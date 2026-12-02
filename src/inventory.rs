//! The shipper's original stays at its workstation. Only a salted commitment
//! enters a signed declaration. GTS recipient opening belongs to the transport.
use crate::{
    model::*,
    package,
    store::{self, World},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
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
        ensure!(!self.items.is_empty(), "inventory needs at least one item");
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
pub fn instantiate(build: &Path, dir: &Path, run: &str, h: &Holon) -> Result<()> {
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
    package::save_json(&original_path(dir, a)?, &original)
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
pub fn recipient(asset: &Asset, actor: &str) -> Result<bool> {
    Ok(actor == asset.label("shipper")?
        || actor == asset.label("consignee")?
        || matches!(actor, "customs-rotterdam" | "customs-felixstowe"))
}
pub fn show(dir: &Path, id: &str, actor: &str) -> Result<serde_json::Value> {
    let _guard = store::lock(dir)?;
    let mut w = World::open(dir)?;
    ensure!(
        w.trust.get(actor) == Some(&w.signer(actor)?.verifying_key().to_bytes()),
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
