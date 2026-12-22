# Release Readiness Assessment (`v0.2.0`)

> **Branch:** `main` (merged via PR #2 at `78745fd8d79ed612aba1c1ff9aa00c9f153cacd6`)
> **Version:** `0.2.0` (experimental)
> **Date:** 22 December 2026
> **Status:** **MERGED TO `main`** (technical checks pass with pinned Rattle `3237c149` and Bazel `9.3.1`; GitHub Actions passed on PR #2 and `main`; tagging `v0.2.0` and publishing the GitHub Release remain separate manual steps).

## Summary

All remediation items from `remediation/security-reliability` and developer-experience improvements from `productization/v0.2-developer-experience` have been built and validated on x86-64 Linux with the pinned toolchain (`cargo 1.99.1`, `rustc 1.99.1`, `node v26.8.1`, `Python 3.14.9`, Bazel `9.3.1`, Rattle `3237c1496bb7566637d2bacf51c67d8c984d4e56`, compiler SHA-256 `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0`).

Key fixes included in `0.2.0`:

- `src/proof.rs::open_goal()` preserves underscores in snake_case function and clause names when matching Rattle's emitted goal names.
- `examples/pricing/` and `docs/TUTORIAL_PYTHON.md` use explicit `pos N` terms for integer constants at `ℤ`.
- `src/runtime/profile_python.py` and `src/workload.rs` harden Python profiling/capture (thread safety, exact special-float encoding, atomic writes, 64 MiB profile cap, `.cpuprofile` cycle guard).
- `doctor` checks Python (`>= 3.9`) and Node (`>= 22.18`) versions and reports explicit `capabilities`.
- `go` surfaces `newly_generated`, stale/untrusted overwrite warnings, and structured mutation survivors/`mutation_summary`.
- `scripts/mcp-inspector.py` checks all 28 tools, 7 prompts, and 8 resource templates.
- Committed example unit `.gitignore` files include `/.rattle-anything.lock` (matching `src/scaffold.rs`).
- Documentation links across `docs/REMEDIATION_AUDIT.md`, `docs/SECURITY_REVIEW.md`, and `docs/VERIFICATION_EVIDENCE.md` use portable relative Markdown links.

## Native-CI Evidence Record

Because `scripts/native-ci.sh` records the current Git `HEAD` commit and `clean` flag in `results.json`, committing `reports/native-ci/results.json` on the same commit it validates would change the commit hash. For `0.2.0`, the evidence was recorded in a two-step process:

1. All code, version, and documentation changes were committed as the release-candidate commit `98860b11f30e9e7be7c030283024ce958c9348ce`.
2. `RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle bash scripts/native-ci.sh` ran on that clean commit, recording `"commit": "98860b11f30e9e7be7c030283024ce958c9348ce"` and `"clean": true`.
3. `target/native-ci/results.json` was copied verbatim into `reports/native-ci/results.json` (with `reports/native-ci/README.md` updated to match) in follow-up commit `27f8e99b028056265863376a5f73b2c2c609b875`, merged into `main` via PR #2 (`78745fd8d79ed612aba1c1ff9aa00c9f153cacd6`).

## Validation Commands

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
node --check src/runtime/node.mjs
python3 scripts/vectors.py --check
python3 scripts/provenance.py --check
python3 scripts/readme-assets.py --check
python3 scripts/third-party-licenses.py > /dev/null
cargo audit --no-fetch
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
- **Unverified external environments/clients:** `Claude Desktop` is unverified; `OpenCode` uses a scripted model; clean-container Arch/Ubuntu package installation in `docs/INSTALL.md` and fresh Rattle `./bootstrap.sh` (4–6 hours) were not re-run in this release pass; `cargo audit` was run offline (`--no-fetch`).
- **Remaining manual publication steps:** Create Git tag `v0.2.0` and publish the GitHub Release after this documentation-finalization PR is merged.
