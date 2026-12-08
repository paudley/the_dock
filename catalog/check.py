"""Check the catalog DataBooks, their shapes, fixtures and the Lua transformer.

Run from this directory with `uv run --locked check.py`. The check reads the files
as bytes, so the digests it compares are the ones a reader of the published
documents would compute. It covers the local contract only: a Rust host or a
catalog service has its own checks.
"""

import hashlib
import re
import sys
from pathlib import Path

import purrdf
from lupa.lua54 import LuaRuntime

HERE = Path(__file__).resolve().parent
DOCK = "https://the-dock.example/ns#"
RECOGNISED_TYPES = {"databook", "transformer-library", "processor-registry"}
REQUIRED = ("id", "title", "type", "version", "created")
BLOCK = re.compile(r"^```([\w-]+)\n((?:<!-- databook:[\w-]+: .*? -->\n)+)(.*?)^```$", re.M | re.S)
COMMENT = re.compile(r"<!-- databook:([\w-]+): (.*?) -->")


class Book:
    """A DataBook read from disk: its bytes, its header lines and its blocks."""

    def __init__(self, path):
        self.path = path
        self.raw = path.read_bytes()
        start, header, body = self.raw.decode("utf-8").split("---\n", 2)
        if start:
            raise ValueError(f"{path.name}: content precedes the header")
        self.header = header
        self.body = body
        self.blocks = {}
        for language, comments, code in BLOCK.findall(body):
            meta = dict(COMMENT.findall(comments))
            name = meta.get("id")
            if name is None:
                raise ValueError(f"{path.name}: a {language} block has no databook:id")
            if name in self.blocks:
                raise ValueError(f"{path.name}: duplicate block {name}")
            self.blocks[name] = (language, meta, code)
        for key in REQUIRED:
            self.field(key)
        if self.field("type") not in RECOGNISED_TYPES:
            raise ValueError(f"{path.name}: type {self.field('type')} is not a DataBook type")

    @property
    def digest(self):
        return "sha256:" + hashlib.sha256(self.raw).hexdigest()

    def field(self, key):
        match = re.search(rf"^{re.escape(key)}: (.+)$", self.header, re.M)
        if not match:
            raise ValueError(f"{self.path.name}: header has no {key}")
        return match.group(1).strip().strip('"')

    def block(self, name, language):
        actual, _, code = self.blocks[name]
        if actual != language:
            raise ValueError(f"{self.path.name}: block {name} is {actual}, not {language}")
        return code

    def lua(self, name):
        """Return the executable block's code and its digest.

        The digest covers the lines after the block's databook comment lines.
        """
        code = self.block(name, "lua")
        meta = self.blocks[name][1]
        if meta.get("executable") != "true" or not meta.get("runtime", "").startswith("lua"):
            raise ValueError(f"{self.path.name}: block {name} is not marked executable for Lua")
        return code, "sha256:" + hashlib.sha256(code.encode("utf-8")).hexdigest()


def ntriples(turtle):
    return "".join(f"{quad} .\n" for quad in purrdf.parse(turtle, purrdf.RdfFormat.TURTLE))


def validate(shapes, data):
    return purrdf.shapes.validate(shapes_ttl=shapes, data_nt=ntriples(data))


def paths(report):
    return sorted({result["path"].rsplit("#", 1)[-1].strip("<>") for result in report["results"]})


def describe(turtle):
    """Return the requirement's properties, with the interval's own properties inline."""
    terms = {}
    for quad in purrdf.parse(turtle, purrdf.RdfFormat.TURTLE):
        terms.setdefault(str(quad.subject), {})[str(quad.predicate).removeprefix(f"<{DOCK}").removesuffix(">")] = (
            str(quad.object)
        )
    (node,) = [t for t in terms.values() if "crate" in t]
    plain = lambda value: value.split('"^^')[0].strip('"')
    result = {k: plain(v) for k, v in node.items() if k != "interval"}
    result["interval"] = {k: plain(v) for k, v in terms[node["interval"]].items()}
    return result


def convert(book):
    """Load the transformer in a Lua environment that only has `string`."""
    code, _ = book.lua("convert")
    lua = LuaRuntime(register_eval=False)
    load = lua.eval('function(s) return assert(load(s, "convert", "t", {string=string}))() end')
    return load(code)


