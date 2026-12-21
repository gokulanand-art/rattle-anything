# Workload profiling and real-call capture design

> Branch: `productization/mcp-usability`, baseline `8271621` (21 December 2026).
> Implementation: `src/workload.rs`, `src/runtime/profile_python.py`, `commands::profile_workload`,
> `commands::capture_cases`; MCP tools `profile_workload` and `capture_cases`.

## 1. Why a workload, and what may be claimed

Static analysis says whether a function *can* cross to Rattle. It cannot say whether moving it is worth the
work. A real workload supplies two facts: whether the function is called, and how much of the measured run is
spent in it.

Because there is no execution bridge, Rattle Anything cannot time a port inside a Python or Node caller. The
measurement is therefore of **the original run only**. Results never promise a speedup and never compare a
port's speed. The tool warnings say this on every call:

- "times measure the original workload only; no port was called and no speedup is promised"
- "timings are sampled by <profiler> and are approximate"

A run shorter than 300 ms is flagged, and no function is marked `migrate-first` from it.

## 2. Candidate categories

For each analyzed function `profile_workload` reports four independent facts and one recommendation:

| Field | Meaning |
| --- | --- |
| `can_migrate` | Analyzer plan is `prove` or `replay`: types and syntax can cross to a Rattle unit |
| `safe_to_migrate` | Analyzer plan is `prove`: no loop, no detected effects, integer/boolean shape that the current proof backend can attempt. It is still only "safe" in shape: a person must write and read the contract |
| `worth_migrating` | `can_migrate`, the workflow called it, `run_ms >= 300`, and its share of the run is at least `min_share` (default 0.05) |
| `recommendation` | `migrate-first` (worth it), `migrate` (can move, not shown hot here), `stay` (cannot move; `reason` says why) |

`measured` holds `calls`, `self_ms`, `inclusive_ms` and `share_of_run`, or `null` when the workload never
called the function. `measured_other` lists up to 10 hot functions that are not in the analyzed project (for
example the workload script itself), for transparency.

This separates the four questions in the request:

- **Can migrate**: `can_migrate`.
- **Safe to migrate**: `safe_to_migrate` (shape supports proof; no detected effects).
- **Worth migrating**: `worth_migrating` / `migrate-first` from measured workload share.
- **Should remain in the original language**: `stay`, with the analyzer's reason, either static or because the
  workload shows no value.

## 3. How measurement works

### Python

`src/runtime/profile_python.py` is written as `sitecustomize.py` into a temporary folder that is put first on
`PYTHONPATH` for the workload command. Each Python process (including subprocesses) installs `sys.setprofile`
(and `threading.setprofile` for threads started later), matches frames by real source path, function name and
first line against the analyzed functions, and records per function:

- call count;
- self time (total time minus time in tracked child functions);
- inclusive time.

Timings use `time.perf_counter()`. Results are written to `<pid>.json` at process exit and merged by the host.
Multiple processes are merged and flagged because their times may overlap. The profiler adds Python-level
overhead; absolute times are approximate, shares are relative to the measured run wall time. A Python that
does not load `sitecustomize` (`-I` or `-S`) writes no report, and that is reported as `FAILED` /
`workload_failed` instead of "no function was called".

### Node / TypeScript / JavaScript

The workload command is run with `node --cpu-prof --cpu-prof-dir <temp>`. The host parses `.cpuprofile` files,
builds inclusive hit counts from the node tree, maps `file://` URLs to canonical source paths, and matches
functions by name. CPU sampling gives no call counts (`calls` is `null`), and the warnings say so.

### Other runtimes

A workload command that does not start with a Python or Node program is refused with `UNSUPPORTED` and code
`unsupported_language`. No tool guesses at a profiler.

## 4. Real-world behaviour capture

`capture_cases(unit, workload, limit = 500, seconds = 60)` runs a Python workload or test suite with the same
`sitecustomize` mechanism. The unit must already have a trusted recording: run `record_original` first, because
the new inputs are added through `recording::add`, which refuses a missing or stale recording. The hook records
only the **arguments** passed to the unit's original functions. It does not trust or keep the workload's answers.

