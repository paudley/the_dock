"""Run `dock resolve` against catalogs served over HTTP and check what it reports.

Run from this directory with `uv run --locked python test_resolve.py` after
`cargo build --locked --bin dock`. Set DOCK_BIN to use another binary.
"""

import hashlib
import json
import os
import re
import select
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from test_host import free_port

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
BINARY = Path(os.environ.get("DOCK_BIN", ROOT / "target/debug/dock")).resolve()
CATALOG = "https://the-dock.example/catalog"
DOCK = "https://the-dock.example/ns#"
FAHRENHEIT = HERE / "profiles/temperature-fahrenheit-to-celsius-v1.databook.md"
STORAGE = HERE / "profiles/storage-requirement-v1.databook.md"
FIXTURE = HERE / "fixtures/bacon-crate.databook.md"
MISSING_UNIT = HERE / "fixtures/bacon-crate-missing-unit.databook.md"
APPROVAL = " ;\n    dock:approval dock:Approved ."
ALT = "temperature-fahrenheit-to-celsius-alt"


def block_digest(path, block):
    """Digest the lines after the block's comment lines, computed apart from the Dock."""
    text = path.read_text(encoding="utf-8")
    body = re.search(rf"```lua\n<!-- databook:id: {block} -->\n(?:<!-- databook:.*? -->\n)+(.*?)^```$", text, re.M | re.S)
    return "sha256:" + hashlib.sha256(body.group(1).encode()).hexdigest()


