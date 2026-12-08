# What must the receiving port understand?

Felixstowe receives a crate that Rotterdam cleared. Suppose the original service is offline. Can a second host identify the release, discover its operations, verify who signed the declaration, and explain the earlier decision using evidence that existed at the time?

The Dock supplies one executable example for discussing those questions. It uses GTS v2, RDF, SHACL and WebAssembly. It also makes application-specific choices about actors, ports, units, trust and receipt interpretation. The cases below can inform a proposed profile. They establish behavior for this host and teaching fixture. The published article proposes a boundary that carries requirements, executable operations and evidence together. Independent implementation and standards adoption are separate milestones. [Lemmas, Lambdas and Lattices for Executable Holons](https://patrickaudley.com/posts/executable-holons.html)

## Trace one package

```mermaid
sequenceDiagram
    participant S as Shipper
    participant R as Rotterdam host
    participant C as Crate package
    participant F as Felixstowe host
    S->>R: Signed declaration and dispatch offer
    R->>C: Append declaration and receiving receipts
    R->>C: Record export decision for this release
    R->>F: Transfer ship, containers and crate histories
    F->>C: Verify publisher, actor signatures and departure reference
    F->>C: Append import decision under local policy
```

The transfer in the diagram moves files through a shared voyage directory on one machine. The destination checks the ship’s departure reference against a signed transition in each carried history. It can then inspect an export receipt even if later receipts record different conditions. Both ports use the same host software and run trust store. [Shipping implementation](../src/simulation.rs) · [Signed package reader](../src/package.rs)

| A second host needs to identify | What the Dock actually carries or supplies |
|---|---|
| Subject and selected release | The publisher signs the first segment. Its manifest identifies the subject, role, facts and labels. The authenticated first head identifies the release. The run supplies the trusted publisher key. |
| Operation and interface | RDF links the subject to a named operation, its module digest, input shape and output shape. The package carries the WASM, Turtle shapes and an operation list. The host uses the manifest and its own calling convention to invoke an export. |
| Units and argument meanings | The guest interface uses four signed 64-bit integers and returns a 32-bit decision code. The shared shapes constrain the RDF structure. The role-specific guest and host code supply the argument order and meanings, such as °C or kilograms. |
| Authority to act | The embedded command bears the actor’s composite ML-DSA-65 and Ed25519 signature. The run supplies trusted actor keys. The host checks actor, port, role or assignment and stage for the requested action. Listing an operation makes it discoverable. Exercising it requires that separate authority. |
| What changed and why | A port signs each appended segment. Its receipt carries the command, subject, release, preceding head, simulated minute, policy name, outcome, evidence and field changes. An action involving several holons can leave a receipt in each one. |
| A declaration written in another format | A foreign DataBook arrives in the actor's signed request and the receipt records its whole-file digest, the selected transformer profile version and the digest of the Lua block that ran. The same receipt holds the declared range and the normalized range, so a reader can separate what the shipper stated from what the Dock calculated. [Arrival receipt](catalog.md#read-the-arrival-receipt) |
| Scope of a conclusion | The crate’s decision may cite another holon’s head. Full inspection of that other participant’s guest inputs can require its package too. The policy name is a Dock identifier. Reproducing host authorization requires the applicable host rules and trust context. |

For example, the RDF graph links a lettuce operation to a module identified by its digest. The signed manifest binds the module bytes. The host still has to know that the first two arguments of `assess-load` are required lower and upper bounds and the last two are offered bounds. An independently written host would need a shared description of those units, argument roles and decision semantics. [Package writer](../src/package.rs) · [Guest host](../src/guest.rs) · [SHACL shapes](../templates/operations.ttl) · [GTS application guide](https://github.com/Blackcat-Informatics/gmeow-gts/blob/ce3b04ba/docs/v2/GUIDE-applications.md)

## Read a historical decision

After the quickstart, these commands work with the servers stopped. Use the same run name. The second command selects the later consignee decision for comparison.

```sh
dock explain lot-02 --decision clear-export --run lesson
dock explain lot-02 --decision deliver --run lesson
dock verify runs/lesson/locations/felixstowe/dock/released/lot-02.gts --run lesson
```

On the first record, read `request.command.actor`, `writer`, `policy`, `release` and `previous`. The actor is `customs-rotterdam`. The port that signed the segment is `rotterdam`. The selected state ends at `export-cleared`. The second record shows the consignee’s delivery decision. Both belong to the same release. The first record cannot cite evidence first observed after departure. The file verification checks the copy against the selected run’s trust keys. Establishing that the copy is the latest version requires a trusted current head as well.

### A receipt you can read on paper

These fields come from the museum crate’s export receipt in `mixed-clearance`. The borrower never accepted the loan. The complete receipt also carries the signed request, the release and preceding head, and the inventory and declaration references. Those references vary by run.

```json
{
  "subject": "lot-04",
  "writer": "rotterdam",
  "policy": "rotterdam-export-v1",
  "outcome": "customs-hold",
  "evidence": {
    "inventory-check": "bound",
    "inventory-recipient": "customs-rotterdam",
    "loan-ready": "false"
  },
  "changes": {
    "customs": "held",
    "hold-reason": "customs holds the crate because the loan paperwork does not cover the declared inventory"
  }
}
```

Read it as two claims. Customs opened the inventory with its own credential and found that it matches the declaration. The loan paperwork lacks the borrower’s acceptance, so the customs decision changed the crate’s customs status to held. A third question, whether anyone has confirmed damage to the art, needs different evidence. To recover the actor’s signature and the rest of the chain, inspect the full receipt with `dock explain lot-04 --decision clear-export --run lesson`. Copying these JSON fields into meeting notes preserves the explanation. Verifying the signature requires the signed package and the trust inputs.

## Cases to put on a standards agenda

| Question for another implementation | Reproduce it here | Evidence to compare |
|---|---|---|
| Can a reader explain an old decision after the state changes? | Follow the export and delivery receipts above. | Same release, different heads, contemporaneous stage and actor at each decision. |
| What does a valid signature establish when two reports disagree? | Run the signed weight discrepancy. | Both signed values remain available, the destination identifies its weighing and records a hold. [Workshop](workshop.md#whose-weight-does-the-signature-establish) |
| Can an implementation distinguish missing evidence from a failed condition? | Run the sensor-gap exercise and the powered-down reefer with its sensor working. | The gap leaves the condition unresolved. The measured 60-minute exposure breaches the 45-minute limit. [Scenario exercise](../scenarios/README.md#write-a-scenario) |
| Does changing a contract change only the releases that depend on it? | Raise the lettuce allowance and repeat the same incident. | Compare the two lettuce releases and the unchanged parts release, then compare the two exposure decisions. [Contract experiment](workshop.md#what-changes-when-one-requirement-changes) |
| Can four named readers open the same protected material while others verify the public history? | Run `dock inventory-open` on one copied restricted crate as its shipper, consignee and each customs agent, then run `dock inspect --trust` on it. | All four openings return the same inventory and commitment. A reader with only public keys verifies the history and sees no catalogue content. An unrelated key, the other crate’s consignee and altered ciphertext fail. [Inventory evidence](inventories.md) |

When discussing a shared requirement, record the exact input package, trusted keys available to the reader, selected release and head, operation, expected decision and permitted disclosure. Ask which of those a second implementation could derive from the package alone. That question exposes the assumptions a shared profile would need to make explicit. [W3C SHACL Recommendation](https://www.w3.org/TR/shacl/) · [GTS release-scoped discovery and receipts](https://github.com/Blackcat-Informatics/gmeow-gts/pull/852)
