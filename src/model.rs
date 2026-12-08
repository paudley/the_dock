use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const ORIGIN: &str = "rotterdam";
pub const DEST: &str = "felixstowe";
pub const SEA: &str = "at-sea";
pub const LOAN_GAP: &str =
    "customs holds the crate because the loan paperwork does not cover the declared inventory";
pub const POLICY_GAP: &str =
    "customs holds the crate because its policy refused the inventory evidence";

pub fn name(s: &str) -> Result<&str> {
    ensure!(
        !s.is_empty()
            && s.len() <= 80
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "invalid identifier {s:?}"
    );
    Ok(s)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub id: String,
    pub role: String,
    pub home: String,
    #[serde(default)]
    pub facts: BTreeMap<String, i64>,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}
impl Asset {
    pub fn number(&self, key: &str) -> Result<i64> {
        self.facts
            .get(key)
            .copied()
            .ok_or_else(|| anyhow::anyhow!("{} lacks fact {key}", self.id))
    }
    pub fn label(&self, key: &str) -> Result<&str> {
        self.labels
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("{} lacks binding {key}", self.id))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub asset: Asset,
    pub wasm: String,
    pub shapes: String,
    pub operations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    pub crate_id: String,
    pub voyage: String,
    pub origin: String,
    pub destination: String,
    pub consignee: String,
    pub inventory_release: String,
    pub gross_kg: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_commitment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub run: String,
    pub id: String,
    pub port: String,
    pub actor: String,
    pub op: String,
    pub target: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration: Option<Declaration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_reference: Option<String>,
    /// The shipper's declaration DataBook, byte for byte, for `arrive-foreign`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databook: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Signed {
    pub command: Command,
    pub signature: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub subject: String,
    pub previous: String,
    pub release: String,
    pub writer: String,
    pub request: Signed,
    pub minute: i64,
    pub policy: String,
    pub outcome: String,
    pub evidence: BTreeMap<String, String>,
    pub changes: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct Holon {
    pub release: Release,
    pub release_id: String,
    pub wasm: Vec<u8>,
    pub shapes: String,
    pub head: String,
    pub history: Vec<Receipt>,
    pub state: BTreeMap<String, String>,
    /// A recipient-sealed inventory segment follows the release.
    pub sealed: bool,
}
impl Holon {
    pub fn asset(&self) -> &Asset {
        &self.release.asset
    }
    pub fn field(&self, k: &str) -> &str {
        self.state.get(k).map(String::as_str).unwrap_or("")
    }
}

pub fn digest(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

impl Command {
    pub fn argument(&self, index: usize) -> Result<&str> {
        self.args
            .get(index)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing {} argument {}", self.op, index + 1))
    }
}