def check_catalog(catalog, profiles):
    entries = catalog.block("entries", "turtle")
    graph = purrdf.parse(entries, purrdf.RdfFormat.TURTLE)
    values = {}
    for quad in graph:
        values.setdefault(str(quad.subject), {}).setdefault(str(quad.predicate), []).append(str(quad.object))

    def one(subject, predicate):
        found = values[subject][f"<{DOCK}{predicate}>"]
        if len(found) != 1:
            raise AssertionError(f"{subject} has {len(found)} values for {predicate}")
        return found[0].strip('"').split('"^^')[0].strip('"')

    listed = values[f"<{catalog.field('id')}>"][f"<{DOCK}entry>"]
    assert len(listed) == len(profiles), "the catalog must list every profile exactly once"
    for book in profiles:
        iri = book.field("id")
        assert f"<{iri}>" in listed, f"{iri} is not listed"
        assert one(f"<{iri}>", "version") == book.field("version"), f"{iri} version differs"
        assert one(f"<{iri}>", "digest") == book.digest, f"{iri} digest differs"


def main():
    storage = Book(HERE / "profiles/storage-requirement-v1.databook.md")
    transformer = Book(HERE / "profiles/temperature-fahrenheit-to-celsius-v1.databook.md")
    fixture = Book(HERE / "fixtures/bacon-crate.databook.md")
    missing = Book(HERE / "fixtures/bacon-crate-missing-unit.databook.md")
    if "--digests" in sys.argv:
        for book in (storage, transformer):
            print(book.field("id"), book.digest)
        print("convert", transformer.lua("convert")[1])
        return

    catalog_book = Book(HERE / "catalog.databook.md")
    check_catalog(catalog_book, [storage, transformer])

    # Every shape a header lists must be defined in a shacl block of one of these books.
    defined = {
        name
        for book in (storage, transformer)
        for language, _, code in book.blocks.values()
        if language == "shacl"
        for name in re.findall(r"^dock:(\w+) a sh:NodeShape", code, re.M)
    }
    for book in (catalog_book, storage, transformer, fixture, missing):
        listed = re.findall(r"^  - " + re.escape(DOCK) + r"(\w+)$", book.header.split("process:")[0], re.M)
        assert set(listed) <= defined, f"{book.path.name}: undefined shapes {set(listed) - defined}"

    shapes = storage.block("shapes", "shacl")
    requirement = fixture.block("requirement", "turtle")
    assert validate(shapes, requirement)["conforms"], "the Fahrenheit fixture must conform"
    report = validate(shapes, missing.block("requirement", "turtle"))
    assert not report["conforms"] and paths(report) == ["temperatureUnit"], paths(report)
    assert validate(shapes, storage.block("worked-example", "turtle"))["conforms"]

    input_shape = transformer.block("input-shape", "shacl")
    output_shape = transformer.block("output-shape", "shacl")
    assert validate(input_shape, requirement)["conforms"], "input shape must accept the fixture"
    celsius = transformer.block("worked-example", "turtle")
    assert not validate(input_shape, celsius)["conforms"], "input shape must reject Celsius"
    assert validate(output_shape, celsius)["conforms"], "output shape must accept the example"
    assert not validate(output_shape, requirement)["conforms"], "output shape must reject Fahrenheit"
    assert validate(shapes, celsius)["conforms"], "the converted requirement is still a requirement"

    transform = convert(transformer)
    assert tuple(transform(32, 41)) == (0, 1, 5, 1), "32-41 F must be exactly 0-5 C"
    assert tuple(transform(33, 41)) == (5, 9, 5, 1), "33 F is 5/9 C and must stay a fraction"
    assert tuple(transform(-40, 212)) == (-40, 1, 100, 1)

    # The conversion keeps everything except the unit and the two bounds, and the
    # worked example's bounds are the ones the Lua block returns for the fixture.
    before, after = describe(requirement), describe(celsius)
    changed = {"temperatureUnit", "lowerBound", "upperBound"}
    assert {k: v for k, v in before.items() if k not in changed} == {
        k: v for k, v in after.items() if k not in changed
    }, "the conversion must preserve the crate, cargo, quantity and interval"
    assert before["interval"] == {"fromHour": "0", "toHour": "48"}
    ln, ld, hn, hd = transform(int(before["lowerBound"]), int(before["upperBound"]))
    assert (ld, hd) == (1, 1), "the fixture must convert to whole degrees"
    assert (after["lowerBound"], after["upperBound"]) == (str(ln), str(hn)), "example bounds differ from Lua"
    print("catalog checks passed")


if __name__ == "__main__":
    main()
