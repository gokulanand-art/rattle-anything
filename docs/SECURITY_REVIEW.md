# Security Review — Rattle Anything

> **Branch:** `remediation/security-reliability` (baseline `1257d65`)
> **Date:** 21 December 2026
> **Scope:** Host Rust CLI/MCP server, Python/Node runtimes, generated build layouts, and native-core boundary.

## Threat Model Summary

Rattle Anything runs **untrusted or semi-trusted project code without an OS sandbox** during `record`, `add-cases`, `check-original`, `compile`, `diff`, `replay`, `search`, `mutate`, `verify`, `gate`, and `selftest`. Its security boundaries are therefore **defense-in-depth**, not isolation from hostile code:

1. **MCP `--root` confinement** limits which paths an MCP *client* can name, not what executed project code can do.
2. **MCP `--read-only`** exposes only the 10 `Touches::Nothing` tools that neither write files nor execute project code.
3. **Evidence integrity** prevents tampered recordings, edited generated files, mismatched executables, or unproved ports from passing as proved.
4. **Secret guard** blocks committing values of common secret-named environment variables into `cases.jsonl`.

## Security Controls Added / Hardened

| ID | Control | Location | Status |
| --- | --- | --- | --- |
| SEC-01 | `job::unlinked()` tracks canonical directories (cycle-safe) and recurses into in-root symlinked directories to catch nested out-of-root symlinks | [src/job.rs](file:///home/administrator/Projects/rattle-anything-clean/src/job.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-02 | Tightened `bazel-*` symlink exemption to exact Bazel output link names (`bazel-bin`, `bazel-out`, `bazel-testlogs`, `bazel-<unit_dir>`) | [src/job.rs](file:///home/administrator/Projects/rattle-anything-clean/src/job.rs), [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-03 | Dedicated `.rattle-anything.lock` file opened with `O_NOFOLLOW` so atomic `rattle-anything.json` replacements never split `flock` locks | [src/commands.rs](file:///home/administrator/Projects/rattle-anything-clean/src/commands.rs), [src/unit.rs](file:///home/administrator/Projects/rattle-anything-clean/src/unit.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-04 | Default MCP root (when `--root` is omitted) refuses system/shared directories (`/`, `$HOME`, `/tmp`, `temp_dir()`, `/etc`, `/var`, `/usr`, `/bin`, `/sbin`, `/lib`, `/lib64`, `/boot`, `/proc`, `/sys`, `/dev`, `/root`) | [src/mcp/mod.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/mod.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-05 | Cancel-safe bounded concurrency limiter (`MAX_CONCURRENT_TOOLS = 4`) on MCP `call_tool` | [src/mcp/mod.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/mod.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-06 | Upper bounds on MCP `cases` (`1..=10000`), `unseen_inputs` (`0..=5000`), `analyze/plan` `limit` (`1..=500`), `history` `limit` (`1..=1000`), and `read_inputs` file size (`16 MiB`) | [src/mcp/tools.rs](file:///home/administrator/Projects/rattle-anything-clean/src/mcp/tools.rs), [src/recording.rs](file:///home/administrator/Projects/rattle-anything-clean/src/recording.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-07 | Explicit `job::allowed()` for `project/` MCP resources and `symlink_metadata()` check before `remove_dir_all` in `scaffold::refresh()` | [src/resources.rs](file:///home/administrator/Projects/rattle-anything-clean/src/resources.rs), [src/scaffold.rs](file:///home/administrator/Projects/rattle-anything-clean/src/scaffold.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| SEC-08 | `kill_group()` guarded with `id > 1` so `kill(0, ...)` / `kill(-1, ...)` cannot occur | [src/process.rs](file:///home/administrator/Projects/rattle-anything-clean/src/process.rs) | Implemented |
| SEC-09 | Broadened `secret_in()` env-var name substrings (`PASSPHRASE`, `ACCESS_KEY`, `AUTH_KEY`, `BEARER`, `COOKIE`, `SESSION_ID`, `DSN`) and extracted pure testable `secret_in_vars()` | [src/recording.rs](file:///home/administrator/Projects/rattle-anything-clean/src/recording.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| COR-04 | `clause_problem()` rejects `/*`, `*/`, `{-`, `-}`, `//`, `;`, control chars, sole `"true"`, and requires exact identifier `result` (not `my_result`) | [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| REL-01 | `compile_dev()` verifies `layout_problems()` before invoking Bazel on bound units | [src/proof.rs](file:///home/administrator/Projects/rattle-anything-clean/src/proof.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |
| REL-02 | Explicit invalid `RATTLE_ANYTHING_BAZEL_BIN` and `ANTT` fail loud instead of silently falling back to `PATH` | [src/toolchain.rs](file:///home/administrator/Projects/rattle-anything-clean/src/toolchain.rs) | Implemented and tested (host `cargo test`, `efbeb79`) |

## Remaining Security Risks

- **No OS sandbox:** Project code runs with full caller permissions. Use only on trusted repositories or inside an external VM/container.
- **TOCTOU window:** Path/symlink checks occur when a call starts; concurrent filesystem mutation by external processes can still race.
- **Grandchild processes using `setsid()`:** Process-group `SIGKILL` does not terminate processes that detach into a new session.
- **Plaintext saved results:** `rattle-state.json` and `gate-history.jsonl` are editable files and not cryptographically signed.
- **Secret scanning limits:** `secret_in()` checks only named env vars (length ≥ 8) against `cases.jsonl`, not error text or MCP tool output.
