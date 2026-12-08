use crate::{
    guest::Guests,
    inventory::{self, Gap},
    model::*,
    package,
    resolve::{self, CatalogConfig},
    store::{self, Positions, Receipts, World},
};
use anyhow::{Context, Result, bail, ensure};
use std::{collections::BTreeMap, path::PathBuf};

struct Action<'a> {
    w: &'a mut World,
    guests: &'a mut Guests,
    request: &'a Signed,
    receipts: Receipts,
    positions: Positions,
    policy: String,
    catalog: Option<&'a CatalogConfig>,
    /// An arrival repeated an accepted one, so no receipt is due.
    settled: bool,
}
impl Action<'_> {
    fn c(&self) -> &Command {
        &self.request.command
    }
    fn h(&mut self, id: &str) -> Result<&Holon> {
        self.w.load(id)
    }
    fn stage(&mut self, id: &str) -> Result<String> {
        Ok(self.h(id)?.field("stage").into())
    }
    fn at(&self, id: &str, port: &str) -> Result<()> {
        ensure!(
            self.w.zone(id)?.starts_with(&format!("locations/{port}/")),
            "{id} is outside {port} custody"
        );
        Ok(())
    }
    fn actor(&self, expected: &str) -> Result<()> {
        ensure!(
            self.c().actor == expected,
            "{} has no authority for this operation; expected {expected}",
            self.c().actor
        );
        Ok(())
    }
    fn receipt(&mut self, id: &str) -> Result<&mut Receipt> {
        if !self.receipts.contains_key(id) {
            let h = self.w.load(id)?;
            let r = Receipt {
                subject: id.into(),
                previous: h.head.clone(),
                release: h.release_id.clone(),
                writer: self.c().port.clone(),
                request: self.request.clone(),
                minute: self.w.index.minute,
                policy: self.policy.clone(),
                outcome: self.c().op.clone(),
                changes: BTreeMap::new(),
                evidence: BTreeMap::new(),
            };
            self.receipts.insert(id.into(), r);
        }
        self.receipts.get_mut(id).context("missing receipt")
    }
    fn change(&mut self, id: &str, k: &str, v: impl ToString) -> Result<()> {
        self.receipt(id)?.changes.insert(k.into(), v.to_string());
        Ok(())
    }
    fn evidence(&mut self, id: &str, k: &str, v: impl ToString) -> Result<()> {
        self.receipt(id)?.evidence.insert(k.into(), v.to_string());
        Ok(())
    }
    fn cite(&mut self, subject: &str, source: &str) -> Result<()> {
        let head = self.h(source)?.head.clone();
        self.evidence(subject, &format!("state-{source}"), head)
    }
    fn outcome(&mut self, id: &str, s: &str) -> Result<()> {
        self.receipt(id)?.outcome = s.into();
        Ok(())
    }
    fn call(&mut self, id: &str, op: &str, args: [i64; 4]) -> Result<i32> {
        let h = self.w.load(id)?;
        let result = self.guests.call(h, op, args)?;
        self.evidence(id, op, format!("{args:?} => {result}"))?;
        Ok(result)
    }
    fn check(&mut self, id: &str, op: &str, args: [i64; 4]) -> Result<()> {
        ensure!(
            self.call(id, op, args)? == 0,
            "{id} refused {op} with {args:?}"
        );
        Ok(())
    }
    fn move_to(&mut self, id: &str, port: &str, zone: &str) {
        self.positions
            .insert(id.into(), store::place(port, zone, id));
    }
    fn members(&mut self, container: &str) -> Result<Vec<String>> {
        let packed = self.h(container)?.field("members");
        Ok(packed.split_whitespace().map(str::to_owned).collect())
    }
    fn handle(&mut self) -> Result<String> {
        let c = self.c().clone();
        let args = &c.args;
        let permitted = match c.op.as_str() {
            "declare" => 1..=2,
            "finish-lift" | "stow" => 0..=1,
            "reserve" | "power-off" | "power-on" | "drop-on-side" | "dispatch" | "receive"
            | "sail" | "arrive" | "clear-export" | "release-import" | "request-inventory"
            | "authorize-loan" | "deliver" | "sensor-off" => 0..=0,
            "start-lift" => 2..=2,
            "advance" | "inspect" | "weigh" | "accept-loan" | "disclose-source"
            | "offer-custody" | "take-custody" => 1..=1,
            "assess-load" => 3..=3,
            "arrive-foreign" => 2..=2,
            _ => bail!("unknown operation {}", c.op),
        };
        ensure!(
            c.databook.is_some() == (c.op == "arrive-foreign"),
            "only arrive-foreign carries a DataBook, and it requires one"
        );
        ensure!(
            permitted.contains(&args.len()),
            "{} takes {permitted:?} arguments",
            c.op
        );
        match c.op.as_str() {
            "arrive-foreign" => self.arrive_foreign(&c),
            "declare" => self.declare(&c),
            "dispatch" => self.dispatch(&c),
            "receive" => self.receive(&c),
            "clear-export" | "release-import" => self.customs(&c),
            "authorize-loan" | "accept-loan" => self.loan(&c),
            "offer-custody" | "take-custody" => self.custody(&c),
            "request-inventory" | "disclose-source" => self.disclosure(&c),
            "weigh" => self.weigh(&c),
            "reserve" => self.reserve(&c),
            "assess-load" => self.assess_load(&c),
            "start-lift" | "finish-lift" => self.lift(&c),
            "stow" => self.stow(&c),
            "sail" | "arrive" => self.voyage(&c),
            "advance" => self.advance(&c),
            "power-off" | "power-on" | "sensor-off" => self.power(&c),
            "drop-on-side" => self.impact(&c),
            "inspect" => self.inspect(&c),
            "deliver" => self.deliver(&c),
            _ => unreachable!(),
        }
    }
    /// Register a crate whose storage requirement the shipper declared in a DataBook.
    ///
    /// The shipper's authority is checked before the catalog is consulted. The declaration is
    /// normalized into Celsius, assessed against the chosen cold storage and, only if it is
    /// admissible, registered with a signed receipt that records both what the shipper
    /// declared and what the Dock calculated.
    fn arrive_foreign(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        ensure!(c.port == ORIGIN, "foreign crates arrive at {ORIGIN}");
        let text = c.databook.as_deref().context("missing DataBook")?;
        let declared_digest = resolve::sha256(text.as_bytes());
        let (container, consignee) = (c.argument(0)?, c.argument(1)?);

        let shipper = self.h(&c.actor)?.asset().clone();
        let authority = shipper
            .labels
            .get("authority")
            .filter(|_| shipper.role == "shipper")
            .with_context(|| format!("{} has no authority over foreign arrivals", c.actor))?
            .clone();
        let declared = resolve::Declared::parse(text)?;
        let crate_iri = format!("{authority}{id}");
        ensure!(
            declared.requirement().crate_iri == crate_iri,
            "the declaration binds {}, but {} has authority only over {crate_iri}",
            declared.requirement().crate_iri,
            c.actor
        );

        ensure!(
            id != "publisher",
            "{id} names an existing identity and cannot be registered"
        );
        if self.w.index.assets.contains_key(id) {
            let existing = self.h(id)?;
            ensure!(
                existing.asset().labels.get("shipper") == Some(&c.actor)
                    && !existing.field("databook-digest").is_empty(),
                "{id} is registered and did not arrive from {}",
                c.actor
            );
            ensure!(
                existing.field("databook-digest") == declared_digest,
                "{id} is already registered from a different DataBook ({}); this one is {declared_digest}",
                existing.field("databook-digest")
            );
            self.settled = true;
            return Ok("admitted".into());
        }

        self.w.ensure_unclaimed(id)?;
        let catalog = self.catalog.context(
            "this port has no profile catalog; start it with --catalog and --catalog-base",
        )?;
        let resolution = resolve::resolve_declared(declared, catalog)?;
        let (low, high) = (
            resolution.requirement.lower_bound,
            resolution.requirement.upper_bound,
        );
        let kg = resolution
            .requirement
            .kilograms()
            .context("the declared quantity must be a positive number of dock:Kilogram")?;
        ensure!(
            self.h(consignee)?.asset().role == "consignee",
            "{consignee} is not a consignee"
        );
        self.at(container, ORIGIN)?;
        let storage = self.h(container)?.asset().clone();
        ensure!(
            storage.role == "container" && storage.label("type")? == "reefer",
            "{container} is not cold storage"
        );
        let (offered_low, offered_high) = (storage.number("low_c")?, storage.number("high_c")?);
        ensure!(offered_low <= offered_high, "invalid reefer guarantee");
        let donor = resolve::crate_guest(self.w)?;
        let args = [low, high, offered_low, offered_high];
        let result = self
            .guests
            .call(self.w.load(&donor)?, "assess-load", args)?;
        ensure!(
            result == 0,
            "{container} guarantees {offered_low}..{offered_high} Celsius and cannot hold {id}, which needs {low}..{high} Celsius; no crate is registered"
        );

        let (wasm, shapes, operations) = {
            let guest = self.h(&donor)?;
            (
                guest.wasm.clone(),
                guest.shapes.clone(),
                guest.release.operations.clone(),
            )
        };
        let requirement = &resolution.declared;
        let asset = Asset {
            id: id.into(),
            role: "crate".into(),
            home: ORIGIN.into(),
            facts: [("kg", kg), ("low_c", low), ("high_c", high)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect(),
            labels: [
                ("shipper", c.actor.as_str()),
                ("consignee", consignee),
                ("container", container),
                ("commodity", requirement.cargo.as_str()),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        };
        self.w.register(asset, &wasm, &shapes, operations)?;

        let unit = |iri: &str| iri.rsplit('#').next().unwrap_or(iri).to_owned();
        let declared_unit = unit(&requirement.temperature_unit);
        for (key, value) in [
            ("databook-digest", declared_digest.clone()),
            ("declared-unit", declared_unit.clone()),
            ("declared-low", requirement.lower_bound.to_string()),
            ("declared-high", requirement.upper_bound.to_string()),
            ("normalized-low-c", low.to_string()),
            ("normalized-high-c", high.to_string()),
            ("arrival", c.id.clone()),
        ] {
            self.change(id, key, value)?;
        }
        let mut evidence = vec![
            ("declaration-digest", declared_digest),
            ("declaration-iri", resolution.declaration.clone()),
            ("declared-crate", requirement.crate_iri.clone()),
            (
                "declared-requirement",
                format!(
                    "{}..{} {declared_unit}",
                    requirement.lower_bound, requirement.upper_bound
                ),
            ),
            (
                "declared-interval-hours",
                format!("{}..{}", requirement.from_hour, requirement.to_hour),
            ),
            ("normalized-requirement", format!("{low}..{high} Celsius")),
            ("offered-container", container.to_owned()),
            (
                "offered-guarantee",
                format!("{offered_low}..{offered_high} Celsius"),
            ),
            ("assess-load", format!("{args:?} => {result}")),
            ("assess-load-guest", donor),
            ("shipper-signature", self.request.signature.clone()),
        ];
        match &resolution.conversion {
            Some(conversion) => {
                for (key, value) in [
                    ("profile-version", &conversion.version),
                    ("block-digest", &conversion.block_digest),
                ] {
                    self.change(id, key, value)?;
                }
                evidence.extend([
                    ("catalog", conversion.catalog.clone()),
                    ("profile", conversion.profile.clone()),
                    ("profile-version", conversion.version.clone()),
                    ("profile-digest", conversion.profile_digest.clone()),
                    ("transform", conversion.transform.clone()),
                    ("block", conversion.block.clone()),
                    ("block-digest", conversion.block_digest.clone()),
                ]);
            }
            None => evidence.push(("conversion", "none; declared in Celsius".into())),
        }
        for (key, value) in evidence {
            self.evidence(id, key, value)?;
        }
        Ok("admitted".into())
    }

    fn declare(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, ORIGIN)?;
        let stage = self.stage(id)?;
        ensure!(
            port == ORIGIN && ["", "received", "secure-stored"].contains(&stage.as_str()),
            "declaration requires an origin crate awaiting export"
        );
        let a = self.h(id)?.asset().clone();
        ensure!(a.role == "crate", "only crates carry declarations");
        self.actor(a.label("shipper")?)?;
        let d = c
            .declaration
            .as_ref()
            .context("missing signed declaration")?;
        let h = self.h(id)?;
        ensure!(
            d.crate_id == id
                && d.inventory_release == h.release_id
                && d.voyage == c.run
                && d.origin == ORIGIN
                && d.destination == DEST
                && d.consignee == c.argument(0)?,
            "declaration is outside this crate, release or voyage"
        );
        validate_declaration(d, &h.shapes, inventory::restricted(&a))?;
        if let Some(commitment) = &d.inventory_commitment {
            if h.field("inventory-commitment") != commitment && a.facts.contains_key("loan") {
                self.change(id, "loan", "awaiting-authorization")?;
                self.change(id, "loan-offer", "")?;
            }
            self.change(id, "inventory-commitment", commitment)?;
        }
        self.check(&c.actor, "declare", [d.gross_kg, 1, 0, 0])?;
        if stage.is_empty() {
            self.change(id, "stage", "declared")?;
        }
        self.change(id, "importer", c.argument(0)?)?;
        self.change(id, "declaration", &c.id)?;
        self.evidence(id, "shipper-signature", self.request.signature.clone())?;

        Ok(c.op.clone())
    }

    fn dispatch(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, ORIGIN)?;
        ensure!(
            port == ORIGIN && ["", "declared"].contains(&self.stage(id)?.as_str()),
            "dispatch requires a crate in the origin warehouse"
        );
        let owner = self.h(id)?.asset().label("shipper")?.to_owned();
        self.actor(&owner)?;
        self.change(id, "stage", "dispatched")?;
        self.move_to(id, ORIGIN, "receiving");

        Ok(c.op.clone())
    }

    fn receive(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.actor(port)?;
        self.at(id, port)?;
        let was_dispatched = self.stage(id)? == "dispatched";
        self.check(port, "receive", [i64::from(was_dispatched), 1, 0, 0])
            .context("receiving requires a dispatched crate")?;
        self.change(id, "stage", "received")?;
        let a = self.h(id)?.asset();
        let custodian = if inventory::restricted(a) {
            a.label("shipper")?.to_owned()
        } else {
            port.into()
        };
        self.change(id, "custodian", custodian)?;

        Ok(c.op.clone())
    }

    fn customs(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, port)?;
        let export = c.op == "clear-export";
        ensure!(
            port == if export { ORIGIN } else { DEST },
            "incorrect customs jurisdiction"
        );
        self.actor(&format!("customs-{port}"))?;
        let h = self.h(id)?;
        let a = h.asset().clone();
        ensure!(
            if export {
                matches!(h.field("stage"), "received" | "secure-stored")
            } else {
                h.field("stage") == "unloaded"
            },
            "crate is outside the customs clearance stage"
        );
        let declaration = h
            .history
            .iter()
            .find(|r| {
                r.request.command.id == h.field("declaration") && r.request.command.op == "declare"
            })
            .context("no signed declaration for this crate")?
            .request
            .clone();
        package::verify(&declaration, &self.w.trust)?;
        let d = declaration
            .command
            .declaration
            .as_ref()
            .context("signed declaration missing")?;
        let h = self.h(id)?;
        validate_declaration(d, &h.shapes, inventory::restricted(&a))?;
        ensure!(
            d.inventory_commitment.as_deref().unwrap_or("") == h.field("inventory-commitment"),
            "declaration commitment differs from current inventory"
        );
        ensure!(
            declaration.command.actor == a.label("shipper")?
                && d.crate_id == id
                && d.voyage == c.run
                && d.origin == ORIGIN
                && d.destination == DEST
                && d.inventory_release == h.release_id,
            "declaration subject, voyage, revision or signer mismatch"
        );
        let importer_matches = d.consignee == a.label("consignee")?;
        let observed = h
            .state
            .get("weighed-kg")
            .map(|v| v.parse::<i64>())
            .transpose()?;

        self.policy = self.h(&c.actor)?.asset().label("policy")?.into();
        self.cite(id, &c.actor)?;
        let inputs = if export {
            [1, d.gross_kg, 0, 0]
        } else {
            [
                i64::from(importer_matches),
                d.gross_kg,
                i64::from(observed.is_some()),
                observed.unwrap_or(0),
            ]
        };
        let decision = self.call(&c.actor, &c.op, inputs)?;
        let hold = if inventory::restricted(&a) {
            self.inspect_inventory(id, d)?
        } else {
            None
        };
        let hold = match hold {
            Some(reason) => Some(reason),
            None if decision != 0 => Some("declaration does not match import evidence"),
            None => None,
        };
        if let Some(reason) = hold {
            self.change(id, "hold-reason", reason)?;
            self.change(id, "customs", "held")?;
            self.evidence(id, "signed-declaration", &declaration.command.id)?;
            if let Some(kg) = observed {
                self.evidence(id, "observed-kg", kg)?;
            }
            self.evidence(id, "declared-kg", d.gross_kg)?;
            self.outcome(id, "customs-hold")?;
            return Ok("customs-hold".into());
        }
        self.evidence(id, "signed-declaration", &declaration.command.id)?;
        self.change(
            id,
            "stage",
            if export { "export-cleared" } else { "released" },
        )?;
        self.change(
            id,
            "customs",
            if export { "export-cleared" } else { "released" },
        )?;
        self.change(id, "hold-reason", "")?;
        if !export {
            self.move_to(id, DEST, "released");
        }

        Ok(c.op.clone())
    }

    /// This station opens the carried inventory with its own recipient credential, binds it to
    /// the signed declaration and applies its inventory rule. Returns the public hold reason, if any.
    fn inspect_inventory(&mut self, id: &str, d: &Declaration) -> Result<Option<&'static str>> {
        let actor = self.c().actor.clone();
        let commitment = d
            .inventory_commitment
            .clone()
            .context("missing commitment")?;
        let a = self.h(id)?.asset().clone();
        let bytes = self.w.package_bytes(id)?;
        let seed = self.w.recipient_seed(&actor)?;
        let gap = inventory::review(&bytes, &self.w.trust, seed.as_ref(), d)?;
        let papers = if a.facts.contains_key("loan") {
            Some(self.loan_papers(id, &commitment)?)
        } else {
            None
        };
        let loan_ready = papers.as_ref().is_none_or(Option::is_some);
        let opened = !matches!(
            gap,
            Some(Gap::Absent | Gap::NoCredential | Gap::Unavailable)
        );
        let admitted = self.call(
            &actor,
            "inspect-inventory",
            [
                1,
                i64::from(opened),
                i64::from(loan_ready),
                i64::from(gap.is_none()),
            ],
        )? == 0;
        let release = self.h(id)?.release_id.clone();
        self.evidence(id, "inventory-commitment", &commitment)?;
        self.evidence(id, "inventory-release", release)?;
        self.evidence(id, "inventory-recipient", &actor)?;
        self.evidence(id, "inventory-check", gap.map_or("bound", Gap::check))?;
        self.evidence(id, "loan-ready", loan_ready)?;
        if let Some(Some((offer, acceptance))) = papers {
            self.evidence(id, "loan-authorization", offer)?;
            self.evidence(id, "loan-acceptance", acceptance)?;
        }
        Ok(match gap {
            Some(gap) => Some(gap.reason()),
            None if !loan_ready => Some(LOAN_GAP),
            None if !admitted => Some(POLICY_GAP),
            None => None,
        })
    }

    /// The lender's authorization and the borrower's acceptance of this inventory revision, as
    /// the signed command IDs recorded in the crate's history.
    fn loan_papers(&mut self, id: &str, commitment: &str) -> Result<Option<(String, String)>> {
        let h = self.h(id)?;
        let (lender, borrower) = (h.asset().label("shipper")?, h.asset().label("consignee")?);
        let covers = |r: &Receipt| {
            r.request.command.inventory_reference.as_deref() == Some(commitment)
                && r.evidence
                    .get("inventory-commitment")
                    .is_some_and(|v| v == commitment)
        };
        let Some(offer) = h.history.iter().rev().find(|r| {
            r.request.command.op == "authorize-loan"
                && r.request.command.actor == lender
                && covers(r)
        }) else {
            return Ok(None);
        };
        let offer = &offer.request.command.id;
        Ok(h.history
            .iter()
            .rev()
            .find(|r| {
                r.request.command.op == "accept-loan"
                    && r.request.command.actor == borrower
                    && r.request.command.args.first() == Some(offer)
                    && r.evidence.get("authorization") == Some(offer)
                    && covers(r)
            })
            .filter(|_| h.field("loan") == "accepted")
            .map(|r| (offer.clone(), r.request.command.id.clone())))
    }

    fn declared_reference(&mut self, c: &Command) -> Result<String> {
        let committed = self.h(&c.target)?.field("inventory-commitment");
        ensure!(
            !committed.is_empty() && Some(committed) == c.inventory_reference.as_deref(),
            "signed inventory reference differs from the declared revision"
        );
        Ok(committed.into())
    }

    fn loan(&mut self, c: &Command) -> Result<String> {
        let id = &c.target;
        self.at(id, ORIGIN)?;
        ensure!(
            c.port == ORIGIN,
            "loan paperwork belongs to the exporting port"
        );
        let h = self.h(id)?;
        let a = h.asset().clone();
        ensure!(
            a.facts.get("loan") == Some(&1),
            "shipment is outside the museum loan policy"
        );
        let offered = h.field("loan") == "offered";
        let offer_id = h.field("loan-offer").to_owned();
        let reference = self.declared_reference(c)?;
        if c.op == "authorize-loan" {
            self.actor(a.label("shipper")?)?;
            self.check(&c.actor, "authorize-loan", [1, a.number("loan")?, 0, 0])?;
            self.change(id, "loan", "offered")?;
            self.change(id, "loan-offer", &c.id)?;
            self.evidence(id, "borrower", a.label("consignee")?)?;
        } else {
            self.actor(a.label("consignee")?)?;
            let matches_offer = c.argument(0)? == offer_id;
            self.check(
                &c.actor,
                "accept-loan",
                [i64::from(offered), i64::from(matches_offer), 0, 0],
            )?;
            self.change(id, "loan", "accepted")?;
            self.evidence(id, "authorization", offer_id)?;
        }
        self.evidence(id, "inventory-commitment", reference)?;
        Ok(c.op.clone())
    }

    fn custody(&mut self, c: &Command) -> Result<String> {
        let id = &c.target;
        self.at(id, &c.port)?;
        let h = self.h(id)?;
        let a = h.asset().clone();
        ensure!(
            inventory::restricted(&a),
            "secure handoff requires a restricted crate"
        );
        let stage = h.field("stage").to_owned();
        let current = h.field("custodian").to_owned();
        let peer = match (c.port.as_str(), stage.as_str(), current.as_str()) {
            (ORIGIN, "received" | "secure-stored", ORIGIN) => a.label("shipper")?,
            (ORIGIN, "received", holder) if holder == a.label("shipper")? => ORIGIN,
            (DEST, "arrived", ORIGIN) => DEST,
            (DEST, "released", DEST) => a.label("consignee")?,
            _ => bail!("secure handoff unavailable in {stage} for {current}"),
        };
        if c.op == "offer-custody" {
            self.actor(&current)?;
            ensure!(c.argument(0)? == peer, "ineligible custody recipient");
            self.change(id, "offered-to", peer)?;
            self.change(id, "custody-offer", &c.id)?;
        } else {
            ensure!(
                h.field("offered-to") == peer && h.field("custody-offer") == c.argument(0)?,
                "no matching outstanding custody offer"
            );
            self.actor(peer)?;
            self.evidence(id, "previous-custodian", &current)?;
            self.change(id, "custodian", peer)?;
            self.change(id, "custody-offer", "")?;
            self.change(id, "offered-to", "")?;
            if peer == a.label("shipper")? {
                self.change(id, "stage", "returned")?;
                self.move_to(id, &c.port, "warehouse");
            }
        }
        Ok(c.op.clone())
    }

    fn disclosure(&mut self, c: &Command) -> Result<String> {
        let id = &c.target;
        self.at(id, &c.port)?;
        let a = self.h(id)?.asset().clone();
        ensure!(
            inventory::restricted(&a),
            "crate has no restricted inventory"
        );
        if c.op == "disclose-source" {
            self.actor(a.label("shipper")?)?;
            let reference = self.declared_reference(c)?;
            ensure!(
                self.h(c.argument(0)?)?.asset().role == "observer",
                "name a teaching observer"
            );
            self.evidence(id, "inventory-commitment", reference)?;
            self.outcome(id, "workstation-original-shown")?;
            return Ok("workstation-original-shown".into());
        }
        let result = if inventory::recipient(&a, &c.actor)? {
            "sealed-inventory-unavailable"
        } else {
            "inventory-access-denied"
        };
        self.outcome(&c.actor, result)?;
        self.change(&c.actor, "last-inventory-request", result)?;
        Ok(result.into())
    }

    fn weigh(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, DEST)?;
        self.actor("customs-felixstowe")?;
        ensure!(
            port == DEST && self.stage(id)? == "unloaded",
            "destination weighing requires unloaded cargo"
        );
        let measured: i64 = c.argument(0)?.parse()?;
        ensure!(measured > 0, "invalid measured mass");
        self.evidence(id, "measurement-kg", measured)?;
        self.change(id, "weighed-kg", measured)?;

        Ok(c.op.clone())
    }

    fn reserve(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, port)?;
        self.actor(port)?;
        let stage = self.stage(id)?;
        let secure = port == ORIGIN
            && stage == "received"
            && self.h(id)?.asset().facts.get("restricted") == Some(&1);
        ensure!(
            secure
                || stage
                    == if port == ORIGIN {
                        "export-cleared"
                    } else {
                        "arrived"
                    },
            "cannot reserve a bay from {stage}"
        );
        if inventory::restricted(self.h(id)?.asset()) {
            ensure!(
                self.h(id)?.field("custodian") == port
                    && self.h(id)?.field("offered-to").is_empty(),
                "dock must hold accepted custody for secure handling"
            );
        }
        if secure {
            let used = self
                .w
                .index
                .assets
                .values()
                .filter(|e| {
                    e.path
                        .starts_with(format!("locations/{port}/dock/secure-bay"))
                })
                .count() as i64;
            let capacity = self.h(port)?.asset().number("secure")?;
            self.check(port, "secure-staging", [used + 1, capacity, 0, 0])?;
            self.change(id, "handling", "secure-storage")?;
            self.change(id, "stage", "at-bay")?;
            self.move_to(id, port, "secure-bay");
            return Ok("secure-bay-reserved".into());
        }
        let used = self
            .w
            .index
            .assets
            .values()
            .filter(|e| {
                e.path
                    .starts_with(format!("locations/{port}/dock/loading-bay"))
            })
            .count() as i64;
        let bays = self.h(port)?.asset().number("bays")?;
        self.check(port, "reserve-bay", [used + 1, bays, 0, 0])?;
        self.change(id, "stage", "at-bay")?;
        self.move_to(id, port, "loading-bay");

        Ok(c.op.clone())
    }

    fn assess_load(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, port)?;
        self.actor(port)?;
        let a = self.h(id)?.asset().clone();
        let container = c.argument(0)?;
        self.at(container, port)?;
        let low = c.argument(1)?.parse()?;
        let high = c.argument(2)?.parse()?;
        ensure!(low <= high, "reversed guarantee bounds");
        let result = self.call(
            id,
            "assess-load",
            [a.number("low_c")?, a.number("high_c")?, low, high],
        )?;
        let outcome: String = if result == 0 {
            "admissible"
        } else {
            "temperature-guarantee-mismatch"
        }
        .into();
        self.evidence(id, "offered-container", container)?;
        self.outcome(id, &outcome)?;

        Ok(outcome)
    }

    fn lift(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, port)?;
        let start = c.op == "start-lift";
        ensure!(
            self.stage(id)? == if start { "at-bay" } else { "lifting" },
            "lift is in the wrong stage"
        );
        let crane = if start {
            c.argument(0)?.to_owned()
        } else {
            self.h(id)?.field("crane").into()
        };
        let crew = if start {
            c.argument(1)?.to_owned()
        } else {
            self.h(id)?.field("crew").into()
        };
        self.actor(&crew)?;
        self.at(&crew, port)?;
        self.at(&crane, port)?;
        let a = self.h(id)?.asset().clone();
        if inventory::restricted(&a) {
            ensure!(
                self.h(id)?.field("custodian") == port,
                "restricted lift requires dock custody"
            );
        }
        if start {
            let crane_free = self.h(&crane)?.field("busy").is_empty();
            let crew_free = self.h(&crew)?.field("busy").is_empty();
            self.check(
                &crew,
                "assign-crew",
                [i64::from(crane_free && crew_free), 1, 0, 0],
            )?;
            let limit = self.h(&crane)?.asset().number("lift_kg")?;
            self.check(&crane, "lift", [a.number("kg")?, limit, 0, 0])?;
            self.change(id, "crane", &crane)?;
            self.change(id, "crew", &crew)?;
            self.change(id, "stage", "lifting")?;
            self.change(&crane, "busy", id)?;
            self.change(&crew, "busy", id)?;
        } else {
            ensure!(
                self.h(&crane)?.field("busy") == id && self.h(&crew)?.field("busy") == id,
                "unmatched active lift"
            );
            self.check(&crane, "finish-lift", [1, 1, 0, 0])?;
            let storage = self.h(id)?.field("handling") == "secure-storage";
            ensure!(
                c.args.is_empty() || port == ORIGIN && !storage,
                "a container can only be selected for export packing"
            );
            if storage {
                self.change(id, "stage", "secure-stored")?;
                self.change(id, "handling", "")?;
            } else if port == ORIGIN {
                ensure!(
                    self.h(id)?.field("customs") != "held",
                    "customs hold prevents packing"
                );
                let container = c
                    .args
                    .first()
                    .map(String::as_str)
                    .unwrap_or(a.label("container")?);
                self.at(container, port)?;
                ensure!(
                    self.h(container)?.field("stage") != "stowed",
                    "container already stowed"
                );
                let box_asset = self.h(container)?.asset().clone();
                ensure!(
                    box_asset.role == "container" && box_asset.number("feet")? == 20,
                    "expected a 20-foot container"
                );
                if inventory::restricted(&a) {
                    ensure!(
                        box_asset.facts.get("secure") == Some(&1),
                        "secure container required"
                    );
                }
                if a.facts.get("upright") == Some(&1) {
                    ensure!(
                        box_asset.facts.get("upright") == Some(&1),
                        "upright stowage required"
                    );
                }
                self.cite(id, container)?;
                self.cite(id, port)?;
                if let (Some(lo), Some(hi)) = (a.facts.get("low_c"), a.facts.get("high_c")) {
                    ensure!(
                        box_asset.label("type")? == "reefer"
                            && self.h(container)?.field("power") != "off",
                        "powered reefer required"
                    );
                    ensure!(
                        box_asset.number("low_c")? <= box_asset.number("high_c")?,
                        "invalid reefer guarantee"
                    );
                    self.check(
                        id,
                        "assess-load",
                        [
                            *lo,
                            *hi,
                            box_asset.number("low_c")?,
                            box_asset.number("high_c")?,
                        ],
                    )?;
                    let powered = self.h(port)?.asset().number("powered")?;
                    let existing = self.w.index.assets.keys().cloned().collect::<Vec<_>>();
                    let mut used = 0;
                    for other in existing {
                        if other != container
                            && self
                                .w
                                .zone(&other)?
                                .starts_with(&format!("locations/{port}/"))
                            && self.h(&other)?.field("plugged") == "yes"
                        {
                            used += 1;
                        }
                    }
                    self.check(port, "reserve-bay", [used + 1, powered, 0, 0])?;
                    self.change(container, "plugged", "yes")?;
                }
                let mut members = self.members(container)?;
                let mut load = box_asset.number("tare_kg")? + a.number("kg")?;
                for member in &members {
                    load += self.h(member)?.asset().number("kg")?;
                }
                self.check(
                    container,
                    "admit-weight",
                    [load, box_asset.number("gross_kg")?, 0, 0],
                )?;
                members.push(id.into());
                self.change(container, "members", members.join(" "))?;
                self.change(id, "container", container)?;
                self.change(id, "stage", "packed")?;
                self.move_to(id, port, "packed");
            } else {
                let container = self.h(id)?.field("container").to_owned();
                let members = self
                    .members(&container)?
                    .into_iter()
                    .filter(|m| m != id)
                    .collect::<Vec<_>>();
                self.change(&container, "members", members.join(" "))?;
                self.change(id, "container", "")?;
                self.change(id, "stage", "unloaded")?;
                self.move_to(id, port, "arrivals");
            }
            self.change(&crew, "busy", "")?;
            self.change(&crane, "busy", "")?;
        }

        Ok(c.op.clone())
    }

    fn stow(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, ORIGIN)?;
        self.actor(ORIGIN)?;
        ensure!(
            port == ORIGIN && self.w.index.route == "alongside",
            "vessel unavailable"
        );
        let members = self.members(id)?;
        ensure!(
            !members.is_empty() && self.stage(id)? != "stowed",
            "container is empty or stowed"
        );
        let ship = "north-star";
        let mut manifest = self
            .h(ship)?
            .field("containers")
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let slots = self.h(ship)?.asset().number("slots")?;
        self.check(ship, "book-slot", [manifest.len() as i64 + 1, slots, 0, 0])?;
        let mut gross = self.h(id)?.asset().number("tare_kg")?;
        for member in &members {
            ensure!(self.stage(member)? == "packed", "crate is not packed");
            gross += self.h(member)?.asset().number("kg")?;
        }
        let crane = c
            .args
            .first()
            .map(String::as_str)
            .unwrap_or("crane-rotterdam-1");
        self.at(crane, port)?;
        ensure!(
            self.h(crane)?.field("busy").is_empty(),
            "quayside crane is busy"
        );
        let max = self.h(crane)?.asset().number("lift_kg")?;
        self.check(crane, "lift", [gross, max, 0, 0])?;
        manifest.push(id.into());
        self.change(ship, "containers", manifest.join(" "))?;
        self.change(id, "stage", "stowed")?;
        self.change(id, "plugged", "")?;
        self.move_to(id, port, "aboard");
        for member in members {
            self.change(&member, "stage", "stowed")?;
            self.move_to(&member, port, "aboard");
        }

        Ok(c.op.clone())
    }

    fn voyage(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        let depart = c.op == "sail";
        self.actor(port)?;
        ensure!(
            id == "north-star"
                && port == if depart { ORIGIN } else { DEST }
                && self.w.index.route == if depart { "alongside" } else { "sailing" },
            "invalid voyage handoff"
        );
        let ship = self.h(id)?;
        let containers = ship
            .field("containers")
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        ensure!(!containers.is_empty(), "empty sailing");
        let departure = ship
            .history
            .iter()
            .find(|r| r.request.command.op == "sail")
            .cloned();
        let mut cargo = containers.clone();
        for b in &containers {
            cargo.extend(self.members(b)?);
        }
        self.check(id, &c.op, [1, 1, 0, 0])?;
        let location = if depart { SEA } else { DEST };
        for item in &cargo {
            self.at(item, if depart { ORIGIN } else { SEA })?;
            let h = self.h(item)?;
            let old = h.head.clone();
            if !depart {
                let expected = departure
                    .as_ref()
                    .context("missing departure manifest")?
                    .evidence
                    .get(item)
                    .context("undeclared asset")?;
                ensure!(
                    h.history
                        .iter()
                        .any(|r| r.previous == *expected && r.request.command.op == "sail"),
                    "departure manifest mismatch for {item}"
                );
            }
            self.evidence(id, item, old)?;
            self.change(item, "stage", if depart { "sailing" } else { "arrived" })?;
            self.move_to(item, location, if depart { "aboard" } else { "arrivals" });
        }
        self.cite(port, id)?;
        self.change(port, "last-vessel", id)?;
        self.w.index.route = if depart { "sailing" } else { "docked" }.into();
        self.change(id, "stage", self.w.index.route.clone())?;
        self.move_to(id, location, if depart { "aboard" } else { "arrivals" });

        Ok(c.op.clone())
    }

    fn advance(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.actor(port)?;
        ensure!(id == port, "clock target must be the acting port");
        let timekeeper = if self.w.index.route == "docked" {
            DEST
        } else {
            ORIGIN
        };
        ensure!(port == timekeeper, "voyage clock belongs to {timekeeper}");
        let delta: i64 = c.argument(0)?.parse()?;
        ensure!(
            (1..=10080).contains(&delta),
            "advance must be 1 to 10080 minutes"
        );
        let now = self
            .w
            .index
            .minute
            .checked_add(delta)
            .context("clock overflow")?;
        self.w.index.minute = now;
        self.change(port, "clock", now)?;
        let ids = self.w.index.assets.keys().cloned().collect::<Vec<_>>();
        for b in ids {
            let zone = self.w.zone(&b)?;
            if !(zone.starts_with(&format!("locations/{port}/"))
                || port == ORIGIN && zone.starts_with("locations/at-sea/"))
            {
                continue;
            }
            if self.h(&b)?.field("power") != "off" {
                continue;
            }
            let sensor = self.h(&b)?.field("sensor") != "off";
            for member in self.members(&b)? {
                if let Some(max) = self.h(&member)?.asset().facts.get("exposure_min").copied() {
                    self.cite(&member, &b)?;
                    if sensor {
                        let previous = self
                            .h(&member)?
                            .state
                            .get("exposure")
                            .map(|s| s.parse())
                            .transpose()?
                            .unwrap_or(0i64);
                        let total = previous + delta;
                        self.change(&member, "exposure", total)?;
                        self.evidence(
                            &member,
                            "simulated-sensor",
                            format!("{b}: 12 C throughout minutes {}..{now}", now - delta),
                        )?;
                        if self.call(&member, "exposure", [total, max, 0, 0])? != 0 {
                            self.change(&member, "condition", "spoiled")?;
                        }
                    } else if self.h(&member)?.field("condition") != "spoiled" {
                        self.change(&member, "condition", "unresolved")?;
                    }
                }
            }
        }

        Ok(c.op.clone())
    }

    fn power(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.actor(port)?;
        let zone = self.w.zone(id)?;
        ensure!(
            zone.starts_with(&format!("locations/{port}/"))
                || (port == ORIGIN && zone.starts_with("locations/at-sea/")),
            "equipment outside port/voyage authority"
        );
        ensure!(
            self.h(id)?.asset().label("type")? == "reefer",
            "requires a reefer"
        );
        self.check(id, "power", [1, 1, 0, 0])?;
        if c.op == "sensor-off" {
            self.change(id, "sensor", "off")?;
        } else {
            self.change(id, "power", if c.op == "power-off" { "off" } else { "on" })?;
        }

        Ok(c.op.clone())
    }

    fn impact(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, port)?;
        ensure!(self.stage(id)? == "lifting", "no active lift");
        let crane = self.h(id)?.field("crane").to_owned();
        self.actor(&crane)?;
        self.change(&crane, "last-impact", id)?;
        self.cite(id, &crane)?;
        let upright = *self.h(id)?.asset().facts.get("upright").unwrap_or(&0);
        if self.call(id, "impact", [1, upright, 0, 0])? != 0 {
            self.change(id, "condition", "inspection-required")?;
        }

        Ok(c.op.clone())
    }

    fn inspect(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, port)?;
        ensure!(
            self.h(id)?.field("condition") == "inspection-required",
            "no open condition inspection"
        );
        let role = if port == DEST { "consignee" } else { "shipper" };
        let who = self.h(id)?.asset().label(role)?.to_owned();
        self.actor(&who)?;
        ensure!(
            ["damaged", "intact"].contains(&c.argument(0)?),
            "expected damaged or intact"
        );
        let inspection_open = self.h(id)?.field("condition") == "inspection-required";
        self.check(&who, "inspect", [i64::from(inspection_open), 1, 0, 0])?;
        self.change(id, "condition", c.argument(0)?)?;

        Ok(c.op.clone())
    }

    fn deliver(&mut self, c: &Command) -> Result<String> {
        let id = c.target.as_str();
        let port = c.port.as_str();
        self.at(id, DEST)?;
        ensure!(port == DEST, "import release required");
        let a = self.h(id)?.asset().clone();
        let consignee = a.label("consignee")?;
        self.actor(consignee)?;
        if inventory::restricted(&a) {
            ensure!(
                self.h(id)?.field("custodian") == consignee,
                "consignee must accept the dock custody offer"
            );
        }
        let released = self.stage(id)? == "released";
        self.check(consignee, "accept-custody", [i64::from(released), 1, 0, 0])
            .context("import release required")?;
        self.change(id, "stage", "delivered")?;
        self.change(id, "custodian", consignee)?;
        if let Some(deadline) = a.facts.get("deadline_min") {
            let late = self.call(id, "deadline", [self.w.index.minute, *deadline, 0, 0])? != 0;
            self.change(id, "delivery", if late { "late" } else { "on-time" })?;
        }

        Ok(c.op.clone())
    }
}

