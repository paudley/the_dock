# Runtime and operator reference

One port process manages many holons. A crate has an executable record, a container has another, and a ship has another. The dock coordinates their decisions. A transfer moves the signed packages. A website reads the resulting projection. Both port processes run on one machine with a shared filesystem.

## Participants and port rules

| Participant | Decision it contributes |
|---|---|
| Shipper and consignee | The shipper signs a declaration scoped to a crate, release and voyage. The named consignee accepts delivery after release. For art, each museum also signs its own part of the loan. |
| Dock management | The manager acknowledges a receiving offer, reserves a bay and coordinates packing, stowage and the ship’s departure or arrival. |
| Customs | Rotterdam checks export declarations. Felixstowe checks the importer and compares any recorded weighing. Both require private inspection of restricted crates. |
| Stevedore crew and crane | The crew signs for the lift. A crane checks capacity, remains busy during the lift and can report a side impact. A failed packing choice leaves the lift active so the crew can choose again. |
| Crate | Its release defines handling facts and operations. The lettuce evaluates exposure, the parts evaluate their deadline and the art evaluates an impact against its upright requirement. |
| Freight container | All four boxes are 20 feet long. Each accounts for its tare and packed members against its gross limit. The reefer supplies a temperature guarantee. The art container provides secure upright stowage. |
| Cargo ship | The North Star books up to four container slots. Its departure receipt identifies the heads of the containers and crates on that sailing. |

| Fictional terminal rules | Rotterdam | Felixstowe |
|---|---:|---:|
| Loading bays / powered positions | 2 / 2 | 1 / 1 |
| Secure bays | 1 | 1 |
| Cranes and maximum individual lift | 2 at 25,000 kg each | 1 at 20,000 kg |
| Timekeeping | Origin and at sea | After arrival |

Every template box has a 2,200 kg tare and a 19,000 kg gross limit. A crew may be able to lift a crate even when the chosen box cannot take another member. At stowage, the quayside crane evaluates the loaded box. These are separate checks on separate subjects. [North Sea assets](../templates/north-sea.json) · [Handling decisions](../src/simulation.rs)

## From dispatch to delivery

| Command or event | Signer | Result to look for |
|---|---|---|
| `declare`, `dispatch` | Assigned shipper | The crate carries a signed declaration. A copy with a signed offer enters Rotterdam receiving. |
| `receive` | Origin dock watcher | The host verifies the offer, advances the canonical crate to `received` and acknowledges it. A restricted crate retains shipper custody until the named dock accepts an offer. |
| `clear-export`, `reserve` | Origin customs, then dock manager | Ordinary admitted cargo becomes `export-cleared`, then `at-bay`. A restricted crate clears only after customs opens its sealed inventory with its own credential, binds it to the declaration and finds the loan paperwork covering that revision. Otherwise the result is a signed hold. A held crate can still move to secure storage. |
| `start-lift`, `finish-lift`, `stow` | Assigned crew, then dock manager for stowage | The crew and crane become busy. On successful packing, the crate names its container and the container lists its members. The ship books the stowed container. |
| `sail`, `arrive` | Origin dock, then destination dock | The packages move through the voyage directory into destination arrivals. Departure and arrival are distinct commands. |
| `reserve`, lift, `release-import`, `deliver` | Destination dock, crew, customs and consignee | Unloading removes the crate from its container. Import release permits delivery. Condition, timeliness and customs status remain individually inspectable. |

A crate’s `stage` answers where it is in handling. Its `customs`, `condition`, `custodian` and `loan` answer different questions. In the mixed run the art is simultaneously received, held for customs, in dock custody and covered by a lender’s authorization that the borrower has not accepted. A folder name alone cannot answer all four questions. [Export](../scenarios/export.dock) · [Packing](../scenarios/pack.dock) · [Crossing](../scenarios/crossing.dock) · [Unloading](../scenarios/unload.dock)

## Commands while the simulation runs

The global `--run NAME` selects the run. It defaults to `lesson`. Use `dock COMMAND --help` for positional arguments and options.

