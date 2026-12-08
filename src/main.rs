mod guest;
mod inventory;
mod model;
mod package;
mod port;
mod resolve;
mod simulation;
mod store;

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use model::*;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[derive(Parser)]
#[command(version, about = "Run, observe and explain an executable Holon voyage")]
struct Cli {
    /// Select the run directory under runs/.
    #[arg(long, global = true, default_value = "lesson")]
    run: String,
    #[command(subcommand)]
    command: Action,
}
/// The profile catalog a port consults when it must convert a foreign declaration.
#[derive(clap::Args)]
struct CatalogArgs {
    /// IRI of the catalog, such as https://the-dock.example/catalog.
    #[arg(long, requires = "catalog_base")]
    catalog: Option<String>,
    /// Where the catalog IRI's origin is served, such as http://127.0.0.1:8080.
    #[arg(long, requires = "catalog")]
    catalog_base: Option<String>,
}
impl CatalogArgs {
    fn pair(&self) -> Option<(&str, &str)> {
        self.catalog.as_deref().zip(self.catalog_base.as_deref())
    }
}
#[derive(Subcommand)]
enum Action {
    /// Compile and sign the template releases under build/.
    Compile,
    /// Create a fresh run with new actor credentials from the compiled template.
    Recreate {
        #[arg(default_value = "north-sea")]
        template: String,
    },
    /// Delete the selected stopped run, including its credentials and evidence.
    Wipe,
    /// Start both port watchers and print their dashboard URLs.
    Start {
        #[command(flatten)]
        catalog: CatalogArgs,
    },
    /// Stop both ports and keep the run available for inspection.
    Stop,
    /// Run one port watcher and its loopback website in the foreground.
    Serve {
        port: String,
        #[arg(long, default_value = "127.0.0.1:0")]
        listen: String,
        #[command(flatten)]
        catalog: CatalogArgs,
    },
    /// Sign an actor command and submit it to a running port.
    Act {
        #[arg(long)]
        port: String,
        #[arg(long = "as")]
        actor: String,
        /// Stable command ID for retrying the same signed inputs.
        #[arg(long)]
        id: Option<String>,
        /// Operation name, such as declare, reserve or finish-lift.
        op: String,
        target: String,
        /// Positional arguments for this operation (see docs/runtime.md). For arrive-foreign
        /// they are CONTAINER CONSIGNEE DECLARATION-FILE.
        args: Vec<String>,
    },
    /// Wait up to 30 seconds for a holon to reach a stage.
    Wait { target: String, stage: String },
    /// Assert a field in the verified current state.
    Expect {
        target: String,
        field: String,
        value: String,
    },
    /// Verify a holon and print its release, state and signed decisions as JSON.
    Explain {
        target: String,
        /// Select a command ID or the latest receipt for an operation.
        #[arg(long)]
        decision: Option<String>,
    },
    /// Read the shipper’s local original as its owner or a witnessed observer.
    SourceInventory {
        target: String,
        #[arg(long = "as")]
        actor: String,
    },
    /// Open a copied crate's sealed inventory with one recipient credential.
    InventoryOpen {
        file: PathBuf,
        /// Public trust file that verifies the package signatures.
        #[arg(long)]
        trust: PathBuf,
        /// Recipient seed file, such as credentials/recipients/merchant.seed in a run.
        #[arg(long)]
        recipient_key: PathBuf,
    },
    /// Inspect a portable Dock GTS file from any directory.
    Inspect {
        file: PathBuf,
        /// Verify publisher, port and actor signatures with this public trust file.
        #[arg(long)]
        trust: Option<PathBuf>,
        /// List each GTS frame with its file offset and encoded length.
        #[arg(long)]
        frames: bool,
        /// Emit a machine-readable report with complete decision receipts.
        #[arg(long)]
        json: bool,
    },
    /// Verify a GTS package file using this run’s trust keys.
    Verify { file: PathBuf },
    /// Print an actor’s local dashboard viewing token.
    Token { actor: String },
    /// Normalize a DataBook storage requirement into whole-degree Celsius using a catalog.
    Resolve {
        /// The shipper's declaration DataBook.
        declaration: PathBuf,
        /// IRI of the catalog, such as https://the-dock.example/catalog.
        #[arg(long)]
        catalog: String,
        /// Where the catalog IRI's origin is served, such as http://127.0.0.1:8080.
        #[arg(long)]
        catalog_base: String,
        /// Also run assess-load against this container's guarantee in the selected run.
        #[arg(long)]
        container: Option<String>,
    },
    /// Run a script from scenarios/ using the same CLI actions as a human operator.
    Scenario {
        name: String,
        /// Pause before each command for inspection or an action in another terminal.
        #[arg(long)]
        step: bool,
    },
}
fn act(
    dir: &Path,
    port: &str,
    actor: &str,
    id: Option<String>,
    op: &str,
    target: &str,
    mut args: Vec<String>,
) -> Result<String> {
    for s in [actor, target, op, port] {
        name(s)?;
    }
    // The file's bytes travel in the signed command; its path stays on this machine.
    let databook = if op == "arrive-foreign" {
        let file = args
            .pop()
            .context("arrive-foreign takes CONTAINER CONSIGNEE DECLARATION-FILE")?;
        Some(fs::read_to_string(&file).with_context(|| format!("read {file}"))?)
    } else {
        None
    };
    let id = id.unwrap_or(hex::encode(&package::secret()?[..12]));
    name(&id)?;
    let run = fs::read_to_string(dir.join(".dock-run"))?;
    let declaration = if op == "declare" {
        let _guard = store::lock(dir)?;
        let mut w = store::World::open(dir)?;
        let h = w.load(target)?;
        let gross_kg = match args.get(1) {
            Some(s) => s.parse()?,
            None => h.asset().number("kg")?,
        };
        Some(Declaration {
            crate_id: target.into(),
            voyage: run.clone(),
            origin: ORIGIN.into(),
            destination: DEST.into(),
            consignee: args
                .first()
                .context("declare requires a consignee")?
                .clone(),
            inventory_release: h.release_id.clone(),
            inventory_commitment: inventory::for_declaration(dir, &run, h, actor)?,
            gross_kg,
        })
    } else {
        None
    };
    let inventory_reference = if matches!(op, "authorize-loan" | "accept-loan" | "disclose-source")
    {
        let _guard = store::lock(dir)?;
        let mut world = store::World::open(dir)?;
        Some(
            world
                .load(target)?
                .state
                .get("inventory-commitment")
                .context("declare this inventory first")?
                .clone(),
        )
    } else {
        None
    };
    port::submit(
        dir,
        Command {
            run,
            id,
            port: port.into(),
            actor: actor.into(),
            op: op.into(),
            target: target.into(),
            args,
            declaration,
            inventory_reference,
            databook,
        },
    )
}
fn expect(dir: &Path, id: &str, field: &str, value: &str) -> Result<()> {
    let _guard = store::lock(dir)?;
    let mut world = store::World::open(dir)?;
    let h = world.load(name(id)?)?;
    let actual = h.state.get(name(field)?);
    ensure!(
        actual.is_some_and(|v| v == value),
        "{id} expected {field}={value}, found {actual:?}; customs: {}, reason: {}",
        h.field("customs"),
        h.field("hold-reason")
    );
    Ok(())
}
fn wait(dir: &Path, id: &str, stage: &str) -> Result<()> {
    let t = Instant::now();
    loop {
        {
            let _g = store::lock(dir)?;
            let mut w = store::World::open(dir)?;
            if w.load(name(id)?)?.field("stage") == stage {
                return Ok(());
            }
        }
        ensure!(
            t.elapsed() < Duration::from_secs(30),
            "timeout waiting for {id} to reach {stage}"
        );
        thread::sleep(Duration::from_millis(80));
    }
}

