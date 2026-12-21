# Migration orchestration design (`go`)

> Branch: `productization/mcp-usability`, baseline `8271621` (21 December 2026).
> Implementation: `commands::go` in `src/commands.rs`; MCP tool `go`; CLI `rattle-anything go`.

## 1. Goal

Give an agent or person one resumable entry point that coordinates the existing operations in the correct
order and reports evidence per category, without duplicating any migration rule. Every step calls the same
application function that the command line uses (`commands::analyze`, `plan`, `new`, `record`, `compile`,
`replay`, `verify`, `gate`; `experiments::mutate`; `inspect::report`). The gate verdict still comes only from
the native core.

## 2. Rust Anything `go` mapped to Rattle Anything

| Rust Anything `go` step | Rattle Anything step | Implemented in `go`? |
| --- | --- | --- |
| `profile` workload, pick hot function | `profile_workload` tool / `go` assumes units come from `plan` | Profiling is its own tool; `go` uses `plan` |
| `analyze` (whole app, dependencies) | `analyze_project`, `plan_migration` | Yes |
| `bridge` crate + bindings | `generate_unit`: Rattle unit with driver, no bindings | Yes, for proposed units |
| `record` generated + test calls | `record_original` (default 200 cases) | Yes; real-call capture is `capture_cases` |
| Agent writes `src/port.rs` | Agent or person uses `write_port`/`set_contract` | No agent started; `go` stops and names edits |
| `build` | `compile_unit` | Yes |
| `diff` / fuzz | `replay_unit` (recorded + unseen), `search_differences` | Yes, replay; search stays a separate tool |
| `gate` | `verify_proofs` then `run_gate` | Yes |
| `mutate` (optional) | `mutate_port` | Optional flag `mutate` (default false) |
| `bench` and `enable` | Not possible without an execution bridge | No; reported as a limit |
| `report` | `project_report` | Yes, Markdown included in `result.report` |
| Continue finished steps | Safe re-run: existing units are reused, trusted recordings kept | Yes |

## 3. Behavior

`go(path, require_proof = true, mutate = false)`:

1. **Single unit or project.** If `path/rattle-anything.json` exists, the folder is one unit. Otherwise it is a
   project folder. A file is refused with `invalid_arguments`.
2. **Analyze and plan** (project mode). Both results are logged as steps.
3. **Generate missing units** from `plan.units` by calling `commands::new`. Existing units are never replaced;
   `plan` already leaves them out. A generation that fails or is blocked is logged and makes the overall
   verdict `FAILED`/`BLOCKED`, even if other units succeed.
4. **Discover units** with `progress::units`. If there are none, return `UNSUPPORTED` `nothing_to_migrate`.
5. **Per unit**, in sorted folder order:
   - If the recording is missing, untrusted or stale, call `commands::record` with default options.
   - For a unit bound to proofs, check `proof::layout_problems`. If generated files are stale or edited, call
     `commands::refresh` (which never changes the port) and reload the unit; a failed refresh stops that unit.
   - Check `progress::open` (unported bodies and contract problems). If anything is open, log
     `awaiting-author:<crate>`, add exact edits to `next`, and move on. No compile or gate is attempted.
   - `compile_unit`; on `FAILED`/`BLOCKED`, log it and skip the rest of the unit. The unit status is
     `compile-failed` or `compile-blocked`.
   - `replay_unit` with the default held-out count (50).
   - If `mutate`, `mutate_port` with limit 20 and no proofs. This is reported, not a gate blocker: if mutation
     cannot run (for example `nothing_to_mutate`), the step records `UNSUPPORTED` and a warning, and the gate
     still runs.
   - If `require_proof` and replay passed, `verify_proofs`.
   - `run_gate` with `require_proof` and default held-out inputs. This is the only source of
     `complete_verified`.
6. **Report**: `project_report` Markdown for the folder is returned in `result.report`, not written to disk
   unless the caller uses `project_report`'s `out` argument.
