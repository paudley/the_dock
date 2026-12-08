"""Check the catalog service from a separate client against a launched process.

Run from this directory with `uv run --locked python test_host.py`.
"""

import hashlib
import re
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
NAMESPACE = "https://the-dock.example"
FILES = {
    f"{NAMESPACE}/catalog/profiles/storage-requirement/1.0.0": "storage-requirement-v1",
    f"{NAMESPACE}/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0": "temperature-fahrenheit-to-celsius-v1",
}


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class HostTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.port = free_port()
        cls.process = subprocess.Popen(
            [sys.executable, str(HERE / "host.py"), "--port", str(cls.port)],
            cwd=HERE,
            stdout=subprocess.PIPE,
            text=True,
        )
        cls.addClassCleanup(cls.process.stdout.close)
        cls.addClassCleanup(cls.process.wait)
        cls.addClassCleanup(cls.process.terminate)
        # The host prints its first URL once it is listening; EOF means it failed to start.
        if not select.select([cls.process.stdout], [], [], 30)[0]:
            raise RuntimeError("host printed nothing within 30 seconds")
        if not cls.process.stdout.readline():
            raise RuntimeError(f"host exited with {cls.process.wait()}")

    def get(self, iri):
        url = iri.replace(NAMESPACE, f"http://127.0.0.1:{self.port}")
        with urllib.request.urlopen(url, timeout=10) as response:
            return response.read()

    def listed(self):
        catalog = self.get(f"{NAMESPACE}/catalog").decode("utf-8")
        return catalog, set(re.findall(rf"<({NAMESPACE}/catalog/profiles/[^>]+)>", catalog))

    def test_discovers_both_profiles_from_the_catalog(self):
        catalog, listed = self.listed()
        self.assertEqual(listed, set(FILES))
        for iri in listed:
            self.assertIn(f"id: {iri}\n".encode(), self.get(iri))

    def test_gets_are_byte_repeatable_and_match_the_digest(self):
        catalog, _ = self.listed()
        for iri, name in FILES.items():
            first, second = self.get(iri), self.get(iri)
            self.assertEqual(first, second)
            self.assertEqual(first, (HERE / "profiles" / f"{name}.databook.md").read_bytes())
            entry = catalog.split(f"<{iri}> a dock:Profile")[1].split(" .\n")[0]
            self.assertIn(f'dock:digest "sha256:{hashlib.sha256(first).hexdigest()}"', entry)

    def test_missing_version_is_404_with_a_reason(self):
        with self.assertRaises(urllib.error.HTTPError) as caught:
            self.get(f"{NAMESPACE}/catalog/profiles/storage-requirement/9.9.9")
        self.assertEqual(caught.exception.code, 404)
        self.assertIn(b"No catalog document", caught.exception.read())

    def test_head_matches_get_without_a_body(self):
        url = f"http://127.0.0.1:{self.port}/catalog"
        with urllib.request.urlopen(urllib.request.Request(url, method="HEAD"), timeout=10) as head:
            self.assertEqual(head.read(), b"")
            self.assertEqual(int(head.headers["Content-Length"]), len(self.get(f"{NAMESPACE}/catalog")))


def replace_once(path, old, new):
    text = path.read_text(encoding="utf-8")
    assert old in text, old
    path.write_text(text.replace(old, new, 1), encoding="utf-8")


STORAGE = "profiles/storage-requirement-v1.databook.md"
FAHRENHEIT = "profiles/temperature-fahrenheit-to-celsius-v1.databook.md"
STORAGE_ENTRY = "<https://the-dock.example/catalog/profiles/storage-requirement/1.0.0>"
DEFECTS = {
    "an entry that is not typed as a profile": (
        "catalog.databook.md", f"{STORAGE_ENTRY} a dock:Profile , dock:StorageRequirementProfile ;",
        f"{STORAGE_ENTRY} a dock:StorageRequirementProfile ;", "catalog.databook.md"),
    "an entry with two versions": (
        "catalog.databook.md", '    dock:version "1.0.0" ;\n    dock:digest "sha256:9ba',
        '    dock:version "1.0.0" , "1.0.1" ;\n    dock:digest "sha256:9ba', "catalog.databook.md"),
    "an entry with no digest": (
        "catalog.databook.md", '    dock:digest "sha256:9ba02f61bc951f06c5a5df3a1f3cff00675c0d32162037e56a8f1d11fda6d51f" .',
        '    dock:name "storage-requirement" .', "catalog.databook.md"),
    "an entry that is never described": (
        "catalog.databook.md", "dock:entry <https://the-dock.example/catalog/profiles/storage-requirement/1.0.0> ,",
        "dock:entry <https://the-dock.example/catalog/profiles/storage-requirement/1.0.0> , <https://the-dock.example/catalog/profiles/ghost/1.0.0> ,",
        "ghost/1.0.0"),
    "a Turtle syntax error": ("catalog.databook.md", "dock:name", "dock:name ;;;;", "not valid Turtle"),
    "a profile with no header": (STORAGE, "---\n", "", "storage-requirement-v1.databook.md: no YAML header"),
    "a changed digest": (STORAGE, "How does", "How did", "digest is sha256"),
    "a changed version": (STORAGE, "version: 1.0.0", "version: 1.0.1", "has version 1.0.1"),
    "an IRI that disagrees with the entry version": (
        "catalog.databook.md", 'profiles/storage-requirement/1.0.0> a dock:Profile , dock:StorageRequirementProfile ;\n    dock:name "storage-requirement" ;\n    dock:version "1.0.0"',
        'profiles/storage-requirement/1.0.0> a dock:Profile , dock:StorageRequirementProfile ;\n    dock:name "storage-requirement" ;\n    dock:version "2.0.0"', "storage-requirement/1.0.0"),
}


class StartupFailureTest(unittest.TestCase):
    def launch(self, mutate):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shutil.copy(HERE / "host.py", root)
            shutil.copy(HERE / "catalog.databook.md", root)
            shutil.copytree(HERE / "profiles", root / "profiles")
            mutate(root)
            return subprocess.run(
                [sys.executable, str(root / "host.py"), "--port", str(free_port())],
                capture_output=True, text=True, timeout=60,
            )

    def assert_refused(self, result, message):
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertTrue(result.stderr.startswith("host: "), result.stderr)
        self.assertIn(message, result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_a_defect_stops_startup_with_a_message(self):
        for label, (name, old, new, message) in DEFECTS.items():
            with self.subTest(label):
                self.assert_refused(self.launch(lambda root: replace_once(root / name, old, new)), message)

    def test_missing_catalog_stops_startup(self):
        result = self.launch(lambda root: (root / "catalog.databook.md").unlink())
        self.assert_refused(result, "catalog.databook.md")

    def test_duplicate_profile_id_stops_startup(self):
        result = self.launch(lambda root: shutil.copy(root / STORAGE, root / "profiles/copy.databook.md"))
        self.assert_refused(result, "both have id")


if __name__ == "__main__":
    unittest.main()
