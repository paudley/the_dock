# Who can see inside the crate?

The dock needs enough information to select a crane. The lending museum needs to identify each work. The borrowing museum needs to know which version of the inventory its signature covers. These are different reasons to read different parts of one shipment record.

## Follow the jewellery declaration

The teaching fixture contains item references, descriptions, quantities, a currency and unit values in minor currency units. Compilation freezes that input. Recreation provisions an original at the shipper’s workstation with a fresh random salt, the voyage identity, crate, shipper and release. The shipper’s CLI hashes the serialized original with BLAKE3 and signs a declaration containing that commitment. Recreation also seals the same original into the crate’s file as one GTS v2 P8 segment, signed by the publisher and written directly after the release. The segment holds a single private RDF statement in the named graph `urn:dock:inventory:CRATE`, whose object is the original’s JSON text, so that an opener recomputes the commitment byte for byte. [Inventory fixture](../templates/inventories/lot-03.json) · [Commitment and opener](../src/inventory.rs) · [Sealing and layout](../src/package.rs)

Each restricted crate has its own audience: its shipper, its named consignee, `customs-rotterdam` and `customs-felixstowe`. Recreation generates one recipient seed per actor under `credentials/recipients/`. A seed is distinct from the actor’s composite ML-DSA-65 and Ed25519 signing credential. The signing credential authorizes decisions. The seed only unwraps a segment key. A fresh random segment key encrypts each crate’s inventory and is never stored.

| Evidence or authority | Who has it in this example | What can be established |
|---|---|---|
| Public handling history | A reader with the run’s public verification keys and the package | The declared commitment, signed history and handling outcome can be verified. The sealed segment appears as frames of type `Keys` and `Sealed` with no readable content. A browser’s public view selects fewer fields. |
| Sealed inventory | That crate’s shipper, consignee and the two customs agents, each with its own recipient seed | The item list, quantities and valuation, opened from the same copied file without the shipper’s workstation. The commitment recomputed from the opened original matches the signed declaration, and the original names the crate, shipper, release and voyage. |
| Shipper’s original | The assigned shipper at its workstation | The authoring source that produces the signed commitment. A declaration over a changed original no longer matches the sealed inventory, and recipients refuse the opening. |
| Deliberate disclosure | One named observer outside the sealed audience, shown that revision by the shipper | A signed disclosure permits reading the workstation original with `dock source-inventory`. It does not add the observer to the sealed audience and opens nothing in the package. A changed commitment requires fresh disclosure. |
| Custody | The holder named after acceptance of a specific signed offer | The holder can exercise the handling authority allowed at that stage. Possession alone supplies no inventory opening. |
| Customs clearance | The customs agent for the relevant port | Each agent opens the carried inventory with its own recipient credential, binds it to the signed declaration and applies its port’s rules. Rotterdam applies export policy. Felixstowe repeats the opening on the arrived package and adds its importer and weighing rules. The receipt records the crate, declaration, inventory revision, deciding actor and policy, and a result that names no item, count or price. |

An unavailable private inventory and an authenticated empty inventory are different results. A credential outside the audience, such as an unrelated actor or the other crate’s consignee, gets an error that the inventory is unavailable. A recipient whose inventory lists no items gets a successful opening with an empty `items` list. A package without a sealed segment reports that it carries none.

## Open one copied crate

Prepare a fresh run after compiling. The `inventory-audience` script has the merchant and an observer ask for the travelling inventory. Neither request opens it, because requesting is a recorded decision and opening needs a recipient seed. The `insider-disclosure` script adds a signed disclosure of the workstation original to the observer.

```sh
dock recreate north-sea --run audience
dock start --run audience
dock scenario inventory-audience --run audience
dock stop --run audience
mkdir away && cd away
cp ../runs/audience/locations/rotterdam/dock/secure-bay/lot-03.gts crate.gts
cp ../runs/audience/trust.json .
cp ../runs/audience/credentials/recipients/merchant.seed .
dock inventory-open crate.gts --trust trust.json --recipient-key merchant.seed
dock inspect crate.gts --trust trust.json --frames
```

