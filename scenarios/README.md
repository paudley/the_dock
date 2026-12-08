# Choose or write a scenario

A scenario is a script of CLI actions. Each action reaches the same signer, port watcher and package reader as a command entered in a terminal. Choose a fresh run, start its two ports, and invoke `dock scenario NAME --run RUN`. Add `--step` to pause before each action. The CLI prints the expanded command so a participant can play the same role from a second terminal. [First run](../README.md#run-the-four-crate-voyage)

## Runnable scenarios

| Scenario | Question to ask | Evidence at the end |
|---|---|---|
| [mixed-clearance](mixed-clearance.dock) | Which two of four crates can sail? | Jewellery in secure storage and art in receiving both have signed holds. The manifest contains lettuce and repair parts. |
| [lettuce](lettuce.dock), [parts](parts.dock), [ordinary-sailing](ordinary-sailing.dock) | What travels with one crate, or with two on one ship? | The origin declaration, export decision, manifest reference, destination release and consignee’s signed acceptance. |
| [reefer-failure](reefer-failure.dock) | Does a power loss affect both crates? | Sixty measured minutes exceed the lettuce’s allowance. The parts retain their own deadline and arrive on time. |
| [missed-repair](missed-repair.dock) | Can intact cargo still fail its purpose? | The crossing consumes 180 minutes. A 75-minute occupied lift at the destination pushes the parts past minute 240. |
| [discrepancy](discrepancy.dock) | Can a valid signature accompany an inaccurate declaration? | The 2,100 kg claim and 2,400 kg destination weighing produce a hold on the unloaded parts. |
| [secure-handling](secure-handling.dock) | When does an impact become confirmed damage? | The crane reports an impact during the lift. The art crate requests inspection. A separate inspection by the shipper records damage. |
| [foreign-arrival](foreign-arrival.dock) | Can a crate the run has never seen arrive from a DataBook? | A bacon crate declared as 32–41 °F is registered with a receipt that cites the declaration digest, the transformer profile version, its block digest and the 0–5 °C result. It then packs into `box-r`. Start the ports with `--catalog` and `--catalog-base` and serve the catalog first. [Arrive from a DataBook](../docs/catalog.md#arrive-from-a-databook) |
| [outsider](outsider.dock) | Where is a refused inventory request recorded? | The outsider’s holon records `inventory-access-denied`. |
| [insider-disclosure](insider-disclosure.dock) | What can an authorized shipper reveal? | A signed disclosure lets one observer outside the sealed audience read one workstation original. The package request and the customs hold remain separately inspectable. |
| [inventory-audience](inventory-audience.dock) | Who may ask for a sealed inventory, and does asking open it? | An intended recipient’s request records `sealed-inventory-unavailable` and an observer’s records `inventory-access-denied`. Neither opens the inventory, and the customs hold remains separately inspectable. |

The full [jewellery](jewellery.dock), [museum](museum.dock), [museum damage in transit](museum-damage.dock) and [shared sailing](shared-sailing.dock) scripts express the intended protected voyages. At the current dependency pin, they stop at the export-stage assertion. A successful hold demonstration is available in `mixed-clearance`. [Sealing and protected voyage work](../docs/inventories.md#what-the-security-demonstration-covers)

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
