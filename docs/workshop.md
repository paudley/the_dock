# Read a decision, then change its assumptions

Work in pairs. One person plays the dock manager and predicts a decision. The other reads the receipt and challenges the explanation. By the end, each person should be able to name the subject, the actor, the rule, the evidence available at the time and the state change it justified.

Use the release executable from the quickstart and run the commands from the checkout root. The first two exercises share a run. The optional contract experiment uses a separate copy of the teaching inputs. [Build and first run](../README.md#run-the-four-crate-voyage)

## Can the lettuce travel?

The lettuce tolerates 0–5 °C. One carrier offers 3–8 °C. Another offers 1–4 °C. Write a prediction for each. If overlap seems sufficient, name a temperature permitted by the first offer that the lettuce cannot tolerate.

```sh
dock compile
dock recreate north-sea --run class
dock start --run class
dock act --run class --port rotterdam --as rotterdam --id warm-offer assess-load lot-01 box-r 3 8
dock act --run class --port rotterdam --as rotterdam --id cool-offer assess-load lot-01 box-r 1 4
dock explain lot-01 --run class --decision warm-offer
```

**Compare.** The first receipt records `temperature-guarantee-mismatch`. The second records `admissible`. The four guest arguments are the required minimum, required maximum, offered minimum and offered maximum. The first two bounds come from the crate’s release. A proposal can be assessed before there is a booking. Neither assessment applied power, measured temperature or packed the crate. Leave the `class` run running; the next exercise uses it. [Crate guest](../guests/crate.wat)

## Whose weight does the signature establish?

The repair-parts shipper declares 2,100 kg. The destination measures 2,400 kg. Predict which port will first hold the crate. Then compare the two ports’ receipts on the **same crate**. This exercise continues the `class` run from the first exercise. If that run has stopped, start it again with `dock start --run class` before the first command.

```sh
dock scenario discrepancy --run class
dock explain lot-02 --decision clear-export --run class
dock explain lot-02 --decision release-import --run class
dock expect lot-02 customs held --run class
dock stop --run class
```

**Compare.** Rotterdam accepts a properly scoped shipper declaration with a positive gross mass. Felixstowe sees the declaration and a weighing. On the second receipt, find `signed-declaration`, `declared-kg`, `observed-kg` and the policy name. The original signature still verifies. What would an inspector need before concluding that the shipper *intended* to misstate the weight? The simulation provides the mismatch and its consequence. It supplies no evidence of intent. [Discrepancy script](../scenarios/discrepancy.dock) · [Customs operations](../guests/customs.wat)

## Does the second port take the first port’s word?

Run the jewellery voyage in its own run and compare the two customs receipts for the same crate.

```sh
dock recreate north-sea --run vault
dock start --run vault
dock scenario jewellery --run vault
dock explain lot-03 --decision clear-export --run vault
dock explain lot-03 --decision release-import --run vault
dock stop --run vault
```

**Compare.** Both receipts bind the crate, the shipper’s signed declaration and the same inventory commitment and release. The actor, writer and policy differ, and each records its own `inventory-recipient`. Felixstowe did not copy Rotterdam’s answer. It opened the arrived package with its own credential and repeated the match. Now predict the result if `credentials/recipients/customs-felixstowe.seed` is replaced with other bytes before the destination decision. Try it in a fresh run and read the hold reason. The scenario then stops with `Error: scenario unload line 5` and `dock scenario jewellery` exits with status 1. That exit status is the expected result: the scenario’s final `expect` asserts a release that customs withheld. Read the hold with `dock explain lot-03 --decision release-import --run NAME`, not the exit status. What does the public site show, and what does a copy of the package reveal? [Customs checks](inventories.md#what-customs-decides)

**Copy the package.** Copy `runs/vault/locations/felixstowe/dock/released/lot-03.gts` into an empty directory, and call the copy `COPY`. Then run these commands from the checkout root:

```sh
head -c 32 /dev/urandom > OTHER.seed
dock inspect COPY --trust runs/vault/trust.json --frames
dock inventory-open COPY --trust runs/vault/trust.json --recipient-key runs/vault/credentials/recipients/merchant.seed
dock inventory-open COPY --trust runs/vault/trust.json --recipient-key OTHER.seed
```

The `vault` run is the one from the jewellery exercise above. The first command lists the sealed frames and the inventory commitment. It shows no item descriptions, quantities or values. The second prints the inventory for the merchant. The third uses `OTHER.seed`, which is 32 random bytes and not an audience credential. That command fails with `the private inventory of lot-03 is unavailable to this recipient credential`.

## What changes when one requirement changes?

Here both classes run the same power failure. The only planned input change is the lettuce exposure allowance. Use a disposable directory so both the original checkout and the two histories are available for comparison. These commands use Python 3 and the release binary already built in the checkout. Run the block in one shell.

```sh
export PATH="$PWD/target/release:$PATH"
lab_dir=$(mktemp -d)
cp -R guests templates scenarios "$lab_dir/"
cd "$lab_dir"
dock compile
dock recreate north-sea --run before
dock start --run before
dock scenario reefer-failure --run before
dock stop --run before
python3 - <<'PY'
import json
from pathlib import Path

template = Path("templates/north-sea.json")
assets = json.loads(template.read_text())
lettuce = next(asset for asset in assets if asset["id"] == "lot-01")
assert lettuce["facts"]["exposure_min"] == 45
lettuce["facts"]["exposure_min"] = 80
template.write_text(json.dumps(assets, indent=2) + "\n")
PY
dock compile
dock recreate north-sea --run after
dock start --run after
dock scenario reefer-failure --run after
dock stop --run after
dock explain lot-01 --decision advance --run before
dock explain lot-01 --decision advance --run after
```

**Compare.** Both `advance` receipts record 60 minutes of exposure. With the 45-minute allowance, the crate records `condition=spoiled`. With 80 minutes it records the exposure and leaves the condition unset. Look at the `release` field in each explanation. The lettuce release changes. Run `dock explain lot-02` with each run name to see that the parts release stays the same. Comparing release IDs isolates the compiled rule change. The run’s actor keys and command IDs also change, so its history heads will naturally differ. [Scenario](../scenarios/reefer-failure.dock) · [Automated comparison](../tests/voyage.py)

## Bring the evidence back to the group

Hand your partner one receipt with the outcome covered. Have them identify who made the claim, who recorded it, the crate revision in force and the inputs that support the decision. Then ask them to name one inference the receipt cannot support. A 60-minute reading can establish spoilage under the example contract. A missing reading leaves the condition unresolved. To produce that third case, write a short scenario using the sensor exercise. [Scenario authoring](../scenarios/README.md#write-a-scenario)
