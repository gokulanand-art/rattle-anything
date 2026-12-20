# Changelog

## 0.1.0-rc1 (not released)

The first version of RATTLE ANYTHING as a repository of its own.

- Finds Python and TypeScript functions that can move, records them, and generates a Rattle unit.
- Compares a port with the recording and with inputs that were not recorded.
- Proves contracts about the same executable that gave the answers.
- A native core in Rattle, proved, gives the verdict.
- The same operations for people and, over MCP, for agents: 25 tools on the official Rust SDK, each with a closed
  schema and one form of result that keeps tested and proved apart, plus 7 prompts, resources (guides, toolchain,
  unit and project views) and resource templates. `mcp` supports `--root` (folder confinement, also against links in a project) and `--read-only`.
  See docs/MCP.md.
- New CLI and MCP operations: `inspect`, `contracts`, `contract`, `cases`, `add-cases`, `check-original`,
  `search`, `mutate`, `evidence`, `history`, `report`, and `selftest`, plus per-unit `gate-history.jsonl`.
- Every file has its origin in `docs/provenance.tsv`, which CI checks.
- `plan` says what a migration would take, `replay` compares a port as it is now, and `status` covers every unit
  in a folder and notices changes since the last gate.

- `plan` takes a file by its bare name, as in `plan a.py`. It answered `No such file or directory` before.
- `benchmarks/`: small programs in Rattle and five other languages. Unproved builds on one machine.

`clamp` and `middle` are proved. The other examples are replayed only.
