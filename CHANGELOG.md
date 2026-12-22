# Changelog

## 0.2.1 (unreleased)

Maintenance fixes from independent `v0.2.0` release smoke testing (merged via PR #4 at `9f57fa4`):

- **Invalid explicit `ANTT` override detection & diagnostics:** `doctor` now exits `1` (`Verdict::Blocked`,
  `complete: false`, `capabilities.prove_and_gate: false`) when `ANTT` is explicitly set to an invalid path,
  non-executable file, or directory, refusing `PATH` fallback and preserving `error.code = "toolchain_missing"`.
  Prints `fix:` instead of misleading `install:` instructions when Rattle and the native core are already present,
  and reports both `fix:` and `install:` when Rattle is missing and `ANTT` is invalid.
- **CLI `--json` replay-only warnings:** `new --prove --json` exposes `warnings` when non-empty while preserving
  all existing JSON fields and omitting `warnings` when empty (e.g., `--no-prove`).
- **CLI/MCP-neutral proof warning messages:** Warnings emitted by `new --prove` / MCP `generate_unit(prove=true)`
  for replay-only functions clarify that requesting proofs (`--prove` / `prove: true`) only lays out the scaffold
  and proves nothing, keeping `evidence.proved = null` and `evidence.complete_verified = false`.
- **Proof-versus-replay gate regression protection:** Added `compiled_replay_only_unit_with_prove_layout_fails_on_proof_requirement`
  verifying that a compiled, behavior-passing replay-only unit laid out for proofs still fails `gate` strictly on
  the proof requirement (`no meaningful contract`), plus expanded CLI and MCP regression tests (155 passing tests).
- **Improved Bazel installation instructions:** `docs/INSTALL.md` §4 quotes
  `export RATTLE_ANYTHING_RATTLE_HOME="$(realpath ../rattle)"`, documents external Rattle checkouts using
  `--override_module=rattle="$RATTLE_ANYTHING_RATTLE_HOME/rattle"` (without cloning into `../rattle`), and
  `docs/TROUBLESHOOTING.md` notes the same flag.
- **`ANTT=""` empty-string behavior & wording docs:** Documented that unset or empty `ANTT=""` falls back to
  `PATH` consistently with other optional binary overrides; aligned CLI `doctor` exit `1` wording vs MCP
  `toolchain_status` (`status: BLOCKED`); added `rm -rf rattle-anything/` cleanup note in `docs/QUICKSTART.md`.
- **`doctor` output alignment:** Aligned `rattle:` label output to column 13 to match `checkout:`, `bazel:`,
  `antt:`, `core:`, `std .rti:`, `python:`, and `node:`.

## 0.2.0 (2026-12-22)

Developer usability, profiler hardening, and transparent mutation reporting:

- `src/runtime/profile_python.py`: thread-safe profiling/capture state (`threading.Lock` and `(thread_id, frame_id)`
  keys), exact `math.isnan`/`math.isinf`/`math.copysign` float encoding (fixes `-0.0`), missing-local guard before
  capturing arguments, and atomic `<pid>.json` writes via `.tmp` + `os.replace`.
- `src/workload.rs`: 64 MiB cap before reading profiler JSON / `.cpuprofile` reports and cycle guard in
  `merge_node::inclusive()` to prevent stack overflow on cyclic `.cpuprofile` graphs.
- `doctor`: validates Python (`>= 3.9`) and Node (`>= 22.18`) versions, reports explicit `capabilities`, and points
  to `docs/INSTALL.md` when Rattle or the native core is unavailable.
- `go`: tracks `newly_generated` at top level (preserving `evidence` keys), warns loudly when refreshing stale or
  edited generated files or re-recording over `untrusted_recording`, and exposes structured `mutation` survivors and
  `mutation_summary` instead of hiding surviving faults.
- Added reproducible Python migration example in `examples/pricing/` (`shipping_fee`, `quote_summary`, workload,
  reference port `shipping_fee.rt`, `contracts.json`, and `README.md`; verified end-to-end on a native host with
  pinned Rattle `3237c149` after using `pos N` contract literals and fixing `open_goal()` underscore handling;
  `quote_summary` remains replay-only and no generated unit is committed).
- Added developer guides: `docs/INSTALL.md`, `docs/QUICKSTART.md`, `docs/TUTORIAL_PYTHON.md`,
  `docs/TROUBLESHOOTING.md`, and `docs/MUTATION_ANALYSIS.md`.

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
