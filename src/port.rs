use crate::{
    guest::Guests,
    model::*,
    package,
    resolve::CatalogConfig,
    simulation,
    store::{self, World},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response, Server, StatusCode};

pub fn location(dir: &Path, p: &str) -> Result<PathBuf> {
    ensure!([ORIGIN, DEST].contains(&p), "unknown port {p}");
    Ok(dir.join("locations").join(p))
}
#[derive(Serialize, Deserialize)]
struct Reply {
    ok: bool,
    message: String,
}

pub fn submit(dir: &Path, c: Command) -> Result<String> {
    let loc = location(dir, &c.port)?;
    ensure!(running(&loc)?, "{} is stopped; use dock start", c.port);
    let sig = package::sign(
        c.clone(),
        &package::key(
            &dir.join("credentials")
                .join(format!("{}.key", name(&c.actor)?)),
        )?,
    )?;
    let fingerprint = digest(&serde_json::to_vec(&sig)?);
    let reply = loc.join("replies").join(&fingerprint);
    if !reply.exists() {
        if c.op == "dispatch" {
            let _guard = store::lock(dir)?;
            let w = World::open(dir)?;
            if !w.index.done.contains_key(&c.id) {
                let e = w
                    .index
                    .assets
                    .get(&c.target)
                    .context("unknown consignment")?;
                let bytes = fs::read(dir.join(&e.path))?;
                let key = w.signer(&c.actor)?;
                let offer = package::offer(&bytes, &sig, &key)?;
                package::save(
                    &loc.join("dock/receiving")
                        .join(format!("{fingerprint}.offer.gts")),
                    &offer,
                )?;
            } else {
                package::save_json(&loc.join("inbox").join(&fingerprint), &sig)?;
            }
        } else {
            package::save_json(&loc.join("inbox").join(&fingerprint), &sig)?;
        }
    }
    let start = Instant::now();
    while !reply.exists() {
        ensure!(
            start.elapsed() < Duration::from_secs(90),
            "timed out; retry the same command ID {}",
            c.id
        );
        thread::sleep(Duration::from_millis(40));
    }
    let r: Reply = package::json(&reply)?;
    ensure!(r.ok, "{}", r.message);
    Ok(r.message)
}

