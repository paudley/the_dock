use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use purrdf_gts::{
    cose::{SigningKeyRef, composite},
    v2::{
        sealing::{RecipientInput, RecipientSecretKey, SealingInputs, SegmentKey},
        *,
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

pub mod inspect;

const PACKAGE_LIMIT: usize = 16 * 1024 * 1024;
/// Hex-encoded ML-DSA-65 plus Ed25519 composite public keys by writer or actor name.
pub type Trust = BTreeMap<String, String>;
const MANIFEST: &str = "application/vnd.dock.release+json";
const RECEIPT: &str = "application/vnd.dock.receipt+json";
const WASM: &str = "application/wasm";
const SHAPES: &str = "text/turtle";
const SEAL_CONTEXT: &[u8] = b"dock inventory/v1";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// What a recipient's credential makes of a crate's sealed inventory segment.
pub enum Sealed {
    /// The package carries no recipient-sealed inventory.
    Absent,
    /// The sealed frames are present and authentic, but this credential does not open them.
    Unavailable,
    /// The shipper's original, as its authenticated JSON text.
    Opened(String),
}

pub fn secret() -> Result<[u8; 32]> {
    let mut b = [0; 32];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("system randomness: {e}"))?;
    Ok(b)
}
/// A signing credential: one composite key signs both GTS commits and actor requests.
pub struct Key(composite::SigningKey);
impl Key {
    pub fn from_seeds(seeds: &[u8; 64]) -> Result<Self> {
        composite::SigningKey::from_bytes(seeds)
            .map(Self)
            .map_err(|e| anyhow::anyhow!("invalid signing credential: {e}"))
    }
    /// The hex composite public key that a trust file lists for this credential.
    pub fn public(&self) -> String {
        hex::encode(self.0.verifying_key().to_bytes())
    }
}
/// Fresh signing credential seeds: an ML-DSA seed followed by an Ed25519 seed.
pub fn signing_seeds() -> Result<[u8; 64]> {
    let mut seeds = [0; 64];
    seeds[..32].copy_from_slice(&secret()?);
    seeds[32..].copy_from_slice(&secret()?);
    Ok(seeds)
}
pub fn key(path: &Path) -> Result<Key> {
    let seeds: [u8; 64] = fs::read(path)
        .with_context(|| format!("reading signing credential {}", path.display()))?
        .try_into()
        .map_err(|_| {
            let remedy = if path.file_name().is_some_and(|n| n == "publisher.key") {
                "remove it and run dock compile"
            } else {
                "rerun dock recreate for a fresh run"
            };
            anyhow::anyhow!(
                "signing credential {} is not 64 bytes; {remedy}",
                path.display()
            )
        })?;
    Key::from_seeds(&seeds)
}
fn key_id(public: &[u8]) -> [u8; 32] {
    // CBOR [2, bstr(public)]: algorithm 2 is the composite signature. Trust entries
    // are validated at load to be exactly one composite public key, so the length
    // always fits the two-byte head.
    debug_assert_eq!(public.len(), composite::PUBLIC_KEY_LENGTH);
    let mut hash = blake3::Hasher::new_derive_key("gts2 key id");
    hash.update(&[0x82, 2, 0x59]);
    hash.update(&(composite::PUBLIC_KEY_LENGTH as u16).to_be_bytes());
    hash.update(public);
    *hash.finalize().as_bytes()
}
fn public_key(who: &str, hex: &str) -> Result<Vec<u8>> {
    let bytes = hex::decode(hex).with_context(|| format!("trust entry {who:?} is not hex"))?;
    composite::VerifyingKey::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("trust entry {who:?} is not a composite public key: {e}"))?;
    Ok(bytes)
}
fn public_keys(trust: &Trust) -> Result<Vec<Vec<u8>>> {
    trust
        .iter()
        .map(|(who, hex)| public_key(who, hex))
        .collect()
}
fn signature_inputs(keys: &[Vec<u8>]) -> SignatureInputs<'_> {
    let held: Vec<_> = keys
        .iter()
        .map(|pk| HeldKey {
            key_id: key_id(pk),
            algorithm: 2,
            public_key: pk,
        })
        .collect();
    SignatureInputs::new(held.iter().map(|k| k.key_id).collect(), held)
}
fn writer_key(trust: &Trust, writer: &str) -> Result<Vec<u8>> {
    public_key(writer, trust.get(writer).context("unknown actor")?)
}
fn commit<W: std::io::Write>(w: &mut SegmentWriter<W>, key: &Key) -> Result<()> {
    w.add_signed_commit_with_mode(
        &[SigningKeyRef::Composite(&key.0)],
        CompositeSigning::Deterministic,
    )?;
    Ok(())
}
fn inventory_graph(crate_id: &str) -> String {
    format!("urn:dock:inventory:{crate_id}")
}
fn audience_id(crate_id: &str) -> [u8; 32] {
    *blake3::hash(crate_id.as_bytes()).as_bytes()
}
/// Seal the shipper's original for these recipient seeds as one publisher-signed segment.
pub fn seal(crate_id: &str, original: &str, recipients: &[[u8; 32]], key: &Key) -> Result<Vec<u8>> {
    let secrets: Vec<_> = recipients
        .iter()
        .map(RecipientSecretKey::from_seed)
        .collect();
    let randomness = secrets
        .iter()
        .map(|_| {
            let mut b = [0; 64];
            getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("system randomness: {e}"))?;
            Ok(b)
        })
        .collect::<Result<Vec<[u8; 64]>>>()?;
    let wraps: Vec<_> = secrets
        .iter()
        .zip(&randomness)
        .map(|(s, r)| WrapRecipient {
            public: s.public_key(),
            randomness: r,
        })
        .collect();
    let segment_key = SegmentKey::from_bytes(secret()?);
    let id = audience_id(crate_id);
    let mut w = RecipientWriter::new(Vec::new())?;
    w.add_audience(Audience {
        id,
        context: SEAL_CONTEXT,
        key: &segment_key,
        recipients: &wraps,
    })?;
    let mut rdf = RdfFold::default();
    let graph = rdf.intern_term(Term::Iri(inventory_graph(crate_id).into()))?;
    let subject = rdf.intern_term(Term::Iri(format!("urn:dock:{crate_id}").into()))?;
    let predicate = rdf.intern_term(Term::Iri("urn:dock:original".into()))?;
    let datatype = rdf.intern_term(Term::Iri(XSD_STRING.into()))?;
    let object = rdf.intern_term(Term::Typed {
        lexical: original.to_owned().into(),
        datatype,
    })?;
    rdf.add_line(Line::Quad([subject, predicate, object], Some(graph)))?;
    let mut used = 0;
    w.add_private_rdf(&id, &rdf, || {
        used += 1;
        Ok(used - 1)
    })?;
    w.add_signed_commit_with_mode(
        &[SigningKeyRef::Composite(&key.0)],
        CompositeSigning::Deterministic,
    )?;
    Ok(w.into_inner())
}
/// Verify a package under the public trust keys, then open its sealed inventory with a recipient seed.
pub fn open_sealed(bytes: &[u8], trust: &Trust, seed: &[u8; 32]) -> Result<(Holon, Sealed)> {
    let id = RecipientSecretKey::from_seed(seed)
        .public_key()
        .identifier();
    let inputs = SealingInputs::new(&[], &[RecipientInput { suite: 1, id, seed }])
        .map_err(|e| anyhow::anyhow!("recipient credential refused: {e:?}"))?;
    let (h, g) = decode(bytes, Some(trust), Some(&inputs))?;
    if !h.sealed {
        return Ok((h, Sealed::Absent));
    }
    let graph = inventory_graph(&h.release.asset.id);
    let term = |id| g.rdf.term(id);
    let originals: Vec<_> = g
        .rdf
        .lines()
        .filter_map(|line| match line {
            Line::Quad([_, p, o], Some(graph_id))
                if matches!(term(graph_id), Some(Term::Iri(i)) if i.as_ref() == graph)
                    && matches!(term(p), Some(Term::Iri(i)) if i.as_ref() == "urn:dock:original") =>
            {
                match term(o) {
                    Some(Term::Typed { lexical, .. }) => Some(lexical.to_string()),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let opened = match <[String; 1]>::try_from(originals) {
        Ok([original]) => Sealed::Opened(original),
        Err(none) if none.is_empty() && g.left_out > 0 => Sealed::Unavailable,
        Err(none) if none.is_empty() => {
            bail!("the opened sealed segment holds no original bound to this crate")
        }
        Err(_) => bail!("sealed inventory holds more than one original"),
    };
    Ok((h, opened))
}
pub fn sign(c: Command, key: &Key) -> Result<Signed> {
    let sig = key
        .0
        .sign_deterministic(&serde_json::to_vec(&c)?)
        .map_err(|e| anyhow::anyhow!("signing the request: {e}"))?;
    Ok(Signed {
        command: c,
        signature: hex::encode(sig.to_bytes()),
    })
}
pub fn verify(s: &Signed, trust: &Trust) -> Result<()> {
    let public = composite::VerifyingKey::from_bytes(&writer_key(trust, &s.command.actor)?)
        .map_err(|e| anyhow::anyhow!("public key: {e}"))?;
    let signature = composite::Signature::from_bytes(&hex::decode(&s.signature)?)
        .map_err(|e| anyhow::anyhow!("invalid signature: {e}"))?;
    public
        .verify(&serde_json::to_vec(&s.command)?, &signature)
        .map_err(|e| anyhow::anyhow!("request signature rejected: {e}"))
}

fn segment(
    id: &str,
    relation: &str,
    object: &str,
    links: &[(String, String, String)],
    blobs: &[(&str, &[u8])],
    key: &Key,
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
    commit(&mut w, key)?;
    Ok(w.into_inner())
}
pub fn release(
    asset: Asset,
    wasm: &[u8],
    shapes: &str,
    operations: Vec<String>,
    key: &Key,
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
pub fn append(receipt: &Receipt, key: &Key) -> Result<Vec<u8>> {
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
    let (holon, _) = decode(bytes, Some(trust), None)?;
    Ok(holon)
}

// Only the developer inspector can project claims without supplying trust.
fn decode<'a>(
    bytes: &'a [u8],
    trust: Option<&Trust>,
    sealing: Option<&'a SealingInputs>,
) -> Result<(Holon, RdfGraph<'a>)> {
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
    let keys = trust.map(public_keys).transpose()?.unwrap_or_default();
    let inputs = signature_inputs(&keys);
    let ReadGraph::Second(g) = read_with_inputs(bytes, limits, &inputs, sealing)? else {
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
        ) && g.invalid_commits.is_empty()
            && g.frame_failures.is_empty()
            && g.segment_durability
                .iter()
                .all(|d| d.committed_frames > 0 && d.uncommitted_tail.is_none()),
        "incomplete or invalid package (GTS end: {:?}, invalid commits: {}, damaged frames: {})",
        g.end,
        g.invalid_commits.len(),
        g.frame_failures.len()
    );
    let sealed_frames = check_layout(&g)?;
    // A reader without the segment key leaves exactly the sealed frames unopened.
    ensure!(
        g.left_out == 0 || g.left_out == sealed_frames,
        "incomplete package: {} frames left out",
        g.left_out
    );
    let h = project(&g, sealed_frames > 0)?;
    if let Some(keys) = trust {
        authenticate(&g, &h, keys)?;
    }
    Ok((h, g))
}

// PurRDF returns verified inline blobs in file order. Check their segment
// boundaries before assigning the publisher's release or a port's receipt. The
// release is segment 0. An optional recipient-sealed inventory follows it, and
// each later segment carries one receipt. Returns the number of sealed frames.
fn check_layout(g: &RdfGraph<'_>) -> Result<u64> {
    let segs = &g.segment_authentication;
    let mut groups = g.frame_wire.chunk_by(|a, b| a.segment == b.segment);
    let mut signed = g.signatures.iter().filter(|s| !s.checks.is_empty());
    let sealed_kind = |f: &FrameWireResult| {
        matches!(
            f.frame_type.and_then(FrameType::from_code),
            Some(FrameType::Keys | FrameType::Sealed)
        )
    };
    let mut sealed_frames = 0;
    let mut blobs = 0;
    for (i, seg) in segs.iter().enumerate() {
        let frames = groups.next().context("missing segment frames")?;
        let (commit, data) = frames.split_last().context("empty segment")?;
        let signature = signed.next().context("missing signed commit")?;
        let carries_seal = data.iter().any(sealed_kind);
        ensure!(
            !carries_seal || i == 1,
            "unexpected sealed frames in segment {i}"
        );
        let count = data
            .iter()
            .filter(|f| f.frame_type == Some(FrameType::Sealed as u64))
            .count();
        sealed_frames += count as u64;
        let expected_blobs = match (i, carries_seal) {
            (0, _) => 3,
            (_, true) => 0,
            _ => 1,
        };
        blobs += expected_blobs;
        ensure!(
            commit.segment == seg.segment
                && commit.frame_type == Some(FrameType::Commit as u64)
                && signature.offset == commit.offset
                && signature.checks.len() == 1
                && signature.checks[0].algorithm == 2
                && !matches!(signature.checks[0].status, SignatureStatus::Invalid(_))
                && data.iter().all(|f| carries_seal == sealed_kind(f)
                    && (carries_seal
                        || matches!(
                            f.frame_type.and_then(FrameType::from_code),
                            Some(FrameType::Terms | FrameType::Quads | FrameType::Blob)
                        )))
                && (count > 0) == carries_seal
                && data
                    .iter()
                    .filter(|f| f.frame_type == Some(FrameType::Blob as u64))
                    .count()
                    == expected_blobs,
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
        !segs.is_empty()
            && g.blobs.len() == blobs
            && groups.next().is_none()
            && signed.next().is_none(),
        "unexpected package layout, trailing frames or signatures"
    );
    Ok(sealed_frames)
}

// Without the segment key, exactly the sealed frames stay unopened.
fn unopened_sealed(g: &RdfGraph<'_>) -> u64 {
    g.frame_wire
        .iter()
        .filter(|f| f.frame_type == Some(FrameType::Sealed as u64))
        .count() as u64
}

fn authenticate(g: &RdfGraph<'_>, h: &Holon, trust: &Trust) -> Result<()> {
    ensure!(
        g.end == FileEnd::AtAuthenticatedCommit
            && g.segment_authentication
                .iter()
                .all(|s| s.authenticity == Authenticity::Authenticated),
        "package signatures do not authenticate under the supplied trust keys"
    );
    let writers = std::iter::once("publisher")
        .chain(h.sealed.then_some("publisher"))
        .chain(h.history.iter().map(|r| r.writer.as_str()));
    for (writer, signature) in writers.zip(g.signatures.iter().filter(|s| !s.checks.is_empty())) {
        let pk = writer_key(trust, writer)
            .with_context(|| format!("unknown package writer {writer:?}"))?;
        let check = &signature.checks[0];
        ensure!(
            check.authenticated && check.key_id == key_id(&pk),
            "wrong writer for {writer:?}"
        );
    }
    for r in &h.history {
        verify(&r.request, trust).context("actor request signature did not verify")?;
    }
    Ok(())
}

fn project(g: &RdfGraph<'_>, sealed: bool) -> Result<Holon> {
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
    for (i, segment) in segs.iter().enumerate().skip(1 + usize::from(sealed)) {
        let r: Receipt = serde_json::from_slice(blob(i + 2 - usize::from(sealed), RECEIPT)?)?;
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
        sealed,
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

pub fn offer(prefix: &[u8], s: &Signed, key: &Key) -> Result<Vec<u8>> {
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
    let keys = public_keys(&w.trust)?;
    let inputs = signature_inputs(&keys);
    let ReadGraph::Second(g) = read_with_signature_inputs(bytes, ReadCapacity::default(), &inputs)?
    else {
        bail!("expected GTS v2")
    };
    let last = g.blobs.last().context("empty offer")?;
    ensure!(
        g.end == FileEnd::AtAuthenticatedCommit
            && g.left_out == unopened_sealed(&g)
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
            && check.checks[0].key_id == key_id(&writer_key(&w.trust, &c.actor)?),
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