fn script(
    root: &Path,
    dir: &Path,
    run: &str,
    script_name: &str,
    params: &[String],
    step: bool,
    stack: &mut Vec<String>,
) -> Result<()> {
    name(script_name)?;
    ensure!(
        !stack.contains(&script_name.to_owned()) && stack.len() < 12,
        "recursive scenario include"
    );
    stack.push(script_name.into());
    let text = fs::read_to_string(root.join("scenarios").join(format!("{script_name}.dock")))?;
    for (line_no, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let words = line
            .split_whitespace()
            .map(|s| -> Result<String> {
                if let Some(n) = s.strip_prefix('$') {
                    let index: usize = n.parse()?;
                    ensure!(index > 0, "parameter numbers start at one");
                    return params
                        .get(index - 1)
                        .cloned()
                        .context("unbound script parameter");
                }
                Ok(s.into())
            })
            .collect::<Result<Vec<_>>>()?;
        if words[0] == "include" {
            ensure!(words.len() >= 2, "missing included scenario");
            script(root, dir, run, &words[1], &words[2..], step, stack)?;
            continue;
        }
        println!("dock --run {run} {}", words.join(" "));
        if step {
            use std::io::Write;
            print!("Enter to run this action > ");
            std::io::stdout().flush()?;
            let mut line = String::new();
            ensure!(
                std::io::stdin().read_line(&mut line)? > 0,
                "step input closed"
            );
        }
        let cli = Cli::try_parse_from(std::iter::once("dock".to_string()).chain(words))?;
        let result = match cli.command {
            Action::Act {
                port,
                actor,
                id,
                op,
                target,
                args,
            } => act(dir, &port, &actor, id, &op, &target, args).map(|s| println!("{s}")),
            Action::Wait { target, stage } => wait(dir, &target, &stage),
            Action::Expect {
                target,
                field,
                value,
            } => expect(dir, &target, &field, &value),
            Action::Explain { target, decision } => explain(dir, &target, decision.as_deref()),
            _ => bail!("unsupported scenario command"),
        };
        result.with_context(|| format!("scenario {script_name} line {}", line_no + 1))?;
    }
    stack.pop();
    Ok(())
}
fn explain(dir: &Path, id: &str, decision: Option<&str>) -> Result<()> {
    let _g = store::lock(dir)?;
    let mut w = store::World::open(dir)?;
    let h = w.load(name(id)?)?;
    let selected = match decision {
        Some(value) => Some(
            h.history
                .iter()
                .rposition(|r| r.request.command.id == value || r.request.command.op == value)
                .context("decision absent from this package")?,
        ),
        None => None,
    };
    let mut state = std::collections::BTreeMap::new();
    let (head, history) = if let Some(i) = selected {
        for r in &h.history[..=i] {
            state.extend(r.changes.clone());
        }
        let head = h.history.get(i + 1).map_or(&h.head, |r| &r.previous);
        (head, &h.history[i..=i])
    } else {
        state = h.state.clone();
        (&h.head, &h.history[..])
    };
    let explanation = serde_json::json!({"asset":h.asset(),"head":head,"release":h.release_id,"wasm":h.release.wasm,"shapes":h.release.shapes,"operations":h.release.operations,"state":state,"receipts":history});
    println!("{}", serde_json::to_string_pretty(&explanation)?);
    Ok(())
}
fn open_inventory(file: &Path, trust: &Path, recipient_key: &Path) -> Result<()> {
    use package::inspect::read_file;
    let trust = serde_json::from_slice(&read_file(trust)?)
        .with_context(|| format!("reading public keys from {}", trust.display()))?;
    let seed: [u8; 32] = read_file(recipient_key)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid recipient credential length"))?;
    let inventory = inventory::open(&read_file(file)?, &trust, &seed)
        .with_context(|| format!("opening {}", file.display()))?;
    println!("{}", serde_json::to_string_pretty(&inventory)?);
    Ok(())
}
fn resolve_declaration(
    run: &str,
    declaration: &Path,
    catalog: &str,
    catalog_base: &str,
    container: Option<&str>,
) -> Result<()> {
    let text = fs::read_to_string(declaration)
        .with_context(|| format!("read {}", declaration.display()))?;
    let catalog = resolve::CatalogConfig::new(catalog, catalog_base)?;
    let resolution = resolve::resolve(&text, &catalog)?;
    let assessment = match container {
        Some(container) => {
            let root = std::env::current_dir()?;
            let dir = store::run_dir(&root, run)?;
            Some(resolve::against_container(
                &dir,
                name(container)?,
                &resolution.requirement,
            )?)
        }
        None => None,
    };
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"resolution": resolution, "assessment": assessment})
        )?
    );
    Ok(())
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Action::Inspect {
        file,
        trust,
        frames,
        json,
    } = &cli.command
    {
        return package::inspect::show(file, trust.as_deref(), *frames, *json);
    }
    if let Action::InventoryOpen {
        file,
        trust,
        recipient_key,
    } = &cli.command
    {
        return open_inventory(file, trust, recipient_key);
    }
    if let Action::Resolve {
        declaration,
        catalog,
        catalog_base,
        container,
    } = &cli.command
    {
        return resolve_declaration(
            &cli.run,
            declaration,
            catalog,
            catalog_base,
            container.as_deref(),
        );
    }
    let root = std::env::current_dir()?;
    ensure!(
        root.join("templates/north-sea.json").is_file(),
        "run dock from the repository root"
    );
    let run = cli.run;
    match cli.command {
        Action::Compile => store::compile(&root),
        Action::Recreate { template } => {
            ensure!(template == "north-sea", "unknown template");
            store::recreate(&root, &run)
        }
        Action::Wipe => store::wipe(&root, &run),
        command => {
            let dir = store::run_dir(&root, &run)?;
            match command {
                Action::Start { catalog } => port::start(&dir, &run, catalog.pair()),
                Action::Stop => port::stop(&dir),
                Action::Serve {
                    port,
                    listen,
                    catalog,
                } => port::serve(&dir, &port, &listen, catalog.pair()),
                Action::Act {
                    port,
                    actor,
                    id,
                    op,
                    target,
                    args,
                } => {
                    println!("{}", act(&dir, &port, &actor, id, &op, &target, args)?);
                    Ok(())
                }
                Action::Wait { target, stage } => wait(&dir, &target, &stage),
                Action::Expect {
                    target,
                    field,
                    value,
                } => expect(&dir, &target, &field, &value),
                Action::Explain { target, decision } => explain(&dir, &target, decision.as_deref()),
                Action::Token { actor } => {
                    println!(
                        "{}",
                        fs::read_to_string(
                            dir.join("credentials")
                                .join(format!("{}.token", name(&actor)?))
                        )?
                    );
                    Ok(())
                }
                Action::SourceInventory { target, actor } => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&inventory::show(
                            &dir,
                            name(&target)?,
                            name(&actor)?
                        )?)?
                    );
                    Ok(())
                }
                Action::Verify { file } => {
                    let h =
                        package::read(&fs::read(file)?, &package::json(&dir.join("trust.json"))?)?;
                    println!(
                        "{} {} signed transitions {}",
                        h.asset().id,
                        h.history.len(),
                        h.head
                    );
                    Ok(())
                }
                Action::Scenario { name, step } => {
                    script(&root, &dir, &run, &name, &[], step, &mut Vec::new())
                }
                _ => unreachable!(),
            }
        }
    }
}
