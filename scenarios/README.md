# Choose or write a scenario

A scenario is a script of CLI actions. Each action reaches the same signer, port watcher and package reader as a command entered in a terminal. Choose a fresh run, start its two ports, and invoke `dock scenario NAME --run RUN`. Add `--step` to pause before each action. The CLI prints the expanded command so a participant can play the same role from a second terminal. [First run](../README.md#run-the-four-crate-voyage)

## Runnable scenarios

| Scenario | Question to ask | Evidence at the end |
|---|---|---|
| [jewellery](jewellery.dock), [museum](museum.dock) | Does customs at both ports open the sealed inventory and bind its decision to the declaration? | Each crate has an export and an import receipt that name the same declaration and inventory revision, a different deciding actor and policy, and separate custody offers and acceptances at each port. The museum receipts also name the lender’s authorization and the borrower’s acceptance. |
| [museum-damage](museum-damage.dock) | Does a damaged but accepted loan still cross? | The side impact, the borrower’s inspection finding and both customs releases are separate records. |
| [shared-sailing](shared-sailing.dock) | Can all four crates share one ship? | The secure, upright, reefer and dry containers fill the four slots. The manifest, both customs decisions for each protected crate and all four deliveries are inspectable. |
| [mixed-clearance](mixed-clearance.dock), [hold-loan](hold-loan.dock) | Which three of four crates can sail? | Jewellery, lettuce and parts are delivered. The lender authorized the art loan and the borrower did not accept it, so customs signs a hold and the art stays in Rotterdam. |
| [lettuce](lettuce.dock), [parts](parts.dock), [ordinary-sailing](ordinary-sailing.dock) | What travels with one crate, or with two on one ship? | The origin declaration, export decision, manifest reference, destination release and consignee’s signed acceptance. |
| [reefer-failure](reefer-failure.dock) | Does a power loss affect both crates? | Sixty measured minutes exceed the lettuce’s allowance. The parts retain their own deadline and arrive on time. |
| [missed-repair](missed-repair.dock) | Can intact cargo still fail its purpose? | The crossing consumes 180 minutes. A 75-minute occupied lift at the destination pushes the parts past minute 240. |
| [discrepancy](discrepancy.dock) | Can a valid signature accompany an inaccurate declaration? | The 2,100 kg claim and 2,400 kg destination weighing produce a hold on the unloaded parts. |
| [secure-handling](secure-handling.dock) | When does an impact become confirmed damage? | The crane reports an impact during the lift. The art crate requests inspection. A separate inspection by the shipper records damage. |
| [foreign-arrival](foreign-arrival.dock) | Can a crate the run has never seen arrive from a DataBook? | A bacon crate declared as 32–41 °F is registered with a receipt that cites the declaration digest, the transformer profile version, its block digest and the 0–5 °C result. It then packs into `box-r`. Start the ports with `--catalog` and `--catalog-base` and serve the catalog first. [Arrive from a DataBook](../docs/catalog.md#arrive-from-a-databook) |
| [outsider](outsider.dock) | Where is a refused inventory request recorded? | The outsider’s holon records `inventory-access-denied`. |
| [insider-disclosure](insider-disclosure.dock) | What can an authorized shipper reveal? | A signed disclosure lets one observer outside the sealed audience read one workstation original. The package request and the customs clearance remain separately inspectable. |
| [inventory-audience](inventory-audience.dock) | Who may ask for a sealed inventory, and does asking open it? | An intended recipient’s request records `sealed-inventory-unavailable` and an observer’s records `inventory-access-denied`. Neither opens the inventory. Customs opens it with its own credential and clears the crate. |

Run each protected voyage in a fresh run. They share crates, so a second one needs another run. The voyage exercise also withholds or replaces a customs agent’s recipient credential, changes the shipper’s original, damages package bytes and completes paperwork afterwards, each in a run of its own. No scenario script can edit files, so those cases live in [the exercise](../tests/voyage.py). [What customs decides](../docs/inventories.md#what-customs-decides)

## Write a scenario

What happens if the reefer loses power **and** no temperature reading comes back? Save this block as `scenarios/sensor-gap.dock`. It uses existing packing, crossing and import actions, with two changes while the ship is at sea.

```text
include out-lettuce
act --port rotterdam --as rotterdam sail north-star
act --port rotterdam --as rotterdam sensor-off box-r
act --port rotterdam --as rotterdam power-off box-r
act --port rotterdam --as rotterdam advance rotterdam 60
expect lot-01 condition unresolved
act --port rotterdam --as rotterdam power-on box-r
act --port felixstowe --as felixstowe arrive north-star
include import lot-01 market
expect lot-01 stage delivered
```

Run it after compiling the North Sea template.

```sh
dock recreate north-sea --run gap
dock start --run gap
dock scenario sensor-gap --run gap
dock explain lot-01 --decision advance --run gap
dock stop --run gap
```

Compare the result with `reefer-failure`. Both scripts switch off the power. Only one supplies a temperature observation for the interval. In this terminal policy a crate can be delivered with an unresolved condition. Ask what additional evidence a food buyer would require before accepting it for sale.

## Script grammar

| Form | Meaning |
|---|---|
| `act --port PORT --as ACTOR [--id ID] OP TARGET [ARGS...]` | Submit a signed request. A named command ID lets a later action refer to a particular custody or loan offer. |
| `wait TARGET STAGE` | Wait for asynchronous acknowledgment. Use it after dispatch because the dock signs its own receiving receipt. |
| `expect TARGET FIELD VALUE` | Assert a field immediately. A signed hold is a successful customs decision, so follow it with `expect` when the script requires actual clearance. |
| `explain TARGET [--decision ID_OR_OP]` | Print verified state or the state at one historical decision. |
| `include SCRIPT [PARAM...]` | Run a file from this directory. An entire token such as `$1` expands to a positional argument supplied by the caller. |

Whitespace separates tokens. A `#` starts a comment. Each executable line is a CLI command or an include. Use single tokens for IDs, field names and assertion values. Recursive includes are rejected. Each command runs against the scenario’s selected run. Edits to scripts take effect the next time the script is read. Changes to asset facts, guest modules, shapes or inventory fixtures require `dock compile` and a newly recreated run.

For ordinary cargo, follow the calls from [ordinary sailing](ordinary-sailing.dock) through [origin preparation](out-parts.dock), [export](export.dock), [packing](pack.dock) and [import](import.dock). The [secure tender](secure-tender.dock) and [museum loan](museum-loan.dock) show how to carry an exact offer ID across two actors’ signatures.
