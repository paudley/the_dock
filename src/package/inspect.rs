use super::{PACKAGE_LIMIT, Trust, decode};
use crate::model::{Receipt, Release};
use anyhow::{Context, Result, ensure};
use purrdf_gts::v2::FrameType;
use serde::Serialize;
use std::{collections::BTreeMap, fs, io::Read, path::Path};

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    ensure!(
        meta.is_file(),
        "expected a regular file: {}",
        path.display()
    );
    ensure!(
        meta.len() <= PACKAGE_LIMIT as u64,
        "{} exceeds 16 MiB",
        path.display()
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(PACKAGE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= PACKAGE_LIMIT,
        "{} exceeds 16 MiB",
        path.display()
    );
    Ok(bytes)
}

#[derive(Serialize)]
struct Report<'a> {
    signatures: &'static str,
    release: &'a Release,
    head: &'a str,
    state: &'a BTreeMap<String, String>,
    segments: Vec<Segment<'a>>,
}

#[derive(Serialize)]
struct Segment<'a> {
    segment: u64,
    head: String,
    frame_count: usize,
    // The first segment carries the release. An optional second segment carries the
    // recipient-sealed inventory, which is never decoded here. Later segments carry
    // one receipt each.
    kind: &'static str,
    receipt: Option<&'a Receipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frames: Option<Vec<Frame<'a>>>,
}

#[derive(Serialize)]
struct Frame<'a> {
    position: usize,
    offset: usize,
    length: usize,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    media_type: Option<&'a str>,
}

pub fn show(path: &Path, trust_path: Option<&Path>, frames: bool, json: bool) -> Result<()> {
    let bytes = read_file(path)?;
    let trust: Option<Trust> = trust_path
        .map(|p| {
            serde_json::from_slice(&read_file(p)?)
                .with_context(|| format!("reading public keys from {}", p.display()))
        })
        .transpose()?;
    let (h, graph) = decode(&bytes, trust.as_ref(), None)
        .with_context(|| format!("inspecting {}", path.display()))?;
    let mut blobs = graph.blobs.iter();
    let receipts = std::iter::once(("release", None))
        .chain(h.sealed.then_some(("sealed-inventory", None)))
        .chain(h.history.iter().map(|r| ("receipt", Some(r))));
    let mut segments = Vec::new();
    for ((s, group), (kind, receipt)) in graph
        .segment_authentication
        .iter()
        .zip(graph.frame_wire.chunk_by(|a, b| a.segment == b.segment))
        .zip(receipts)
    {
        let details = if frames {
            let mut details = Vec::new();
            for f in group {
                let kind = f
                    .frame_type
                    .and_then(FrameType::from_code)
                    .context("unknown Dock frame")?;
                let media_type = if kind == FrameType::Blob {
                    blobs
                        .next()
                        .context("missing inline blob")?
                        .media_type
                        .as_deref()
                } else {
                    None
                };
                details.push(Frame {
                    position: f.position,
                    offset: f.offset,
                    length: f.length,
                    kind: format!("{kind:?}"),
                    media_type,
                });
            }
            Some(details)
        } else {
            None
        };
        segments.push(Segment {
            segment: s.segment,
            head: hex::encode(s.head),
            frame_count: group.len(),
            kind,
            receipt,
            frames: details,
        });
    }
    let report = Report {
        signatures: if trust.is_some() {
            "verified"
        } else {
            "unverified"
        },
        release: &h.release,
        head: &h.head,
        state: &h.state,
        segments,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        report.print();
    }
    Ok(())
}

impl Report<'_> {
    fn print(&self) {
        let asset = &self.release.asset;
        println!(
            "{} ({})   signatures: {}",
            asset.id,
            asset.role.escape_debug(),
            self.signatures
        );
        println!("Head  {}", self.head);
        println!("State");
        if self.state.is_empty() {
            println!("  (no receipts yet)");
        }
        for (key, value) in self.state {
            println!("  {} = {}", key.escape_debug(), value.escape_debug());
        }
        println!("History  {} segments in file order", self.segments.len());
        for s in &self.segments {
            if let Some(r) = s.receipt {
                let c = &r.request.command;
                println!(
                    "  {}  min {}  {} by {}  recorded by {}  {}  [{} frames]",
                    s.segment,
                    r.minute,
                    c.op.escape_debug(),
                    c.actor.escape_debug(),
                    r.writer.escape_debug(),
                    r.outcome.escape_debug(),
                    s.frame_count
                );
            } else {
                let what = if s.kind == "release" {
                    "release"
                } else {
                    "recipient-sealed inventory"
                };
                println!(
                    "  {}  {what} by publisher  [{} frames]",
                    s.segment, s.frame_count
                );
            }
            for f in s.frames.iter().flatten() {
                println!(
                    "      {:>2}  byte {:>7}  {:>6} bytes  {}{}",
                    f.position,
                    f.offset,
                    f.length,
                    f.kind,
                    f.media_type.map(|m| format!(" ({m})")).unwrap_or_default()
                );
            }
        }
    }
}