Both commands need only the three copied files and run from any directory. Substitute the shipper’s seed, `customs-rotterdam.seed` or `customs-felixstowe.seed` to open the same bytes as another recipient. The other crate’s consignee, `borrowing-museum.seed`, receives the unavailable error. The observer’s request receipt says `inventory-access-denied`. The merchant is an intended package recipient and sees `sealed-inventory-unavailable` from the port, which holds no credential for the merchant. Customs opens the inventory with its own recipient credential when it decides, so the crate’s export receipt records `bound` and the crate clears. [Audience script](../scenarios/inventory-audience.dock) · [Audience checks](../tests/voyage.py)

The disclosure script covers an observer outside the sealed audience. Both scripts tender the jewellery crate, so run this one in a fresh run.

```sh
dock recreate north-sea --run disclosure
dock start --run disclosure
dock scenario insider-disclosure --run disclosure
dock source-inventory lot-03 --as observer --run disclosure
dock stop --run disclosure
```

The last command prints the shipper’s workstation original. It works with both servers stopped, because it is a local operation. It refuses the other crate and any actor the shipper has not shown that revision. [Disclosure script](../scenarios/insider-disclosure.dock)

## What the security demonstration covers

The run owner holds every simulated signing credential, browser token and workstation file on one machine. The operator can play each actor. The websites authorize a view before serializing it. Some facts, such as an item’s presence in a secure bay, remain observable. These exercises demonstrate scoped application decisions and signed evidence. Production tenant isolation and resistance to inference require separate evaluation.

Both customs agents hold recipient credentials for both restricted crates. The run owner keeps them with every other simulated credential, and each port reads only its own customs agent’s seed when it decides. That separation is a convention of the simulation. [Customs decision](../src/simulation.rs) · [Opening and binding](../src/inventory.rs)

## What customs decides

A restricted crate clears only when four checks pass. Each is repeated independently at Felixstowe on the package that arrived, with that port’s credential.

1. The package verifies and its sealed segment opens with the station’s own recipient credential.
2. The commitment recomputed from the opened original equals the signed declaration’s commitment, and the original names this crate, its shipper, its release and the declared voyage.
3. For the museum crate, the lender’s authorization and the borrower’s acceptance cover that same commitment. Acceptance names the authorization’s command ID. A fresh declaration with a different commitment starts the paperwork over.
4. The station’s policy accepts the evidence. Export applies the declared-mass rule. Import applies the importer match and the weighing rule.

Every other outcome is a signed hold that prevents clearance and the handling that depends on it. A held crate may still go to secure storage or return to its shipper. It cannot be packed, stowed, sailed, released or delivered, and a later `clear-export` or `release-import` decides again from the current evidence.

| Evidence value | Cause | Hold reason names |
|---|---|---|
| `absent` | The package carries no sealed inventory. | The missing inventory. |
| `no-credential` | The station holds no recipient credential. | The missing credential. |
| `unavailable` | The sealed frames are authentic but the station’s credential does not open them. | The credential that does not open the inventory. |
| `mismatch` | The opened inventory differs from the signed declaration. | The difference from the declaration. |
| `bound` | The inventory opened and matches. | Nothing, unless the loan paperwork or the policy refuses. |

Damaged package bytes are not a hold. The package fails verification, the command is refused and the crate keeps its earlier state. A malformed original is refused the same way.

A receipt carries `inventory-commitment`, `inventory-release`, `inventory-recipient`, `inventory-check` and `loan-ready`, plus `loan-authorization` and `loan-acceptance` for the museum crate. Its subject is the crate, its request is the signed customs command, and its policy is the port’s customs policy. The public view and the receipts name no item, quantity or price. `shared-sailing`, `jewellery`, `museum` and `museum-damage` run the complete voyage. `hold-loan` and `mixed-clearance` show a hold. The voyage exercise also damages and withholds credentials in a run of its own. [Scenarios](../scenarios/README.md) · [Voyage checks](../tests/voyage.py)

Opening reads a whole inventory. Authenticated range queries over private snapshots address a separate question about reading a subset. [P8 specification](https://github.com/Blackcat-Informatics/gmeow-gts/blob/ce3b04ba/docs/v2/P8.md) · [Recipient vectors](https://github.com/Blackcat-Informatics/gmeow-gts/tree/ce3b04ba/vectors/v2/P8)
