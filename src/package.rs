use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use purrdf_ed25519::{Signature, SigningKey, VerifyingKey};
use purrdf_gts::{cose::SigningKeyRef, v2::*};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

pub mod inspect;

const PACKAGE_LIMIT: usize = 16 * 1024 * 1024;
pub type Trust = BTreeMap<String, [u8; 32]>;
const MANIFEST: &str = "application/vnd.dock.release+json";
const RECEIPT: &str = "application/vnd.dock.receipt+json";
const WASM: &str = "application/wasm";
const SHAPES: &str = "text/turtle";

pub fn secret() -> Result<[u8; 32]> {
    let mut b = [0; 32];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("system randomness: {e}"))?;
    Ok(b)
}
pub fn key(path: &Path) -> Result<SigningKey> {
    let seed: [u8; 32] = fs::read(path)
        .with_context(|| format!("reading signing credential {}", path.display()))?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid signing credential length"))?;
    Ok(SigningKey::from_bytes(&seed))
}
fn key_id(public: &[u8; 32]) -> [u8; 32] {
    let mut hash = blake3::Hasher::new_derive_key("gts2 key id");
    hash.update(&[0x82, 1, 0x58, 32]);
    hash.update(public);
    *hash.finalize().as_bytes()
}
pub fn sign(c: Command, key: &SigningKey) -> Result<Signed> {
    let sig = key.sign(&serde_json::to_vec(&c)?);
    Ok(Signed {
        command: c,
        signature: hex::encode(sig.to_bytes()),
    })
}
pub fn verify(s: &Signed, trust: &Trust) -> Result<()> {
    let pk = trust.get(&s.command.actor).context("unknown actor")?;
    let bytes: [u8; 64] = hex::decode(&s.signature)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid signature length"))?;
    VerifyingKey::from_bytes(pk)?.verify_strict(
        &serde_json::to_vec(&s.command)?,
        &Signature::from_bytes(&bytes),
    )?;
    Ok(())
}

fn segment(
    id: &str,
    relation: &str,
    object: &str,
    links: &[(String, String, String)],
    blobs: &[(&str, &[u8])],
    key: &SigningKey,
) -> Result<Vec<u8>> {
    let mut w = SegmentWriter::new(Vec::new())?;
    let mut rdf = RdfFold::default();
    let root = (id.to_owned(), relation.to_owned(), object.to_owned());
    for (subject, predicate, object) in std::iter::once(&root).chain(links) {
        let mut iri = |s: &str| rdf.intern_term(Term::Iri(format!("urn:dock:{s}").into()));
        let terms = [iri(subject)?, iri(predicate)?, iri(object)?];
        rdf.add_line(Line::Quad(terms, None))?;
    }
    w.add_rdf(&rdf)?;
    for &(media, bytes) in blobs {
        w.add_blob(bytes, Some(media))?;
    }
    w.add_signed_commit(&[SigningKeyRef::Ed25519(key)])?;
    Ok(w.into_inner())
}
pub fn release(
    asset: Asset,
    wasm: &[u8],
    shapes: &str,
    operations: Vec<String>,
    key: &SigningKey,
) -> Result<Vec<u8>> {
    let desc = Release {
        asset,
        wasm: digest(wasm),
        shapes: digest(shapes.as_bytes()),
        operations,
    };
    let mut links = Vec::new();
    for op in &desc.operations {
        let operation = format!("operation:{}:{op}", desc.asset.role);
        links.push((desc.asset.id.clone(), "operation".into(), operation.clone()));
        links.push((
            operation.clone(),
            "implementation".into(),
            format!("blake3:{}", desc.wasm),
        ));
        links.push((operation.clone(), "inputShape".into(), "InputShape".into()));
        links.push((operation, "outputShape".into(), "OutputShape".into()));
    }
    segment(
        &desc.asset.id,
        "role",
        &desc.asset.role,
        &links,
        &[
            (MANIFEST, &serde_json::to_vec(&desc)?),
            (WASM, wasm),
            (SHAPES, shapes.as_bytes()),
        ],
        key,
    )
}
pub fn append(receipt: &Receipt, key: &SigningKey) -> Result<Vec<u8>> {
    let id = &receipt.request.command.id;
    let links = vec![
        (
            id.clone(),
            "priorState".into(),
            format!("head:{}", receipt.previous),
        ),
        (
            id.clone(),
            "actor".into(),
            receipt.request.command.actor.clone(),
        ),
        (id.clone(), "policy".into(), receipt.policy.clone()),
        (
            id.clone(),
            "release".into(),
            format!("head:{}", receipt.release),
        ),
    ];
    segment(
        &receipt.subject,
        "decision",
        id,
        &links,
        &[(RECEIPT, &serde_json::to_vec(receipt)?)],
        key,
    )
}
pub fn read(bytes: &[u8], trust: &Trust) -> Result<Holon> {
    let (holon, _) = decode(bytes, Some(trust))?;
    Ok(holon)
}