fn queued(
    dir: &Path,
    port: &str,
    guests: &mut Guests,
    catalog: Option<&CatalogConfig>,
) -> Result<()> {
    let loc = location(dir, port)?;
    let mut inputs = Vec::new();
    for (sub, offer) in [("inbox", false), ("dock/receiving", true)] {
        for entry in fs::read_dir(loc.join(sub))? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let path = entry.path();
            let filename = entry.file_name().to_string_lossy().into_owned();
            if (offer && path.extension().is_some_and(|s| s == "gts"))
                || (!offer
                    && filename.len() == 64
                    && filename.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                inputs.push((path, filename, offer));
            }
        }
    }
    inputs.sort();
    for (path, filename, offer) in inputs {
        let _guard = store::lock(dir)?;
        let mut w = World::open(dir)?;
        // The watcher also owns acknowledged crates kept in receiving.
        if offer && w.index.assets.values().any(|e| dir.join(&e.path) == path) {
            continue;
        }
        let supplied = filename.strip_suffix(".offer.gts").unwrap_or(&filename);
        let mut fingerprint =
            if supplied.len() == 64 && supplied.bytes().all(|b| b.is_ascii_hexdigit()) {
                supplied.to_owned()
            } else {
                digest(filename.as_bytes())
            };
        let res = (|| -> Result<String> {
            let size = fs::metadata(&path)?.len();
            ensure!(
                size <= if offer { 16 * 1024 * 1024 } else { 64 * 1024 },
                "incoming request exceeds the port limit"
            );
            let request: Signed = if offer {
                package::open_offer(&fs::read(&path)?, &w)?
            } else {
                package::json(&path)?
            };
            let expected = digest(&serde_json::to_vec(&request)?);
            ensure!(offer || expected == fingerprint, "request digest mismatch");
            fingerprint = expected;
            ensure!(
                request.command.port == port,
                "request is addressed to another port"
            );
            simulation::execute(&mut w, guests, catalog, &request)
        })();
        let reply = match res {
            Ok(message) => Reply { ok: true, message },
            Err(e) => Reply {
                ok: false,
                message: format!("{e:#}"),
            },
        };
        package::save_json(&loc.join("replies").join(&fingerprint), &reply)?;
        if reply.ok {
            fs::remove_file(path)?;
        } else {
            fs::rename(path, loc.join("rejected").join(fingerprint))?;
        }
    }
    // Resolve signed offers even after a restart between dispatch and acknowledgment.
    for e in fs::read_dir(loc.join("dock/receiving"))? {
        let path = e?.path();
        if path.extension().and_then(|x| x.to_str()) != Some("gts") {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("invalid receiving filename")?;
        if name(id).is_err() {
            continue;
        }
        let _guard = store::lock(dir)?;
        let mut w = World::open(dir)?;
        if !w
            .index
            .assets
            .get(id)
            .is_some_and(|e| dir.join(&e.path) == path)
        {
            continue;
        }
        // A damaged crate in receiving is recorded as this port's reply; it must not end the server.
        let holon = match w.load(id) {
            Ok(holon) => holon,
            Err(e) => {
                package::save_json(
                    &loc.join("replies").join(format!("receive-{id}")),
                    &Reply {
                        ok: false,
                        message: format!("{e:#}"),
                    },
                )?;
                continue;
            }
        };
        if holon.field("stage") != "dispatched" {
            continue;
        }
        let c = Command {
            run: w.index.run.clone(),
            id: format!("receive-{id}"),
            port: port.into(),
            actor: port.into(),
            op: "receive".into(),
            target: id.into(),
            args: vec![],
            declaration: None,
            inventory_reference: None,
            databook: None,
        };
        let req = package::sign(c, &w.signer(port)?)?;
        // A refused receive is recorded as this port's reply; it must not end the server.
        if let Err(e) = simulation::execute(&mut w, guests, catalog, &req) {
            package::save_json(
                &loc.join("replies").join(format!("receive-{id}")),
                &Reply {
                    ok: false,
                    message: format!("{e:#}"),
                },
            )?;
        }
    }
    Ok(())
}
pub fn running(loc: &Path) -> Result<bool> {
    let p = loc.join("server.lock");
    if !p.exists() {
        return Ok(false);
    }
    let f = fs::OpenOptions::new().read(true).write(true).open(p)?;
    match fs2::FileExt::try_lock_exclusive(&f) {
        Ok(()) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(true),
        Err(e) => Err(e.into()),
    }
}

