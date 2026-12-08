# The Dock

Four shippers tender four crates in Rotterdam. Only three crates reach Felixstowe. The lender has authorized the museum loan, the dock has accepted custody, and the art still cannot sail. Which decision is missing, who can make it, and what evidence do they need?

The Dock is a working example of holonic development. A crate is a whole with its own handling rules and history. Packed into a container, it becomes part of a larger whole whose decisions concern combined weight, refrigeration and ship space. The crate keeps its identity throughout. Its executable record travels as a signed `.gts` file. At the next port, a different actor can inspect an earlier decision and make a new one.

Patrick Audley and Kurt Cagle open their article with apples and machine parts that fit inside the same container. The Dock turns their question about conditions of carriage into an executable test. A **lemma** states a condition worth checking, such as “the whole temperature guarantee fits the cargo’s requirements.” A **lambda** implements a named operation that checks it. A **lattice** orders the possible guarantees by inclusion. A reefer promising 3–8 °C overlaps the lettuce’s 0–5 °C requirement and still allows the lettuce to get too warm. You can ask the crate to assess that offer yourself. [Lemmas, Lambdas and Lattices for Executable Holons](https://patrickaudley.com/posts/executable-holons.html) · [Temperature exercise](docs/workshop.md#can-the-lettuce-travel)

## Watch the 60-second demo

<video src="docs/media/the_dock_demo.mp4" controls width="100%">
  <a href="docs/media/the_dock_demo.mp4">Watch the demo video</a>
</video>

The video starts both ports, runs the mixed scenario, asks why the museum art stayed and opens one signed crate file offline. It was recorded before customs opened sealed inventories, so it shows the jewellery held as well. The current script clears the jewellery and holds only the art. [Download the video](docs/media/the_dock_demo.mp4)

## Run the four-crate voyage

From the checkout root on Linux, use Rust 1.98 or newer with Cargo and a native linker. The first build fetches the pinned dependencies and builds Wasmtime. The guests are WebAssembly text files compiled by the Dock CLI. Use a fresh run name for each voyage you want to keep.

```sh
cargo build --release --locked --bin dock
export PATH="$PWD/target/release:$PATH"
dock compile
dock recreate north-sea --run lesson
dock start --run lesson
```

Open the two loopback URLs printed by `start`. Leave both websites visible and run the script in the same terminal. Add `--step` if you want to pause before each action.

```sh
dock scenario mixed-clearance --run lesson
dock explain lot-03 --decision clear-export --run lesson
```

| Crate | What it needs | Where to look after the voyage |
|---|---|---|
| Lettuce · `lot-01` | A 0–5 °C range and a 45-minute exposure allowance | Felixstowe. The market accepted the crate after import release. |
| Repair parts · `lot-02` | Delivery to the repair yard by simulated minute 240 | Felixstowe. Its delivery receipt records `on-time`. |
| Jewellery · `lot-03` | Secure custody and private inventory inspection | Felixstowe. Both customs agents opened the sealed inventory with their own credentials, matched it to the signed declaration and released the crate. The merchant accepted custody and delivery. |
| Museum art · `lot-04` | Upright handling, secure custody, a signed loan and private inspection | Rotterdam receiving. The lender authorized the loan and the borrower never accepted it. Customs opened the inventory, found the paperwork incomplete and signed a hold. |

The public websites show movements, stages and conditions. To see why the art stayed, run `dock token customs-rotterdam --run lesson` and paste the token into the **Rotterdam** site. The hold names the loan paperwork. Each restricted crate carries its inventory in its own file for the shipper, the named consignee and both customs agents. A customs receipt records the declaration, the inventory commitment and revision, the deciding actor and its policy, and a public reader sees no item descriptions, counts or valuations. Run `dock scenario jewellery`, `museum`, `museum-damage` or `shared-sailing` in a fresh run for a complete protected voyage. The two ports use fictional rulebooks. [Inventory access and encryption work](docs/inventories.md)

Stop the servers when you finish. The signed files remain readable with `explain`. Use `wipe` only when you want to delete that run and its credentials.

```sh
dock stop --run lesson
```

## Open a crate file

After the voyage, you can hand someone the repair-parts crate and the run’s public verification keys. With just those files and the Dock binary, they can see who declared the parts in Rotterdam and who accepted them in Felixstowe.

```sh
crate=runs/lesson/locations/felixstowe/dock/released/lot-02.gts
dock inspect "$crate" --trust runs/lesson/trust.json
```

Look for `delivery = on-time` in the current state and `deliver by repair-yard` in the final receipt. Add `--frames` to locate each decision in the file, or `--json` to read its signed request, evidence and changes. Without `--trust`, the inspector displays the same claims with signatures marked `unverified`. [Developer inspection guide](docs/runtime.md#inspect-a-package-offline)

## Choose a route through the example

| What you want to do | Guide |
|---|---|
| Present two ports and one decision to a room | [Presenter’s walkthrough](docs/presenting.md) · A short live sequence, audience questions and a replay from saved files. |
| Teach someone to read a holon’s evidence | [Hands-on workshop](docs/workshop.md) · Predict an admission decision, compare two signers and change one contract. |
| Review a candidate interoperability requirement | [Standards discussion](docs/standards.md) · Trace a release and receipt, identify the local conventions and run evidence-bearing cases. |
| Understand the host, reproduce a run or diagnose a refusal | [Runtime and operator reference](docs/runtime.md) · Participants, state transitions, commands, files, retries and recovery. |
| Publish or read a cargo-requirement profile | [Profile catalog](docs/catalog.md) · A DataBook catalog, a storage profile and a Fahrenheit-to-Celsius transformer, with a bacon-crate declaration to try them on, `dock resolve` to convert it and `arrive-foreign` to admit the crate with a signed receipt that cites the DataBook digest, the transformer and its block digest. |
| Write a script or choose an incident | [Scenario catalogue and authoring guide](scenarios/README.md) · Runnable cases, expected holds and a small sensor exercise. |

## Verify the example

The Python exercise runs the actual CLI and both port processes in a temporary directory. It checks signed declarations and custody, port-specific decisions, scoped disclosure, sealed-inventory opening by four recipients and refusals for others, complete protected voyages with each customs agent’s own opening, receipts and views, customs holds for a wrong or missing credential, a changed original, incomplete loan paperwork and damaged bytes, spoilage, damage, late delivery, command retries, package integrity and the effect of changing the lettuce contract. The Rust unit tests exercise journal recovery after an interrupted append and a completed file move, the sealed inventory’s authenticated empty opening against unavailable evidence, and customs’ classification of every inventory gap. The Lua sandbox has no ambient libraries, pattern matching or loader functions, and limits instructions and memory. [Voyage checks](tests/voyage.py) · [Recovery test](src/store.rs) · [Sealed inventory test](src/inventory.rs) · [Lua sandbox](src/resolve/lua.rs)

```sh
cargo test --locked --bin dock
python3 -B tests/voyage.py target/release/dock
```

## Contribute, cite and reuse

For changes to a scenario or port rule, include the command and receipt that demonstrate the outcome. [Contributing](CONTRIBUTING.md) · [Community conduct](CODE_OF_CONDUCT.md) · [Security reporting](SECURITY.md)

Cite the software as **Patrick Audley, *The Dock*** and include the commit used for the demonstration. GitHub’s “Cite this repository” entry uses the citation metadata. The published article has a separate citation. [Software citation](CITATION.cff) · [Lemmas, Lambdas and Lattices for Executable Holons](https://patrickaudley.com/posts/executable-holons.html)

Choose MIT, Apache-2.0 or MulanPSL-2.0 for the software, runnable examples and fictional fixtures. The original teaching prose, tables and diagrams use CC BY 4.0. When adapting a workshop, credit Patrick Audley, link to the repository and license, and identify your changes. [License and full texts](LICENSE) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)
