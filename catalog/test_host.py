"""Check the catalog service from a separate client against a launched process.

Run from this directory with `uv run --locked python test_host.py`.
"""

import hashlib
import re
import socket
import subprocess
import sys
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


if __name__ == "__main__":
    unittest.main()