| Need | What to do |
|---|---|
| Send an action | `dock act --run NAME --port PORT --as ACTOR OP TARGET [ARGS...]`. The CLI signs the request and submits it to the addressed watcher. |
| Select a different container or crane | During an origin packing lift, the assigned crew can use `finish-lift lot-01 box-r`. The Rotterdam manager can use `stow box-r crane-rotterdam-2` for a packed container. |
| Introduce an incident | During a lift the assigned crane can send `drop-on-side lot-04`. The dock can send `power-off box-r` or `sensor-off box-r`. Use `advance rotterdam 60` while Rotterdam owns the clock to supply a 60-minute interval. |
| Synchronize or assert | `wait TARGET STAGE` polls for up to 30 seconds. `expect TARGET FIELD VALUE` checks immediately. Both read verified state. |
| Normalize a foreign declaration | `dock resolve DECLARATION.databook.md --catalog IRI --catalog-base URL` fetches the catalog, converts a non-Celsius storage requirement with its approved Lua transformer and prints the result. Add `--container ID` to assess it against a container in the selected run. [Profile catalog](catalog.md#resolve-a-declaration) |
| Admit a foreign crate | Start the ports with `dock start --catalog IRI --catalog-base URL`, then `dock act --port rotterdam --as sender-northfield arrive-foreign CRATE CONTAINER CONSIGNEE FILE`. The origin port normalizes the DataBook through the catalog, assesses it against the container and registers the crate with one signed receipt. Nothing is registered on refusal. [Arrive from a DataBook](catalog.md#arrive-from-a-databook) |
| Explain a decision | `explain TARGET` gives current state and the complete receipt history. Add `--decision ID` for one decision, or use an operation name for its latest occurrence. |
| Repeat a request | Supply `--id NAME` on the first request and reuse the same ID and inputs on retry. A completed request returns its recorded result. Changed signed inputs under the same ID produce a conflict. |
| Recreate a lesson | `compile` builds templates. `recreate` instantiates fresh keys and packages. `start` prints current URLs. `stop` keeps evidence. `wipe` deletes a stopped run. |

## Files, signatures and recovery

| Location | Contents |
|---|---|
| `build/` | Publishing key, current build selector and versioned templates. The build version includes the private authoring fixtures. |
| `runs/NAME/locations/PORT/` | Watcher inbox, replies, rejected requests, server log and address. Under `dock/` the active packages move through zones such as `receiving/`, `secure-bay/` and `released/`. |
| `runs/NAME/locations/at-sea/dock/aboard/` | The ship, its containers and their crates while sailing. File histories grow as actions occur. |
| `runs/NAME/workstations/` under the run | Shipper originals, the authoring source of each restricted crate’s signed commitment. |
| `runs/NAME/credentials/` under the run | Actor signing keys and dashboard tokens. A signing key is 64 bytes: an ML-DSA-65 seed followed by an Ed25519 seed. That one composite credential signs both GTS commits and actor requests. `recipients/` holds one 32-byte recipient seed per actor for opening sealed inventories. It is distinct from the signing key. A foreign crate that arrives gets its own key and token, and `publisher.key` lets the origin port publish its release. |
| `runs/NAME/trust.json` | Public verification keys as hex composite ML-DSA-65 and Ed25519 keys. A copy lets any reader verify a package without the run. |
| `runs/NAME/index.json` | Paths, expected file digests and heads, completed commands, route and simulated minute. A transient `pending.json` records an in-progress update. |

The publisher signs a release containing RDF links, a manifest, SHACL shapes and WASM. A guest call uses an import-free module with a 100,000-unit fuel budget and four integer inputs. The host validates the RDF invocation and assessment against the embedded shapes. Decision codes are 0 for satisfied, 1 for failed and 2 for unresolved. The host interprets the result for the operation. A guest can assess a condition. The port holds the keys and appends the signed state changes. [Guest host](../src/guest.rs) · [Shapes](../templates/operations.ttl) · [Package encoding](../src/package.rs)

A run lock serializes changes across the two ports. Before appending receipts or renaming files, the host writes a journal containing the expected old state, tails and destinations. Reopening the run finishes a matching partial append or recognizes a completed move. Unexpected contents produce an error. The operator can check a file against the selected run’s public keys with `dock verify FILE --run NAME`. To act on the current record, the host also checks the index’s registered head and file digest. [Store and recovery](../src/store.rs)

## Inspect a package offline

`dock inspect FILE` reads a canonical crate, container, ship or other Dock holon with PurRDF. It works from any directory with both watchers stopped. You can copy a package out of a running voyage and inspect that snapshot. Its only inputs are the package bytes and any public verification keys you supply. During an art scenario, `dock act --port rotterdam --as sender-lot-04 inspect lot-04 damaged` records a participant’s assessment of damage. The top-level `dock inspect` command reads the resulting receipt without executing the guest or changing the crate.

After the mixed voyage, try the following from the checkout root. The second command uses `jq` to pick the export decision out of the portable history.

```sh
crate=runs/lesson/locations/felixstowe/dock/released/lot-02.gts
keys=runs/lesson/trust.json
dock inspect "$crate" --trust "$keys" --frames
dock inspect "$crate" --trust "$keys" --json |
  jq '.segments[].receipt | select(.request.command.op == "clear-export") |
      {actor: .request.command.actor, writer, outcome, changes}'
```

Read the report in three steps.

1. **Find the contract.** Segment 0 is the publisher’s release. Its blob frames carry the manifest, WebAssembly module and SHACL shapes. The JSON report lists the asset and its operations under `release`.
2. **Find the decision.** Each subsequent segment carries one receipt and closes with a commit. In the export receipt, `customs-rotterdam` signs the command and `rotterdam` records the result. The receipt sets `stage` to `export-cleared`. With `--frames`, each row gives the frame’s position within its segment, byte offset from the start of the file and encoded length. Segment openers precede position 1.
3. **Follow the state forward.** Apply each receipt’s `changes` in file order to reproduce the displayed `state`. Each receipt names the previous segment head and the original release. Later receipts record import release and delivery. The final head identifies the history through delivery.

Both output formats report signature status. Without keys, `unverified` means the reader has checked the frame structure, commits, content hashes and receipt chain, while the named authors are claims. Supply a trusted copy of the public `trust.json` for this voyage to validate the publisher’s release, the recording port’s signature on each decision and the actor’s signature on its request. Failed verification exits with an error. A valid older copy still verifies against the same keys. Compare its head with a trusted current head to check freshness.

Use a canonical package from a dock zone or a compiled release. A transient receiving offer contains a separate dispatch envelope. A restricted crate carries one recipient-sealed segment directly after its release. `inspect` lists that segment as `sealed-inventory` with its frame positions and never prints its contents. A recipient opens a copy anywhere with `dock inventory-open FILE --trust trust.json --recipient-key NAME.seed`. The command verifies signatures, opens the inventory, recomputes the commitment from the opened original and prints it, and checks the original against the crate, shipper and release, and against the voyage in the signed declaration when a declaration exists. A credential outside the crate’s audience, or a package with altered ciphertext, fails with an error. A package without a sealed segment reports that. An authenticated empty inventory prints an empty `items` list. [Package reader](../src/package.rs) · [Inventory model](inventories.md)

## Read the website or diagnose a stopped action

Each port serves a public page at `/`, a current JSON projection at `/state` and server-sent updates at `/events`. Submitting a run token at `/session` selects a viewer through a port-specific cookie. Both data endpoints use the same server-side projection. The local dock and its customs agent can inspect decisions for cargo there. A named shipper, consignee or assigned crew sees additional detail for its assigned assets. Rotterdam also shows the sailing while it is at sea. [Watcher and projections](../src/port.rs) · [Browser client](../web/index.html)

- **“Run already exists.”** Choose a new name, or stop and wipe the old run if its history is disposable.
- **A receiving wait times out.** Check the selected run and port, the last dispatch result and `locations/rotterdam/server.log` inside the run. Restart the watchers with `dock start --run NAME` if they have stopped.
- **An action returns a hold.** Read the crate’s `explain --decision` for that action. A signed hold is a recorded decision. A request refused for lack of authority leaves the crate at its prior state.
- **The UI shows a stage but no customs evidence.** Check the port, run and viewing token. The public view intentionally shows fewer fields. Use the local operator’s `explain` command to inspect signed records directly.