// Only the developer inspector can project claims without supplying trust.
fn decode<'a>(bytes: &'a [u8], trust: Option<&Trust>) -> Result<(Holon, RdfGraph<'a>)> {
    ensure!(
        bytes.len() <= PACKAGE_LIMIT,
        "package exceeds 16 MiB teaching profile"
    );
    let mut limits = ReadLimits::default();
    let budget = PACKAGE_LIMIT as u64;
    limits.second_generation = ReadCapacity {
        payload: PayloadCapacity {
            stored_bytes_per_frame: budget,
            decoded_bytes_per_frame: budget,
            decoded_bytes_per_read: budget,
        },
        formed_bytes: budget,
        rebuilt_bytes: budget,
        items: ReadCapacity::default().items,
    };
    ensure!(
        detect_generation_with_capacity(bytes, limits.detection)? == Some(Generation::Second),
        "GTS generation 2 required"
    );
    let held: Vec<_> = trust
        .into_iter()
        .flat_map(|keys| keys.values())
        .map(|pk| HeldKey {
            key_id: key_id(pk),
            algorithm: 1,
            public_key: pk,
        })
        .collect();
    let inputs = SignatureInputs::new(held.iter().map(|k| k.key_id).collect(), held);
    let ReadGraph::Second(g) = read_with_limits_and_signature_inputs(bytes, limits, &inputs)?
    else {
        bail!("GTS generation 2 required")
    };
    ensure!(
        g.unsupported_registries.is_empty(),
        "unsupported GTS registries (offset, number): {:?}",
        g.unsupported_registries
    );
    ensure!(
        matches!(
            g.end,
            FileEnd::AtValidCommit | FileEnd::AtAuthenticatedCommit
        ) && g.left_out == 0
            && g.invalid_commits.is_empty()
            && g.frame_failures.is_empty()
            && g.segment_durability
                .iter()
                .all(|d| d.committed_frames > 0 && d.uncommitted_tail.is_none()),
        "incomplete or invalid package (GTS end: {:?})",
        g.end
    );
    check_layout(&g)?;
    let h = project(&g)?;
    if let Some(keys) = trust {
        authenticate(&g, &h, keys)?;
    }
    Ok((h, g))
}

// PurRDF returns verified inline blobs in file order. Check their segment
// boundaries before assigning the publisher's release or a port's receipt.
fn check_layout(g: &RdfGraph<'_>) -> Result<()> {
    let segs = &g.segment_authentication;
    ensure!(
        !segs.is_empty() && g.blobs.len() == segs.len() + 2,
        "unexpected package layout"
    );
    let mut groups = g.frame_wire.chunk_by(|a, b| a.segment == b.segment);
    let mut signed = g.signatures.iter().filter(|s| !s.checks.is_empty());
    for (i, seg) in segs.iter().enumerate() {
        let frames = groups.next().context("missing segment frames")?;
        let (commit, data) = frames.split_last().context("empty segment")?;
        let signature = signed.next().context("missing signed commit")?;
        ensure!(
            commit.segment == seg.segment
                && commit.frame_type == Some(FrameType::Commit as u64)
                && signature.offset == commit.offset
                && signature.checks.len() == 1
                && signature.checks[0].algorithm == 1
                && !matches!(signature.checks[0].status, SignatureStatus::Invalid(_))
                && data.iter().all(|f| matches!(
                    f.frame_type.and_then(FrameType::from_code),
                    Some(FrameType::Terms | FrameType::Quads | FrameType::Blob)
                ))
                && data
                    .iter()
                    .filter(|f| f.frame_type == Some(FrameType::Blob as u64))
                    .count()
                    == if i == 0 { 3 } else { 1 },
            "unexpected Dock frame layout in segment {i}"
        );
        for f in frames {
            ensure!(
                f.link == LinkState::Linked
                    && f.payload == PayloadOutcome::Verified
                    && f.stored != Some(StoredState::Mismatch),
                "damaged frame at byte {}",
                f.offset
            );
        }
    }
    ensure!(
        groups.next().is_none() && signed.next().is_none(),
        "unexpected trailing frames or signatures"
    );
    Ok(())
}

fn authenticate(g: &RdfGraph<'_>, h: &Holon, trust: &Trust) -> Result<()> {
    ensure!(
        g.end == FileEnd::AtAuthenticatedCommit
            && g.segment_authentication
                .iter()
                .all(|s| s.authenticity == Authenticity::Authenticated),
        "package signatures do not authenticate under the supplied trust keys"
    );
    let writers = std::iter::once("publisher").chain(h.history.iter().map(|r| r.writer.as_str()));
    for (writer, signature) in writers.zip(g.signatures.iter().filter(|s| !s.checks.is_empty())) {
        let pk = trust
            .get(writer)
            .with_context(|| format!("unknown package writer {writer:?}"))?;
        let check = &signature.checks[0];
        ensure!(
            check.authenticated && check.key_id == key_id(pk),
            "wrong writer for {writer:?}"
        );
    }
    for r in &h.history {
        verify(&r.request, trust).context("actor request signature did not verify")?;
    }
    Ok(())
}

