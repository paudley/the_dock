# Who can see inside the crate?

The dock needs enough information to select a crane. The lending museum needs to identify each work. The borrowing museum needs to know which version of the inventory its signature covers. These are different reasons to read different parts of one shipment record.

## Follow the jewellery declaration

The teaching fixture contains item references, descriptions, quantities, a currency and unit values in minor currency units. Compilation freezes that input. Recreation provisions an original at the shipper’s workstation with a fresh random salt, the voyage identity, crate, shipper and release. The shipper’s CLI hashes the serialized original with BLAKE3 and signs a declaration containing that commitment. Item details stay off the travelling crate at the current pin. [Inventory fixture](../templates/inventories/lot-03.json) · [Commitment and original reader](../src/inventory.rs)

| Evidence or authority | Who has it in this example | What can be established |
|---|---|---|
| Public handling history | A reader with the run’s public verification keys and the package | The declared commitment, signed history and handling outcome can be verified. A browser’s public view selects fewer fields. |
| Shipper’s original | The assigned shipper at its workstation | The item list, quantities and valuation that reproduce the signed commitment. |
| Deliberate disclosure | One named observer shown that revision by the shipper | A signed disclosure permits reading that workstation original. A changed commitment requires fresh disclosure. |
| Custody | The holder named after acceptance of a specific signed offer | The holder can exercise the handling authority allowed at that stage. Possession alone supplies no inventory opening. |
| Intended P8 audience | That crate’s shipper, its consignee and the two customs agents | These four parties are the intended independent readers of the eventual sealed package. A missing private read remains unresolved. |
| Customs clearance | The customs agent for the relevant port | Export or import clearance depends on the applicable policy and available evidence, including private inspection for these crates. |

## Try both audiences

Prepare a fresh run after compiling. The script gives an observer a deliberate workstation disclosure and asks both the merchant and the observer to request the travelling inventory.

```sh
dock recreate north-sea --run disclosure
dock start --run disclosure
dock scenario insider-disclosure --run disclosure
dock source-inventory lot-03 --as observer --run disclosure
dock explain observer --decision request-inventory --run disclosure
dock explain merchant --decision request-inventory --run disclosure
dock explain lot-03 --decision clear-export --run disclosure
dock stop --run disclosure
```

The first command after the scenario displays the jeweller’s workstation original. The observer’s own request receipt says `inventory-access-denied`. The merchant is an intended package recipient and sees `sealed-inventory-unavailable`. The crate’s receipt records a customs hold. Run `dock source-inventory lot-04 --as observer --run disclosure` to see the refusal for the other crate. The refusal also works with both servers stopped. The source viewer is a local CLI operation. [Disclosure script](../scenarios/insider-disclosure.dock) · [Audience checks](../tests/voyage.py)

## What the security demonstration covers

The run owner holds every simulated signing credential, browser token and workstation file on one machine. The operator can play each actor. The websites authorize a view before serializing it. Some facts, such as an item’s presence in a secure bay, remain observable. These exercises demonstrate scoped application decisions and signed evidence. Production tenant isolation and resistance to inference require separate evaluation.

Both customs agents require an authenticated opening of the restricted inventory. At the Dock’s pinned PurRDF revision that operation is unavailable. Customs records the declaration ID, inventory commitment, reason for the hold and museum loan readiness. Either shipper can sign an accurate public declaration while the inventory opening is still missing. [Pinned dependency](../Cargo.toml) · [Customs decision](../src/simulation.rs)

| Delivery step | Acceptance evidence |
|---|---|
| Package the inventory for its four recipients | Each recipient independently opens the same copied file. A reader with only the public verification keys verifies handling history. An unrelated key and modified ciphertext fail the private read. [Dock #1](https://github.com/paudley/the_dock/issues/1) · [PurRDF #1700](https://github.com/Blackcat-Informatics/purrdf/issues/1700) |
| Use the package at both customs stations | Each station opens the arrived inventory with its own credential, checks the signed commitment and records its own decision. The protected cargos can then be exercised on one sailing with the ordinary crates. [Dock #2](https://github.com/paudley/the_dock/issues/2) |

The two Dock issues need whole-inventory opening. Authenticated range queries over private snapshots address a separate question about reading a subset. [P8 specification](https://github.com/Blackcat-Informatics/gmeow-gts/blob/ce3b04ba/docs/v2/P8.md) · [Recipient vectors](https://github.com/Blackcat-Informatics/gmeow-gts/tree/ce3b04ba/vectors/v2/P8) · [PurRDF migration](https://github.com/Blackcat-Informatics/purrdf/issues/1494) · [PurRDF snapshots](https://github.com/Blackcat-Informatics/purrdf/issues/1570) · [GTS recipient-scoped queries](https://github.com/Blackcat-Informatics/gmeow-gts/issues/843)
