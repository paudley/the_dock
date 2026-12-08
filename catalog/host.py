"""Serve the profile catalog and its profile DataBooks over HTTP.

Run from this directory with `uv run --locked python host.py --port 8080`.

The namespace IRI `https://the-dock.example/catalog/...` is served at
`http://127.0.0.1:PORT/catalog/...`; the documents keep the namespace IRIs. The
service publishes the exact bytes of each file and nothing else. It does not
select or run transformers. Startup fails if a catalog entry is malformed, lists
a profile that is not on disk, or disagrees with the file about its version or
digest.
"""

import argparse
import hashlib
import re
import sys
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import purrdf

HERE = Path(__file__).resolve().parent
NAMESPACE = "https://the-dock.example"
DOCK = f"{NAMESPACE}/ns#"
ENTRY_SHAPE = f"""
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
@prefix dock: <{DOCK}> .

dock:EntryShape a sh:NodeShape ;
    sh:targetObjectsOf dock:entry ;
    sh:class dock:Profile ;
    sh:property [ sh:path dock:name ; sh:datatype xsd:string ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:version ; sh:datatype xsd:string ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:digest ; sh:datatype xsd:string ; sh:pattern "^sha256:[0-9a-f]{{64}}$" ;
                  sh:minCount 1 ; sh:maxCount 1 ] .
"""
ENTRIES = re.compile(r"^```turtle\n<!-- databook:id: entries -->\n(?:<!-- databook:[\w-]+: .*? -->\n)*(.*?)^```$", re.M | re.S)


class StartupError(Exception):
    """The catalog or a profile on disk breaks the catalog contract."""


def header_field(raw, key, path):
    parts = raw.decode("utf-8").split("---\n", 2)
    if len(parts) < 3 or parts[0]:
        raise StartupError(f"{path.name}: no YAML header")
    match = re.search(rf"^{key}: (.+)$", parts[1], re.M)
    if not match:
        raise StartupError(f"{path.name}: header has no {key}")
    return match.group(1).strip().strip('"')


def iri_path(iri):
    if iri != f"{NAMESPACE}/catalog" and not iri.startswith(f"{NAMESPACE}/catalog/"):
        raise StartupError(f"{iri} is outside {NAMESPACE}/catalog")
    return iri.removeprefix(NAMESPACE)


def read(path):
    try:
        return path.read_bytes()
    except OSError as error:
        raise StartupError(f"cannot read {path}: {error.strerror}") from error


def load(root):
    """Return a dict of served path to file bytes, after checking every entry."""
    catalog_path = root / "catalog.databook.md"
    catalog = read(catalog_path)
    catalog_iri = header_field(catalog, "id", catalog_path)
    block = ENTRIES.search(catalog.decode("utf-8"))
    if block is None:
        raise StartupError(f"{catalog_path.name} has no turtle block with id entries")
    try:
        quads = list(purrdf.parse(block.group(1), purrdf.RdfFormat.TURTLE))
    except ValueError as error:
        raise StartupError(f"{catalog_path.name}: the entries block is not valid Turtle: {error}") from error
    report = purrdf.shapes.validate(shapes_ttl=ENTRY_SHAPE, data_nt="".join(f"{quad} .\n" for quad in quads))
    if not report["conforms"]:
        raise StartupError(f"{catalog_path.name}: catalog entries are malformed: {report['results']}")

    values = {}
    for quad in quads:
        values.setdefault(str(quad.subject), {}).setdefault(str(quad.predicate), []).append(
            str(quad.object).split('"^^')[0].strip('"')
        )
    listed = [v.strip("<>") for v in values.get(f"<{catalog_iri}>", {}).get(f"<{DOCK}entry>", [])]
    if not listed:
        raise StartupError(f"{catalog_iri} lists no entries")

    on_disk = {}
    for path in sorted((root / "profiles").glob("*.databook.md")):
        raw = read(path)
        iri = header_field(raw, "id", path)
        if iri in on_disk:
            raise StartupError(f"{on_disk[iri][0].name} and {path.name} both have id {iri}")
        on_disk[iri] = (path, raw)

    served = {iri_path(catalog_iri): catalog}
    for iri in listed:
        if iri not in on_disk:
            raise StartupError(f"{iri} is listed but no file in profiles/ has that id")
        path, raw = on_disk[iri]
        entry = values.get(f"<{iri}>", {})

        def one(term):
            found = entry.get(f"<{DOCK}{term}>", [])
            if len(found) != 1:
                raise StartupError(f"{iri}: the entry has {len(found)} values for {term}, not one")
            return found[0]

        name, version, digest = one("name"), one("version"), one("digest")
        if not iri.endswith(f"/profiles/{name}/{version}"):
            raise StartupError(f"{iri}: the IRI does not end in the entry's name {name} and version {version}")
        found = header_field(raw, "version", path)
        if found != version:
            raise StartupError(f"{iri}: {path.name} has version {found}, the catalog lists {version}")
        actual = "sha256:" + hashlib.sha256(raw).hexdigest()
        if actual != digest:
            raise StartupError(f"{iri}: {path.name} digest is {actual}, the catalog lists {digest}")
        served[iri_path(iri)] = raw
    return served


def handler(served):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.respond(send_body=True)

        def do_HEAD(self):
            self.respond(send_body=False)

        def respond(self, send_body):
            body = served.get(self.path)
            if body is None:
                status, content_type = HTTPStatus.NOT_FOUND, "text/plain; charset=utf-8"
                body = f"No catalog document at {self.path}\n".encode()
            else:
                status, content_type = HTTPStatus.OK, "text/markdown; charset=utf-8"
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if send_body:
                self.wfile.write(body)

    return Handler


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--port", type=int, required=True)
    args = parser.parse_args()
    try:
        served = load(HERE)
    except StartupError as error:
        sys.exit(f"host: {error}")
    server = ThreadingHTTPServer(("127.0.0.1", args.port), handler(served))
    for path in served:
        print(f"http://127.0.0.1:{args.port}{path}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
