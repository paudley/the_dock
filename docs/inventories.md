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
| Customs clearance | The customs agent for the relevant port | Export or import clearance depends on the applicable policy and available evidence. Customs does not yet record an opened inventory in its decision, so these crates still receive a hold. |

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

Both commands need only the three copied files and run from any directory. Substitute the shipper’s seed, `customs-rotterdam.seed` or `customs-felixstowe.seed` to open the same bytes as another recipient. The other crate’s consignee, `borrowing-museum.seed`, receives the unavailable error. The observer’s request receipt says `inventory-access-denied`. The merchant is an intended package recipient and sees `sealed-inventory-unavailable` from the port, which holds no recipient credential. The crate’s receipt records a customs hold. [Audience script](../scenarios/inventory-audience.dock) · [Audience checks](../tests/voyage.py)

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

Both customs agents hold recipient credentials for both restricted crates, and the customs decision does not yet use an opened inventory. Customs records the declaration ID, inventory commitment, reason for the hold and museum loan readiness. Either shipper can sign an accurate public declaration while customs has not opened the inventory. The hold reason names the missing opening. [Pinned dependency](../Cargo.toml) · [Customs decision](../src/simulation.rs)

Opening reads a whole inventory. Authenticated range queries over private snapshots address a separate question about reading a subset. [P8 specification](https://github.com/Blackcat-Informatics/gmeow-gts/blob/ce3b04ba/docs/v2/P8.md) · [Recipient vectors](https://github.com/Blackcat-Informatics/gmeow-gts/tree/ce3b04ba/vectors/v2/P8)
