"""Exercise the installed dock binary and its two actual port processes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import select
import shutil
import socket
import subprocess
import tempfile
from urllib.error import HTTPError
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


def assert_hidden(items, texts, binaries):
    """Item text and numbers stay out of every output. Numbers are matched only in parsed JSON outputs,
    because a short number matches random binary bytes by chance."""
    def scalars(value):
        if isinstance(value, dict):
            return [s for v in value.values() for s in scalars(v)]
        if isinstance(value, list):
            return [s for v in value for s in scalars(v)]
        return [str(value)]
    numbers = [s for b in texts for s in scalars(json.loads(b))]
    for item in items:
        for field in ("description", "reference"):
            assert all(str(item[field]).encode() not in b for b in texts + binaries), field
        assert str(item["unit_value_minor"]) not in numbers, "unit_value_minor"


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

    def receipt(self, history, outcome):
        """The latest receipt in an explained history with this outcome."""
        return next(r for r in reversed(history["receipts"]) if r["outcome"] == outcome)

    def destination(self, actor, *args, succeeds=True):
        return self.dock("act", "--port", "felixstowe", "--as", actor, *args, succeeds=succeeds)

    def check_mixed(self):
        self.dock("scenario", "mixed-clearance")
        jewels, art = self.state("lot-03"), self.state("lot-04")
        assert jewels["state"]["stage"] == "delivered" and jewels["state"]["customs"] == "released"
        self.check_decisions("lot-03")
        assert self.state("north-star")["state"]["containers"] == "box-s box-r box-d"
        hold = self.receipt(art, "customs-hold")
        declare = self.receipt(art, "declare")["request"]["command"]
        commitment = declare["declaration"]["inventory_commitment"]
        assert len(bytes.fromhex(commitment)) == 32
        assert hold["writer"] == "rotterdam" and hold["request"]["command"]["actor"] == "customs-rotterdam"
        assert hold["evidence"]["inventory-commitment"] == commitment
        assert hold["evidence"]["signed-declaration"] == declare["id"]
        assert hold["evidence"]["inventory-check"] == "bound" and hold["evidence"]["loan-ready"] == "false"
        assert "loan-acceptance" not in hold["evidence"]
        assert "loan paperwork" in art["state"]["hold-reason"] and art["state"]["custodian"] == "rotterdam"

        # The held crate may be stored securely but never packed, stowed or sailed.
        self.origin("rotterdam", "reserve", "lot-04")
        self.origin("crew-rotterdam-1", "start-lift", "lot-04", "crane-rotterdam-1", "crew-rotterdam-1")
        assert "only be selected for export packing" in self.origin("crew-rotterdam-1", "finish-lift", "lot-04", "box-a", succeeds=False)
        self.origin("crew-rotterdam-1", "finish-lift", "lot-04")
        self.dock("expect", "lot-04", "stage", "secure-stored")
        assert "cannot reserve a bay" in self.origin("rotterdam", "reserve", "lot-04", succeeds=False)
        self.origin("rotterdam", "stow", "box-a", succeeds=False)
        self.origin("rotterdam", "--id", "return-offer", "offer-custody", "lot-04", "sender-lot-04")
        assert "outstanding custody offer" in self.origin("sender-lot-04", "take-custody", "lot-04", "old-offer", succeeds=False)
        assert "no authority" in self.origin("observer", "take-custody", "lot-04", "return-offer", succeeds=False)
        self.origin("sender-lot-04", "take-custody", "lot-04", "return-offer")
        self.dock("expect", "lot-04", "stage", "returned")
        self.dock("expect", "lot-04", "customs", "held")

    def check_decisions(self, crate):
        """Both ports' receipts bind the crate, declaration, inventory revision, actor and policy."""
        shipper, consignee = {"lot-03": ("sender-lot-03", "merchant"),
                              "lot-04": ("sender-lot-04", "borrowing-museum")}[crate]
        history = self.state(crate)
        declare = self.receipt(history, "declare")["request"]["command"]
        commitment = declare["declaration"]["inventory_commitment"]
        assert declare["actor"] == shipper and declare["declaration"]["inventory_release"] == history["release"]
        cleared = {}
        for outcome, port, actor, policy in (
                ("clear-export", "rotterdam", "customs-rotterdam", "rotterdam-export-v1"),
                ("release-import", "felixstowe", "customs-felixstowe", "felixstowe-import-v1")):
            r = cleared[port] = self.receipt(history, outcome)
            assert r["subject"] == crate and r["writer"] == port and r["policy"] == policy
            assert r["request"]["command"]["actor"] == actor and r["request"]["command"]["target"] == crate
            assert r["release"] == history["release"]
            e = r["evidence"]
            assert e["signed-declaration"] == declare["id"] and e["inventory-commitment"] == commitment
            assert e["inventory-release"] == history["release"] and e["inventory-recipient"] == actor
            assert e["inventory-check"] == "bound" and e["loan-ready"] == "true"
        if crate == "lot-04":
            offer = self.receipt(history, "authorize-loan")["request"]["command"]
            accept = self.receipt(history, "accept-loan")["request"]["command"]
            assert offer["actor"] == shipper and accept["actor"] == consignee and accept["args"] == [offer["id"]]
            assert offer["inventory_reference"] == accept["inventory_reference"] == commitment
            for r in cleared.values():
                assert r["evidence"]["loan-authorization"] == offer["id"]
                assert r["evidence"]["loan-acceptance"] == accept["id"]
        # Each custody offer and acceptance is its own signed command at one port.
        custody = [r["request"]["command"] | {"writer": r["writer"]} for r in history["receipts"]
                   if r["request"]["command"]["op"] in ("offer-custody", "take-custody")]
        assert [(c["op"], c["writer"], c["actor"]) for c in custody] == [
            ("offer-custody", "rotterdam", shipper), ("take-custody", "rotterdam", "rotterdam"),
            ("offer-custody", "felixstowe", "rotterdam"), ("take-custody", "felixstowe", "felixstowe"),
            ("offer-custody", "felixstowe", "felixstowe"), ("take-custody", "felixstowe", consignee)]
        assert len({c["id"] for c in custody}) == 6
        for offer, take in zip(custody[::2], custody[1::2]):
            assert take["args"] == [offer["id"]]

    def view(self, port, actor=None):
        """The live /events document that a signed-in viewer, or the public, receives."""
        url = self.port_url(port)
        headers = {}
        if actor:
            token = self.dock("token", actor).strip()
            with urlopen(Request(url + "/session", data=token.encode(), method="POST")) as response:
                headers["Cookie"] = response.headers["Set-Cookie"].split(";")[0]
        with urlopen(Request(url + "/events", headers=headers)) as response:
            assert response.headers["Content-Type"] == "text/event-stream"
            return json.loads(next(line[6:] for line in response if line.startswith(b"data: ")))

    def check_protected(self, crates):
        """Inspect a finished voyage as customs, the consignee, an outsider and the public."""
        containers = {"lot-01": "box-r", "lot-02": "box-d", "lot-03": "box-s", "lot-04": "box-a"}
        consignees = {"lot-01": "market", "lot-02": "repair-yard", "lot-03": "merchant", "lot-04": "borrowing-museum"}
        sealed = [c for c in crates if c in ("lot-03", "lot-04")]
        ship = self.state("north-star")
        sail = next(r for r in ship["receipts"] if r["request"]["command"]["op"] == "sail")
        arrive = next(r for r in ship["receipts"] if r["request"]["command"]["op"] == "arrive")
        for crate in crates:
            assert self.state(crate)["state"]["stage"] == "delivered"
            for event in (sail, arrive):
                assert crate in event["evidence"] and containers[crate] in event["evidence"]
        for crate in sealed:
            self.check_decisions(crate)
        views = {"public": self.view("felixstowe"), "outsider": self.view("felixstowe", "outsider"),
                 "customs": self.view("felixstowe", "customs-felixstowe")}
        for crate in crates:
            row = lambda v: next(a for a in v["assets"] if a["id"] == crate)
            for viewer in ("public", "outsider"):
                assert row(views[viewer])["stage"] == "delivered"
                assert "decisions" not in row(views[viewer]) and "handling" not in row(views[viewer])
            decision = next(d for d in row(views["customs"])["decisions"] if d["action"] == "release-import")
            assert decision["actor"] == "customs-felixstowe" and decision["policy"] == "felixstowe-import-v1"
            if crate in sealed:
                assert row(views["customs"])["handling"]["customs"] == "released"
            consignee = self.view("felixstowe", consignees[crate])
            assert any(d["action"] == "release-import" for d in row(consignee)["decisions"])
            views[f"consignee-{crate}"] = consignee
        for crate in sealed:
            other = self.view("felixstowe", "merchant" if crate == "lot-04" else "borrowing-museum")
            assert "decisions" not in next(a for a in other["assets"] if a["id"] == crate)
            views[f"other-{crate}"] = other
        # None of the views, receipts or files discloses an item, a count field or a price.
        run = self.root / "runs" / self.run
        index = json.loads((run / "index.json").read_text())
        trust = (run / "trust.json").read_bytes()
        seeds = {p.stem: p.read_bytes() for p in (run / "credentials/recipients").glob("*.seed")}
        texts = [json.dumps(v).encode() for v in views.values()] + [(run / "index.json").read_bytes()]
        binaries = [f.read_bytes() for f in (run / "locations").rglob("*") if f.is_file()]
        inventories = []
        for crate in crates:
            texts.append(self.dock("explain", crate).encode())
            package = (run / index["assets"][crate]["path"]).read_bytes()
            with tempfile.TemporaryDirectory() as temp:
                away = Path(temp)
                (away / "copy.gts").write_bytes(package)
                (away / "trust.json").write_bytes(trust)
                report = json.loads(self.dock("inspect", "copy.gts", "--json", "--trust", "trust.json", cwd=away))
            assert report["signatures"] == "verified"
            texts.append(json.dumps(report).encode())
            if crate in sealed:
                inventories.append(self.open_copy(package, trust, seeds["customs-felixstowe"]))
        for inventory in inventories:
            assert_hidden(inventory["items"], texts, binaries)
        assert all(b"unit_value_minor" not in b and b'"quantity"' not in b for b in texts + binaries)

    def seed_path(self, actor):
        return self.root / "runs" / self.run / "credentials/recipients" / f"{actor}.seed"

    def expect_hold(self, port, crate, command_id, check, reason):
        """A customs hold is signed, names its cause without private content and stops clearance."""
        station = "customs-" + port
        self.dock("act", "--port", port, "--as", station, "--id", command_id,
                  "clear-export" if port == "rotterdam" else "release-import", crate)
        self.dock("expect", crate, "customs", "held")
        history = self.state(crate)
        hold = self.receipt(history, "customs-hold")
        assert hold["request"]["command"]["id"] == command_id and hold["writer"] == port
        assert hold["evidence"]["inventory-check"] == check and hold["evidence"]["inventory-recipient"] == station
        assert reason in history["state"]["hold-reason"], history["state"]["hold-reason"]
        assert history["state"]["stage"] not in ("export-cleared", "released", "delivered")

    def check_holds(self):
        run = self.root / "runs" / self.run
        self.dock("scenario", "outsider")
        # A sign-in body that is not UTF-8 text is refused, and the port still answers a later command.
        try:
            urlopen(Request(self.port_url("rotterdam") + "/session", data=b"\xff\xfe", method="POST"))
            raise AssertionError("a non-UTF-8 sign-in body was accepted")
        except HTTPError as error:
            assert error.code == 400
            error.close()
        refusal = self.origin("outsider", "--id", "after-bad-body", "clear-export", "lot-03", succeeds=False)
        assert "outsider has no authority for this operation" in refusal, refusal
        rotterdam = self.seed_path("customs-rotterdam")
        felixstowe = self.seed_path("customs-felixstowe")
        issued = {rotterdam: rotterdam.read_bytes(), felixstowe: felixstowe.read_bytes()}
        # An incorrect credential and a missing credential each hold the crate at export.
        rotterdam.write_bytes(os.urandom(32))
        self.expect_hold("rotterdam", "lot-03", "wrong-key", "unavailable", "does not open the sealed inventory")
        rotterdam.unlink()
        self.expect_hold("rotterdam", "lot-03", "no-key", "no-credential", "no recipient credential")
        rotterdam.write_bytes(issued[rotterdam])
        # A declaration over a changed original no longer matches the sealed original.
        original = run / "workstations/sender-lot-03/originals/lot-03.json"
        text = original.read_text()
        changed = json.loads(text)
        changed["contents"]["items"][0]["quantity"] += 1
        original.write_text(json.dumps(changed))
        # The observer needs the shipper's signed disclosure before the original-mismatch refusal can be reached.
        self.origin("sender-lot-03", "disclose-source", "lot-03", "observer")
        assert "differs from signed declaration" in self.dock("source-inventory", "lot-03", "--as", "observer", succeeds=False)
        self.origin("sender-lot-03", "declare", "lot-03", "merchant")
        self.expect_hold("rotterdam", "lot-03", "changed-original", "mismatch", "differs from the signed declaration")
        # A declaration over the changed original no longer matches the sealed original, so the observer's
        # disclosure and an inventory open with the merchant's seed are both refused.
        self.dock("source-inventory", "lot-03", "--as", "observer", succeeds=False)
        package = (run / json.loads((run / "index.json").read_text())["assets"]["lot-03"]["path"]).read_bytes()
        merchant_seed = (run / "credentials/recipients/merchant.seed").read_bytes()
        refused = self.open_copy(package, (run / "trust.json").read_bytes(), merchant_seed, succeeds=False)
        assert "differs from the signed declaration" in refused
        original.write_text(text)
        self.origin("sender-lot-03", "declare", "lot-03", "merchant")
        # While held, the crate cannot be packed, stowed or sailed.
        assert "empty" in self.origin("rotterdam", "stow", "box-s", succeeds=False)
        assert "empty sailing" in self.origin("rotterdam", "sail", "north-star", succeeds=False)
        self.origin("customs-rotterdam", "--id", "export-ok", "clear-export", "lot-03")
        self.dock("expect", "lot-03", "stage", "export-cleared")

        # Museum loan paperwork that stops after the lender's authorization holds the crate.
        self.dock("scenario", "hold-loan")
        art = self.state("lot-04")
        hold = self.receipt(art, "customs-hold")
        assert hold["evidence"]["inventory-check"] == "bound" and hold["evidence"]["loan-ready"] == "false"
        assert "loan paperwork" in art["state"]["hold-reason"]
        # Damaged package bytes fail verification and clear nothing.
        index = json.loads((run / "index.json").read_text())
        path = run / index["assets"]["lot-04"]["path"]
        good = path.read_bytes()
        with tempfile.TemporaryDirectory() as temp:
            away = Path(temp)
            (away / "copy.gts").write_bytes(good)
            (away / "trust.json").write_bytes((run / "trust.json").read_bytes())
            frames = json.loads(self.dock("inspect", "copy.gts", "--frames", "--json",
                                          "--trust", "trust.json", cwd=away))["segments"][1]["frames"]
        frame = next(f for f in frames if f["kind"] == "Sealed")
        damaged = bytearray(good)
        damaged[frame["offset"] + frame["length"] // 2] ^= 1
        path.write_bytes(damaged)
        refused = self.origin("customs-rotterdam", "--id", "damaged-try", "clear-export", "lot-04", succeeds=False)
        assert "unexpected file contents" in refused, refused
        self.dock("verify", str(path), succeeds=False)
        # While the damaged crate is registered in receiving, the public event stream reports the failure,
        # and the port still answers later commands.
        try:
            urlopen(Request(self.port_url("rotterdam") + "/events"))
            raise AssertionError("the event stream served a damaged crate")
        except HTTPError as error:
            assert error.code == 500 and b"unexpected file contents" in error.read()
        still = self.origin("customs-rotterdam", "--id", "damaged-still-serving", "clear-export", "lot-04", succeeds=False)
        assert "unexpected file contents" in still, still
        path.write_bytes(good)
        self.dock("expect", "lot-04", "customs", "held")
        self.dock("verify", str(path))
        # The completed paperwork lets the same inventory revision clear.
        self.origin("borrowing-museum", "accept-loan", "lot-04", "loan-to-borrower")
        self.origin("customs-rotterdam", "--id", "loan-ok", "clear-export", "lot-04")
        self.dock("expect", "lot-04", "stage", "export-cleared")
        assert self.receipt(self.state("lot-04"), "clear-export")["evidence"]["loan-ready"] == "true"

        # Felixstowe repeats the opening with its own credential.
        self.origin("rotterdam", "reserve", "lot-03")
        self.origin("crew-rotterdam-1", "start-lift", "lot-03", "crane-rotterdam-1", "crew-rotterdam-1")
        self.origin("crew-rotterdam-1", "finish-lift", "lot-03", "box-s")
        self.origin("rotterdam", "stow", "box-s")
        self.dock("scenario", "crossing")
        self.destination("rotterdam", "--id", "to-port", "offer-custody", "lot-03", "felixstowe")
        self.destination("felixstowe", "take-custody", "lot-03", "to-port")
        self.destination("felixstowe", "reserve", "lot-03")
        self.destination("crew-felixstowe-1", "start-lift", "lot-03", "crane-felixstowe-1", "crew-felixstowe-1")
        self.destination("crew-felixstowe-1", "finish-lift", "lot-03")
        felixstowe.write_bytes(os.urandom(32))
        self.expect_hold("felixstowe", "lot-03", "import-wrong-key", "unavailable", "does not open the sealed inventory")
        self.destination("felixstowe", "offer-custody", "lot-03", "merchant", succeeds=False)
        self.destination("merchant", "deliver", "lot-03", succeeds=False)
        felixstowe.unlink()
        self.expect_hold("felixstowe", "lot-03", "import-no-key", "no-credential", "no recipient credential")
        felixstowe.write_bytes(issued[felixstowe])
        self.destination("customs-felixstowe", "--id", "import-ok", "release-import", "lot-03")
        self.dock("expect", "lot-03", "stage", "released")
        self.destination("felixstowe", "--id", "to-merchant", "offer-custody", "lot-03", "merchant")
        self.destination("merchant", "take-custody", "lot-03", "to-merchant")
        self.destination("merchant", "deliver", "lot-03")
        released = self.state("lot-03")
        assert released["state"]["stage"] == "delivered" and released["state"]["customs"] == "released"
        exported = self.receipt(released, "clear-export")["evidence"]
        imported = self.receipt(released, "release-import")["evidence"]
        for key in ("inventory-commitment", "inventory-release", "signed-declaration"):
            assert exported[key] == imported[key]
        assert exported["inventory-recipient"] != imported["inventory-recipient"]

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
        assert crate["handling"]["customs"] == "export-cleared"
        assert any(d["action"] == "clear-export" and d["evidence"]["inventory-check"] == "bound"
                   for d in crate["decisions"])

        run = self.root / "runs" / self.run
        texts = [json.dumps(data).encode() for data in (public, private, self.state("lot-03"))]
        opened = self.check_sealed_inventories(run, texts)
        texts.append((run / "index.json").read_bytes())
        binaries = [f.read_bytes() for f in (run / "locations").rglob("*") if f.is_file()]
        texts.append(self.dock("explain", "lot-04").encode())
        assert opened["lot-03"]["total_value_minor"] == 46000000
        assert opened["lot-03"]["declared"] and not opened["lot-04"]["declared"]
        assert opened["lot-03"]["items"] == owner["items"]
        for inventory in opened.values():
            assert_hidden(inventory["items"], texts, binaries)
        assert all(b'unit_value_minor' not in b and b'"quantity"' not in b for b in texts + binaries)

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

        for scenario, crates in (("jewellery", ["lot-03"]), ("museum", ["lot-04"]),
                                 ("museum-damage", ["lot-04"]),
                                 ("shared-sailing", ["lot-01", "lot-02", "lot-03", "lot-04"])):
            self.run = scenario
            self.recreate()
            self.dock("scenario", scenario)
            self.check_protected(crates)
            if scenario == "museum-damage":
                art = self.state("lot-04")
                assert art["state"]["condition"] == "damaged"
                assert self.receipt(art, "inspect")["request"]["command"]["actor"] == "borrowing-museum"
            self.finish()

        self.run = "mixed"
        self.recreate()
        self.check_mixed()
        self.finish()

        self.run = "holds"
        self.recreate()
        self.check_holds()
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
    # A failed run keeps its runs and each port's server.log, so the failure can be attributed.
    temp = Path(tempfile.mkdtemp(prefix="dock-voyage-"))
    exercise = Exercise(args.binary, temp)
    passed = False
    try:
        exercise.run_all()
        passed = True
    finally:
        marker = exercise.root / "runs" / exercise.run / ".dock-run"
        if marker.exists():
            exercise.dock("stop")
        if passed:
            shutil.rmtree(temp)
        else:
            print(f"voyage failed; runs and port logs are kept under {temp}")
    print("Verified mixed sailing, custody, museum loan, scoped disclosure, four-recipient sealed inventories, customs opening and holds at both ports, foreign arrivals through the catalog, live views, handling choices, incidents, retries and contract changes.")
