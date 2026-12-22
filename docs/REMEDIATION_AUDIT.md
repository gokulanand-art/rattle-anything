# Rattle Anything — Security and Reliability Remediation Audit

> **Baseline commit:** `1257d651714838e5abc1604b493c3ab9abbc053d` (`1257d65`, `main`)
> **Remediation branch:** `remediation/security-reliability`
> **Audit date:** 21 December 2026
> **Environment constraint:** This Snap environment provides `python3` (`3.14.4`) and `go`, and does **not** provide `cargo`, `rustc`, `node`, or `bazel`. Python findings were reproduced directly by execution; Rust, TypeScript/Node, Bazel, and real Rattle/AnTT findings were verified by static source inspection and must be compiled and executed on a host with the full toolchain.

---

## Executive Summary

An independent review of `rattle-anything` at commit `1257d65` confirmed **23 actionable findings** across security/isolation (`SEC`), correctness/evidence integrity (`COR`), and reliability/maintainability (`REL`), plus **2 accepted architectural limitations** and **1 public-contract-preserving decision** (CLI exit code comment vs behavior).

Every finding below is mapped directly to its code path, reproduction, impact, severity, planned fix, and required regression tests.

---

## Phase A Findings — Security and Isolation

### SEC-01 — Symlinked directory traversal bypass in `job::unlinked`
- **Affected:** [src/job.rs](file:///home/administrator/Projects/rattle-anything-clean/src/job.rs#L130-L156), `unlinked()`
- **Vulnerable code:** `entry.file_type()` does not follow symlinks on Unix. When a unit contains a symlink to a directory *inside* `--root` (`kind.is_symlink()`), `allowed(&entry.path())?` succeeds and the loop does **not** recurse into it. Any symlink nested inside that directory pointing *outside* `--root` is never checked by `unlinked()`.
- **Reproduction:** Under `--root <R>`, create `<R>/outside_unit/src/secret.rt -> /etc/hostname`, and inside `<R>/unit` symlink `port -> <R>/outside_unit`. Call `Unit::load("<R>/unit")`. `allowed("<R>/unit/port")` resolves to `<R>/outside_unit` (inside `<R>`) and returns `Ok(())`, bypassing inspection of `secret.rt`.
- **Impact:** Partial bypass of MCP `--root` confinement for operations that walk or read unit files without re-checking every nested symlink.
- **Severity:** **High**
- **Remediation:** Track visited canonical directories (to prevent cycles) and recurse into symlinked directories that resolve inside `--root` so every nested symlink is checked with `allowed()`.
- **Regression tests:** `src/job.rs` unit test creating an in-root symlinked directory containing an out-of-root file symlink and a symlink cycle; verify out-of-root fails with `outside_roots` and cycles terminate safely.

### SEC-02 — Over-broad `bazel-*` symlink exemption at unit root
- **Affected:** [src/job.rs](file:///home/administrator/Projects/rattle-anything-clean/src/job.rs#L148-L151), `unlinked()`; [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs#L297-L302), `source_files()`
- **Vulnerable code:** `entry.file_name().to_string_lossy().starts_with("bazel-")` exempts *any* symlink whose name begins with `bazel-` at the unit root (e.g., `bazel-evil -> /etc/passwd`).
- **Reproduction:** Place symlink `<unit>/bazel-secret -> /etc/passwd` in a unit directory under `--root`. `unlinked()` ignores it.
- **Impact:** Allows arbitrary unit-root symlinks matching `bazel-*` to bypass `unlinked()`. Also `inspect::unit()` calls `proof::source_files()` which similarly skips any unit-root `bazel-*` symlink.
- **Severity:** **Medium**
- **Remediation:** Restrict the `bazel-*` exemption to Bazel's actual output links: `bazel-bin`, `bazel-out`, `bazel-testlogs`, and `bazel-<unit_dir_name>` (when present as symlinks). Also verify `baz-*` links pointing outside root aren't treated as project source files.
- **Regression tests:** Test that `bazel-evil -> /outside` is refused with `outside_roots` by `unlinked()` and flagged as unexpected in `source_files()`, while `bazel-bin` and `bazel-<unit_name>` continue to work.

### SEC-03 — Per-unit `flock` invalidated by atomic manifest replacement
- **Affected:** [src/commands.rs](file:///home/administrator/Projects/rattle-anything-clean/src/commands.rs#L82-L100), `hold()`; [src/inspect.rs](file:///home/administrator/Projects/rattle-anything-clean/src/inspect.rs#L409-L416), `set_contract()`
- **Vulnerable code:** `commands::open()` locks `dir.join("rattle-anything.json")`. `set_contract()` then overwrites `rattle-anything.json` via `util::write_atomic()` (temp file + `rename`), which replaces the inode. Process A holds a lock on the *unlinked* old inode while Process B opens and immediately locks the *new* inode during `scaffold::refresh()`.
- **Reproduction:** Start `set_contract()` on a unit concurrently with `refresh_unit` or `run_gate`. Both can hold locks on different inodes simultaneously and race on `contract/`, `driver/`, and `probe/`.
- **Impact:** Concurrent unit corruption, torn generated files, or races between proof verification and manifest writes.
- **Severity:** **High**
- **Remediation:** Lock a dedicated, never-replaced lockfile (`.rattle-anything.lock`) opened with `create(true).read(true).write(true)` (never unlinked or atomically renamed). Exclude `.rattle-anything.lock` from `proof::UNBUILT` and `progress::RESULTS` so it never breaks `layout_problems()` or `inputs_sha256()`. Check symlink refusal before opening the lockfile. Wait: check whether `unit/.rattle-anything.lock` would trigger `proof::source_files()` — yes, so add it to `UNBUILT` (and `RESULTS` + `.gitignore` template) OR put the lockfile in a per-unit hash path under the cache dir? Keeping `.rattle-anything.lock` inside the unit directory (added to `UNBUILT`, `RESULTS`, and `GITIGNORE`) is safest against symlink races only if checked with `O_NOFOLLOW` on Unix — wait, using `OpenOptionsExt::custom_flags(libc::O_NOFOLLOW)` on Unix guarantees the lockfile can never follow a symlink! Even better: verify whether `layout_problems` tests fail on committed examples without `.rattle-anything.lock` — they won't, because `UNBUILT` is an allowlist, not required!
- **Regression tests:** Concurrent thread test calling `set_contract` and `open()`/lock acquisition simultaneously verifying mutual exclusion across manifest inode replacement; verify `.rattle-anything.lock` is ignored by `layout_problems()` and `inputs_sha256()` and refused if symlinked.

### SEC-04 — Unsafe MCP default root selection
- **Affected:** [src/mcp/mod.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/mod.rs#L226-L248), `roots()`
- **Vulnerable code:** When `--root` is omitted, `roots()` only refuses `/` (`here.parent().is_none()`) and `$HOME`. Starting the server in `/tmp`, `/etc`, `/var`, `/usr`, `/proc`, `/sys`, `/dev`, `/boot`, `/root`, or `/lib` silently opens that entire system directory to MCP tools.
- **Reproduction:** Launch `rattle-anything mcp` with `cwd = /tmp` (or `/etc`) and no `--root`. Tools can access everything inside that directory.
- **Impact:** Overly broad default filesystem exposure when `--root` is omitted in system or shared temp directories.
- **Severity:** **Medium**
- **Remediation:** In addition to `/` and `$HOME`, refuse well-known system/shared roots (`/etc`, `/var`, `/usr`, `/bin`, `/sbin`, `/lib`, `/lib64`, `/boot`, `/proc`, `/sys`, `/dev`, `/root`, `/tmp`, and `std::env::temp_dir()`) when `--root` is not explicitly given. Explicit `--root DIR` still works (important for tests running in temp subdirs!).
- **Regression tests:** Unit test checking `roots()` refuses `/`, `$HOME`, `/tmp`, `/etc`, etc., when `named` is empty, while accepting explicit `--root` and ordinary project subdirectories.

### SEC-05 — Unbounded concurrent MCP tool calls
- **Affected:** [src/mcp/mod.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/mod.rs#L169-L173), [L280-L333](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/mod.rs#L280-L333), `Server::call_tool()`
- **Vulnerable code:** Every `call_tool` dispatches directly to `tokio::task::spawn_blocking` with no concurrency cap.
- **Reproduction:** Send 32+ simultaneous `tools/call` requests for heavy tools (`run_gate`, `compile_unit`, `search_differences`, `mutate_port`). All execute concurrently on Tokio's blocking pool (up to 512 threads).
- **Impact:** Local CPU, memory, disk, and Bazel-server exhaustion (DoS).
- **Severity:** **Medium**
- **Remediation:** Gate tool execution with a bounded `tokio::sync::Semaphore` (e.g., `MAX_CONCURRENT_TOOLS = 4`, configurable via `RATTLE_ANYTHING_MAX_CONCURRENT_TOOLS` or a sensible constant; keep cancellation responsive while waiting for a permit!). Separate lightweight read-only calls (`MAX_CONCURRENT_READS = 8`) or use one semaphore with cancellation-aware `tokio::select!` on `acquire_owned()` so cancelled waiters never run.
- **Regression tests:** Unit test verifying queued calls wait cleanly and respect `context.ct.cancelled()` while waiting for a permit, and do not deadlock.

### SEC-06 — Unbounded `cases`, `unseen_inputs`, and `limit` MCP arguments
- **Affected:** [src/mcp/tools.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/tools.rs#L72-L109), [L534-L539](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/tools.rs#L534-L539), [L580](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/tools.rs#L580), [L621](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/tools.rs#L621)
- **Vulnerable code:** `RecordArguments.cases`, `ReplayArguments.unseen_inputs`, and `GateArguments.unseen_inputs` accept any `u32` (including `0` for `cases` and `u32::MAX` for all three).
- **Reproduction:** Call `record_original` with `cases: 100000000` or `replay_unit` with `unseen_inputs: 4000000000`.
- **Impact:** Unbounded memory allocation and CPU hang (DoS). Note: `cases: 0` fails later with a confusing message.
- **Severity:** **Medium**
- **Remediation:** Enforce explicit upper bounds and schema ranges (using existing `within()` helper and `#[schemars(range(...))]`):
  - `RecordArguments.cases`: `1..=10_000` (default `200`)
  - `ReplayArguments.unseen_inputs`: `0..=5_000` (default `50`)
  - `GateArguments.unseen_inputs`: `0..=5_000` (default `50`)
  - `ProjectArguments.limit`: `1..=500` (default `50`)
  - `HistoryArguments.limit`: `1..=1_000` (default `20`)
  - `RecordingArguments.examples`: already `0..=20`
  - Also bound `RecordArguments.inputs` file size before reading (`read_inputs`) — e.g., refuse > 16 MiB.
  - Also check `driver.rs` / `original.rs` / `recording.rs`: keep limits generous so no legitimate workflow breaks.
- **Regression tests:** Schema and validation tests in `src/mcp/mod.rs` verifying out-of-range values are rejected with `invalid_arguments`.

### SEC-07 — Missing direct `job::allowed()` check for `project/` resources & `unlinked` symlink protection in `inspect::write` / `scaffold::refresh`
- **Affected:** [src/resources.rs](file:///home/administrator/Projects/rattle-anything-clean/src/resources.rs#L240-L245), [src/scaffold.rs](file:///home/administrator/Projects/rattle-anything-clean/src/scaffold.rs#L210-L226), [src/commands.rs](file:///home/administrator/Projects/rattle-anything-clean/src/commands.rs#L70-L76)
- **Vulnerable code:**
  - `resources::read` validates `job::allowed(&path)` explicitly for `kind == "unit"`, relying implicitly on downstream `commands::status` / `inspect::report` for `kind == "project"`. Checking it explicitly at the entry point makes confinement defense-in-depth.
  - `scaffold::refresh()` calls `old.is_dir()` (which follows symlinks!) before `std::fs::remove_dir_all(&old)`. If `contract`, `driver`, or `probe` is a symlink, `refresh` should explicitly refuse symlinks via `symlink_metadata()` rather than relying on `std::fs::remove_dir_all` behavior.
- **Impact:** Defense-in-depth gap on symlink handling in `refresh` and `resources::read`.
- **Severity:** **Low–Medium**
- **Remediation:** Add explicit `job::allowed(&path)` for both `unit` and `project` in `resources::read`; check `symlink_metadata()` for `contract`/`driver`/`probe` in `scaffold::refresh()` and refuse if any is a symlink.
- **Regression tests:** Test `resources::read` rejects `project/` URI outside `--root`, and `scaffold::refresh` refuses a symlinked `driver` directory.

### SEC-08 — `original::Scratch` & `process` cancellation / orphan note (no OS sandbox)
- **Affected:** [src/process.rs](file:///home/administrator/Projects/rattle-anything-clean/src/process.rs#L137-L145)
- **Details:** `kill_group(id)` sends `SIGKILL` to `-id`. If executed project code calls `setsid()` to escape its process group, it survives cancellation/timeout (inherent without PID namespaces/cgroups). `process::output_with_input` already closes after a 2s grace period if pipes stay open.
- **Severity:** **Accepted Limitation (Low in trusted-code model)** — documented clearly in `docs/SECURITY_REVIEW.md` and `docs/KNOWN_LIMITATIONS.md`.
- **Improvement:** Also guard `kill_group` against `id == 0` / `id <= 1` (`if id > 1`) as defense-in-depth so `kill(-0)` or `kill(-1)` is structurally impossible even in theory.

### SEC-09 — `secret_in` covers narrow env-var pattern and only `cases.jsonl`
- **Affected:** [src/recording.rs](file:///home/administrator/Projects/rattle-anything-clean/src/recording.rs#L269-L284)
- **Details:** Only checks 6 substrings (`TOKEN`, `PASSWORD`, `SECRET`, `CREDENTIAL`, `API_KEY`, `PRIVATE_KEY`) with value length ≥ 8. Misses common names like `AUTH`, `ACCESS_KEY`, `SESSION`, `COOKIE`, `BEARER`, `DSN`, `CERT`, `PASS`, `KEY`. Also checks `json.trim_matches('"')` against raw serialized JSON text.
- **Severity:** **Low–Medium**
- **Remediation:** Keep the existing list and broaden safely with `ACCESS_KEY`, `AUTH_KEY`, `BEARER`, `COOKIE`, `SESSION_ID`, `DSN`, `PASSPHRASE` (keeping length ≥ 8 to avoid noisy false positives on ordinary values).
- **Regression tests:** Unit test confirming secret values under new names are refused and not written to `cases.jsonl`.

---

## Phase B Findings — Correctness and Evidence Integrity

### COR-01 — `{"$num": ...}` inputs are not decoded in Python or Node runtimes (**REPRODUCED**)
- **Affected:** [src/runtime/python.py](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/python.py#L53-L61), [src/runtime/node.mjs](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/node.mjs#L53-L62)
- **Reproduced output (Python 3.14.4):**
  - `is_nan({"$num": "NaN"})` → `{"error": "must be real number, not dict", "error_type": "TypeError"}`
  - `show({"$num": "-0"})` → `{"ok": "dict"}`
- **Impact:** Custom test cases with `{"$num": "NaN"}`, `{"$num": "-0"}`, `{"$num": "Infinity"}`, or `{"$num": "-Infinity"}` pass `replay::float_of()` and reach the Rattle driver as actual floats, while Python/Node receive a raw `dict`/`object` — causing guaranteed false mismatches. Also `python.py` `before = json.dumps(args)` should handle decoded `NaN`/`Infinity` consistently (compare via a recursive value/type-preserving snapshot or custom repr helper instead of `json.dumps(args)` which produces non-strict JSON `NaN`, and in `node.mjs` distinguish `[null]` vs `[undefined]`).
- **Severity:** **High**
- **Remediation:** Add `decode()` helper in both `src/runtime/python.py` and `src/runtime/node.mjs` decoding `{"$num": "-0" | "NaN" | "Infinity" | "-Infinity"}` (and recursively inside lists), and preserve `-0.0` encoding explicitly in `python.py` (`math.copysign(1.0, value) < 0` for `value == 0.0` → `{"$num": "-0"}`) to match `node.mjs`.
- **Regression tests:** Python execution test verifying `NaN`, `Infinity`, `-Infinity`, `-0.0`, and nested list variants decode to real floats in Python and round-trip cleanly. Mirror in Rust unit test in `src/original.rs` (for both Python and Node when Node is present on host).

### COR-02 — `"-packages"` substring filter drops project source files from recording digests (**REPRODUCED**)
- **Affected:** [src/runtime/python.py](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/python.py#L97-L100)
- **Reproduced output (Python 3.14.4):** Running `src/runtime/python.py` on `<tmp>/my-packages/main.py` importing `helper.py` produced `{"loaded": []}` — **both** `main.py` and `helper.py` were dropped from `recorded-from.json`!
- **Impact:** Editing the original or its imported modules inside any directory containing the substring `-packages` will **not** invalidate the recording or trigger `untrusted_recording`.
- **Severity:** **High** (Evidence integrity bypass)
- **Remediation:** Replace `"-packages" not in p` with:
  1. Checking path prefix against `sysconfig.get_paths()` (`stdlib`, `platstdlib`, `purelib`, `platlib`) **plus** `site.getsitepackages()` and `site.getusersitepackages()` (guarded in `try/except`).
  2. Checking exact path *component* names (`"site-packages"` or `"dist-packages"`), never substring `"-packages"`.
  3. **Always** keeping `os.path.realpath(source)` in `own`.
- **Regression tests:** Directly test `my-packages/main.py` + `my-packages/helper.py` are both tracked in `loaded`, while `site-packages` / `dist-packages` / stdlib remain excluded.

### COR-03 — `outside_types` detection uses JSON substring match
- **Affected:** [src/recording.rs](file:///home/administrator/Projects/rattle-anything-clean/src/recording.rs#L220-L232)
- **Vulnerable code:** `if value.to_string().contains("\"$int\"") { continue; }`
- **Reproduction:** Declare a Python function returning `int`, but actually return the string `'{"$int": "not an int"}'`. `ask()` silently discards the case as `outside_types` instead of reporting a type-annotation mismatch error.
- **Impact:** Silently hides type errors in originals whose return value happens to contain `"$int"`.
- **Severity:** **Medium**
- **Remediation:** Write a structured recursive helper `has_big_int(value: &Value) -> bool` that checks only JSON objects with exact single key `"$int"` whose value is a string (or arrays containing one).
- **Regression tests:** Unit test asserting `json!("{\"$int\": \"x\"}")` returns `false`, while `json!({"$int": "123456789012345678901"})` and `json!([{"$int": "123456789012345678901"}])` return `true`.

### COR-04 — Weak contract clause validation in `proof::clause_problem`
- **Affected:** [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs#L68-L91)
- **Vulnerable code:**
  - Only rejects `{`, `}`, `\n`, `\r`, `?`, and `--`. Does **not** reject `/*`, `*/`, `{-`, `-}`, `//`, `;`, or control characters (`\0`).
  - `text.split(|c: char| !c.is_alphanumeric())` splits on `_`, so `my_result` falsely satisfies `"mentions result"`.
  - Also `text == "⊤"` only catches literal `"⊤"`, not `"⊤ ∧ ⊤"` or `"true"`.
- **Impact:** Malformed or comment-injected clauses can slip past host validation (and rely solely on Rattle/AnTT parser rejection), and clauses referencing `my_result` instead of `result` pass pre-check.
- **Severity:** **Medium**
- **Remediation:**
  - Reject `/*`, `*/`, `{-`, `-}`, `//`, `;`, `\0` (and other ASCII control chars).
  - Split identifiers with `|c: char| !c.is_alphanumeric() && c != '_'` so only the exact identifier `result` matches.
  - Also check stripped tautology tokens (`"true"` as sole clause in addition to `"⊤"`).
- **Regression tests:** Extend `contracts_that_say_nothing_are_refused` in `src/proof.rs` to test `my_result`, `/* x */`, `{- x -}`, `// x`, `;`, `\0`, and `"true"`.

### COR-05 — Batch timeout/cancellation/missing-binary amplification in `replay`
- **Affected:** [src/replay.rs](file:///home/administrator/Projects/rattle-anything-clean/src/replay.rs#L158-L199)
- **Vulnerable code:** `run_batch()` uses `.ok()?` on `process::output_with_input()`, discarding the error class (`timed_out`, `cancelled`, `missing_program`). `replay()` then falls back to running every single line in the batch (up to 32 KiB) individually with `CASE_TIMEOUT = 10s` each.
- **Reproduction:** A hanging driver with 100 cases in a batch hits one 10s batch timeout, then runs all 100 cases individually (up to 1000s!). A missing driver fails 100 times in a row.
- **Impact:** Severe latency amplification on hangs or broken driver binaries.
- **Severity:** **Medium**
- **Remediation:** Return an enum `BatchResult { Replies(Vec<DriverReply>), CrashOrMisaligned, Fatal(String) }` from `run_batch()`.
  - On `CrashOrMisaligned` (non-zero exit, missing trailing newline, misaligned markers): fall back per-line as required by `tests/replay.rs:30-31`.
  - On `Fatal` (`timed_out`, `cancelled`, `missing_program`): stop retrying the batch immediately and record the error (for `cancelled`, return early cleanly). Also fix `first_difference()` (`L309-L311`) to report the actual offending case when `line()` fails instead of `some.first()`.
- **Regression tests:** Test that a crashing driver still falls back per-line (preserving `tests/replay.rs`), while a missing or timing-out driver does not amplify into N separate invocations.

### COR-06 — `shrink()` mishandles non-finite floats and `{"$num": "-0"}`
- **Affected:** [src/experiments.rs](file:///home/administrator/Projects/rattle-anything-clean/src/experiments.rs#L158-L191)
- **Vulnerable code:** `smaller()` for `Type::Float` calls `v.as_f64().unwrap_or_default()` (turning `{"$num": "-0"}`, `{"$num": "NaN"}`, `{"$num": "Infinity"}` into `0.0`), and `json!(f)` produces `Value::Null` if `f` is non-finite. `size()` also assigns `1 << 80` to any `Value::Object`, treating `{"$num": "-0"}` as huge while `0.0` is `2`.
- **Impact:** Poor or invalid shrinking candidates on special floats (`-0.0`, `NaN`, `±Infinity`).
- **Severity:** **Low–Medium**
- **Remediation:** Reuse `replay::float_of()` (make it `pub(crate)`) and add a `float_json(f: f64) -> Value` helper encoding `-0.0`, `NaN`, `Infinity`, `-Infinity` properly with `{"$num": ...}`. Use `replay::float_of()` in `size()` too.
- **Regression tests:** Unit tests in `src/experiments.rs` for `size()` and `smaller()` with `{"$num": "-0"}`, `{"$num": "NaN"}`, `{"$num": "Infinity"}`, `{"$num": "-Infinity"}`.

### COR-07 — `original::run_within` silently discards JSON parse errors on `answers.jsonl`
- **Affected:** [src/original.rs](file:///home/administrator/Projects/rattle-anything-clean/src/original.rs#L63-L67)
- **Vulnerable code:** `.collect::<Result<_, _>>().unwrap_or_default()` turns any malformed JSON line into an empty list, yielding a misleading `"ended before its last case"` error.
- **Severity:** **Low–Medium**
- **Remediation:** Propagate the JSON parse error explicitly when `ran.success()` is true so diagnostics identify the corrupt line.
- **Regression tests:** Verify behavior matches existing `an_original_that_exits_is_an_error` (when process exits early with incomplete output) and reports JSON parse failure clearly if output is malformed.

### COR-08 — `python.py` `SystemExit` & `tuple` handling, `node.mjs` `undefined` vs `null` (**REPRODUCED**)
- **Affected:** [src/runtime/python.py](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/python.py#L30-L32), [L63-L64](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/python.py#L63-L64); [src/runtime/node.mjs](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/node.mjs#L33), [L69](file:///home/administrator/Projects/rattle-anything-clean/src/runtime/node.mjs#L69)
- **Reproduced output (Python 3.14.4):**
  - `ret_tuple()` returning `(1, 2)` → `{"ok": [1, 2]}` (silently coerced to `list`)
  - `do_exit()` raising `SystemExit(3)` → `{"error": "3", "error_type": "SystemExit"}` (should be treated as process exit/refusal rather than a normal caught exception)
- **Node (`node.mjs`):** `JSON.stringify([null]) === JSON.stringify([undefined])`, so mutating an array element from `null` to `undefined` goes undetected; `undefined` is silently coerced to `null`.
- **Severity:** **Low–Medium**
- **Remediation:**
  - In `python.py`: re-raise `SystemExit` alongside `KeyboardInterrupt` (Wait: wait — does any test expect `SystemExit` as error? Checked `tests/` — none do; `os._exit(0)` expects `"ended before its last case"`), and refuse `tuple`? Wait — **check** whether any example or test returns a tuple! Let's keep backward compatibility on `tuple` vs refusing it: refuse `tuple` could break user scripts returning tuples into `list[T]`, so **document** tuple→list coercion in `KNOWN_LIMITATIONS.md` or check `examples/` first. For `SystemExit`, definitely re-raise so a function calling `sys.exit()` doesn't masquerade as a catchable exception!
  - In `node.mjs`: use a strict mutation-check serializer that distinguishes `undefined` from `null`, `-0` from `0`, and `NaN`/`Infinity` from `null`.

### COR-09 — `proof::verify` deletes prior `proof-evidence.json` before validating toolchain/layout & `MODULE.bazel` missing check
- **Affected:** [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs#L366-L372), [L564-L566](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs#L564-L566)
- **Vulnerable code:**
  - `layout_problems()` calls `std::fs::read_to_string(dir.join("MODULE.bazel")).unwrap_or_default()`, so a **missing** `MODULE.bazel` is silently ignored until Bazel fails later.
  - `proof::verify()` deletes `proof-evidence.json` unconditionally at line 565, even if the run is cancelled or `BLOCKED` by missing toolchain — *however*, note that deleting stale evidence when a **proof fails** on changed code *prevents* stale evidence from looking current!
  - Actually, check `tests/gate.rs` to see if any test asserts `proof-evidence.json` is deleted on failure/block! (We must keep removing stale evidence on proof failure so nothing stale masquerades as verified; only avoid deleting it if `job::check()` or missing-toolchain `Blocked`? Wait — even safer: keep deleting stale evidence when `verify` runs on changed/failing code so a misleading old `proof-evidence.json` cannot persist after a failed verification, OR delete only *after* confirming the run wasn't cancelled/blocked — wait, if `proof-evidence.json` IS tied to `sources_sha256` and `inspect_evidence` checks digests, deleting it on `Failed` guarantees no old evidence remains, while NOT deleting it on `Blocked`/`Cancelled` avoids destroying valid evidence just because someone forgot to export `RATTLE_ANYTHING_RATTLE_HOME`! That's strictly better for evidence integrity!)
- **Severity:** **Medium**
- **Remediation:** Flag missing `MODULE.bazel` in `layout_problems()`. In `proof::verify()`, only remove prior `proof-evidence.json` if `outcome` is `Failed` (not `Blocked` or `Cancelled`) — and of course overwrite it atomically on `Passed` via `util::write_atomic()`. Wait: also ensure `gate()` does NOT overwrite `rattle-state.json` on `Cancelled` (already guarded at `gate.rs:264`). Check whether `tests/gate.rs` expects `proof-evidence.json` deleted on `Blocked` (let's verify before editing!).

---

## Phase C Findings — Reliability and Maintainability

### REL-01 — `proof::compile_dev()` skips `layout_problems()` for bound units
- **Affected:** [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs#L521-L560), [src/gate.rs](file:///home/administrator/Projects/rattle-anything-clean/src/gate.rs#L85-L104)
- **Issue:** Unbound units verify generated `src/main.rs` before compiling, whereas bound units in `compile_dev()` skip `layout_problems()`. An edited `driver/src/main.rs`, `contract/src/lib.rt`, or `driver/BUILD.bazel` is compiled without complaint by `compile` or `gate --no-proof`.
- **Severity:** **Medium**
- **Remediation:** Run `proof::layout_problems(dir, unit)` in `compile_dev()` before invoking Bazel. Wait: verify existing tests (`tests/gate.rs`, `tests/mcp_services.rs`) don't intentionally call `compile_dev()` on a bound unit with an edited file expecting it to compile! (Let's check during Phase C.)

### REL-02 — Silent fallback for invalid `RATTLE_ANYTHING_BAZEL_BIN` / `ANTT`
- **Affected:** [src/toolchain.rs](file:///home/administrator/Projects/rattle-anything-clean/src/toolchain.rs#L224-L234)
- **Issue:** Unlike `RATTLE_ANYTHING_RATTLE_BIN` and `RATTLE_ANYTHING_CORE_BIN`, setting `RATTLE_ANYTHING_BAZEL_BIN` or `ANTT` to a nonexistent/non-executable path silently falls through to `PATH`.
- **Severity:** **Medium**
- **Remediation:** Fail loud and record a diagnostic note in `tc.notes`, matching `RATTLE_ANYTHING_RATTLE_BIN` and `RATTLE_ANYTHING_CORE_BIN`.
- **Regression tests:** Unit test in `src/toolchain.rs` verifying invalid explicit `RATTLE_ANYTHING_BAZEL_BIN` / `ANTT` do not fall through to `PATH`.

### REL-03 — `status` / `report` return `SUCCESS` when 0 units exist
- **Affected:** [src/commands.rs](file:///home/administrator/Projects/rattle-anything-clean/src/commands.rs#L737-L741), [src/inspect.rs](file:///home/administrator/Projects/rattle-anything-clean/src/inspect.rs#L951-L955)
- **Issue:** `if complete == units.len()` evaluates `0 == 0` as `true`, returning `Verdict::Success` for `"0 of 0 unit(s) verified"`.
- **Severity:** **Low**
- **Remediation:** Check `if !units.is_empty() && complete == units.len()`, returning `Verdict::Partial` (with clear summary) when 0 units exist. Note: keep `tests/cli.rs:110` passing (it checks empty folder returns `no unit in` error via `progress::project`, which errors when no unit exists at all — verify!).

### REL-04 — Misleading MCP tool annotations (`destructiveHint`, `idempotentHint`)
- **Affected:** [src/mcp/tools.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/tools.rs#L309-L316)
- **Issue:** `destructive_hint` is `false` for tools that overwrite/delete files (`record_original`, `refresh_unit`, `verify_proofs`, `run_gate`, `add_cases`, `search_differences`, `project_report`) or execute arbitrary project code. `idempotent_hint` is `true` for non-idempotent tools (`run_gate` appends history, `add_cases` mutates recordings, `record_original` overwrites custom cases, `search_differences` may keep found cases).
- **Severity:** **Low–Medium**
- **Remediation:** Set `destructiveHint` to `true` for `Touches::Written`, `Touches::Code`, and file-replacing tools (`record_original`, `refresh_unit`, `project_report`), and `idempotentHint` to `true` only for genuinely idempotent calls (`Touches::Nothing`, `write_port`, `set_contract`, `refresh_unit`, `compile_unit`, `replay_unit`).

### REL-05 — Redundant compilation in `gate()` when both `run_compile` and `require_proof` are true
- **Affected:** [src/gate.rs](file:///home/administrator/Projects/rattle-anything-clean/src/gate.rs#L223-L242)
- **Issue:** Default `gate()` compiles `driver:{name}_dev` (unproved) and then immediately compiles/proves `port`, `contract`, and `driver:{name}_driver` separately.
- **Severity:** **Low (performance)**
- **Remediation:** Carefully inspect whether `tests/gate.rs` expects `compilation` check to run `compile_dev` specifically; if `require_proof` is true and the unit is bound, run `proof::verify()` first and still record `compilation` faithfully without dropping the claim or changing the 432-vector contract! (If changing compilation order could affect error messages in existing tests, keep the dev build check ONLY when `!require_proof || !unit.is_bound()`, or wait — document carefully and check all tests in `tests/gate.rs` before altering!)

### REL-06 — Static analyzer edge cases (Python, TypeScript, Rattle identifiers)
- **Affected:** [src/analyze/python.py](file:///home/administrator/Projects/rattle-anything-clean/src/analyze/python.py#L89-L95), [src/analyze/typescript.rs](file:///home/administrator/Projects/rattle-anything-clean/src/analyze/typescript.rs#L102-L137), [L396-L400](file:///home/administrator/Projects/rattle-anything-clean/src/analyze/typescript.rs#L396-L400), [src/analyze/mod.rs](file:///home/administrator/Projects/rattle-anything-clean/src/analyze/mod.rs#L151-L167)
- **Reproduced (Python):** `def f(os: int) -> int: return os + (-42)` yields `"effects": ["uses the operating system"], "ints": [42]`.
- **TypeScript:** `names.dedup()` only removes consecutive duplicates; `visit_unary_expression` propagates `negative = true` into parenthesized subexpressions like `-(a + 5)` and fails to cancel `--5`.
- **Rattle identifiers:** `is_name()` does not reserve Rattle/AnTT/primitive words (`ensures`, `requires`, `decreases`, `invariant`, `i64`, `f64`, `bool`, `String`).
- **Severity:** **Low–Medium**
- **Remediation:** Fix Python negative integer extraction (skip child `Constant` of `UnaryOp(USub)` and append `-val` if in `i64` range) and track parameter/local variable names shadowing `imported` modules; fix TS `dedup` using a `BTreeSet` (preserving order) and scope `negative` strictly to direct numeric literal operands; add missing Rattle/contract keywords to `is_name()` (checking no example uses them).

### REL-07 — `mutants.rs` lexer bugs on raw strings, nested `#[...]`, and `where`
- **Affected:** [src/mutants.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mutants.rs#L43-L115)
- **Issue:** `bodies()` does not handle Rust raw strings (`r"..."`, `r#"..."#`), stops attribute skipping at the first `]` inside strings/nested brackets, and treats `where` in Rust trait bounds as an AnTT contract clause (skipping the entire function body).
- **Severity:** **Low**
- **Remediation:** Handle raw strings (`r"..."` / `r#"..."#`), bracket-depth + string-aware `#[...]` skipping, and tighten `clause` detection so `where` only marks a clause when used outside a trait bound or keep `ensures`/`requires`/`decreases` (Wait: in Rattle, `where` in AnTT is followed by `{`, whereas Rust `where T: Foo {` is followed by body — safer to keep existing behavior for `ensures`/`requires`/`decreases` and check existing tests!).
- **Regression tests:** Add test case in `src/mutants.rs` covering raw strings and `#[doc = "a]b"]`.

### REL-08 — Unnecessary subprocess spawn in `recording::add`, CLI exit-code doc mismatch, streaming/hash notes
- **Affected:** [src/recording.rs](file:///home/administrator/Projects/rattle-anything-clean/src/recording.rs#L175-L185), [src/main.rs](file:///home/administrator/Projects/rattle-anything-clean/src/main.rs#L351), [src/gate.rs](file:///home/administrator/Projects/rattle-anything-clean/src/gate.rs#L330-L334)
- **Issues:**
  - `recording::add()` spawns Python/Node even when `fresh.is_empty()` (all inputs already recorded).
  - `src/main.rs:351` comment claims `2: it could not run`, whereas `Verdict::Blocked` (`doctor`, `gate`) intentionally returns exit code `1` (verified by `tests/cli.rs:92`). Keep exit code contract intact; fix the doc comment.
  - `gate.rs:331` and `commands.rs:467,642` read entire driver binaries into memory to SHA-256 hash them; switch to streaming `BufReader` hashing in `util::sha256_file()`.
  - `recording.rs:242` (`read_inputs`) reads arbitrary file sizes without a cap.
- **Severity:** **Low**

---

## Accepted / Documented Architectural Limitations (Not Code Bugs)

| ID | Limitation | Status |
| --- | --- | --- |
| LIM-01 | No OS-level sandbox when running originals, ports, or compilers (`record`, `replay`, `search`, `mutate`, `verify`, `gate`, `selftest`) | ACCEPTED LIMITATION |
| LIM-02 | No automatic code translation; no host FFI bridge (standalone driver binary only) | ACCEPTED LIMITATION |
| LIM-03 | Formal proof coverage limited to 2 small integer functions (`clamp`, `middle`); no loops/strings/lists/floats/concurrency proofs | ACCEPTED LIMITATION |
| LIM-04 | Exceptions cannot be faithfully ported (driver only emits `Protocol`/`UnknownFunction`; panics become `Aborted`) | ACCEPTED LIMITATION |
| LIM-05 | Real Rattle/AnTT proofs rest on Anthropic's unaudited research-preview trusted base and human contract review | ACCEPTED LIMITATION |
| LIM-06 | `rattle-state.json` and `gate-history.jsonl` are plain editable files, not signed verdicts | ACCEPTED LIMITATION |
| LIM-07 | GitHub Actions does not run Rattle proofs; Claude Desktop unverified; OpenCode tested with scripted model | ACCEPTED LIMITATION |

---

## Final Finding-by-Finding Status (Phase F Independent Audit)

| ID | Summary | Final Status |
| --- | --- | --- |
| SEC-01 | `job::unlinked()` recurses into in-root symlinked dirs (cycle-safe) | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-02 | Tightened `bazel-*` symlink exemption to exact Bazel link names | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-03 | Dedicated `.rattle-anything.lock` with `O_NOFOLLOW` replaces manifest-inode `flock` | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-04 | Hardened default MCP `roots()` against system/shared dirs | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-05 | Cancel-safe bounded MCP tool concurrency (`MAX_CONCURRENT_TOOLS = 4`) | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-06 | Upper bounds on `cases`, `unseen_inputs`, `limit`, and `read_inputs` (16 MiB) | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-07 | Explicit `job::allowed()` on `project/` resources + symlink check in `scaffold::refresh()` | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| SEC-08 | `kill_group()` guarded with `id > 1`; `setsid()` escape remains accepted OS limit | ACCEPTED LIMITATION |
| SEC-09 | Broadened `secret_in()` env-var patterns + pure testable `secret_in_vars()` | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| COR-01 | Special float `{"$num": ...}` decoded/encoded in `python.py` & `node.mjs` | FIXED AND TESTED (Python + Node `26.8.1` via `cargo test`, `efbeb79`) |
| COR-02 | Replaced `"-packages"` substring filter with `site` + exact component checks | FIXED AND TESTED |
| COR-03 | Structured `has_big_int()` replaces substring check on `to_string()` | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| COR-04 | Stricter `clause_problem()` (comments, `;`, control chars, `true`, exact `result`) | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| COR-05 | `BatchResult::Fatal` prevents per-line timeout/missing-driver amplification | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| COR-06 | `shrink()`/`size()` reuse `replay::float_of()` & `replay::float_json()` | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| COR-07 | `original::run_within()` propagates malformed JSON errors instead of dropping lines | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| COR-08 | `python.py` re-raises `SystemExit`; `node.mjs` uses strict `snapshot()` (tuple/undefined coercion documented) | FIXED AND TESTED (Python + Node `26.8.1` via `cargo test`, `efbeb79`) |
| COR-09 | Missing `MODULE.bazel` flagged & atomic write for `proof-evidence.json`; deleting stale evidence on `Blocked` confirmed intentional by `tests/gate.rs:326` | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`; deletion sub-item: NOT REPRODUCED / intentional design) |
| REL-01 | `compile_dev()` checks `layout_problems()` on bound units | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| REL-02 | Invalid explicit `RATTLE_ANYTHING_BAZEL_BIN` / `ANTT` fail loud | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| REL-03 | `status` / `report` return `PARTIAL` for 0 units | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| REL-04 | Corrected MCP `destructiveHint` / `idempotentHint` annotations | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| REL-05 | Redundant `compile_dev()` in default `gate()` kept intentionally to preserve independent `compilation`/`behavior` evidence on proof failure (`tests/gate.rs:174`) | ACCEPTED LIMITATION |
| REL-06 | Fixed Python negative int extraction & shadowing, TS `dedup` & unary `-`, Rattle reserved names | FIXED AND TESTED (Python + Rust/TS via `cargo test`, `efbeb79`) |
| REL-07 | Fixed `mutants.rs` raw strings & bracket/string-aware `#[...]` skipping (caught `end = 2` off-by-one in Phase F) | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |
| REL-08 | Early return in `recording::add()`, streaming `util::sha256_file()`, fixed `main.rs` exit-code comment | FIXED AND VERIFIED (host `cargo test` + `native-ci.sh`, `efbeb79`) |

### Bugs Caught & Fixed During Phase F Diff Audit
1. **`src/recording.rs`:** Duplicate `#[cfg(test)] mod tests` block would have failed Rust compilation (`E0428`) — removed.
2. **`src/mutants.rs`:** Attribute skipper initialized `end = 1` (at `[`) instead of `end = 2` (past `[`), causing `depth` to start at `1` instead of `0` and scan past the closing `]` — fixed to `end = 2`.
