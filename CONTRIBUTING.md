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
connects other MCP clients to the server; run it for a change to `src/mcp/`, `src/prompts.rs` or
`src/resources.rs`. A change to a tool also needs [docs/MCP.md](docs/MCP.md), which a test holds to the
server.

## Rules

- Do not weaken a check to make something pass. A new way to fool the gate needs a test that tries it.
- Say what was measured or proved, at which commit, and what was not.
- Code from elsewhere comes with its licence, an entry in [NOTICE](NOTICE) and one in
  [docs/provenance.md](docs/provenance.md). Every new file needs a rule in `scripts/provenance.py` and a row in
  `docs/provenance.tsv`. The script writes the table and needs a clone of the fork for its line counts; without
  one, add the row by hand with `-` for the three counts.
- A file without a notice of its own is under this repository's [LICENSE](LICENSE). One with code from
  elsewhere names its author and licence in the file.
- Write generated files with the tool (`refresh`, `scripts/vectors.py`), never by hand. The figures in `docs/assets/`
  come from `scripts/readme-assets.py`, and its `--check` says whether they still fit the results they show.
  The logo comes from `scripts/logo.py`.
- Never edit `benchmarks/results/raw/`. Take local paths out of a new log with `benchmarks/sanitize.py`. `benchmarks/analyze.py` makes the rest from it, for one log at a time.

By contributing you agree that your work is under the [MIT licence](LICENSE).
