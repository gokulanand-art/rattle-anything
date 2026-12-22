# Known Limitations

> **Branch:** `remediation/security-reliability` (baseline `1257d65`)
> **Date:** 21 December 2026

## Architectural & Scope Limitations

1. **No automatic code translation:** Humans or agents write every Rattle port and contract.
2. **No host FFI / application bridge:** Ports execute only as standalone `driver@1` subprocesses; Python and Node applications cannot call them directly yet.
3. **No OS-level sandbox:** `record`, `add-cases`, `check-original`, `compile`, `diff`, `replay`, `search`, `mutate`, `verify`, `gate`, and `selftest` execute project code or compilers with the caller's full rights.
4. **Narrow formal-proof coverage:** Only two small integer functions (`clamp`, `middle`) and the native gate-decision core are formally proved in this repository. Loops, strings, lists, floats, recursion, and concurrency have no proved examples here.
5. **Exceptions cannot be faithfully ported:** Python/JS exceptions are recorded by `error_type` (message ignored), while generated Rattle drivers only emit `Protocol`/`UnknownFunction` and treat panics as `Aborted`.
6. **Restricted source subset:** Top-level, non-async, non-decorated, non-generic functions only; booleans, `i64`, `f64`, strings, unit, and flat lists of scalars. No dicts, sets, classes, default args, `*args`/`**kwargs`, or arbitrary-precision integers past `i64`.
7. **Trusted base & contract review:** Proofs rest on Anthropic's unaudited Rattle/AnTT research preview (pinned at `3237c149`), and only a human can confirm a written contract matches the original function's intent.

## Runtime, Protocol, and Tooling Limitations

- **Python `tuple` coercion:** `src/runtime/python.py` encodes `tuple` as JSON `list`, erasing the distinction from `list`.
- **Node `undefined` coercion:** `src/runtime/node.mjs` encodes `undefined` as `null` for `unit`/void interoperability.
- **Side-effect visibility:** Recording captures `stdout` and argument mutation (at return time); it does **not** capture `stderr`, temporary mutation+restoration, global-state changes, filesystem/clock/network calls inside helper functions, or C-extension writes.
- **Non-streaming driver stdin:** `src/driver.rs` and `src/runtime/node.mjs` read stdin into memory before processing lines.
- **No `fsync` on atomic writes:** `util::write_atomic()` prevents partial reads during concurrent access, not power-loss durability.
- **Gate double-compilation:** Default `gate()` runs `compile_dev()` in addition to `proof::verify()` so `compilation` and `behavior` evidence remain populated even if `proof::verify()` fails (matching `tests/gate.rs`).
- **Editable state files:** `rattle-state.json` and `gate-history.jsonl` are plain JSON/JSONL logs, not signed attestations.
- **Contract probe completeness:** `proof::trivial_bodies()` probes `0`/params (and `""`/`false`/`true`/`Vec::new()`), with no probe for `Type::Unit`. A contract like `result ≡ 1` or `result > 0` is not caught by those probes.
- **Mutation testing scope:** `src/mutants.rs` only mutates space-delimited binary operators, `true`/`false`, and integer literal `+1` inside function bodies.
- **Unbounded input generation distributions:** `src/inputs.rs` does not automatically draw `NaN`, `±Infinity`, NUL bytes, or escape-like literals (`\e`, `\c`) unless supplied explicitly.
- **Process-group kill boundary:** Grandchildren calling `setsid()` survive cancellation/timeouts (no PID namespaces/cgroups).
- **CI coverage:** GitHub Actions does not build Rattle or run real AnTT proofs. `Claude Desktop` is unverified; `OpenCode` was tested with a scripted model.
- **CLI exit code semantics:** `0` = `SUCCESS`/`PARTIAL`, `1` = `FAILED`/`BLOCKED`/`UNSUPPORTED`, `2` = fatal command error (preserved for backward compatibility with `tests/cli.rs`).
- **Benchmarks:** Measure unproved `-O3` builds only; Go was run in a separate Snap environment; the incremental rebuild probe is comment-only.

## Productization branch notes (`productization/mcp-usability`, baseline `8271621`)

- **`profile_workload` measures the original only:** Python uses `sys.setprofile`, Node uses `--cpu-prof` (no call counts). No port is timed and no speedup is promised. Runs under 300 ms are flagged and never yield `migrate-first`.
- **`capture_cases` is Python only:** Node workloads return `UNSUPPORTED`. It captures inputs only and re-asks the original through the recording path; dictionaries, objects, keyword arguments and non-JSON-like values are skipped.
- **Scratch `sitecustomize.py`:** During profiling/capture, a temporary `sitecustomize.py` is first on `PYTHONPATH`, shadowing any project one.
- **`go` starts no agent:** It stops at unported bodies/contracts and returns edits. It may compile/prove more than once per unit, and `complete_verified` still comes only from `run_gate`.
- **No whole-app or adapter capability yet:** `WHOLE_APPLICATION_ROADMAP.md` and `EXECUTION_ADAPTER_DESIGN.md` are designs only.
- **Hand-written MCP is a separate experiment:** `experiments/handwritten-mcp/` has no concurrency, cancellation, prompts or resources and is not part of the product build; rmcp is kept.

## v0.2 developer-experience branch notes (`productization/v0.2-developer-experience`)

- **Fixed in `ea09b96`:** `src/runtime/profile_python.py` is now thread-safe with exact special-float encoding, missing-local safety, and atomic report writes; `src/workload.rs` enforces a 64 MiB profile-file cap and guards `merge_node::inclusive()` against cyclic `.cpuprofile` graphs; `doctor` validates Python/Node versions and reports `capabilities`; `go` exposes `newly_generated`, warns on stale/untrusted overwrites, and reports `mutation_summary`/survivors transparently.
- **Mutation engine unchanged:** `src/mutants.rs` still mutates only space-delimited binary operators, `true`/`false`, and integer literal `+1` (no unary/return/guard/statement operators yet). The 2 surviving `clamp_rt` mutants are mathematically equivalent; see [MUTATION_ANALYSIS.md](MUTATION_ANALYSIS.md).
- **`examples/pricing/` host verification:** Verified end-to-end on a native Linux host at `efbeb79` with pinned Rattle (`3237c149`) and Bazel `9.3.1` (`analyze`, `profile`, `new`, `record`, `capture`, `compile`, `replay`, `mutate` 9/9 noticed, `verify`, `gate` `complete verified: true`, `report`, and `go` for `shipping_fee`, after fixing `pos N` contract literals and `src/proof.rs::open_goal()` underscore handling in `efbeb79`). `quote_summary` remains replay-only, and no generated `rattle-anything/` unit is committed inside `examples/pricing/`. Proofs remain limited to the written contract under Rattle's trusted base, not intent equivalence, unbounded Python integers, or stack/memory exhaustion.
