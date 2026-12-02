use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use purrdf_ed25519::{Signature, SigningKey, VerifyingKey};
use purrdf_gts::{cose::SigningKeyRef, v2::*};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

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
    ensure!(
        bytes.len() <= 16 * 1024 * 1024,
        "package exceeds 16 MiB teaching profile"
    );
    let held: Vec<_> = trust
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
        bail!("GTS generation 2 required")
    };
    ensure!(
        g.unsupported_registries.is_empty(),
        "unsupported GTS registries (offset, number): {:?}",
        g.unsupported_registries
    );
    ensure!(
        g.end == FileEnd::AtAuthenticatedCommit
            && g.left_out == 0
            && g.invalid_commits.is_empty()
            && g.frame_failures.is_empty()
            && g.segment_authentication
                .iter()
                .all(|a| a.authenticity == Authenticity::Authenticated),
        "incomplete or unauthenticated package"
    );
    let signers: Vec<_> = g
        .signatures
        .iter()
        .filter(|s| !s.checks.is_empty())
        .collect();
    let segs = &g.segment_authentication;
    ensure!(
        !segs.is_empty() && signers.len() == segs.len() && g.blobs.len() == segs.len() + 2,
        "unexpected package layout"
    );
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
    let expected_signer = |i: usize, who: &str| -> Result<()> {
        let pk = trust.get(who).context("unknown package writer")?;
        let s = &signers[i];
        ensure!(
            s.segment == segs[i].segment
                && s.checks.len() == 1
                && s.checks[0].authenticated
                && s.checks[0].key_id == key_id(pk),
            "wrong writer for {who}"
        );
        Ok(())
    };
    expected_signer(0, "publisher")?;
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
        verify(&r.request, trust)?;
        ensure!(
            [ORIGIN, DEST].contains(&r.writer.as_str()) && r.writer == r.request.command.port,
            "wrong recording jurisdiction"
        );
        expected_signer(i, &r.writer)?;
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
