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
- `profile_workload` / `profile`: measures a real Python workload under `sys.setprofile` or a Node workload
  under `--cpu-prof`, ranks analyzed functions (`can_migrate`, `safe_to_migrate`, `worth_migrating`, `stay`) and
  warns that times are of the original only; no port is timed and no speedup is promised.
- `capture_cases` / `capture`: adds real inputs from a Python workload or test suite through the existing
  recording path (the original is asked again), so checksums, fingerprints and stale-recording checks stay
  intact. Node capture is refused explicitly.
- `go` / `go`: runs analyze, plan, generate, record, then compile, replay, optionally mutate, verify, gate and
  report for a project or one unit; it starts no agent, stops where hand-written code is needed, and still
  relies on `run_gate` for `complete_verified`.
- The MCP server exposes 28 tools. A hand-written MCP prototype lives only as a separate experiment in
  `experiments/handwritten-mcp/`; the product server keeps `rmcp`.
- Design notes for workload profiling, orchestration, whole-application migration and the execution adapter
  are in `docs/`; whole-application migration and adapters are designs only.
- Every file has its origin in `docs/provenance.tsv`, which CI checks.
- `plan` says what a migration would take, `replay` compares a port as it is now, and `status` covers every unit
  in a folder and notices changes since the last gate.

- `plan` takes a file by its bare name, as in `plan a.py`. It answered `No such file or directory` before.
- `benchmarks/`: small programs in Rattle and five other languages. Unproved builds on one machine.

`clamp` and `middle` are proved. The other examples are replayed only.