fn project(g: &RdfGraph<'_>) -> Result<Holon> {
    let segs = &g.segment_authentication;
    let blob = |i: usize, m: &str| -> Result<&[u8]> {
        let b = g.blobs.get(i).context("missing package blob")?;
        ensure!(b.media_type.as_deref() == Some(m), "wrong blob type at {i}");
        Ok(b.bytes.as_ref())
    };
    let release: Release = serde_json::from_slice(blob(0, MANIFEST)?)?;
    name(&release.asset.id)?;
    let wasm = blob(1, WASM)?.to_vec();
    let shapes = std::str::from_utf8(blob(2, SHAPES)?)?.to_owned();
    ensure!(
        release.wasm == digest(&wasm) && release.shapes == digest(shapes.as_bytes()),
        "release binding mismatch"
    );
    let release_id = hex::encode(segs[0].head);
    let mut head = release_id.clone();
    let mut state = BTreeMap::new();
    let mut history = Vec::new();
    for (i, segment) in segs.iter().enumerate().skip(1) {
        let r: Receipt = serde_json::from_slice(blob(i + 2, RECEIPT)?)?;
        ensure!(
            r.subject == release.asset.id && r.previous == head && r.release == release_id,
            "broken application history at {i}"
        );
        ensure!(
            [ORIGIN, DEST].contains(&r.writer.as_str()) && r.writer == r.request.command.port,
            "wrong recording jurisdiction"
        );
        state.extend(r.changes.clone());
        history.push(r);
        head = hex::encode(segment.head);
    }
    Ok(Holon {
        release,
        release_id,
        wasm,
        shapes,
        head,
        state,
        history,
    })
}

pub fn json<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(
        &fs::read(path).with_context(|| path.display().to_string())?,
    )?)
}
pub fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().context("missing parent")?;
    fs::create_dir_all(parent)?;
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    save(path, &serde_json::to_vec(value)?)
}

pub fn offer(prefix: &[u8], s: &Signed, key: &SigningKey) -> Result<Vec<u8>> {
    let document = serde_json::to_vec(&(digest(prefix), s))?;
    let mut bytes = prefix.to_vec();
    bytes.extend(segment(
        &s.command.target,
        "offers",
        &s.command.id,
        &[],
        &[("application/vnd.dock.offer+json", &document)],
        key,
    )?);
    Ok(bytes)
}
pub fn open_offer(bytes: &[u8], w: &crate::store::World) -> Result<Signed> {
    ensure!(bytes.len() <= 16 * 1024 * 1024, "oversize offer");
    let held: Vec<_> = w
        .trust
        .values()
        .map(|pk| HeldKey {
            key_id: key_id(pk),
            algorithm: 1,
            public_key: pk,
        })
        .collect();
    let inputs = SignatureInputs::new(held.iter().map(|k| k.key_id).collect(), held);
    let ReadGraph::Second(g) = read_with_signature_inputs(bytes, ReadCapacity::default(), &inputs)?
    else {
        bail!("expected GTS v2")
    };
    let last = g.blobs.last().context("empty offer")?;
    ensure!(
        g.end == FileEnd::AtAuthenticatedCommit
            && g.left_out == 0
            && g.invalid_commits.is_empty()
            && last.media_type.as_deref() == Some("application/vnd.dock.offer+json"),
        "invalid offer envelope"
    );
    let (expected, s): (String, Signed) = serde_json::from_slice(&last.bytes)?;
    verify(&s, &w.trust)?;
    let c = &s.command;
    ensure!(
        c.op == "dispatch" && c.port == ORIGIN,
        "only dispatches enter receiving"
    );
    let check = g
        .signatures
        .iter()
        .rev()
        .find(|s| !s.checks.is_empty())
        .context("unsigned offer")?;
    ensure!(
        check.checks.len() == 1
            && check.checks[0].authenticated
            && check.checks[0].key_id == key_id(&w.trust[&c.actor]),
        "wrong offer signer"
    );
    if !w.index.done.contains_key(&c.id) {
        let e = w
            .index
            .assets
            .get(&c.target)
            .context("unknown offered crate")?;
        let canonical = fs::read(w.dir.join(&e.path))?;
        ensure!(
            expected == e.digest && bytes.starts_with(&canonical) && digest(&canonical) == expected,
            "offered crate differs from current signed state"
        );
    }
    Ok(s)
}
