use crate::{
    guest::Guests,
    model::*,
    package::{self, Trust, json, save, save_json},
};
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub digest: String,
    pub head: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Index {
    pub run: String,
    pub minute: i64,
    pub route: String,
    pub assets: BTreeMap<String, Entry>,
    pub done: BTreeMap<String, (String, String)>,
}
pub type Positions = BTreeMap<String, PathBuf>;
pub type Receipts = BTreeMap<String, Receipt>;
#[derive(Serialize, Deserialize)]
struct PendingAppend {
    before: Entry,
    after: Entry,
    length: usize,
    tail: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
struct Journal {
    index: Index,
    writes: Vec<PendingAppend>,
}

pub fn compile(root: &Path) -> Result<()> {
    let build = root.join("build");
    fs::create_dir_all(&build)?;
    let _lock = lock(&build)?;
    let publisher = build.join("publisher.key");
    if !publisher.exists() {
        save(&publisher, &package::signing_seeds()?)?;
    }
    let key = package::key(&publisher)?;
    let assets: Vec<Asset> = json(&root.join("templates/north-sea.json"))?;
    let shapes = fs::read_to_string(root.join("templates/operations.ttl"))?;
    let guests = Guests::new()?;
    let temp = tempfile::tempdir_in(&build)?;
    let mut names = BTreeSet::new();
    let mut private_templates = BTreeMap::new();
    for asset in assets {
        name(&asset.id)?;
        name(&asset.role)?;
        ensure!(
            names.insert(asset.id.clone()) && [ORIGIN, DEST].contains(&asset.home.as_str()),
            "duplicate asset or unknown home"
        );
        let wasm = wat::parse_file(root.join("guests").join(format!("{}.wat", asset.role)))?;
        let ops = guests.exports(&wasm)?;
        if crate::inventory::restricted(&asset) {
            let bytes = crate::inventory::compile(
                &root.join("templates/inventories"),
                &temp.path().join("authoring"),
                &asset,
            )?;
            private_templates.insert(asset.id.clone(), digest(&bytes));
        }
        let path = temp.path().join(format!("{}.gts", asset.id));
        save(&path, &package::release(asset, &wasm, &shapes, ops, &key)?)?;
    }
    let catalog = serde_json::to_vec(&names)?;
    let mut inputs = catalog.clone();
    for n in &names {
        inputs
            .extend_from_slice(digest(&fs::read(temp.path().join(format!("{n}.gts")))?).as_bytes());
    }
    inputs.extend(serde_json::to_vec(&private_templates)?);
    let version = digest(&inputs);
    save(&temp.path().join("catalog.json"), &catalog)?;
    let target = build.join(&version);
    if !target.exists() {
        fs::rename(temp.path(), &target)?;
    }
    save(&build.join("current"), version.as_bytes())?;
    Ok(())
}
pub fn lock(dir: &Path) -> Result<fs::File> {
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".lock"))?;
    f.lock_exclusive()?;
    Ok(f)
}
pub fn recreate(root: &Path, run: &str) -> Result<()> {
    let base = root.join("runs");
    name(run)?;
    fs::create_dir_all(&base)?;
    let _guard = lock(&base)?;
    let dest = base.join(run);
    ensure!(
        !dest.exists(),
        "run already exists; select a fresh name or wipe it explicitly"
    );
    let build = root.join("build");
    let _build_guard = lock(&build).context("run dock compile first")?;
    let version = fs::read_to_string(build.join("current"))?;
    name(&version)?;
    let release = build.join(version);
    let ids: BTreeSet<String> = json(&release.join("catalog.json"))?;
    let temp = tempfile::tempdir_in(&base)?;
    let dir = temp.path();
    let mut trust = Trust::new();
    let publisher = package::key(&build.join("publisher.key"))?;
    trust.insert("publisher".into(), publisher.public());
    let mut assets = BTreeMap::new();
    let run_id = hex::encode(package::secret()?);
    // Recipient credentials open sealed inventories. They are never signing keys.
    let seeds = ids
        .iter()
        .map(|id| Ok((id.clone(), package::secret()?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    for id in ids {
        name(&id)?;
        let mut file = fs::read(release.join(format!("{id}.gts")))?;
        let h = package::read(&file, &trust)?;
        ensure!(h.asset().id == id, "template identity mismatch");
        if crate::inventory::restricted(h.asset()) {
            file.extend(crate::inventory::instantiate(
                &release, dir, &run_id, &h, &seeds, &publisher,
            )?);
            ensure!(
                package::read(&file, &trust)?.head == h.head,
                "sealed inventory moved the release head"
            );
        }
        let path = PathBuf::from(format!(
            "locations/{}/dock/{}/{id}.gts",
            h.asset().home,
            if h.asset().role == "crate" {
                "warehouse"
            } else {
                "station"
            }
        ));
        save(&dir.join(&path), &file)?;
        assets.insert(
            id.clone(),
            Entry {
                path,
                digest: digest(&file),
                head: h.head,
            },
        );
        let secret = package::signing_seeds()?;
        let public = package::Key::from_seeds(&secret)?.public();
        save(&dir.join("credentials").join(format!("{id}.key")), &secret)?;
        save(
            &dir.join("credentials/recipients")
                .join(format!("{id}.seed")),
            &seeds[&id],
        )?;
        save(
            &dir.join("credentials").join(format!("{id}.token")),
            hex::encode(package::secret()?).as_bytes(),
        )?;
        trust.insert(id, public);
    }
    // The origin port publishes the release of a crate that arrives from outside the run.
    save(
        &dir.join("credentials/publisher.key"),
        &fs::read(build.join("publisher.key")).context("read the publisher credential")?,
    )?;
    for port in [ORIGIN, DEST] {
        for zone in [
            "receiving",
            "loading-bay",
            "secure-bay",
            "warehouse",
            "aboard",
            "arrivals",
            "released",
            "station",
        ] {
            fs::create_dir_all(dir.join(format!("locations/{port}/dock/{zone}")))?;
        }
        for queue in ["inbox", "replies", "rejected"] {
            fs::create_dir_all(dir.join(format!("locations/{port}/{queue}")))?;
        }
    }
    save_json(&dir.join("trust.json"), &trust)?;
    save_json(
        &dir.join("index.json"),
        &Index {
            run: run_id.clone(),
            minute: 0,
            route: "alongside".into(),
            assets,
            done: BTreeMap::new(),
        },
    )?;
    save(&dir.join(".dock-run"), run_id.as_bytes())?;
    fs::rename(dir, dest)?;
    Ok(())
}
pub fn run_dir(root: &Path, run: &str) -> Result<PathBuf> {
    let dir = root.join("runs").join(name(run)?);
    ensure!(
        !dir.symlink_metadata()?.file_type().is_symlink() && dir.join(".dock-run").is_file(),
        "not a generated dock run"
    );
    Ok(dir)
}

pub struct World {
    pub dir: PathBuf,
    pub index: Index,
    pub trust: Trust,
    pub holons: BTreeMap<String, Holon>,
}
impl World {
    pub fn open(dir: &Path) -> Result<Self> {
        recover(dir)?;
        let index: Index = json(&dir.join("index.json"))?;
        ensure!(
            fs::read_to_string(dir.join(".dock-run"))? == index.run,
            "wrong run marker"
        );
        Ok(Self {
            dir: dir.into(),
            index,
            trust: json(&dir.join("trust.json"))?,
            holons: BTreeMap::new(),
        })
    }
    pub fn load(&mut self, id: &str) -> Result<&Holon> {
        if !self.holons.contains_key(id) {
            let e = self
                .index
                .assets
                .get(id)
                .with_context(|| format!("unknown holon {id}"))?;
            let bytes =
                fs::read(self.dir.join(&e.path)).with_context(|| e.path.display().to_string())?;
            ensure!(
                digest(&bytes) == e.digest,
                "unexpected file contents for {id}"
            );
            let h = package::read(&bytes, &self.trust)?;
            ensure!(
                h.asset().id == id && h.head == e.head,
                "selected state differs from registered head"
            );
            self.holons.insert(id.into(), h);
        }
        Ok(&self.holons[id])
    }
    pub fn signer(&self, id: &str) -> Result<package::Key> {
        package::key(
            &self
                .dir
                .join("credentials")
                .join(format!("{}.key", name(id)?)),
        )
    }
    /// A registered package's bytes, checked against the index digest.
    pub fn package_bytes(&self, id: &str) -> Result<Vec<u8>> {
        let e = self
            .index
            .assets
            .get(id)
            .with_context(|| format!("unknown holon {id}"))?;
        let bytes =
            fs::read(self.dir.join(&e.path)).with_context(|| e.path.display().to_string())?;
        ensure!(
            digest(&bytes) == e.digest,
            "unexpected file contents for {id}"
        );
        Ok(bytes)
    }
    /// An actor's own recipient credential, or `None` when the run holds none for it.
    pub fn recipient_seed(&self, actor: &str) -> Result<Option<[u8; 32]>> {
        let path = self
            .dir
            .join("credentials/recipients")
            .join(format!("{}.seed", name(actor)?));
        match fs::read(&path) {
            Ok(bytes) => bytes
                .try_into()
                .map(Some)
                .map_err(|_| anyhow::anyhow!("invalid recipient credential {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| path.display().to_string()),
        }
    }
    pub fn zone(&self, id: &str) -> Result<String> {
        Ok(self
            .index
            .assets
            .get(id)
            .context("unknown asset")?
            .path
            .parent()
            .context("missing zone")?
            .to_string_lossy()
            .into_owned())
    }
    /// Refuse an ID that names a credential the run already holds.
    ///
    /// The ID `publisher` is the release signer, and an ID that is registered or has a public
    /// key in `trust.json` already has an identity. Registering over either would replace it.
    /// A key or token file alone is a leftover of an unfinished registration, not an identity.
    ///
    /// # Errors
    /// The ID is `publisher`, is registered, or has a trust entry.
    pub fn ensure_unclaimed(&self, id: &str) -> Result<()> {
        ensure!(
            id != "publisher"
                && !self.index.assets.contains_key(id)
                && !self.trust.contains_key(id),
            "{id} names an existing identity and cannot be registered"
        );
        Ok(())
    }
    /// Publish and register a new asset in the warehouse of its home port.
    ///
    /// The release is signed with the run's publisher credential, the asset gets its own
    /// signing key and viewing token, and the index lists it. Any earlier key or token file for
    /// the ID is replaced. The key, token, release file and, last, the trust entry are written
    /// at once. The index is saved by the next [`World::commit`]. An error before the trust
    /// write leaves only key, token or release files that a retry replaces. An error after the
    /// trust write but before that commit leaves a trust entry without an index entry, and
    /// retries of that ID are then refused.
    ///
    /// # Errors
    /// The ID is not unclaimed (see [`World::ensure_unclaimed`]) or a write fails.
    pub fn register(
        &mut self,
        asset: Asset,
        wasm: &[u8],
        shapes: &str,
        operations: Vec<String>,
    ) -> Result<()> {
        let id = name(&asset.id)?.to_owned();
        self.ensure_unclaimed(&id)?;
        let path = place(&asset.home, "warehouse", &id);
        let bytes = package::release(asset, wasm, shapes, operations, &self.signer("publisher")?)?;
        let head = package::read(&bytes, &self.trust)?.head;
        let credentials = self.dir.join("credentials");
        let key_path = credentials.join(format!("{id}.key"));
        let seeds = package::signing_seeds()?;
        save(&key_path, &seeds)?;
        let signing = package::Key::from_seeds(&seeds)?;
        let token_path = credentials.join(format!("{id}.token"));
        save(&token_path, hex::encode(package::secret()?).as_bytes())?;
        self.trust.insert(id.clone(), signing.public());
        save(&self.dir.join(&path), &bytes)?;
        save_json(&self.dir.join("trust.json"), &self.trust)?;
        self.index.assets.insert(
            id,
            Entry {
                path,
                digest: digest(&bytes),
                head,
            },
        );
        Ok(())
    }
    pub fn commit(
        &mut self,
        req: &Signed,
        receipts: Receipts,
        positions: Positions,
        answer: &str,
    ) -> Result<()> {
        let mut writes = Vec::new();
        let key = self.signer(&req.command.port)?;
        let req_digest = digest(&serde_json::to_vec(req)?);
        for (id, r) in receipts {
            let before = self
                .index
                .assets
                .get(&id)
                .context("unregistered participant")?
                .clone();
            let mut bytes = fs::read(self.dir.join(&before.path))?;
            ensure!(
                digest(&bytes) == before.digest,
                "concurrent modification of {id}"
            );
            let length = bytes.len();
            let tail = package::append(&r, &key)?;
            bytes.extend_from_slice(&tail);
            let after = Entry {
                path: positions
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| before.path.clone()),
                digest: digest(&bytes),
                head: package::read(&bytes, &self.trust)?.head,
            };
            ensure!(
                after.path == before.path || !self.dir.join(&after.path).exists(),
                "destination occupied"
            );
            writes.push(PendingAppend {
                before,
                after: after.clone(),
                length,
                tail,
            });
            self.index.assets.insert(id, after);
        }
        self.index
            .done
            .insert(req.command.id.clone(), (req_digest, answer.into()));
        save_json(
            &self.dir.join("pending.json"),
            &Journal {
                index: self.index.clone(),
                writes,
            },
        )?;
        recover(&self.dir)
    }
}
fn recover(dir: &Path) -> Result<()> {
    let journal = dir.join("pending.json");
    if !journal.exists() {
        return Ok(());
    }
    let j: Journal = json(&journal)?;
    for w in j.writes {
        let source = dir.join(&w.before.path);
        let dest = dir.join(&w.after.path);
        if source != dest && dest.exists() {
            ensure!(
                !source.exists() && digest(&fs::read(&dest)?) == w.after.digest,
                "transfer conflict at {}",
                dest.display()
            );
            continue;
        }
        let bytes = fs::read(&source)?;
        ensure!(
            bytes.len() >= w.length
                && digest(&bytes[..w.length]) == w.before.digest
                && w.tail.starts_with(&bytes[w.length..]),
            "inconsistent append at {}",
            source.display()
        );
        let mut f = fs::OpenOptions::new().append(true).open(&source)?;
        f.write_all(&w.tail[bytes.len() - w.length..])?;
        f.sync_all()?;
        if source != dest {
            let parent = dest.parent().context("missing destination directory")?;
            fs::create_dir_all(parent)?;
            fs::rename(&source, &dest)?;
            fs::File::open(parent)?.sync_all()?;
            fs::File::open(source.parent().context("missing source directory")?)?.sync_all()?;
        }
    }
    save_json(&dir.join("index.json"), &j.index)?;
    fs::remove_file(journal)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
pub fn place(port: &str, zone: &str, id: &str) -> PathBuf {
    PathBuf::from(format!("locations/{port}/dock/{zone}/{id}.gts"))
}
pub fn wipe(root: &Path, run: &str) -> Result<()> {
    let _parent = lock(&root.join("runs"))?;
    let dir = run_dir(root, run)?;
    let _guard = lock(&dir)?;
    for p in [ORIGIN, DEST] {
        let path = dir.join(format!("locations/{p}/server.lock"));
        if path.exists() {
            let f = fs::OpenOptions::new().read(true).write(true).open(path)?;
            if FileExt::try_lock_exclusive(&f).is_err() {
                bail!("stop {p} before wiping this run");
            }
        }
    }
    let index: Index = json(&dir.join("index.json"))?;
    ensure!(
        fs::read_to_string(dir.join(".dock-run"))? == index.run,
        "invalid run marker"
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_finishes_the_torn_append_and_preserves_a_completed_move() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let before = b"existing signed history";
        let tail = b"next signed segment";
        let final_bytes = [before.as_slice(), tail.as_slice()].concat();
        let mut index = Index {
            run: "test".into(),
            minute: 12,
            route: "sailing".into(),
            assets: BTreeMap::new(),
            done: BTreeMap::new(),
        };
        let mut writes = Vec::new();
        for id in ["crate", "ship"] {
            let src = Entry {
                path: format!("origin/{id}.gts").into(),
                digest: digest(before),
                head: "first".into(),
            };
            let dst = Entry {
                path: format!("sea/{id}.gts").into(),
                digest: digest(&final_bytes),
                head: "second".into(),
            };
            if id == "crate" {
                save(
                    &dir.path().join(&src.path),
                    &final_bytes[..before.len() + 3],
                )?;
            } else {
                save(&dir.path().join(&dst.path), &final_bytes)?;
            }
            index.assets.insert(id.into(), dst.clone());
            writes.push(PendingAppend {
                before: src,
                after: dst,
                length: before.len(),
                tail: tail.to_vec(),
            });
        }
        save_json(&dir.path().join("pending.json"), &Journal { index, writes })?;
        recover(dir.path())?;
        recover(dir.path())?;
        let recovered: Index = json(&dir.path().join("index.json"))?;
        for (id, e) in recovered.assets {
            assert_eq!(fs::read(dir.path().join(e.path))?, final_bytes);
            assert!(!dir.path().join(format!("origin/{id}.gts")).exists());
        }
        Ok(())
    }
}