def file_digest(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def launch_host(root):
    """Start the real catalog host on a copy of the catalog directory."""
    port = free_port()
    process = subprocess.Popen(
        [sys.executable, str(root / "host.py"), "--port", str(port)],
        cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    if not select.select([process.stdout], [], [], 30)[0] or not process.stdout.readline():
        process.wait()
        raise RuntimeError(f"host exited with {process.returncode}: {process.stderr.read()}")
    return process, port


def copy_catalog(root):
    shutil.copy(HERE / "host.py", root)
    shutil.copy(HERE / "catalog.databook.md", root)
    shutil.copytree(HERE / "profiles", root / "profiles")


class Static(ThreadingHTTPServer):
    """Serves fixed bytes, including bytes the real host would refuse to publish."""

    def __init__(self, files):
        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                body = files.get(self.path)
                self.send_response(200 if body is not None else 404)
                self.end_headers()
                self.wfile.write(body or b"missing\n")

            def log_message(self, *_):
                pass

        super().__init__(("127.0.0.1", 0), Handler)


class ResolveTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.work = Path(tmp.name)
        cls.dock_root = cls.work / "dock"
        for directory in ("guests", "templates", "scenarios"):
            shutil.copytree(ROOT / directory, cls.dock_root / directory)
        for command in (["compile"], ["recreate", "north-sea"]):
            cls.dock(*command)
        cls.main = cls.host(None)

    @classmethod
    def dock(cls, *args):
        return subprocess.run([BINARY, "--run", "resolve", *args], cwd=cls.dock_root,
                              capture_output=True, text=True, timeout=120, check=True)

    @classmethod
    def host(cls, mutate):
        root = cls.work / f"catalog-{len(list(cls.work.glob('catalog-*')))}"
        root.mkdir()
        copy_catalog(root)
        if mutate:
            mutate(root)
        process, port = launch_host(root)
        cls.addClassCleanup(process.wait)
        cls.addClassCleanup(process.terminate)
        cls.addClassCleanup(process.stdout.close)
        cls.addClassCleanup(process.stderr.close)
        return port

    def declaration(self, text=None):
        path = self.work / f"declaration-{len(list(self.work.glob('declaration-*')))}.databook.md"
        path.write_text(text if text is not None else FIXTURE.read_text(encoding="utf-8"), encoding="utf-8")
        return path

    def resolve(self, declaration, port, catalog=CATALOG, container=None):
        command = [BINARY, "--run", "resolve", "resolve", declaration, "--catalog", catalog,
                   "--catalog-base", f"http://127.0.0.1:{port}"]
        if container:
            command += ["--container", container]
        return subprocess.run(command, cwd=self.dock_root, capture_output=True, text=True, timeout=120)

    def succeeds(self, declaration, port, **kwargs):
        result = self.resolve(declaration, port, **kwargs)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def refused(self, declaration, port, message, **kwargs):
        result = self.resolve(declaration, port, **kwargs)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn(message, result.stderr)
        self.assertNotIn("panicked", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_fahrenheit_declaration_becomes_exact_celsius_and_records_what_ran(self):
        """32-41 F reaches the Dock's assessment as 0-5 C, with the crate, cargo, quantity and interval kept."""
        out = self.succeeds(self.declaration(), self.main, container="box-r")
        declared, requirement, conversion = (out["resolution"][k] for k in ("declared", "requirement", "conversion"))
        self.assertEqual((declared["lower_bound"], declared["upper_bound"]), (32, 41))
        self.assertEqual((requirement["lower_bound"], requirement["upper_bound"]), (0, 5))
        self.assertEqual(requirement["temperature_unit"], DOCK + "Celsius")
        for key in ("node", "crate", "cargo", "quantity", "quantity_unit", "from_hour", "to_hour"):
            self.assertEqual(requirement[key], declared[key], key)
        self.assertEqual((requirement["crate"], requirement["cargo"], requirement["quantity"]),
                         ("https://northfield-provisions.example/crates/bacon-07", "bacon", 400))
        self.assertEqual((requirement["from_hour"], requirement["to_hour"]), (0, 48))
        self.assertEqual(conversion["catalog"], CATALOG)
        self.assertEqual(conversion["profile"], "https://the-dock.example/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0")
        self.assertEqual(conversion["version"], "1.0.0")
        self.assertEqual(conversion["profile_digest"], file_digest(FAHRENHEIT))
        self.assertEqual(conversion["block"], "convert")
        self.assertEqual(conversion["block_digest"], block_digest(FAHRENHEIT, "convert"))
        self.assertEqual(out["assessment"]["verdict"], "admissible")
        self.assertEqual((out["assessment"]["offered_low_c"], out["assessment"]["offered_high_c"]), (1, 4))
        wider = self.succeeds(self.declaration(), self.main, container="box-d")
        self.assertEqual(wider["assessment"]["verdict"], "temperature-guarantee-mismatch")

    def test_celsius_declaration_needs_no_catalog(self):
        celsius = FIXTURE.read_text(encoding="utf-8").replace("dock:Fahrenheit", "dock:Celsius").replace(
            "dock:lowerBound 32", "dock:lowerBound 0").replace("dock:upperBound 41", "dock:upperBound 5")
        out = self.succeeds(self.declaration(celsius), free_port())
        self.assertIsNone(out["resolution"]["conversion"])
        self.assertEqual((out["resolution"]["requirement"]["lower_bound"], out["resolution"]["requirement"]["upper_bound"]), (0, 5))

    def test_missing_unit_is_sent_back_to_the_shipper(self):
        self.refused(self.declaration(MISSING_UNIT.read_text(encoding="utf-8")), self.main, "states no dock:temperatureUnit")

    def test_fraction_is_reported_and_never_rounded(self):
        text = FIXTURE.read_text(encoding="utf-8").replace("dock:lowerBound 32", "dock:lowerBound 33")
        self.refused(self.declaration(text), self.main, "lower bound as 5/9 degrees Celsius")

    def test_shape_violation_in_the_declaration_names_the_property(self):
        text = FIXTURE.read_text(encoding="utf-8").replace("dock:lowerBound 32", "dock:lowerBound 50")
        self.refused(self.declaration(text), self.main, "violates the storage profile at: lowerBound")

    def test_unreachable_catalog_is_reported_with_its_location(self):
        self.refused(self.declaration(), free_port(), f"{CATALOG} is unavailable at http://127.0.0.1:")

    def test_unknown_catalog_is_a_404(self):
        self.refused(self.declaration(), self.main, "HTTP status 404", catalog=CATALOG + "-old")

    def test_missing_profile_is_a_404(self):
        files = self.served(without="temperature-fahrenheit-to-celsius/1.0.0")
        self.refused(self.declaration(), files, "temperature-fahrenheit-to-celsius/1.0.0 is unavailable")

    def test_profile_bytes_that_differ_from_the_catalog_digest_are_refused(self):
        files = self.served(tamper=STORAGE)
        self.refused(self.declaration(), files, "storage-requirement/1.0.0 has digest sha256:")

    def served(self, without=None, tamper=None):
        files = {"/catalog": (HERE / "catalog.databook.md").read_bytes()}
        for path in (STORAGE, FAHRENHEIT):
            iri = re.search(r"^id: https://the-dock.example(\S+)$", path.read_text(encoding="utf-8"), re.M).group(1)
            if not without or without not in iri:
                files[iri] = path.read_bytes() + (b"\n" if path == tamper else b"")
        server = Static(files)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        return server.server_address[1]

    def test_no_approved_match_is_reported(self):
        def unapprove(root):
            replace(root / "catalog.databook.md", APPROVAL, " .")
        self.refused(self.declaration(), self.host(unapprove), "no approved transformer takes")

    def duplicate(self, approved):
        def add(root):
            alt = FAHRENHEIT.read_text(encoding="utf-8").replace(
                "temperature-fahrenheit-to-celsius/1.0.0", f"{ALT}/1.0.0")
            (root / "profiles" / f"{ALT}-v1.databook.md").write_text(alt, encoding="utf-8")
            digest = "sha256:" + hashlib.sha256(alt.encode()).hexdigest()
            iri = f"https://the-dock.example/catalog/profiles/{ALT}/1.0.0"
            catalog = root / "catalog.databook.md"
            replace(catalog, "dock:entry <https://the-dock.example/catalog/profiles/storage-requirement/1.0.0> ,",
                    f"dock:entry <{iri}> , <https://the-dock.example/catalog/profiles/storage-requirement/1.0.0> ,")
            entry = (f'\n<{iri}> a dock:Profile , dock:TransformerProfile ;\n    dock:name "{ALT}" ;\n'
                     f'    dock:version "1.0.0" ;\n    dock:digest "{digest}"' + (APPROVAL[:-2] if approved else "") + " .\n")
            replace(catalog, "\n```\n\nThe vocabulary", entry + "```\n\nThe vocabulary")
        return self.host(add)

    def test_two_approved_matches_are_ambiguous(self):
        self.refused(self.declaration(), self.duplicate(approved=True), "2 approved transformers match")

    def test_an_unapproved_duplicate_is_not_a_candidate(self):
        out = self.succeeds(self.declaration(), self.duplicate(approved=False))
        self.assertTrue(out["resolution"]["conversion"]["profile"].endswith("temperature-fahrenheit-to-celsius/1.0.0"))


def replace(path, old, new):
    text = path.read_text(encoding="utf-8")
    assert old in text, old
    path.write_text(text.replace(old, new, 1), encoding="utf-8")


if __name__ == "__main__":
    unittest.main()
