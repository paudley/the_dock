//! Reads the parts of a DataBook that resolution uses: header fields and addressable blocks.
//!
//! The rules follow the catalog check: a block is a fenced code block whose first lines
//! are `<!-- databook:KEY: VALUE -->` comments, and its digest covers the lines after
//! those comments and before the closing fence.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(super) struct Block {
    pub language: String,
    pub meta: BTreeMap<String, String>,
    /// Lines after the comment lines, each ending with a line feed.
    pub code: String,
}

impl Block {
    /// `sha256:` followed by the SHA-256 of the block's code.
    pub fn digest(&self) -> String {
        sha256(self.code.as_bytes())
    }
}

pub(super) struct DataBook {
    header: String,
    blocks: Vec<(String, Block)>,
}

/// `sha256:` followed by the lowercase hexadecimal SHA-256 of `bytes`.
pub(super) fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(bytes)))
}

fn comment(line: &str) -> Option<(&str, &str)> {
    let inner = line.strip_prefix("<!-- databook:")?.strip_suffix(" -->")?;
    let (key, value) = inner.split_once(": ")?;
    (!key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some((key, value))
}

fn language(line: &str) -> Option<&str> {
    let language = line.strip_prefix("```")?;
    (!language.is_empty()
        && language
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(language)
}

impl DataBook {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts = text.splitn(3, "---\n");
        let (before, header, body) = (parts.next(), parts.next(), parts.next());
        let (Some(""), Some(header), Some(body)) = (before, header, body) else {
            return Err("the document has no YAML header".into());
        };
        let mut blocks: Vec<(String, Block)> = Vec::new();
        let mut lines = body.lines().peekable();
        while let Some(line) = lines.next() {
            let Some(language) = language(line) else {
                continue;
            };
            let mut meta = BTreeMap::new();
            while let Some((key, value)) = lines.peek().copied().and_then(comment) {
                meta.insert(key.to_owned(), value.to_owned());
                lines.next();
            }
            if meta.is_empty() {
                continue;
            }
            let mut code = String::new();
            let mut closed = false;
            for line in lines.by_ref() {
                if line == "```" {
                    closed = true;
                    break;
                }
                code.push_str(line);
                code.push('\n');
            }
            if !closed {
                return Err(format!("a {language} block is never closed"));
            }
            let id = meta
                .get("id")
                .ok_or_else(|| format!("a {language} block has no databook:id"))?
                .clone();
            if blocks.iter().any(|(existing, _)| *existing == id) {
                return Err(format!("duplicate block {id}"));
            }
            blocks.push((
                id,
                Block {
                    language: language.to_owned(),
                    meta,
                    code,
                },
            ));
        }
        Ok(Self {
            header: header.to_owned(),
            blocks,
        })
    }

    pub fn field(&self, key: &str) -> Result<&str, String> {
        let prefix = format!("{key}: ");
        self.header
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .map(|value| value.trim().trim_matches('"'))
            .ok_or_else(|| format!("the header has no {key}"))
    }

    pub fn block(&self, id: &str, language: &str) -> Result<&Block, String> {
        let (_, block) = self
            .blocks
            .iter()
            .find(|(name, _)| name == id)
            .ok_or_else(|| format!("no block {id}"))?;
        if block.language != language {
            return Err(format!("block {id} is {}, not {language}", block.language));
        }
        Ok(block)
    }

    pub fn blocks_of<'a>(&'a self, language: &'a str) -> impl Iterator<Item = &'a Block> {
        self.blocks
            .iter()
            .map(|(_, block)| block)
            .filter(move |block| block.language == language)
    }
}