pub fn execute(
    w: &mut World,
    guests: &mut Guests,
    catalog: Option<&CatalogConfig>,
    req: &Signed,
) -> Result<String> {
    let c = &req.command;
    package::verify(req, &w.trust)?;
    for n in [&c.id, &c.actor, &c.target] {
        name(n)?;
    }
    ensure!(
        c.run == w.index.run && [ORIGIN, DEST].contains(&c.port.as_str()),
        "request belongs to another run or port"
    );
    let hash = digest(&serde_json::to_vec(req)?);
    if let Some((original, result)) = w.index.done.get(&c.id) {
        ensure!(
            *original == hash,
            "command ID already has different signed inputs"
        );
        return Ok(result.clone());
    }
    let policy = w.load(&c.port)?.asset().label("policy")?.to_owned();
    let mut a = Action {
        w,
        guests,
        request: req,
        receipts: BTreeMap::new(),
        positions: BTreeMap::<String, PathBuf>::new(),
        policy,
        catalog,
        settled: false,
    };
    let result = a.handle()?;
    ensure!(
        !a.receipts.is_empty() || a.settled,
        "operation produced no receipt"
    );
    a.w.commit(req, a.receipts, a.positions, &result)?;
    Ok(result)
}

fn validate_declaration(d: &Declaration, shapes: &str, restricted: bool) -> Result<()> {
    ensure!(
        d.inventory_commitment.is_some() == restricted,
        "incorrect inventory commitment for this declaration"
    );
    name(&d.consignee)?;
    name(&d.inventory_release)?;
    let mut data = format!(
        "<urn:dock:form> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:dock:Declaration> .\n<urn:dock:form> <urn:dock:consignee> <urn:dock:{}> .\n<urn:dock:form> <urn:dock:inventoryRelease> <urn:dock:head:{}> .\n<urn:dock:form> <urn:dock:grossKg> \"{}\"^^<http://www.w3.org/2001/XMLSchema#integer> .",
        d.consignee, d.inventory_release, d.gross_kg
    );
    if let Some(commitment) = &d.inventory_commitment {
        ensure!(
            commitment.len() == 64
                && commitment
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "invalid inventory commitment"
        );
        data.push_str(&format!(
            "\n<urn:dock:form> <urn:dock:inventoryCommitment> \"{commitment}\" ."
        ));
    }
    crate::guest::validate(&data, shapes)
}
