# Verification Evidence

> **Branch:** `remediation/security-reliability` (baseline `1257d65`)
> **Date:** 21 December 2026

This document keeps **every category of evidence strictly separate**. Checks that could not run in this environment are explicitly marked **NOT RUN**.

## 1. Checks Executed in This Environment (Snap: Python 3.14.4, Go available; no Cargo/Rustc/Node/Bazel)

| Category | Command / Suite | Result |
| --- | --- | --- |
| Decision vectors | `python3 scripts/vectors.py --check` | **PASS** (exit `0`) |
| Provenance table | `python3 scripts/provenance.py --check` | **PASS** (exit `0`) *(re-run after adding Phase E docs)* |
| README assets | `python3 scripts/readme-assets.py --check` | **PASS** (exit `0`) |
| Python syntax | `python3 -m py_compile scripts/*.py benchmarks/*.py src/analyze/python.py src/runtime/python.py` | **PASS** (exit `0`) |
| Whitespace / patch hygiene | `git diff --check 1257d65..HEAD` | **PASS** (exit `0`) |
| Python runtime regression tests | Direct execution of `src/runtime/python.py` (`$num` decode/encode for `NaN`/`±Infinity`/`-0.0`, nested lists, arg mutation checks for sign & type, `SystemExit` propagation, lone surrogate refusal, `print()` refusal, `my-packages/` tracking vs `site-packages/` & `dist-packages/` exclusion) | **PASS** (`11/11` + `path tracking` + `SystemExit`) |
| Python static analyzer regression tests | Direct execution of `src/analyze/python.py` (negative integer constants, local shadowing of imported modules `os`/`time`, unshadowed `time.time()`) | **PASS** (`3/3`) |

## 2. Checks NOT Executed Here (Must Be Run on Host With Full Toolchain)

| Category | Command | Status | Reason |
| --- | --- | --- | --- |
| Rust formatting | `cargo fmt --check` | **NOT RUN** | `cargo` not available in Snap |
| Rust lints | `cargo clippy --all-targets --all-features -- -D warnings` | **NOT RUN** | `cargo` not available in Snap |
| Rust unit & integration tests | `cargo test --locked` | **NOT RUN** | `cargo` not available in Snap |
| Release build | `cargo build --release --locked` | **NOT RUN** | `cargo` not available in Snap |
| License inventory | `python3 scripts/third-party-licenses.py > /dev/null` | **NOT RUN** | Requires `cargo metadata` |
| Node runtime tests | `node --check src/runtime/node.mjs` & `src/original.rs` TS tests | **NOT RUN** | `node` not available in Snap |
| MCP client scripts | `scripts/mcp-client.py`, `scripts/mcp-clients.sh` | **NOT RUN** | Requires compiled binary & `node`/SDK venv |
| Real Rattle compilation & AnTT proofs | `scripts/native-ci.sh` | **NOT RUN** | Requires pinned Rattle checkout (`3237c149`) and Bazel |

## 3. Historical Pre-Remediation Native Evidence (Baseline Repository Only)

The repository preserves earlier native Rattle/AnTT results in [reports/native-ci/](file:///home/administrator/Projects/rattle-anything-clean/reports/native-ci/README.md):
- `results.json` — commit `5720343d`, clean checkout, empty proof cache: 432 decision vectors, 2 proved units (`clamp_rt`, `middle_rt`), 3 replayed-only units, 7/7 planted faults refused.
- `working-tree-20261220.json` — uncommitted working tree on top of `2557cde5` (`"clean": false`): same outcomes.

**Important:** Neither report covers the new commits on `remediation/security-reliability`. Do **not** treat historical native results as verification of the remediation branch until `scripts/native-ci.sh` is re-run on the host.

## 4. What Each Evidence Type Does (and Does Not) Show

- **Unit tests:** Exercise isolated Rust/Python functions (including mocks/stand-ins for Rattle/Bazel). They do **not** prove Rattle compiler compatibility.
- **Integration tests:** Exercise CLI, MCP protocol, replay, and gate logic against shell-script stand-ins. They do **not** produce formal proofs.
- **Behavioral comparisons:** Check that a port agrees with the original on recorded and unseen inputs. Testing is **not** formal proof.
- **Compilation (`compile` / `compile_dev`):** Shows syntax/type acceptance without proofs.
- **Formal verification (`verify` / proved `gate`):** Shows Rattle/AnTT proved the manifest contract for the exact executable digest hashed during the run — **only** when executed with the real pinned Rattle toolchain.
- **Security testing:** Checks specific confinement, locking, validation, and resource-limit regressions. Does **not** imply the absence of all vulnerabilities.
