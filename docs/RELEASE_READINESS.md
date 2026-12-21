# Release Readiness Assessment

> **Branch:** `remediation/security-reliability` (baseline `1257d65`)
> **Date:** 21 December 2026
> **Verdict:** **NOT READY TO MERGE OR RELEASE** until host Rust/Node/Rattle validation passes on this branch.

## Why It Is Blocked Right Now

All targeted code remediations from Phases A, B, and C are implemented on `remediation/security-reliability`, and every check available inside the Snap sandbox passes (`vectors.py`, `provenance.py`, `readme-assets.py`, `py_compile`, `git diff --check`, and Python runtime/analyzer regression suites).

However, this Snap environment lacks `cargo`, `rustc`, `node`, and `bazel`, so **none of the Rust or Node code modified on this branch has been compiled or tested here yet**.

## Required Host Validation Checklist (Before Merge / Tag)

Run on an x86-64 Linux host with Rust ≥ 1.97, Node ≥ 22.18, Python ≥ 3.9, and the pinned Rattle checkout (`3237c1496bb7566637d2bacf51c67d8c984d4e56`):

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --release --locked
node --check src/runtime/node.mjs
python3 scripts/vectors.py --check
python3 scripts/provenance.py --check
python3 scripts/readme-assets.py --check
python3 scripts/third-party-licenses.py > /dev/null
```

Then run real MCP client and native Rattle/AnTT checks:

```sh
export RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle
export RATTLE_ANYTHING_CORE_BIN=$PWD/native/bazel-bin/cli/rattle_anything
scripts/mcp-clients.sh target/release/rattle-anything
scripts/native-ci.sh
```

## Specific Behavioral Changes to Double-Check on Host

1. `src/proof.rs::compile_dev()` now enforces `layout_problems()` on bound units before calling Bazel (REL-01).
2. `src/toolchain.rs::discover_from()` now fails loud on invalid explicit `RATTLE_ANYTHING_BAZEL_BIN` and `ANTT` (REL-02).
3. `src/mcp/tools.rs` now bounds `cases` (`1..=10000`), `unseen_inputs` (`0..=5000`), `analyze`/`plan` `limit` (`1..=500`), and `history` `limit` (`1..=1000`) (SEC-06), and updates `destructiveHint`/`idempotentHint` (REL-04).
4. `src/commands.rs::hold()` now locks `.rattle-anything.lock` with `O_NOFOLLOW` instead of `rattle-anything.json` (SEC-03).
5. `src/job.rs::unlinked()` now recurses into in-root symlinked dirs and restricts unit-root `bazel-*` exemptions to exact Bazel link names (SEC-01, SEC-02).
6. `src/commands.rs::status()` and `src/inspect.rs::report()` now return `PARTIAL` when 0 units exist (REL-03).
7. `src/runtime/python.py` now re-raises `SystemExit`, decodes `{"$num": ...}`, encodes `-0.0` explicitly, and tracks `my-packages/` directories (COR-01, COR-02, COR-08).
8. `src/analyze/mod.rs::is_name()` reserves 12 additional Rattle/contract/type words (`bool`, `i64`, `f64`, `str`, `String`, `Vec`, `Option`, `Result`, `ensures`, `requires`, `decreases`, `invariant`) (REL-06).