7. **Verdict**: `SUCCESS` only if every discovered unit is `complete_verified` and no earlier step failed;
   `FAILED` if any step failed; `BLOCKED` if the only block is a missing toolchain (or another blocked
   prerequisite) and no unit waits for hand-written code; `PARTIAL` otherwise (for example a port waits for a
   human or agent). Failed steps are kept in `status`, `steps`, and `evidence`; the overall `error.code`
   names the first failure, preferring `FAILED` over `BLOCKED`.

## 4. Result shape (`rattle-anything/go@1`)

```json
{
  "schema": "rattle-anything/go@1",
  "path": "/project",
  "steps": [
    {"step": "analyze", "status": "SUCCESS", "code": null, "summary": "..."},
    {"step": "plan", "status": "PARTIAL", "code": null, "summary": "..."},
    {"step": "generate:larger_rt", "status": "PARTIAL", "code": null, "summary": "..."},
    {"step": "record:larger_rt", "status": "SUCCESS", "code": null, "summary": "..."},
    {"step": "awaiting-author:larger_rt", "status": "PARTIAL", "code": null, "summary": "..."},
    {"step": "report", "status": "PARTIAL", "code": null, "summary": "..."}
  ],
  "units": [
    {
      "unit": "/project/rattle-anything/larger_rt",
      "crate_name": "larger_rt",
      "functions": ["larger"],
      "status": "awaiting-author",
      "evidence": {"recorded": true, "compiled": null, "tested": null,
                   "mutated": null, "proved": null, "complete_verified": false},
      "blockers": ["`larger` is not ported", "contract of larger: no clause says anything"]
    }
  ],
  "evidence": {"generated": 1, "recorded": 1, "compiled": 0, "tested": 0,
               "mutated": 0, "proved": 0, "complete_verified": 0},
  "report": "<!-- Written by `rattle-anything report`. -->\n# Migration to Rattle\n..."
}
```

The top-level envelope keeps `evidence.compiled/tested/proved/complete_verified`; `go` never sets
`complete_verified` unless every unit's gate did. Compiled, tested, mutated and proved are counted separately.
Warnings always state that no execution bridge exists and that only `complete_verified` means a verified
migration.

## 5. Safety and limits

- Runs project code and the toolchain with the caller's rights; marked `Touches::Code`, hidden by
  `--read-only`, `openWorldHint` true.
- Never writes or edits a port or contract, never replaces an existing unit and never starts an agent.
- The unit lock is taken by each inner command, not held across the whole workflow, so cancellation and status
  calls are not deadlocked.
- `go` may compile and prove more than once per unit (compile, replay, verify, gate). The proofs reuse Rattle's
  cache, but the first proof can take minutes; clients should raise timeouts or run `verify` once in a terminal.
- `profile_workload` and `capture_cases` are separate tools: `go` does not run a workload, because the right
  workload and thresholds need a person or agent to choose.

## 6. Test evidence

`tests/mcp_workflow.rs` runs the real binary over MCP with `python3`. Without a Rattle toolchain it checks
generation, recording, `awaiting-author`, exact next edits, report inclusion, repeat-run safety, refusal of a
file path, and `compile-blocked` with overall `BLOCKED`/`toolchain_missing`. With the test suite's stand-in
toolchain it checks a full `compile -> replay -> mutate -> verify -> gate` run to `SUCCESS` with
`complete_verified`, a failing proof (`FAILED`/`gate_failed`), and refresh of stale generated files before
compiling. Those stand-in scripts test the orchestration, not Rattle: the real compiler and AnTT proof path
still needs the pinned native toolchain (see `docs/native-ci.md`).

On this host with the pinned Rattle compiler (revision `3237c1496bb7566637d2bacf51c67d8c984d4e56`, matching
the compiler SHA-256 in `native/rattle-toolchain.env`), `rattle-anything go` reached `SUCCESS` with
`complete_verified: 1` on a copy of `examples/python/rattle-anything/clamp_rt`: compile, replay (200 recorded,
100 unseen), verify and gate all passed. The same run with `--mutate` recorded `mutated: 1` and still reached
`complete_verified: 1`. The mutation step returned `PARTIAL` because some planted faults survived, which is
reported and does not block the gate.
