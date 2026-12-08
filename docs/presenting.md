# Present the voyage

“The lender authorized the loan. The dock took custody of the art. May the ship take it aboard?” Ask for a prediction before showing the manifest. The audience can answer the question from three records in about ten minutes.

For a reading link on the opening slide, cite Patrick Audley and Kurt Cagle. [Lemmas, Lambdas and Lattices for Executable Holons](https://patrickaudley.com/posts/executable-holons.html)

## Set the room

Build the release CLI before the session. From the checkout root, put it on your path and prepare a fresh run. The two servers share the run directory and listen on loopback. You can present without internet access once Cargo’s dependencies and the executable are available. [Build instructions](../README.md#run-the-four-crate-voyage)

```sh
export PATH="$PWD/target/release:$PATH"
dock compile
dock recreate north-sea --run talk
dock start --run talk
```

Open the two printed addresses side by side. Leave Felixstowe public. In Rotterdam, sign in with the value printed by `dock token customs-rotterdam --run talk`. Keep this terminal on the same run throughout. The excerpts below use `jq` to fit the receipt on a projector. Omit the pipe and everything after it to read the complete JSON.

## Follow three signatures

**Minute 0–2 · The shipper makes a claim.** Run the mixed scenario. At a short talk, let it finish. In a longer session, add `--step` and pause before `take-custody` to show the difference between offering and accepting. Each command identifies the actor who signed it.

```sh
dock scenario mixed-clearance --run talk
dock explain lot-04 --decision declare --run talk | jq '.receipts[0].request.command | {actor, declaration}'
```

Point to `inventory_commitment`, the consignee and the voyage identifier. The museum attests to one version of its inventory. A person reading the declaration can identify that version without learning the catalogue entries.

**Minute 2–5 · The lender authorizes, the borrower does not.** Ask who can speak for each museum and what exactly each person signed.

```sh
dock explain lot-04 --decision authorize-loan --run talk | jq '.receipts[0] | {actor: .request.command.actor, offer: .request.command.id, revision: .request.command.inventory_reference}'
dock explain lot-04 --decision accept-loan --run talk
```

The lender, `sender-lot-04`, signed offer `loan-to-borrower` for the declared inventory revision. The second command exits with status 1 and prints `Error: decision absent from this package`. That is the expected result, because `borrowing-museum` never signed an acceptance and no receipt exists for it. Ask the room to name the actor that controls export. Now show the historical state at clearance.

**Minute 5–8 · Customs makes an independent decision.**

```sh
dock explain lot-04 --decision clear-export --run talk | jq '.receipts[0] | {writer, actor: .request.command.actor, outcome, evidence, changes}'
dock explain north-star --decision sail --run talk | jq '.receipts[0].evidence | keys'
```

The port writer is `rotterdam`. The decision came from `customs-rotterdam`. The receipt records `inventory-check` as `bound`, so customs opened the inventory and it matched the declaration. It records `loan-ready` as false and a hold for the incomplete loan paperwork. The manifest names the secure container, reefer and dry container. Have someone point to the three delivered crates on the Felixstowe site, then locate the held art in Rotterdam.

**Minute 8–10 · Debrief.** Ask “Which signed fact would you carry forward, and which decision must the next port still make?” The next port can verify the shipper’s declaration and prior decisions on the crates that arrive. Its customs agent opens the inventory again with its own credential and applies its own importer and weighing rules. To show the art complete the crossing, run `museum` in a fresh run and compare the two ports’ receipts for `lot-04`: each names the same declaration, inventory revision, loan authorization and acceptance, and a different actor and policy. [Standards questions](standards.md)

## Rehearse or recover

- **For a shorter slot**, complete the voyage before the audience arrives. Start with the manifest, take predictions, then show the two customs receipts for one crate in reverse order.
- **If a website disconnects**, run `dock start --run talk` again and open the addresses it prints. The CLI can still explain the recorded decisions with the servers stopped.
- **To keep the rehearsal**, stop it with `dock stop --run talk`. Choose a fresh name for the next performance and use that name consistently. Replaying a whole scenario in a completed run exits with status 1 and prints `Error: scenario tender line 1`, because the crate stages it would record already exist. Start a fresh run instead.
- **For a different audience**, use the signed weight discrepancy to discuss evidence quality or the museum side impact to distinguish a report, an inspection request and a finding. [Other scenarios](../scenarios/README.md)
