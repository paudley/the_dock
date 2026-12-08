//! The shipper's original is authored at its workstation and travels in the
//! crate as one recipient-sealed segment for the shipper, the named consignee and
//! both customs agents. Only a salted commitment enters a signed declaration.
use crate::{
    model::*,
    package::{self, Sealed, Trust},
    store::{self, World},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contents {
    currency: String,
    items: Vec<Item>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    reference: String,
    description: String,
    quantity: u32,
    unit_value_minor: u64,
}
impl Contents {
    fn value(&self) -> Result<u64> {
        ensure!(
            self.currency.len() == 3 && self.currency.bytes().all(|c| c.is_ascii_uppercase()),
            "expected three-letter inventory currency"
        );
        let mut ids = BTreeSet::new();
        self.items.iter().try_fold(0u64, |total, item| {
            name(&item.reference)?;
            ensure!(
                ids.insert(&item.reference)
                    && !item.description.trim().is_empty()
                    && item.quantity > 0,
                "invalid or duplicate inventory item"
            );
            u64::from(item.quantity)
                .checked_mul(item.unit_value_minor)
                .and_then(|v| total.checked_add(v))
                .context("inventory valuation overflow")
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Original {
    run: String,
    subject: String,
    shipper: String,
    release: String,
    salt: String,
    contents: Contents,
}
impl Original {
    fn commitment(&self) -> Result<String> {
        Ok(digest(&serde_json::to_vec(self)?))
    }
}
pub fn restricted(asset: &Asset) -> bool {
    asset.facts.get("restricted") == Some(&1)
}
fn original_path(dir: &Path, asset: &Asset) -> Result<PathBuf> {
    Ok(dir
        .join("workstations")
        .join(name(asset.label("shipper")?)?)
        .join("originals")
        .join(format!("{}.json", name(&asset.id)?)))
}
pub fn compile(template: &Path, dest: &Path, asset: &Asset) -> Result<Vec<u8>> {
    let contents: Contents = package::json(&template.join(format!("{}.json", asset.id)))?;
    contents.value()?;
    let bytes = serde_json::to_vec(&contents)?;
    package::save(&dest.join(format!("{}.json", asset.id)), &bytes)?;
    Ok(bytes)
}
/// The recipients of a crate's sealed inventory, in a fixed order.
fn audience(asset: &Asset) -> Result<[&str; 4]> {
    Ok([
        asset.label("shipper")?,
        asset.label("consignee")?,
        "customs-rotterdam",
        "customs-felixstowe",
    ])
}
pub fn recipient(asset: &Asset, actor: &str) -> Result<bool> {
    Ok(audience(asset)?.contains(&actor))
}
/// Write the shipper's original and return the sealed segment that carries it.
/// `seeds` holds each actor's recipient credential, which is separate from its signing key.
pub fn instantiate(
    build: &Path,
    dir: &Path,
    run: &str,
    h: &Holon,
    seeds: &BTreeMap<String, [u8; 32]>,
    publisher: &package::Key,
) -> Result<Vec<u8>> {
    let a = h.asset();
    let contents: Contents = package::json(&build.join("authoring").join(format!("{}.json", a.id)))
        .context("missing compiled inventory; run dock compile before recreating")?;
    contents.value()?;
    let original = Original {
        run: run.into(),
        subject: a.id.clone(),
        shipper: a.label("shipper")?.into(),
        release: h.release_id.clone(),
        salt: hex::encode(package::secret()?),
        contents,
    };
    package::save_json(&original_path(dir, a)?, &original)?;
    let recipients = audience(a)?
        .into_iter()
        .map(|actor| {
            seeds
                .get(actor)
                .copied()
                .with_context(|| format!("no recipient credential for {actor}"))
        })
        .collect::<Result<Vec<_>>>()?;
    package::seal(
        &a.id,
        &serde_json::to_string(&original)?,
        &recipients,
        publisher,
    )
}
fn read_original(dir: &Path, run: &str, h: &Holon) -> Result<Original> {
    let original: Original = package::json(&original_path(dir, h.asset())?)
        .context("missing shipper original; use a run recreated with this inventory template")?;
    ensure!(
        original.run == run
            && original.subject == h.asset().id
            && original.shipper == h.asset().label("shipper")?
            && original.release == h.release_id,
        "inventory original belongs to another shipment"
    );
    original.contents.value()?;
    Ok(original)
}
pub fn for_declaration(dir: &Path, run: &str, h: &Holon, actor: &str) -> Result<Option<String>> {
    if !restricted(h.asset()) {
        return Ok(None);
    }
    ensure!(
        actor == h.asset().label("shipper")?,
        "only the assigned shipper can commit its inventory original"
    );
    Ok(Some(read_original(dir, run, h)?.commitment()?))
}
pub fn show(dir: &Path, id: &str, actor: &str) -> Result<serde_json::Value> {
    let _guard = store::lock(dir)?;
    let mut w = World::open(dir)?;
    ensure!(
        w.trust.get(actor) == Some(&w.signer(actor)?.public()),
        "invalid local actor credential"
    );
    let run = w.index.run.clone();
    let h = w.load(id)?;
    let owner = h.asset().label("shipper")?;
    let declared = h.field("inventory-commitment");
    let shared = h.history.iter().any(|r| {
        r.request.command.op == "disclose-source"
            && r.request.command.actor == owner
            && r.request.command.target == id
            && r.request.command.args.first().is_some_and(|a| a == actor)
            && r.request.command.inventory_reference.as_deref() == Some(declared)
            && r.evidence
                .get("inventory-commitment")
                .is_some_and(|c| c == declared)
    });
    ensure!(
        actor == owner || shared,
        "the shipper has not shown this original to this actor"
    );
    let original = read_original(dir, &run, h)?;
    let commitment = original.commitment()?;
    ensure!(
        declared.is_empty() || declared == commitment,
        "original differs from signed declaration"
    );
    Ok(
        serde_json::json!({"source":"shipper-workstation","crate":id,"commitment":commitment,"currency":original.contents.currency,"total_value_minor":original.contents.value()?,"items":original.contents.items}),
    )
}
/// Open a copied package's sealed inventory with one recipient credential. The commitment is
/// recomputed from the opened original and compared with the signed declaration, and the
/// original must name this crate, its shipper, its release and the declared voyage.
pub fn open(bytes: &[u8], trust: &Trust, seed: &[u8; 32]) -> Result<serde_json::Value> {
    let (h, sealed) = package::open_sealed(bytes, trust, seed)?;
    let id = &h.asset().id;
    let original: Original = match sealed {
        Sealed::Absent => bail!("{id} carries no recipient-sealed inventory"),
        Sealed::Unavailable => {
            bail!("the private inventory of {id} is unavailable to this recipient credential")
        }
        Sealed::Opened(text) => {
            serde_json::from_str(&text).context("sealed inventory is not a Dock original")?
        }
    };
    ensure!(
        original.subject == *id
            && original.release == h.release_id
            && original.shipper == h.asset().label("shipper")?,
        "sealed inventory names another crate, shipper or release"
    );
    let total = original.contents.value()?;
    let commitment = original.commitment()?;
    let declared = h.field("inventory-commitment");
    if !declared.is_empty() {
        ensure!(
            declared == commitment,
            "sealed original differs from the signed declaration"
        );
        let declaration = h
            .history
            .iter()
            .rev()
            .filter_map(|r| r.request.command.declaration.as_ref())
            .find(|d| d.inventory_commitment.as_deref() == Some(declared))
            .context("signed declaration absent for the declared commitment")?;
        ensure!(
            declaration.voyage == original.run
                && declaration.crate_id == *id
                && declaration.inventory_release == original.release,
            "sealed original names another voyage, crate or release than its signed declaration"
        );
    }
    Ok(serde_json::json!({
        "source": "recipient-sealed-package",
        "crate": id,
        "voyage": original.run,
        "release": original.release,
        "declared": !declared.is_empty(),
        "commitment": commitment,
        "currency": original.contents.currency,
        "total_value_minor": total,
        "items": original.contents.items,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crate_asset() -> Asset {
        Asset {
            id: "lot-09".into(),
            role: "crate".into(),
            home: ORIGIN.into(),
            facts: BTreeMap::from([("restricted".into(), 1)]),
            labels: BTreeMap::from([
                ("shipper".into(), "sender-lot-09".into()),
                ("consignee".into(), "buyer".into()),
            ]),
        }
    }

    // An authenticated empty inventory is a successful opening with no items.
    // Missing private evidence is an error and never reads as an empty inventory.
    #[test]
    fn an_authenticated_empty_inventory_differs_from_unavailable_private_evidence() -> Result<()> {
        let publisher = package::Key::from_seeds(&package::signing_seeds()?)?;
        let trust = Trust::from([("publisher".into(), publisher.public())]);
        let wasm = wat::parse_str("(module)")?;
        let asset = crate_asset();
        let released = package::release(asset.clone(), &wasm, "", Vec::new(), &publisher)?;
        let h = package::read(&released, &trust)?;
        let seeds: BTreeMap<String, [u8; 32]> = audience(&asset)?
            .into_iter()
            .chain(["unrelated"])
            .map(|n| Ok((n.to_owned(), package::secret()?)))
            .collect::<Result<_>>()?;
        let original = Original {
            run: "run".into(),
            subject: asset.id.clone(),
            shipper: "sender-lot-09".into(),
            release: h.release_id.clone(),
            salt: "00".into(),
            contents: Contents {
                currency: "EUR".into(),
                items: Vec::new(),
            },
        };
        let recipients: Vec<_> = audience(&asset)?.iter().map(|n| seeds[*n]).collect();
        let sealed = package::seal(
            &asset.id,
            &serde_json::to_string(&original)?,
            &recipients,
            &publisher,
        )?;
        let package = [released, sealed].concat();
        for actor in audience(&asset)? {
            let opened = open(&package, &trust, &seeds[actor])?;
            assert_eq!(opened["items"], serde_json::json!([]));
            assert_eq!(opened["commitment"], original.commitment()?);
        }
        let refused = open(&package, &trust, &seeds["unrelated"]).unwrap_err();
        assert!(
            format!("{refused:#}").contains("unavailable"),
            "{refused:#}"
        );
        Ok(())
    }
}
