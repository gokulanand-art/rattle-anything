# Provenance

Where each part of this repository comes from. [NOTICE](../NOTICE) has the licences, and
[provenance.tsv](provenance.tsv) has a row for every file.

RATTLE ANYTHING started on 19 December 2026 as a Rattle backend inside a fork of
[Rust Anything](https://github.com/erkamyaman/rust-anything) by Erkam Yaman, at its commit `2cdee6d4`. This
repository was then put together file by file, with a history of its own that starts here. The history of the
fork is not in it. The files marked *moved* were written for this project inside that fork.

Being separate does not make it independent of what it learned there: the method of recording, replaying,
holding inputs out and gating is Rust Anything's, and this code was written with knowledge of that program.

## A. Written for RATTLE ANYTHING

| Part | Origin |
| --- | --- |
| `native/core`, `native/cli` | moved, then reduced to what decides a gate |
| `native/decision-vectors.tsv`, `scripts/vectors.py` | moved, then rewritten to cover all 432 combinations |
| `src/proof.rs`, `src/gate.rs`, `src/toolchain.rs`, `src/status.rs` | moved, then adapted to the new unit format |
| `src/replay.rs`, `src/driver.rs` | parts moved, the rest new |
| `src/analyze/`, `src/recording.rs`, `src/original.rs`, `src/runtime/`, `src/inputs.rs` | new, in place of Rust Anything's analysis and recorders |
| `src/scaffold.rs`, `src/unit.rs`, `src/types.rs`, `src/commands.rs`, `src/outcome.rs`, `src/plan.rs`, `src/progress.rs`, `src/job.rs`, `src/main.rs`, `src/mcp.rs`, `src/util.rs`, `src/lib.rs` | new |
| `examples/python`, `examples/typescript`, and the port in `examples/escape-string-regexp` | moved; units generated and recorded again |
| `tests/` | new, apart from the line in B |
| `scripts/native-ci.sh`, `scripts/native-ci-results.py`, `scripts/third-party-licenses.py` | moved, then adapted |
| `scripts/bench.sh`, the documentation, the workflow | new |

The MCP server was designed after reading and running Rust Anything's, as
[MCP_REFERENCE_ANALYSIS.md](MCP_REFERENCE_ANALYSIS.md) tells. That it cancels a call by ending its process
groups, and answers others meanwhile, is behaviour seen there. The protocol is the official Rust SDK's, and the
code around it was written here.

## B. Adapted from other projects

| Part | From | License |
| --- | --- | --- |
| `src/process.rs` | Rust Anything, `src/process.rs` | MIT, Erkam Yaman |
| `Scratch` in `tests/common/mod.rs` | Rust Anything, `tests/common/mod.rs` | MIT, Erkam Yaman |
| `examples/escape-string-regexp/{index.js,index.d.ts,package.json,license}` | escape-string-regexp 5.0.0, unchanged | MIT, Sindre Sorhus |
| the generator in `src/inputs.rs` | SplitMix64, by Sebastiano Vigna | public domain |

## C. Needed, and not in this repository

| Dependency | For | License |
| --- | --- | --- |
| Rattle and AnTT, pinned in `native/rattle-toolchain.env` | compiling and proving | Apache-2.0, Anthropic |
| Bazel 9.3.1, through Bazelisk | Rattle's builds | Apache-2.0 |
| `rmcp`, the official Rust SDK for MCP | the protocol of the MCP server | Apache-2.0 |
| the crates in `Cargo.lock` | the host program | as `scripts/third-party-licenses.py` prints |
| Python 3, Node | running the originals | not distributed |

## D. Left out of Rust Anything

Its Rust bridges and code generators (napi, PyO3, WebAssembly, C, JNI and others), the analysis of languages
besides Python and TypeScript, whole-application capture, front doors and lifting, `shadow`, `enable`,
`bench`, `profile`, `fuzz`, mutation and state exploration, the obligations registry, `crates/js-compat`, the
demos, the website, the plugins and skills, the packaging, and their tests and documentation.

## How this was checked

`scripts/provenance.py` compared every line of at least 25 characters with the complete tree of Rust Anything
at `2cdee6d4` and with what this project had added to the fork, with whitespace and the two names evened out.
The counts are in the table. Outside B and the licence texts, only single lines match Rust Anything: common
Rust such as `use` and `derive` lines, a few shared file, field and option names, and the public crates in
`Cargo.lock`.

It is a check of text. It cannot show where an idea came from, which is why the third paragraph says it.
