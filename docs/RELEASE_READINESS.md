# Release Readiness Assessment (`v0.2.1`)

> **Branch:** `chore/prepare-v0.2.1-release-metadata` (based on `main` at `9f57fa47d9fac147beadd56bf577b544fb22473a`, PR #4 merge)
> **Version:** `0.2.1` (unreleased, experimental)
> **Date:** 23 December 2026
> **Status:** **UNRELEASED — PREPARATION PR** (maintenance fixes from PR #4 passed `cargo test --locked` [155/155] and GitHub Actions on `main`; tagging `v0.2.1` and publishing the GitHub Release remain separate manual steps).

## Summary

`v0.2.1` packages the narrowly scoped maintenance fixes from the independent `v0.2.0` release smoke test (merged in PR #4, `9f57fa47d9fac147beadd56bf577b544fb22473a`, commit `c096c0d584cf554a86bf00f3274468ab2dbcddba`). No proof engine, Rattle driver, or native-core verdict code changed since `v0.2.0`.

Key changes included in `0.2.1`:

- `doctor` exits `1` on invalid explicit `ANTT` overrides (non-existent, non-executable, directory), refuses `PATH` fallback, prints `fix:` without misleading `install:` when Rattle/core are present, reports both when Rattle is also missing, and keeps `error.code = "toolchain_missing"`.
- `new --prove --json` exposes `warnings` only when non-empty, preserving all existing JSON fields.
- CLI- and MCP-neutral replay-only warnings clarify that requesting proofs (`--prove` / `prove: true`) only lays out the scaffold and proves nothing.
- Added 4 regression tests (`tests/cli.rs`, `tests/gate.rs`, `tests/mcp_services.rs`; 155 Rust tests total), including proof-only gate refusal on a compiled, behavior-passing replay-only unit.
- `docs/INSTALL.md` §4 quotes `realpath` and documents external Rattle checkouts with `--override_module=rattle="$RATTLE_ANYTHING_RATTLE_HOME/rattle"`; `docs/INSTALL.md` and `docs/TROUBLESHOOTING.md` document `ANTT=""` fallback-to-`PATH`; `docs/QUICKSTART.md` includes `rm -rf rattle-anything/` cleanup; CLI `doctor` exit `1` vs MCP `BLOCKED` wording aligned.
- `doctor` aligns `rattle:` to column 13 across all fields (`rattle:`, `checkout:`, `bazel:`, `antt:`, `core:`, `std .rti:`, `python:`, `node:`).

## Native-CI Evidence Record

`reports/native-ci/results.json` remains the clean `v0.2.0` release-candidate run on commit `98860b11f30e9e7be7c030283024ce958c9348ce` (`"clean": true`, Bazel `9.3.1`, Rattle `3237c1496bb7566637d2bacf51c67d8c984d4e56`, compiler SHA-256 `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0`), merged via PR #2 (`78745fd8d79ed612aba1c1ff9aa00c9f153cacd6`) and published as `v0.2.0` (`b5cf1df2815ec423478cd04432ca73f5135f2c21`). No proof, driver, or native-core verdict code changed in `v0.2.1`; re-running `scripts/native-ci.sh` is optional before tagging `v0.2.1` if you want a fresh evidence artifact tied directly to the `v0.2.1` commit.

## Validation Commands

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
python3 scripts/vectors.py --check
python3 scripts/provenance.py --check
python3 scripts/readme-assets.py --check
git diff --check
```

With pinned Rattle (`RATTLE_ANYTHING_RATTLE_HOME` and `RATTLE_ANYTHING_CORE_BIN` set):

```sh
scripts/mcp-clients.sh target/release/rattle-anything
scripts/native-ci.sh
```

## Preserved Limitations & Outstanding Verification Items

- **Not a security certification / no OS sandbox:** Project code and compilers run with caller permissions; `setsid()` grandchildren can escape process-group kills; TOCTOU races exist on concurrent filesystem changes.
- **No automatic code translation / no host FFI bridge:** Ports are hand/agent-written standalone `driver@1` binaries.
- **Narrow proof scope:** Committed proved units cover `clamp_rt`, `middle_rt`, and the native gate-decision core. The `examples/pricing/` tutorial (`shipping_fee`) is verified end-to-end on host when generated, with `quote_summary` replay-only and no generated unit committed. No proofs exist here for loops, strings, lists, floats, recursion, or concurrency.
- **Trusted base & human contract review:** Proofs establish conformance to the written contract under Anthropic's unaudited Rattle/AnTT research preview (`3237c149`), not intent equivalence, unbounded Python integers past `i64`, or stack/memory exhaustion.
- **CI gaps:** GitHub Actions (`.github/workflows/checks.yml`) does not run Rattle proofs, `scripts/readme-assets.py --check`, `scripts/mcp-inspector.py`, `node --check src/runtime/node.mjs`, `cargo audit`, or `cargo build --locked --release`.
- **Unverified external environments/clients:** `Claude Desktop` is unverified; `OpenCode` uses a scripted model; clean-container Arch/Ubuntu package installation in `docs/INSTALL.md` and fresh Rattle `./bootstrap.sh` (4–6 hours) were not re-run; `cargo audit` was run offline (`--no-fetch`).
- **Remaining manual publication steps:** Review and merge this PR, optionally re-run `scripts/native-ci.sh` on the final `v0.2.1` commit, finalize `CHANGELOG.md` / `README.md` release wording if desired, create annotated tag `v0.2.1`, and publish the GitHub Release.
