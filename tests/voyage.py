"""Exercise the installed dock binary and its two actual port processes."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import select
import shutil
import socket
import subprocess
import tempfile
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
CATALOG = "https://the-dock.example/catalog"
FIXTURES = ROOT / "catalog/fixtures"
BLOCK = r"```lua\n<!-- databook:id: {} -->\n(?:<!-- databook:.*? -->\n)+(.*?)^```$"


def sha256(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def start_catalog():
    """Start the Python catalog host from the catalog project, as `uv run` would for a reader."""
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    host = subprocess.Popen(
        ["uv", "run", "--locked", "python", "host.py", "--port", str(port)],
        cwd=ROOT / "catalog", stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    if not select.select([host.stdout], [], [], 60)[0] or not host.stdout.readline():
        host.wait()
        raise RuntimeError(f"catalog host exited with {host.returncode}: {host.stderr.read()}")
    return host, f"http://127.0.0.1:{port}"


class Exercise:
    def __init__(self, binary, root):
        self.binary = binary
        self.root = root
        self.run = "voyage"
        for directory in ("guests", "templates", "scenarios"):
            shutil.copytree(ROOT / directory, root / directory)

    def dock(self, *args, succeeds=True, cwd=None):
        result = subprocess.run(
            [self.binary, "--run", self.run, *args], cwd=cwd or self.root,
            capture_output=True, text=True, timeout=180,
        )
        if (result.returncode == 0) != succeeds:
            raise AssertionError(f"{args}: {result.stdout}\n{result.stderr}")
        return result.stdout if succeeds else result.stderr

    def state(self, asset):
        return json.loads(self.dock("explain", asset))

    def recreate(self, *start):
        self.dock("recreate", "north-sea")
        self.dock("start", *start)

    def finish(self):
        self.dock("stop")
        self.dock("wipe")

    def port_url(self, port):
        return (self.root / "runs" / self.run / "locations" / port / "address").read_text()

    def check_views(self):
        url = self.port_url("felixstowe")
        with urlopen(url + "/state") as response:
            public = json.load(response)
        assert public["viewer"] == "public"
        assert any(m["action"] == "arrive" and m["subject"] == "north-star" for m in public["movements"])
        assert all("decisions" not in row for row in public["assets"])
        token = self.dock("token", "customs-felixstowe").strip()
        with urlopen(Request(url + "/session", data=token.encode(), method="POST")) as response:
            cookie = response.headers["Set-Cookie"].split(";")[0]
        with urlopen(Request(url + "/events", headers={"Cookie": cookie})) as response:
            assert response.headers["Content-Type"] == "text/event-stream"
            data = next(line[6:] for line in response if line.startswith(b"data: "))
            privileged = json.loads(data)
        crate = next(a for a in privileged["assets"] if a["id"] == "lot-01")
        assert any(r["action"] == "release-import" for r in crate["decisions"])
        with urlopen(url + "/") as response:
            assert b"Port observer" in response.read()

    def origin(self, actor, *args, succeeds=True):
        return self.dock("act", "--port", "rotterdam", "--as", actor, *args, succeeds=succeeds)

    def check_mixed(self):
        self.dock("scenario", "mixed-clearance")
        for crate in ("lot-03", "lot-04"):
            history = self.state(crate)
            hold = next(r for r in history["receipts"] if r["outcome"] == "customs-hold")
            request = next(r["request"] for r in history["receipts"] if r["outcome"] == "declare")
            commitment = request["command"]["declaration"]["inventory_commitment"]
            assert len(bytes.fromhex(commitment)) == 32
            assert hold["evidence"]["inventory-commitment"] == commitment
            assert hold["evidence"]["signed-declaration"] == request["command"]["id"]
            assert hold["request"]["command"]["actor"] == "customs-rotterdam"
            assert history["state"]["custodian"] == "rotterdam"
        art = self.state("lot-04")
        loan = next(r for r in art["receipts"] if r["outcome"] == "accept-loan")
        assert loan["request"]["command"]["actor"] == "borrowing-museum"
        assert loan["request"]["command"]["inventory_reference"] == art["state"]["inventory-commitment"]
        assert loan["evidence"]["authorization"] == "loan-to-borrower"
        assert self.state("north-star")["state"]["containers"] == "box-r box-d"

        assert "refused secure-staging" in self.origin("rotterdam", "reserve", "lot-04", succeeds=False)
        self.origin("rotterdam", "--id", "return-offer", "offer-custody", "lot-03", "sender-lot-03")
        assert "outstanding custody offer" in self.origin("sender-lot-03", "take-custody", "lot-03", "old-offer", succeeds=False)
        assert "no authority" in self.origin("observer", "take-custody", "lot-03", "return-offer", succeeds=False)
        self.origin("sender-lot-03", "take-custody", "lot-03", "return-offer")
        self.dock("expect", "lot-03", "stage", "returned")
        self.dock("expect", "lot-03", "customs", "held")
        self.origin("rotterdam", "reserve", "lot-04")
        self.origin("crew-rotterdam-1", "start-lift", "lot-04", "crane-rotterdam-1", "crew-rotterdam-1")
        assert "only be selected for export packing" in self.origin("crew-rotterdam-1", "finish-lift", "lot-04", "box-a", succeeds=False)
        self.dock("expect", "lot-04", "stage", "lifting")
        self.origin("crew-rotterdam-1", "finish-lift", "lot-04")
        self.dock("expect", "lot-04", "stage", "secure-stored")
        self.dock("expect", "lot-04", "customs", "held")

    def open_copy(self, package, trust, seed, succeeds=True):
        """Open a copied crate with only the package, public keys and one recipient seed."""
        with tempfile.TemporaryDirectory() as temp:
            away = Path(temp)
            (away / "copy.gts").write_bytes(package)
            (away / "trust.json").write_bytes(trust)
            (away / "recipient.seed").write_bytes(seed)
            out = self.dock("inventory-open", "copy.gts", "--trust", "trust.json",
                            "--recipient-key", "recipient.seed", cwd=away, succeeds=succeeds)
            assert {p.name for p in away.iterdir()} == {"copy.gts", "trust.json", "recipient.seed"}
            return json.loads(out) if succeeds else out

    def check_sealed_inventories(self, run, outputs):
        index = json.loads((run / "index.json").read_text())
        trust = (run / "trust.json").read_bytes()
        seeds = {p.stem: p.read_bytes() for p in (run / "credentials/recipients").glob("*.seed")}
        audience = {"lot-03": ("sender-lot-03", "merchant"), "lot-04": ("sender-lot-04", "borrowing-museum")}
        opened = {}
        for crate, (shipper, consignee) in audience.items():
            package = (run / index["assets"][crate]["path"]).read_bytes()
            readers = (shipper, consignee, "customs-rotterdam", "customs-felixstowe")
            results = [self.open_copy(package, trust, seeds[r]) for r in readers]
            assert all(r == results[0] for r in results), "all four recipients read the same inventory"
            inventory = opened[crate] = results[0]
            assert inventory["crate"] == crate and inventory["source"] == "recipient-sealed-package"
            assert len(bytes.fromhex(inventory["commitment"])) == 32 and inventory["items"]
            # The publisher-signed history is verifiable and the sealed segment is not described.
            with tempfile.TemporaryDirectory() as temp:
                away = Path(temp)
                (away / "copy.gts").write_bytes(package)
                (away / "trust.json").write_bytes(trust)
                report = json.loads(self.dock("inspect", "copy.gts", "--frames", "--json",
                                              "--trust", "trust.json", cwd=away))
            assert report["signatures"] == "verified"
            assert [s["kind"] for s in report["segments"]][:2] == ["release", "sealed-inventory"]
            sealed = report["segments"][1]
            assert {f["kind"] for f in sealed["frames"]} <= {"Keys", "Sealed", "Commit"}
            assert all("media_type" not in f for f in sealed["frames"])
            outputs.append(json.dumps(report).encode())
            self.dock("verify", str(run / index["assets"][crate]["path"]))
            # Unrelated credentials, including the other crate's consignee, open nothing.
            others = [a for a in seeds if a not in readers]
            for who in ("outsider", "observer", "sender-lot-01",
                        "borrowing-museum" if crate == "lot-03" else "merchant", *others[:2]):
                refused = self.open_copy(package, trust, seeds[who], succeeds=False)
                assert "unavailable to this recipient credential" in refused, (who, refused)
                assert not any(str(i["reference"]) in refused for i in inventory["items"])
            # Modified ciphertext fails closed for the recipient and for a public reader.
            _, sealed_frame = next((i, f) for i, f in enumerate(sealed["frames"]) if f["kind"] == "Sealed")
            damaged = bytearray(package)
            damaged[sealed_frame["offset"] + sealed_frame["length"] // 2] ^= 1
            refused = self.open_copy(bytes(damaged), trust, seeds[shipper], succeeds=False)
            assert "damaged frames" in refused and "unavailable" not in refused, refused
            with tempfile.TemporaryDirectory() as temp:
                away = Path(temp)
                (away / "copy.gts").write_bytes(bytes(damaged))
                (away / "trust.json").write_bytes(trust)
                self.dock("inspect", "copy.gts", "--trust", "trust.json", cwd=away, succeeds=False)
            # A truncated recipient credential is refused before any package is read.
            self.open_copy(package, trust, seeds[shipper][:-1], succeeds=False)
        # A crate without a sealed segment reports that, not an empty inventory.
        plain = (run / index["assets"]["lot-01"]["path"]).read_bytes()
        assert "carries no recipient-sealed inventory" in self.open_copy(plain, trust, seeds["merchant"], succeeds=False)
        return opened

    def check_audiences(self):
        self.dock("scenario", "insider-disclosure")
        self.origin("outsider", "request-inventory", "lot-03")
        self.dock("expect", "outsider", "last-inventory-request", "inventory-access-denied")
        # A signed disclosure lets one observer outside the sealed audience read the workstation original.
        owner = json.loads(self.dock("source-inventory", "lot-03", "--as", "sender-lot-03"))
        assert owner == json.loads(self.dock("source-inventory", "lot-03", "--as", "observer"))
        assert owner["total_value_minor"] == 46000000
        self.dock("source-inventory", "lot-04", "--as", "observer", succeeds=False)
        self.dock("source-inventory", "lot-03", "--as", "outsider", succeeds=False)
        self.dock("source-inventory", "lot-03", "--as", "merchant", succeeds=False)
        self.origin("observer", "offer-custody", "lot-03", "outsider", succeeds=False)
        self.origin("observer", "clear-export", "lot-03", succeeds=False)
        self.origin("merchant", "disclose-source", "lot-03", "outsider", succeeds=False)
        url = self.port_url("rotterdam")
        with urlopen(url + "/state") as response:
            public = json.load(response)
        assert all("handling" not in a and "decisions" not in a for a in public["assets"])
        token = self.dock("token", "customs-rotterdam").strip()
        with urlopen(Request(url + "/session", data=token.encode())) as response:
            cookie = response.headers["Set-Cookie"].split(";")[0]
        with urlopen(Request(url + "/events", headers={"Cookie": cookie})) as response:
            private = json.loads(next(line[6:] for line in response if line.startswith(b"data: ")))
        crate = next(a for a in private["assets"] if a["id"] == "lot-03")
        assert crate["handling"]["customs"] == "held"

        run = self.root / "runs" / self.run
        outputs = [json.dumps(data).encode() for data in (public, private, self.state("lot-03"))]
        opened = self.check_sealed_inventories(run, outputs)
        public_files = [run / "index.json", *(run / "locations").rglob("*")]
        outputs += [f.read_bytes() for f in public_files if f.is_file()]
        outputs.append(self.dock("explain", "lot-04").encode())
        assert opened["lot-03"]["total_value_minor"] == 46000000
        assert opened["lot-03"]["declared"] and not opened["lot-04"]["declared"]
        assert opened["lot-03"]["items"] == owner["items"]
        for inventory in opened.values():
            for item in inventory["items"]:
                for field in ("description", "reference", "unit_value_minor"):
                    assert all(str(item[field]).encode() not in b for b in outputs), field
        assert all(b'unit_value_minor' not in b and b'"quantity"' not in b for b in outputs)

        original = run / "workstations/sender-lot-03/originals/lot-03.json"
        changed = json.loads(original.read_text())
        changed["contents"]["items"][0]["quantity"] += 1
        original.write_text(json.dumps(changed))
        assert "differs from signed declaration" in self.dock("source-inventory", "lot-03", "--as", "observer", succeeds=False)
        # A declaration over a changed workstation original no longer matches the sealed original.
        self.origin("sender-lot-03", "declare", "lot-03", "merchant")
        self.dock("source-inventory", "lot-03", "--as", "observer", succeeds=False)
        package = (run / json.loads((run / "index.json").read_text())["assets"]["lot-03"]["path"]).read_bytes()
        seed = (run / "credentials/recipients/merchant.seed").read_bytes()
        refused = self.open_copy(package, (run / "trust.json").read_bytes(), seed, succeeds=False)
        assert "differs from the signed declaration" in refused

    def check_inspector(self, package, trust, parts):
        # Only these two portable inputs are available in this directory.
        with tempfile.TemporaryDirectory() as temp:
            away = Path(temp)
            crate = away / "copy.gts"
            keys = away / "trust.json"
            crate.write_bytes(package)
            keys.write_bytes(trust)
            inspect = ("inspect", crate.name)
            summary = self.dock(*inspect, cwd=away)
            assert "signatures: unverified" in summary and "delivery = on-time" in summary
            report = json.loads(self.dock(*inspect, "--frames", "--json", "--trust", keys.name, cwd=away))
            assert report["signatures"] == "verified"
            assert report["release"]["asset"]["id"] == "lot-02"
            assert report["head"] == parts["head"] and report["state"] == parts["state"]
            release, *history = report["segments"]
            assert [release["kind"], *{s["kind"] for s in history}] == ["release", "receipt"]
            assert release["receipt"] is None and release["head"] == parts["release"]
            assert [f["media_type"] for f in release["frames"] if f["kind"] == "Blob"] == [
                "application/vnd.dock.release+json", "application/wasm", "text/turtle"]
            assert [s["receipt"] for s in history] == parts["receipts"]
            previous = release["head"]
            for segment in history:
                assert segment["receipt"]["previous"] == previous
                previous = segment["head"]
                assert [f["media_type"] for f in segment["frames"] if f["kind"] == "Blob"] == [
                    "application/vnd.dock.receipt+json"]
            last_frame = history[-1]["frames"][-1]
            assert last_frame["kind"] == "Commit" and last_frame["offset"] + last_frame["length"] == len(package)
            assert set(away.iterdir()) == {crate, keys} and crate.read_bytes() == package and keys.read_bytes() == trust

            wrong_trust = json.loads(trust)
            del wrong_trust["sender-lot-02"]  # Port commits still verify.
            keys.write_text(json.dumps(wrong_trust))
            assert "actor request signature" in self.dock(*inspect, "--trust", keys.name, cwd=away, succeeds=False)
            wrong_trust = json.loads(trust)
            wrong_trust["rotterdam"], wrong_trust["felixstowe"] = wrong_trust["felixstowe"], wrong_trust["rotterdam"]
            keys.write_text(json.dumps(wrong_trust))
            assert "wrong writer" in self.dock(*inspect, "--trust", keys.name, cwd=away, succeeds=False)
            crate.write_bytes(package[:-1])
            self.dock(*inspect, cwd=away, succeeds=False)

    def arrive(self, crate, container, file, succeeds=True):
        return self.origin("sender-northfield", "arrive-foreign", crate, container, "market", str(file),
                           succeeds=succeeds)

    def registered(self):
        return set(json.loads((self.root / "runs" / self.run / "index.json").read_text())["assets"])

    def check_foreign_arrival(self):
        """A foreign bacon crate absent at the start is admitted only through the catalog."""
        host, base = start_catalog()
        try:
            self.run = "arrival"
            self.recreate("--catalog", CATALOG, "--catalog-base", base)
            fixture = FIXTURES / "bacon-crate.databook.md"
            (self.root / "catalog").mkdir()
            shutil.copytree(FIXTURES, self.root / "catalog/fixtures")
            before = self.registered()
            assert "bacon-07" not in before and "sender-northfield" in before

            fahrenheit_33 = self.root / "bacon-33.databook.md"
            fahrenheit_33.write_text(fixture.read_text().replace("dock:lowerBound 32", "dock:lowerBound 33"))
            narrow = self.root / "bacon-narrow.databook.md"  # Celsius, so it needs no conversion.
            narrow.write_text(fixture.read_text().replace("dock:Fahrenheit", "dock:Celsius")
                              .replace("dock:lowerBound 32", "dock:lowerBound 2")
                              .replace("dock:upperBound 41", "dock:upperBound 3"))
            refusals = [
                ("bacon-07", "box-r", FIXTURES / "bacon-crate-missing-unit.databook.md", "states no dock:temperatureUnit", "sender-northfield"),
                ("bacon-07", "box-r", fahrenheit_33, "does not round", "sender-northfield"),
                ("bacon-07", "box-d", fixture, "is not cold storage", "sender-northfield"),
                ("bacon-07", "box-r", narrow, "cannot hold", "sender-northfield"),
                ("bacon-08", "box-r", fixture, "has authority only over", "sender-northfield"),
                ("bacon-07", "box-r", fixture, "no authority", "sender-lot-01"),
            ]
            run = self.root / "runs" / self.run
            names = lambda: sorted(p.name for p in (run / "credentials").iterdir())
            keys, credentials = (run / "trust.json").read_bytes(), names()
            takeover = self.root / "bacon-publisher.databook.md"
            takeover.write_text(fixture.read_text().replace("bacon-07", "publisher"))
            failed = self.arrive("publisher", "box-r", takeover, succeeds=False)
            assert "existing identity" in failed, failed
            assert (run / "trust.json").read_bytes() == keys and names() == credentials
            assert self.registered() == before
            for crate, container, file, message, actor in refusals:
                failed = self.origin(actor, "arrive-foreign", crate, container, "market", str(file), succeeds=False)
                assert message in failed, (message, failed)
                assert self.registered() == before
                self.dock("explain", crate, succeeds=False)

            self.dock("scenario", "foreign-arrival")
            crate = self.state("bacon-07")
            assert self.registered() == before | {"bacon-07"}
            arrival = crate["receipts"][0]
            assert arrival["outcome"] == "arrive-foreign" and arrival["writer"] == "rotterdam"
            assert arrival["request"]["command"]["actor"] == "sender-northfield"
            assert arrival["request"]["command"]["databook"] == fixture.read_text()
            evidence = arrival["evidence"]
            profile = FIXTURES.parent / "profiles/temperature-fahrenheit-to-celsius-v1.databook.md"
            block = re.compile(BLOCK.format(evidence["block"]), re.M | re.S).search(profile.read_text()).group(1)
            assert evidence["declaration-digest"] == sha256(fixture.read_bytes())
            assert evidence["declared-requirement"] == "32..41 Fahrenheit"
            assert evidence["normalized-requirement"] == "0..5 Celsius"
            assert evidence["profile-version"] == "1.0.0" and evidence["profile"].endswith("/1.0.0")
            assert evidence["profile-digest"] == sha256(profile.read_bytes())
            assert evidence["block-digest"] == sha256(block.encode())
            assert evidence["assess-load"] == "[0, 5, 1, 4] => 0" and evidence["offered-container"] == "box-r"
            assert crate["state"]["databook-digest"] == evidence["declaration-digest"]
            assert self.state("box-r")["state"]["members"] == "bacon-07"

            # The same arrival under a new command ID finds the crate and writes nothing.
            head = self.state("bacon-07")["head"]
            self.arrive("bacon-07", "box-r", fixture)
            assert self.state("bacon-07")["head"] == head and self.registered() == before | {"bacon-07"}
            changed = self.arrive("bacon-07", "box-r", fahrenheit_33, succeeds=False)
            assert "different DataBook" in changed

            # Once the catalog is gone, a new foreign crate is refused and not registered.
            host.terminate()
            host.wait()
            later = self.root / "bacon-09.databook.md"
            later.write_text(fixture.read_text().replace("bacon-07", "bacon-09"))
            gone = self.arrive("bacon-09", "box-r", later, succeeds=False)
            assert "is unavailable at" in gone, gone
            assert self.registered() == before | {"bacon-07"}
            self.finish()
        finally:
            if host.poll() is None:
                host.terminate()
                host.wait()

    def run_all(self):
        self.dock("compile")
        self.recreate()
        denied = self.dock("act", "--port", "rotterdam", "--as", "sender-lot-02",
                           "declare", "lot-01", "market", succeeds=False)
        assert "no authority" in denied
        overlap = self.dock("act", "--port", "rotterdam", "--as", "rotterdam",
                            "assess-load", "lot-01", "box-r", "3", "8")
        assert "mismatch" in overlap
        self.dock("scenario", "reefer-failure")
        lettuce, parts = self.state("lot-01"), self.state("lot-02")
        assert lettuce["state"]["condition"] == "spoiled"
        assert parts["state"]["delivery"] == "on-time" and "condition" not in parts["state"]
        departure = next(r for r in self.state("north-star")["receipts"]
                         if r["request"]["command"]["op"] == "sail")
        assert all(asset in departure["evidence"] for asset in ("lot-01", "lot-02", "box-r", "box-d"))
        prior = json.loads(self.dock("explain", "lot-01", "--decision", "clear-export"))
        assert prior["state"]["stage"] == "export-cleared" and "condition" not in prior["state"]
        assert prior["receipts"][0]["writer"] == "rotterdam"
        self.check_views()
        self.dock("stop")
        self.dock("start")
        self.check_views()
        last = parts["receipts"][-1]["request"]["command"]
        self.dock("act", "--port", last["port"], "--as", last["actor"], "--id", last["id"],
                  last["op"], last["target"], *last["args"])
        assert self.state("lot-02")["head"] == parts["head"]
        conflict = self.dock("act", "--port", last["port"], "--as", last["actor"], "--id",
                             last["id"], "deliver", "lot-01", succeeds=False)
        assert "different signed inputs" in conflict
        file = self.root / "runs" / self.run / "locations/felixstowe/dock/released/lot-02.gts"
        damaged = self.root / "damaged.gts"
        damaged.write_bytes(file.read_bytes()[:-1])
        self.dock("verify", str(damaged), succeeds=False)
        self.dock("verify", str(file))
        package = file.read_bytes()
        trust = (self.root / "runs" / self.run / "trust.json").read_bytes()
        self.finish()
        self.check_inspector(package, trust, parts)

        self.run = "delay"
        self.recreate()
        self.dock("scenario", "missed-repair")
        assert self.state("lot-02")["state"]["delivery"] == "late"
        self.dock("scenario", "inventory-audience")
        self.finish()

        self.run = "inspect"
        self.recreate()
        blocked = self.dock("scenario", "jewellery", succeeds=False)
        assert "does not yet open the recipient-sealed inventory" in blocked
        self.dock("expect", "lot-03", "stage", "received")
        self.dock("scenario", "secure-handling")
        art = self.state("lot-04")
        assert art["state"]["condition"] == "damaged" and art["state"]["stage"] == "secure-stored"
        assert next(r for r in art["receipts"] if r["outcome"] == "drop-on-side")["changes"]["condition"] == "inspection-required"
        self.dock("scenario", "discrepancy")
        held = self.state("lot-02")
        assert held["state"]["customs"] == "held" and held["state"]["stage"] == "unloaded"
        assert held["receipts"][-1]["evidence"]["observed-kg"] == "2400"
        assert "import release required" in self.dock("act", "--port", "felixstowe",
                    "--as", "repair-yard", "deliver", "lot-02", succeeds=False)
        self.finish()

        self.run = "mixed"
        self.recreate()
        self.check_mixed()
        self.finish()

        self.run = "audiences"
        self.recreate()
        self.check_audiences()
        self.finish()

        self.run = "handling-choice"
        self.recreate()
        self.dock("scenario", "outsider")
        self.origin("sender-lot-04", "declare", "lot-04", "borrowing-museum")
        self.origin("borrowing-museum", "--id", "wrong-lender", "authorize-loan", "lot-04", succeeds=False)
        self.origin("sender-lot-04", "--id", "from-lender", "authorize-loan", "lot-04")
        self.origin("merchant", "accept-loan", "lot-04", "from-lender", succeeds=False)
        self.origin("borrowing-museum", "accept-loan", "lot-04", "stale-authorization", succeeds=False)
        self.dock("expect", "lot-04", "loan", "offered")

        self.origin("sender-lot-02", "declare", "lot-02", "repair-yard")
        self.origin("sender-lot-02", "dispatch", "lot-02")
        self.dock("wait", "lot-02", "received")
        self.origin("customs-rotterdam", "clear-export", "lot-02")
        self.origin("rotterdam", "reserve", "lot-02")
        self.origin("crew-rotterdam-1", "start-lift", "lot-02", "crane-rotterdam-1", "crew-rotterdam-1")
        self.origin("crew-rotterdam-1", "finish-lift", "lot-02", "box-r")
        self.dock("expect", "lot-02", "container", "box-r")
        self.origin("sender-lot-01", "declare", "lot-01", "market")
        self.origin("sender-lot-01", "dispatch", "lot-01")
        self.dock("wait", "lot-01", "received")
        self.origin("customs-rotterdam", "clear-export", "lot-01")
        self.origin("rotterdam", "reserve", "lot-01")
        self.origin("crew-rotterdam-2", "start-lift", "lot-01", "crane-rotterdam-2", "crew-rotterdam-2")
        self.origin("crew-rotterdam-2", "finish-lift", "lot-01", "box-s", succeeds=False)
        self.dock("expect", "crane-rotterdam-2", "busy", "lot-01")
        self.origin("crew-rotterdam-2", "finish-lift", "lot-01", "box-r")
        self.origin("rotterdam", "stow", "box-r", "crane-felixstowe-1", succeeds=False)
        self.origin("rotterdam", "stow", "box-r", "crane-rotterdam-2")
        self.dock("scenario", "crossing")
        self.dock("expect", "lot-01", "stage", "arrived")
        self.dock("expect", "box-r", "members", "lot-02 lot-01")
        self.finish()

        # Rebuild just the changed release identity, then repeat the same inputs.
        template = self.root / "templates/north-sea.json"
        assets = json.loads(template.read_text())
        next(a for a in assets if a["id"] == "lot-01")["facts"]["exposure_min"] = 80
        template.write_text(json.dumps(assets))
        self.dock("compile")
        self.run = "change-contract"
        self.recreate()
        self.dock("scenario", "reefer-failure")
        revised = self.state("lot-01")
        assert revised["release"] != lettuce["release"]
        assert revised["state"]["exposure"] == "60" and revised["state"].get("condition") != "spoiled"
        assert self.state("lot-02")["release"] == parts["release"]
        self.finish()

        self.check_foreign_arrival()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda v: Path(v).resolve())
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        exercise = Exercise(args.binary, Path(temp))
        try:
            exercise.run_all()
        finally:
            marker = exercise.root / "runs" / exercise.run / ".dock-run"
            if marker.exists():
                exercise.dock("stop")
    print("Verified mixed sailing, custody, museum loan, scoped disclosure, four-recipient sealed inventories, customs holds, foreign arrivals through the catalog, live views, handling choices, incidents, retries and contract changes.")
