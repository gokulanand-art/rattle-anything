# Building and testing

```sh
cargo build --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/vectors.py --check
python3 scripts/provenance.py --check
python3 scripts/third-party-licenses.py > /dev/null
```

The tests need Python 3.9 and Node 22.18, or newer ones, on a Unix system, and no Rattle: shell scripts stand in for
it. The real one is tested by `scripts/native-ci.sh`, which [docs/native-ci.md](docs/native-ci.md) explains.
Run it for a change to `native/`, the generated files, the gate or the examples. `scripts/mcp-clients.sh`
connects other MCP clients to the server; run it for a change to `src/mcp.rs`.

## Rules

- Do not weaken a check to make something pass. A new way to fool the gate needs a test that tries it.
- Say what was measured or proved, at which commit, and what was not.
- Code from elsewhere comes with its licence, an entry in [NOTICE](NOTICE) and one in
  [docs/provenance.md](docs/provenance.md). Every new file needs a row in `docs/provenance.tsv`.
- Write generated files with the tool (`refresh`, `scripts/vectors.py`), never by hand.

By contributing you agree that your work is under the [MIT licence](LICENSE).