fn view(w: &mut World, port: &str, viewer: &str) -> Result<Value> {
    let mut items = Vec::new();
    let ids = w.index.assets.keys().cloned().collect::<Vec<_>>();
    let local = viewer == port || viewer == format!("customs-{port}");
    for id in ids {
        let zone = w.zone(&id)?;
        if !zone.starts_with(&format!("locations/{port}/"))
            && !(port == ORIGIN && zone.starts_with("locations/at-sea/"))
        {
            continue;
        }
        let h = w.load(&id)?;
        let a = h.asset();
        if !["crate", "ship", "container", "crane", "crew", "dock"].contains(&a.role.as_str()) {
            continue;
        }
        let assigned = local
            || a.labels.get("shipper").is_some_and(|v| v == viewer)
            || a.labels.get("consignee").is_some_and(|v| v == viewer)
            || h.field("crew") == viewer;
        let mut row = json!({"id":id,"role":a.role,"zone":zone.rsplit('/').next(),"stage":h.field("stage"),"head":h.head,"condition":h.field("condition")});
        if assigned {
            if a.role == "crate" {
                let status: BTreeMap<_, _> = [
                    "customs",
                    "hold-reason",
                    "loan",
                    "custodian",
                    "offered-to",
                    "handling",
                    "container",
                ]
                .into_iter()
                .filter_map(|key| h.state.get(key).filter(|v| !v.is_empty()).map(|v| (key, v)))
                .collect();
                row["handling"] = json!(status);
            }
            row["facts"] = json!(a.facts);
            row["decisions"]=Value::Array(h.history.iter().map(|r|json!({"action":r.outcome,"minute":r.minute,"actor":r.request.command.actor,"policy":r.policy,"prior":r.previous,"evidence":r.evidence})).collect());
        }
        items.push(row);
    }
    let movements: Vec<_> = w
        .load(port)?
        .history
        .iter()
        .rev()
        .filter(|r| {
            matches!(
                r.request.command.op.as_str(),
                "sail" | "arrive" | "reserve" | "receive"
            )
        })
        .take(12)
        .map(|r| json!({"minute":r.minute,"action":r.outcome,"subject":r.request.command.target}))
        .collect();
    Ok(
        json!({"port":port,"viewer":viewer,"minute":w.index.minute,"voyage":w.index.route,"assets":items,"movements":movements}),
    )
}
fn header(k: &str, v: &str) -> Result<Header> {
    Header::from_bytes(k, v).map_err(|_| anyhow::anyhow!("invalid response header"))
}
fn http(
    req: tiny_http::Request,
    loc: &str,
    dir: &Path,
    tokens: &BTreeMap<String, String>,
    cache: &mut BTreeMap<String, (usize, Value)>,
) -> Result<()> {
    let mut req = req;
    let path = req.url().to_owned();
    let mut extra = Vec::new();
    let (status, mime, body) = match (req.method(), path.as_str()) {
        (&Method::Get, "/") => (
            200,
            "text/html",
            include_str!("../web/index.html").to_owned(),
        ),
        (&Method::Post, "/session") => {
            let mut token = String::new();
            use std::io::Read;
            // A body that cannot be read as text is refused; it must not end the server.
            if req
                .as_reader()
                .take(128)
                .read_to_string(&mut token)
                .is_err()
            {
                (
                    400,
                    "text/plain",
                    "The sign-in request body could not be read".into(),
                )
            } else if tokens.contains_key(token.trim()) {
                extra.push(header(
                    "Set-Cookie",
                    &format!(
                        "dock_{}={}; HttpOnly; SameSite=Strict; Path=/",
                        loc,
                        token.trim()
                    ),
                )?);
                (200, "text/plain", "Signed in".into())
            } else {
                (403, "text/plain", "Unknown viewing credential".into())
            }
        }
        (&Method::Get, "/events") | (&Method::Get, "/state") => {
            let key = format!("dock_{loc}=");
            let viewer = req
                .headers()
                .iter()
                .filter(|h| h.field.equiv("Cookie"))
                .flat_map(|h| h.value.as_str().split(';'))
                .find_map(|c| c.trim().strip_prefix(&key).and_then(|v| tokens.get(v)))
                .map(String::as_str)
                .unwrap_or("public");
            let _guard = store::lock(dir)?;
            let mut w = World::open(dir)?;
            let version = w.index.done.len();
            let rendered = if cache.get(viewer).is_none_or(|(rev, _)| *rev != version) {
                // A view that cannot be built is reported to the reader; the port keeps serving.
                view(&mut w, loc, viewer).map(|document| {
                    cache.insert(viewer.into(), (version, document));
                })
            } else {
                Ok(())
            };
            match rendered {
                // The browser stream reports the failure as an event; the stream reconnects after repair.
                Err(e) if path == "/events" => (
                    200,
                    "text/event-stream",
                    format!(
                        "retry: 800\nevent: unavailable\ndata: {}\n\n",
                        serde_json::to_string(&format!("{e:#}"))?
                    ),
                ),
                Err(e) => (500, "text/plain", format!("{e:#}")),
                Ok(()) => {
                    let data = serde_json::to_string(&cache[viewer].1)?;
                    if path == "/events" {
                        (
                            200,
                            "text/event-stream",
                            format!("retry: 800\nid: {version}\ndata: {data}\n\n"),
                        )
                    } else {
                        (200, "application/json", data)
                    }
                }
            }
        }
        _ => (404, "text/plain", "Unknown resource".into()),
    };
    let mut response = Response::from_string(body)
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", mime)?)
        .with_header(header("Cache-Control", "no-store")?);
    for h in extra.drain(..) {
        response.add_header(h);
    }
    req.respond(response)?;
    Ok(())
}
pub fn serve(dir: &Path, port: &str, listen: &str, catalog: Option<(&str, &str)>) -> Result<()> {
    let catalog = catalog
        .map(|(iri, base)| CatalogConfig::new(iri, base))
        .transpose()?;
    let addr: std::net::SocketAddr = listen.parse()?;
    ensure!(
        addr.ip().is_loopback(),
        "the teaching server binds to loopback"
    );
    let loc = location(dir, port)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(loc.join("server.lock"))?;
    fs2::FileExt::try_lock_exclusive(&file).context("port server already running")?;
    let stop = loc.join("stop");
    if stop.exists() {
        fs::remove_file(&stop)?;
    }
    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut tokens = BTreeMap::new();
    for e in fs::read_dir(dir.join("credentials"))? {
        let p = e?.path();
        if p.extension().and_then(|s| s.to_str()) == Some("token") {
            tokens.insert(
                fs::read_to_string(&p)?,
                p.file_stem()
                    .context("missing actor")?
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    let mut guests = Guests::new()?;
    let mut cache = BTreeMap::new();
    package::save(
        &loc.join("address"),
        format!("http://{}", server.server_addr()).as_bytes(),
    )?;
    while !stop.exists() {
        queued(dir, port, &mut guests, catalog.as_ref())?;
        if let Some(req) = server.recv_timeout(Duration::from_millis(35))? {
            // A disconnected browser can close its event stream between polls.
            if let Err(e) = http(req, port, dir, &tokens, &mut cache) {
                match e.downcast_ref::<std::io::Error>().map(std::io::Error::kind) {
                    Some(std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset) => {}
                    _ => return Err(e),
                }
            }
        }
    }
    fs::remove_file(loc.join("address"))?;
    Ok(())
}
pub fn start(dir: &Path, run: &str, catalog: Option<(&str, &str)>) -> Result<()> {
    for port in [ORIGIN, DEST] {
        let loc = location(dir, port)?;
        if !running(&loc)? {
            let addr = loc.join("address");
            if addr.exists() {
                fs::remove_file(&addr)?;
            }
            let log = fs::File::create(loc.join("server.log"))?;
            let mut launcher = std::process::Command::new(std::env::current_exe()?);
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut launcher, 0);
            let mut child = launcher
                .args(["--run", run, "serve", port])
                .args(
                    catalog
                        .into_iter()
                        .flat_map(|(iri, base)| ["--catalog", iri, "--catalog-base", base]),
                )
                .stdin(std::process::Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .spawn()?;
            let started = Instant::now();
            while !addr.exists() {
                if let Some(code) = child.try_wait()? {
                    bail!(
                        "{port} exited with {code}; see {}",
                        loc.join("server.log").display()
                    );
                }
                ensure!(
                    started.elapsed() < Duration::from_secs(15),
                    "{port} startup timed out"
                );
                thread::sleep(Duration::from_millis(35));
            }
        }
        println!("{port} {}", fs::read_to_string(loc.join("address"))?);
    }
    Ok(())
}
pub fn stop(dir: &Path) -> Result<()> {
    for port in [ORIGIN, DEST] {
        let loc = location(dir, port)?;
        if running(&loc)? {
            package::save(&loc.join("stop"), b"stop")?;
            let start = Instant::now();
            while running(&loc)? {
                ensure!(
                    start.elapsed() < Duration::from_secs(30),
                    "timed out stopping {port}"
                );
                thread::sleep(Duration::from_millis(40));
            }
        }
    }
    Ok(())
}