The host then:

1. Keeps only calls to functions of the unit.
2. Validates each input with the same type check that recordings use; calls that do not fit the unit's types
   are counted as `skipped_invalid`.
3. Deduplicates by `(fn, args)` and sorts deterministically.
4. Caps at `limit`.
5. Calls `recording::add`, which asks the original for each input and writes `cases.jsonl` and
   `recorded-from.json` atomically, including the new source fingerprints.

Consequences:

- The recording remains deterministic and checksummed; editing it still fails inspection.
- A changed original still makes the recording `untrusted_recording`.
- Answers always come from the existing original runner, not from the instrumented workload.
- Secret screening still applies because `recording::add` uses the same save path.
- Node capture is refused with `UNSUPPORTED` / `unsupported_language`; Node profiling still works.

`calls_seen` counts every call to the unit's functions that the profiler saw, including calls past the internal
cap (`limit * 4`, at most 20,000) kept to bound memory. When that cap cuts calls off, a warning says so and
`calls_kept` in the result holds the smaller number. If no valid input is captured, the result is `FAILED` with
code `nothing_captured`.

Both commands check their ranges on the command line and MCP alike: `seconds` is 1 to 600, `min_share` is a
finite number from 0 to 1, and `limit` is 1 to 5000.

## 5. Security and resource notes

- Both tools run the user's workload with the caller's rights; no OS sandbox. They are `Touches::Code`,
  hidden by `--read-only`, and marked `openWorldHint`.
- The scratch `sitecustomize.py` shadows any project `sitecustomize.py` during the run; this is a documented
  limit of the instrumentation approach.
- The workload has a timeout (`seconds`, default 60, max 600); on timeout the process group is ended.
- No network, no telemetry; only the named workload command runs.
- Works on an ordinary laptop: profiling adds no toolchain requirement, only the workload's own runtime.

## 6. Measured evidence

Manual smoke run on this host (Python 3.14.9, debug build):

| Run | Result |
| --- | --- |
| `pick.py` with `shade` (int), `words` (str), `clock` (reads clock) and a 30k-iteration workload | 67 ms run: 3 can migrate, 2 safe, 1 stay, 0 migrate-first; short-run warning |
| Same, 300k iterations | 369 ms run: `shade` measured 300,000 calls, 83.5 ms self/inclusive, 23% share, `migrate-first` |
| `capture_cases` on `larger_rt` with a 2-call script after 200 generated cases | 2 calls seen, 2 distinct, 2 added, recording 202 cases, still trusted |

Automated tests: `tests/mcp_workflow.rs` covers Python profiling (ranking, short workloads, unsupported
runtimes, a failing workload, a Python that skips `sitecustomize`, and argument ranges) and Python capture
(real inputs, invalid inputs skipped, nothing captured, stale-recording detection, Node refusal).
`tests/cli.rs` runs the `profile`, `capture` and `go` commands from the shell. Node profiling was checked by
hand on this host with Node 26.8.1; it is not part of the automated suite.

## 7. Limits

- Timing is only as good as the workload: a short or unrepresentative run misleads, hence the 300 ms and 5%
  thresholds and explicit warnings.
- Python `sys.setprofile` on C extensions sees only Python frames. Threads that existed before
  `sitecustomize` ran (only interpreter start-up threads in practice) are not profiled; threads started later
  are. Counters are updated under the GIL without a lock, so multithreaded runs are approximate.
- Node CPU profiles have no call counts and are sample-based; source mapping relies on Node's `file://` stack
  URLs.
- No measurement of a Rattle port is possible until the execution adapter exists (`EXECUTION_ADAPTER_DESIGN.md`).
- Capture records only top-level arguments that fit the supported JSON-like types; dictionaries, objects,
  keyword arguments, `*args` and class instances are skipped or fail the type check.
