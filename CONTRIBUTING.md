# Contributing to The Dock

A useful contribution starts with a question someone at the dock could ask. For example, can a museum authorize a loan while its crate is still held for inspection? A good scenario gives the reader a way to see which actor answered, what evidence they had, and which state changed.

## Choose where to work

| Change | Start here | How to check it |
|---|---|---|
| Add a voyage or handling incident | [Scenario grammar and examples](scenarios/README.md) | Recreate a fresh run and execute the script. Add an `expect` for the fact the example is meant to establish. |
| Change a cargo requirement | [North Sea template](templates/north-sea.json) and [guest operations](guests) | Compile the inputs, recreate the run and compare the old and new receipts. |
| Change a port decision or package format | [Host and trust model](docs/runtime.md) and [source](src) | Exercise the real CLI and both port processes. For a behavior change, add or extend the matching case in the voyage exercise. |
| Add or change a catalog profile | [Profile catalog](docs/catalog.md) and [catalog](catalog) | From `catalog`, run `uv run --locked check.py` with Python 3.13 or newer and uv. Update the profile digest in the catalog entry. |
| Improve a workshop or talk | [Workshop](docs/workshop.md) and [presenter’s guide](docs/presenting.md) | Run the changed commands from the checkout root and check that the named receipt contains the evidence described. |

Use synthetic cargo, identities and valuations. Keep workstation originals, credentials and generated run directories on the operator’s machine. Link to the published article when discussing its model. [Inventory handling](docs/inventories.md) · [Article](https://patrickaudley.com/posts/executable-holons.html)

## Check the change

Use Linux, Rust 1.98 or newer with Cargo, rustfmt and Clippy, a native linker with a C compiler (the Lua runtime builds from vendored source), and Python 3. The voyage exercise uses the Python standard library and starts two loopback listeners. Build the CLI before passing its path to the exercise.

```sh
cargo fmt --check
cargo clippy --locked --bin dock -- -D warnings
cargo test --locked --bin dock
cargo build --locked --bin dock
python3 -B tests/voyage.py target/debug/dock
```

The catalog check is separate. It needs Python 3.13 or newer and uv. From the `catalog` directory, run `uv run --locked check.py` and `uv run --locked python test_host.py`. After building the CLI, run `uv run --locked python test_resolve.py` there to exercise `dock resolve` against the served catalog.

Open a pull request against `main`. Describe the behavior or teaching question, the files or scenarios that exercise it, and the checks you ran. For a bug report, include the revision, scenario, command and expected decision. Report security concerns privately. [Issues](https://github.com/paudley/the_dock/issues) · [Security policy](SECURITY.md) · [Community conduct](CODE_OF_CONDUCT.md)

## Licensing contributions

Contribute original code, examples and fixtures under the project’s three alternative software licenses and original documentation under CC BY 4.0. Identify the source and terms of third-party material so maintainers can review its use. [License and scope](LICENSE)
