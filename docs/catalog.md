# Profile catalog

A shipper outside the Dock sends a crate of bacon with a DataBook that asks for 32–41 °F. The Dock works in whole degrees Celsius. Before it can ask whether its cold storage fits, it needs to read the shipper's declaration the way the shipper meant it and convert the range without changing its meaning. The catalog is the Dock's answer to the first half of that problem: where to find the profile that explains the declaration and the transformer that converts it, and how to be sure it found the same ones later.

The catalog, both profiles and the fixtures are DataBooks, which are Markdown documents with a YAML header and addressable blocks for shapes, data and code. [Kurt Cagle’s DataBook format reference](https://github.com/kurtcagle/databook/blob/27d014a5e69c3ccbde0a59fb5efc1feea86e7478/SPEC.md) supplies the conventions. The names, shapes and entries are proposals for this example. They are not a group specification. Every shipper, crate and quantity is fictional.

## Who does what

The example keeps four roles apart. Each answers a different question, and none of them can answer another's.

| Role | Question it answers | What it does not decide |
|---|---|---|
| Shipper | What does this crate need? | Whether a dock can meet the need, or which converter a dock trusts. |
| Profile publisher | What do these terms mean, and what does this conversion keep? | Whether any crate is accepted. A catalog entry marked approved says the publisher offers the transformer. A host applies its own policy. |
| Catalog service | Which bytes belong to this IRI and version? | Which transformer applies, whether to run it or whether to admit a crate. |
| Receiving dock | Does this declaration match a profile, did the conversion hold, and can its storage meet the result? | What the shipper meant beyond what the profile captured. |

The catalog service belongs with the publisher's side of that table. The receiving dock fetches from it as one more outside party and keeps the selection, execution and admission decisions for itself. The repository holds all four roles so a reader can follow one exchange end to end. A deployment could place each role under a different organization without changing the documents. The Dock's use of the catalog is `dock resolve`, described under [Resolve a declaration](#resolve-a-declaration), and the `arrive-foreign` action, described under [Arrive from a DataBook](#arrive-from-a-databook). The first covers the receiving dock's column of the table without writing anything. The second admits a crate on that result and signs what it decided.

## What the exercise tests

The example is also a way to find where a draft DataBook, catalog or receipt convention fails when a real host has to use it. The formats are different on purpose. GTS carries signed, replayable history in a binary package. A DataBook is a document a person reads, with addressable blocks. A normative specification that covers both, and possibly OKF alongside them, has to say what crosses between them. A DataBook declaration arrives at the Dock and a signed GTS receipt answers it. The example does not exercise OKF.

### Exercised by the files

| Question | How the files put it |
|---|---|
| Is a unit part of a value? | A bound with no unit fails the shapes, and the conversion contract has no input it could guess from. |
| Where does exactness live? | The Lua block returns reduced fractions. A result such as 5/9 °C stays visible, and the output shape accepts only whole degrees. |
| What identifies a profile? | The catalog entry lists the version and the SHA-256 of the document bytes. |
| What does a runnable block need to declare? | The block carries `databook:executable: true` and a `databook:runtime`, and the check refuses a block without both. |
| What does "approved" mean? | A catalog entry can say a version is approved. Beyond the selection condition in the transformer profile, the files do not say what a host must do with that. |

### Answered by the Dock's resolution

| Question | What `dock resolve` does |
|---|---|
| How does an identifier become a location? | The host is configured with the catalog IRI and a base URL. An IRI that starts with the catalog IRI's origin is fetched from the base followed by the rest of the IRI. Any other IRI is refused. The documents and the result keep the namespace IRIs, so a receipt can cite an IRI and not a location. |
| What identifies the code that ran? | The profile digest covers the document and the block digest covers the text that ran. The result carries both, with the profile IRI and version, for a receipt to cite. |
| What does "approved" mean to a host? | The Dock selects only transformers that the catalog marks approved, and it requires exactly one match. It runs the block under that standing policy: the profile bytes match the catalog's digest, the block is marked executable for Lua, and the block runs with only `string`. |

### Answered by the arrival receipt

| Question | What the receipt does |
|---|---|
| What does a receipt cite from a DataBook? | The receipt records the declaration's `id`, its digest and the crate IRI it binds. The signed request in the same receipt carries the DataBook text, so the signed history alone holds the document the digest covers. |
| What does a declaration digest cover? | The digest is `sha256:` followed by the SHA-256 of the whole DataBook file's bytes, exactly as the shipper's file was read. It is not a block digest and does not survive a conversion that rewrites the header. |
| What does a second reader recover? | The `declared-*` fields hold what the shipper said and the `normalized-*`, `profile-*` and `block-digest` fields hold what the Dock calculated. [Read the arrival receipt](#read-the-arrival-receipt) |

### Still open

| Question | What a later change would settle |
|---|---|
| Does a digest survive a format round trip? | A digest over whole DataBook bytes changes if a conversion normalizes the header, even when the body bytes are unchanged. This is untested here. A profile may need to say which bytes a digest covers. |

## Arrive from a DataBook

`arrive-foreign` takes a crate that has never been registered in the run. The shipper's declaration DataBook is the only description of it. The action reads the declaration, normalizes it through the catalog, assesses it against a chosen cold-storage container and registers the crate only if every step succeeds.

The shipper `sender-northfield` is in the North Sea template with an `authority` label, `https://northfield-provisions.example/crates/`. It binds a crate ID to the declaration's crate IRI. The shipper may arrive `bacon-07` only with a declaration whose `dock:crate` is that label followed by `bacon-07`. Another shipper has no authority over foreign arrivals, and the shipper cannot present the same declaration under a different crate ID. These checks run before the catalog is consulted.

The port process, and not the signed request, knows the catalog. Start both ports with it, from the repository root with the catalog host running:

```sh
(cd catalog && uv run --locked python host.py --port 8080) &
dock compile
dock recreate north-sea --run arrive
dock start --run arrive --catalog https://the-dock.example/catalog --catalog-base http://127.0.0.1:8080
dock act --run arrive --port rotterdam --as sender-northfield --id arrive-bacon \
  arrive-foreign bacon-07 box-r market catalog/fixtures/bacon-crate.databook.md
```

The arguments are the cold-storage container, the consignee and the declaration file. The CLI reads the file and signs its bytes into the request, so the port never opens a path the sender names. `dock scenario foreign-arrival --run arrive` runs the arrival and then handles the new crate like a registered one: declaration, dispatch, export clearance, a bay, a lift and packing into `box-r`.

| Outcome | What happens |
|---|---|
| Accepted | The release is published for `bacon-07` from the first registered crate's guest, with `kg`, `low_c` and `high_c` taken from the normalized requirement. One signed receipt is its first decision. The crate waits in the Rotterdam warehouse like the template crates. |
| Refused: no authority, wrong crate IRI, missing unit, no or several approved transformers, a bound that is not a whole degree, an unavailable catalog, or a container whose guarantee does not fit within 0–5 °C | The command fails with the reason. Nothing is registered: `dock explain bacon-07` reports an unknown holon and the run's index is unchanged. |
| Repeated | The same signed command ID returns the recorded result. A new command ID with the same DataBook finds the crate by its recorded digest and appends no receipt, though the command ID is recorded in the run's index. A different DataBook for a registered crate is a conflict. The catalog is not consulted again. |

The release is signed with the run's publisher credential, which `recreate` copies into the run's `credentials` directory so that the origin port can publish it. The run is a teaching sandbox on one machine. A deployment would publish new releases from a separate service.

### Read the arrival receipt

```sh
dock explain bacon-07 --decision arrive-foreign --run arrive
crate=$(find runs/arrive/locations -name bacon-07.gts)
dock inspect "$crate" --trust runs/arrive/trust.json --json
```

The package moves between zones as the crate is handled, so `find` locates its current file. The first receipt in the history is the arrival. Its `evidence` holds these fields.

| Field | What it says | Whose statement |
|---|---|---|
| `declaration-digest`, `declaration-iri`, `declared-crate` | The whole-file digest, DataBook `id` and crate IRI of the declaration. The request's `command.databook` holds the same text. | The shipper's |
| `declared-requirement`, `declared-interval-hours` | `32..41 Fahrenheit` and `0..48` as written. | The shipper's |
| `catalog`, `profile`, `profile-version`, `profile-digest`, `transform` | The catalog IRI and the selected transformer profile, its version, the digest of its bytes and the named transform. | The Dock's selection |
| `block`, `block-digest` | The Lua block that ran and the digest of its text. | The Dock's selection |
| `normalized-requirement` | `0..5 Celsius`, the result of the block. | The Dock's calculation |
| `offered-container`, `offered-guarantee`, `assess-load`, `assess-load-guest` | The chosen box, its guarantee, the guest's call as `[required low, required high, offered low, offered high] => 0` and the crate whose guest answered. | The Dock's calculation |

The crate's current `state` repeats the compact subset that a reader of `dock inspect` without `--json` sees: `databook-digest`, `declared-unit`, `declared-low`, `declared-high`, `normalized-low-c`, `normalized-high-c`, `profile-version` and `block-digest`.

To check the chain: compute `sha256sum` of the declaration file and compare it with `declaration-digest`; fetch the profile named by `profile` and compare `sha256sum` with `profile-digest`; compute the block digest as described under [identifiers](#identifiers-and-what-they-recover) and compare it with `block-digest`. A declaration already in Celsius needs no conversion, so its receipt records `conversion` as `none; declared in Celsius` and no profile fields.

The catalog fetch, the SHACL checks and the Lua conversion run inside the port's request handling while it holds the run lock. Each catalog request is limited to 10 seconds, and a slow catalog delays other commands in the run for that long per request.

## Where the example departs from the DataBook reference

The documents follow the [format reference](https://github.com/kurtcagle/databook/blob/27d014a5e69c3ccbde0a59fb5efc1feea86e7478/SPEC.md) wherever it speaks: plain YAML frontmatter with the five required fields, `shacl` blocks listed in `shapes`, `databook:` comment lines for block metadata, a process stamp on authored documents and a `transformer-library` for the transform. These are the places where the example needs something the reference does not say, or where it differs from what the reference says. Each is a question for the specification.

| The reference | The example | Question |
|---|---|---|
| A named transform declares `build:inputType` and `build:outputType` as fence labels such as `turtle`. | Both ends of the Fahrenheit conversion are `turtle`, so the transform also names an input shape and an output shape. | Can a transform's contract refer to a shape, so that a Fahrenheit requirement and a Celsius requirement are different types? |
| A code block is display-only unless it sets `databook:executable: true`, and a runner must obtain explicit confirmation before it executes. The reference permits ordinary code labels such as `python` but does not name Lua. | The `convert` block is `lua` with `databook:executable: true` and `databook:runtime: lua>=5.4`. The Dock runs it unattended under a standing policy of an approved, digest-checked profile instead of interactive confirmation. | What can stand in for confirmation: an approved digest, a signed approval or both? The Dock uses the catalog's approval and the profile digest. Does the vocabulary need a `lua` label? |
| The core format has no document or block digest. `graph.triple_count` is its integrity field, and the encryption profile adds an `auth_tag` for encrypted blocks. | The catalog entry carries a SHA-256 of the whole file, and a receipt would cite a block digest. | Where does a digest live, and what bytes does it cover? A patch release that fixes prose changes the file digest. |
| The reference defines a manifest, a transformer library and a processor registry. | The catalog is a `databook` with a Turtle block of `dock:` terms that lists profiles a host can adopt. | Does the format need a catalog of adoptable profiles, or can the manifest or library serve? |
| A library names a transform by a fragment such as `#normalise-turtle`. A block is also addressed by a fragment. | The named transform is `#fahrenheit-to-celsius` and its code block is `#convert`. | Is a fragment a block identifier or an RDF node, and how does a reader tell? |
| An `id` should be dereferenceable. | The IRIs use the reserved `the-dock.example` namespace, and the Dock maps them to a location it is configured with. | The Dock takes the mapping from its own configuration, and the result cites the IRI. Where should a host learn it, and how does a reader of a receipt know which mapping applied? |

## What is published

| Document | What a reader finds |
|---|---|
| [Catalog](../catalog/catalog.databook.md) | A list of profile entries, each with a version, a digest and, for a transformer, an approval. |
| [Storage requirement profile](../catalog/profiles/storage-requirement-v1.databook.md) | How a crate states its cargo, quantity, temperature range and interval, with SHACL shapes and a worked example. |
| [Fahrenheit-to-Celsius profile](../catalog/profiles/temperature-fahrenheit-to-celsius-v1.databook.md) | What the conversion accepts, returns and preserves, and the Lua block that performs it. |
| [Bacon crate declaration](../catalog/fixtures/bacon-crate.databook.md) | The shipper's declaration of 32–41 °F for 48 hours, using the storage profile. |
| [Declaration without a unit](../catalog/fixtures/bacon-crate-missing-unit.databook.md) | The same declaration with no `temperatureUnit`, which the shapes reject. |

## Identifiers and what they recover

Every document has an IRI in its header `id`. A profile IRI includes its version, so the version in the IRI and the `version` field agree. The catalog's own IRI is the one a Dock is to be given.

| What a decision receipt is to cite | Where it comes from | What a reader recovers |
|---|---|---|
| Catalog IRI | The configured catalog address | The list of entries in force when the Dock looked. |
| Profile IRI and version | The catalog entry | The profile document for that version. |
| Profile digest | The catalog entry's `digest` | Assurance that the fetched bytes are the ones the catalog listed. |
| Block name | The `dock:implementation` property of the transform in the transformer profile's `contract` block | The `convert` block inside the transformer profile. |
| Block digest | Computed by the host when it loads the block | The exact Lua text that ran. |

A profile digest is `sha256:` followed by the SHA-256 of the DataBook file's bytes. A block digest covers the lines after the block's `databook:` comment lines and before the closing fence, joined by line feeds and ending with a line feed. A host that runs the block computes this digest, and `dock resolve` reports it. A receipt that cites it is meant to let a second reader confirm that the code they read is the code that ran. No receipt does this yet.

## Recover a profile and check it

1. Fetch the catalog and find the entry for the profile version that a decision receipt cites.
2. Fetch the profile at its IRI and compute `sha256sum` over the bytes. Compare it with the entry's `digest`.
3. Read the profile for its explanation, shapes and worked example. For the transformer, read the `convert` block and compute its digest.

The `catalog` directory contains the canonical bytes for these documents. Its check reads them as bytes and verifies the catalog entries, the shapes against both fixtures, what the conversion preserves and the exact results of the Lua block. It needs Python 3.13 or newer and [uv](https://docs.astral.sh/uv/).

```sh
cd catalog
uv run --locked check.py
```

The catalog host serves the catalog and both profiles from the same files. It publishes profiles only. It does not select or run a transformer. The namespace IRI `https://the-dock.example/catalog/...` is served at `http://127.0.0.1:PORT/catalog/...`, and the documents keep the namespace IRIs. The host returns the exact file bytes, so a reader can compare them with the catalog's digest. At startup it validates the entries with PurRDF and exits with an error if a listed profile is missing, its digest differs from the bytes on disk, or its version differs from the entry. A request for a document that is not published gets a 404 with a text reason.

```sh
cd catalog
uv run --locked python host.py --port 8080
uv run --locked python test_host.py
```

The test launches the host on a free port and fetches both profiles from a separate client. It checks that two requests return identical bytes, equal to the file and to the catalog digest, and that a missing version returns 404.

The check fails if a digest in the catalog no longer matches its profile. After you edit a profile on purpose, run `uv run --locked check.py --digests` and copy the new profile digest into the catalog entry.

## Resolve a declaration

`dock resolve` reads a declaration DataBook and prints the requirement in whole degrees Celsius. A declaration already in Celsius passes through and needs no catalog. Any other unit takes these steps.

1. Read the one `dock:StorageRequirement` node from the declaration's `requirement` block. A node with no `temperatureUnit` stops here.
2. Fetch the catalog and the storage requirement profile. Check the profile against the catalog's digest, then validate the node against the profile's shapes.
3. Fetch each transformer profile the catalog marks approved, again checking its digest. A transform matches when its input type and `fromUnit` equal the node's explicit type and unit, its `toUnit` is Celsius, and the node conforms to its input shape.
4. Require exactly one match. No match and two matches are separate errors.
5. Check that the named block is a Lua block marked executable, then run it with the declared bounds. The runtime is Lua 5.4 with only `string` in scope, no `os`, `io`, `package`, `debug`, `load` or `require`. The block must declare a `lua>=` runtime no newer than 5.4. The pattern functions `find`, `match`, `gmatch` and `gsub` are removed, because a C pattern match cannot be interrupted by the instruction limit. The other `string` functions remain. Lua instructions are limited to 1,000,000, and the live Lua heap may not grow more than 1 MiB above the bare interpreter. Time spent inside a remaining C `string` function is not otherwise limited, but none of them backtracks.
6. Accept the result only when both denominators are 1. Build the Celsius requirement from the declared one, so the crate, cargo, quantity and interval are unchanged, and validate it against the transformer's output shape and the storage shapes.

The catalog document itself has no digest, so the Dock trusts it exactly as served. Its profiles are checked against the digests it lists, and that list is only as trustworthy as the host. Use a trusted base such as loopback.

The catalog is served over plain HTTP at the configured base because the Dock carries no TLS stack. Pass the host's address as the base:

```sh
cd catalog
uv run --locked python host.py --port 8080 &
cd ..
target/debug/dock resolve catalog/fixtures/bacon-crate.databook.md \
  --catalog https://the-dock.example/catalog --catalog-base http://127.0.0.1:8080
```

With `--run NAME --container ID` in a generated run, the same command also runs the crate guest's `assess-load` against that container's guarantee, using the first registered crate's guest, and reports `admissible` or `temperature-guarantee-mismatch`. The JSON has `resolution.declared`, `resolution.requirement` and `resolution.conversion`. Inspect `conversion.version`, `conversion.profile_digest` and `conversion.block_digest` to see which profile and which Lua text produced the numbers.

| Failure | What the message names |
|---|---|
| No unit | The requirement node, with the instruction to go back to the shipper. |
| Catalog or profile unavailable | The IRI, the URL it mapped to and the HTTP status or transport error. |
| Profile bytes differ from the catalog | The expected and actual digests. |
| No approved match | The unit and how many approved transformers were considered. |
| Two approved matches | Each matching profile and transform. |
| A bound that is not a whole degree | The bound and its fraction, such as 5/9. The Dock does not round. |

`cd catalog && uv run --locked python test_resolve.py` runs each row against the catalog host after `cargo build --locked --bin dock`.

## Worked conversion

The bacon declaration states 32–41 °F. The transformer returns `0, 1, 5, 1`: the lower bound 0/1 and the upper bound 5/1. Both denominators are 1, so the Dock's requirement is 0–5 °C for the same crate, cargo, quantity and interval. A lower bound of 33 °F gives 5/9 °C. That falls between whole degrees, so the transformer profile requires the host to report the problem to the shipper and not to round the bound.

The declaration without a unit cannot be converted. The storage shapes report `temperatureUnit` as the missing property, and the receiving dock has to go back to the shipper.
