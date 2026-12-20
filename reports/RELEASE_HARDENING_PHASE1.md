# Release hardening, phase 1: v0.1.0-rc1

20 December 2026. The baseline is an internal engineering audit of the same day. It is not published, since it
describes the machine it was made on; section 1 repeats each of its issues. Everything here was run on x86-64 Linux
with the pinned Rattle, on the tree that this report is committed with, before the commit. **Nothing was tagged or
pushed, no remote was added, and upstream Rattle is unmodified** at `3237c1496bb7566637d2bacf51c67d8c984d4e56`.

## Verdict

**A local release candidate, not ready to publish yet.** No defect that was found in the code, the attribution or
the documentation is still open. What is left comes after this commit: see
[Remaining blockers](#9-remaining-blockers).

The scope of the release does not change: two small integer functions are proved, every other migration is tested
only, and no application can call a port.

## 1. Every issue of the audit

| # | Issue | Now | Evidence |
| --- | --- | --- | --- |
| 1 | Working tree is not committed | **RESOLVED** by the commit that holds this report | section 11 |
| 2 | `docs/provenance.tsv` is stale, 68 paths | **RESOLVED** | `provenance.py --check` passes; section 3 |
| 3 | README, CONTRIBUTING and SECURITY are out of date | **RESOLVED** | section 4 |
| 4 | No OS sandbox | **NOT RESOLVED**, by design | now stated in README, SECURITY and MCP.md, with the commands it concerns |
| 5 | Only two functions are proved | **NOT RESOLVED**, the scope of this version | stated in README and CHANGELOG |
| 6 | Go is missing from the host benchmark | **PARTIALLY RESOLVED** | each environment has its own labelled report; no run has all six languages |
| 7 | The incremental test adds only a comment | **PARTIALLY RESOLVED** | labelled so in table, text and README; incremental builds of changed code are **NOT VERIFIED** |
| 8 | Peak memory of 0 for Rattle programs | **PARTIALLY RESOLVED** | shown as "not measured (0)"; the audit's explanation was wrong, see section 8 |
| 9 | Inspector, OpenCode and Claude Code not checked with 25 tools | **RESOLVED** | section 5 |
| 10 | Claude Desktop | **NOT VERIFIED** | not on this machine |
| 11 | `native-ci.sh` not run since `5720343d` | **PARTIALLY RESOLVED** | passed on a copy of the same source before the commit. A commit cannot hold the result of a run on itself; that run follows it |
| 12 | `third-party-licenses.py` not run | **RESOLVED** | 178 crates, none without a licence text |
| 13 | Python client without Rattle, as CI runs it | **RESOLVED** | passes, with the pinned `mcp==2.4.0` and `jsonschema==4.25.1` |
| 14 | `clippy -D warnings --locked` not run | **RESOLVED** | clean |
| 15 | 31 files have no copyright notice of their own | **RESOLVED** by a rule, not by headers | CONTRIBUTING: they are under LICENSE, and only files with code from elsewhere name an author. Headers can be added if the owner wants them |
| 16 | No way to call a port from an application | **NOT RESOLVED**, a later milestone | stated in README; MCP_CAPABILITY_MATRIX.md lists the tools that need it |
| 17 | Real `mutate --prove` and a real difference found by `search` not tested | **PARTIALLY RESOLVED** | `mutate clamp_rt --prove` was run with real Rattle and the final binary: of 3 faults, the contract refuses 1 and allows 2, which answer the same as the port. A real difference that `search` finds is only tested with a stand-in |

The audit counts 25 commands. There are 26, with `mcp`.

### Found in this phase, and not in the audit

| Issue | Now |
| --- | --- |
| **`--root` could be left through links in a project.** With a link in the place of a unit's port, `refresh_unit` returned the text of a file outside. Reading the code showed two more ways: a unit generated into a linked `rattle-anything/` folder was written outside, and a linked `.d.ts` was read | **RESOLVED** for the moment when a call begins; section 6 |
| `Scratch` in `src/original.rs` follows Rust Anything's, and had no credit | **RESOLVED** |
| `mcp-clients.sh` tested the examples of the last commit, gave the Inspector a folder outside of its `--root`, and stopped at listing tools | **RESOLVED** |
| Benchmark wall times come in steps of about 1.1 ms, and nothing said so | **RESOLVED** by saying so |
| `docs/MCP.md` said that `self_test` answers `PARTIAL` without Rattle. It answers `BLOCKED` | **RESOLVED** |
| Raw benchmark logs contained local paths of the machine | **RESOLVED**: taken out of the published copies, section 8 |

## 2. Every file changed, and why

Changes of this phase only. The commit also holds the 25-tool server and `benchmarks/`, which were there before,
uncommitted.

| File | Why |
| --- | --- |
| `src/job.rs`, `src/unit.rs` | a unit with a link out of the open folders is refused |
| `src/scaffold.rs`, `src/analyze/typescript.rs` | the same for a new unit's folder, and for declarations beside a JavaScript file |
| `src/original.rs` | credit for `Scratch`; no change of code |
| `tests/mcp_services.rs` | a new test for the links |
| `scripts/provenance.py`, `docs/provenance.tsv`, `docs/provenance.md`, `NOTICE` | section 3 |
| `scripts/mcp-clients.sh`, `scripts/mcp-inspector.py` (new), `scripts/scripted-model.py` (new) | section 5 |
| `README.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, `docs/MCP.md`, `docs/MCP_REFERENCE_ANALYSIS.md`, `docs/MCP_CAPABILITY_MATRIX.md` (new) | section 4 |
| `benchmarks/analyze.py`, `benchmarks/sanitize.py` (new), `benchmarks/README.md`, `benchmarks/run_all.sh`, `benchmarks/results/REPORT.md`, two charts, the raw logs, `benchmarks/results/snap-go-python/` (new) | section 8 |
| `reports/native-ci/README.md`, `reports/native-ci/working-tree-20261220.json` (new) | the new native run, beside the old one |
| `reports/RELEASE_HARDENING_PHASE1.md` (new) | this report |

## 3. Provenance and attribution

`scripts/provenance.py --check` reported 68 paths: `src/mcp.rs`, which had become `src/mcp/mod.rs`, 13 new files
of the server, its guides and tests, and 54 files of `benchmarks/`.

Each was compared with the complete trees of Rust Anything at `2cdee6d4`, of the fork, and of Rattle at its
pinned revision: by single lines, and by runs of four consecutive lines.

| Files | Class | Why |
| --- | --- | --- |
| `src/mcp/`, `src/{prompts,resources,experiments,mutants,inspect}.rs`, `docs/guides/`, the two test files | own | they share only common code with the other projects: imports, the head of a test module, starting a child process. The table names the ideas that came from Rust Anything |
| 36 benchmark programs, harness, analysis | own | nothing but includes and idioms in common. `csv_quote` follows `quote_csv_field` of this repository's examples |
| `benchmarks/results/` | generated | `raw/` by the harness, the rest by `analyze.py` |

None of the 68 was found to be copied or adapted. **One older file was**: `Scratch` in `src/original.rs` has the
form of Rust Anything's in `src/harness.rs`. It is now `adapted`, with Erkam Yaman's notice in the file, NOTICE and
provenance.md. NOTICE also names the operations whose idea came from there.

The licence texts of Rust Anything, Rattle and AnTT are unchanged, and `native-ci.sh` compared Rattle's with
the checkout byte for byte. `--check` now also compares each row's origin with the script's rules, so a row
cannot be edited into something else unnoticed. A comparison of text cannot show where an idea came from, nor
find code that was rewritten.

## 4. Documentation

- **README**: all 26 commands, the 25 tools, prompts, resources, `--root`, `--read-only`, which commands run a
  project's code, that there is no sandbox, and what the benchmarks do not show.
- **SECURITY**: which commands and tools run code; what `--root` limits, and that it does not limit that code.
- **CONTRIBUTING**: the new paths, how to add a file's origin without the fork, the rule on notices, raw logs.
- **docs/MCP.md**: what was tried with which client, links, `--root` in every example.
- **docs/MCP_CAPABILITY_MATRIX.md**: all 38 tools of Rust Anything: 18 done here, 3 possible, 15 that need a
  part which does not exist, 2 left out.
- **docs/MCP_REFERENCE_ANALYSIS.md**: marked as the record of the 11-tool version.
- `docs/design.md` was checked and already right. A test holds MCP.md to the server's tools and arguments.

## 5. MCP clients

Against `target/release/rattle-anything` with SHA-256 `82ba92768282…`, and real Rattle:

| Client | Result | What was done |
| --- | --- | --- |
| Python SDK `mcp` 2.4.0 | **PASS** | all 25 tools called, with input and output schemas validated; 7 prompts, 37 resources and 8 templates listed; one prompt and two resources read; `self_test` 13 of 13; `clamp_rt` proved (`98a0730ec5d7`); a planted fault refused by `verify_proofs` and `run_gate` |
| the same, without Rattle | **PASS** | what needs Rattle is `BLOCKED`, as CI expects |
| MCP Inspector 2.20.0 | **PASS** | 12 tools called, among them `run_gate` with a real proof; prompts, resources and templates listed and read; 10 tools with `--read-only`; `/etc` refused |
| OpenCode 2.6.4 | **PASS**, with a script as the model | connected; 7 tools called through its `execute` tool, among them `replay_unit` with real Rattle; `/etc` refused |
| Claude Code 2.1.353, Haiku 5.5 | **PASS** | 7 calls of 6 tools, among them `run_gate` with `complete_verified: true`; `/etc` refused |
| Claude Desktop | **NOT VERIFIED** | not installed here |

```sh
export RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle RATTLE_ANYTHING_CORE_BIN=$PWD/native/bazel-bin/cli/rattle_anything
scripts/mcp-clients.sh target/release/rattle-anything        # Python SDK, Inspector, OpenCode
claude -p "<the seven calls>" --mcp-config mcp.json --strict-mcp-config --setting-sources "" \
  --allowedTools mcp__rattle-anything --model haiku          # Claude Code, with an account
```

Limits: OpenCode's run shows that its client works with the server, and not how a model chooses tools. Claude
Code was one run with exact instructions. The Inspector did not call the other 13 tools.

## 6. CI and security

| Check | Result |
| --- | --- |
| `scripts/native-ci.sh`, empty proof cache, on a copy with the same files | **PASS**: 432 verdicts, 2 units proved, 3 replayed, 7 of 7 planted faults refused for the planted reason. The proved executables are those of `5720343d` |
| `scripts/third-party-licenses.py` | **PASS**: 178 crates |
| `cargo audit`, 1,663 advisories | **PASS**: none applies |
| root confinement | **PASS** after the fix below |
| `--read-only` | **PASS**: exactly 10 tools, no other can be called |
| cancelling a real proof, and SIGTERM during one | **PASS**: no process of the server was left after 4 seconds, and it answered the next call |
| schemas | **PASS**: every tool refuses unknown arguments, and results match the output schema |
| search for secrets in all files | no key or token found |
| the workflow on GitHub | **NOT VERIFIED**: there is no remote. Its steps were run here one by one |

**The hole in `--root`.** A path was judged after following its links, but files inside a unit were then used by
name. A unit is now searched for links each time it is opened, and refused with `outside_roots` if one leads
out. Bazel's own `bazel-*` links are left out. The new test covers nine tools and three kinds of link in a unit,
and the two other ways. It was run with each of the three guards taken away, and failed each time. The command line has no such limit, as
before.

What stays: the check is made when a call begins, so a program that swaps files meanwhile can get around it. And
`--root` never limits the project's own code, which the tools run without a sandbox.

`destructiveHint` is false for tools that run code, such as `record_original`, which replaces a recording.
`openWorldHint` is true for them. Whether a client should ask more often is worth a thought before 0.1.0.

## 7. Tests

On the tree of this report:

| Check | Result |
| --- | --- |
| `cargo fmt --check` | pass |
| `cargo clippy --locked --all-targets -- -D warnings` | pass, no warnings |
| `cargo build --release --locked` | pass, the binary of section 5 |
| `cargo test --locked` | **127 passed, 0 failed, 0 ignored**: library 55, cli 5, gate 19, mcp 20, mcp_services 21, replay 7 |
| `git diff --check`, staged and not | pass |
| `scripts/provenance.py --check` | pass |
| `scripts/vectors.py --check`, `scripts/third-party-licenses.py`, `cargo audit` | pass |
| syntax of all shell and Python scripts | pass |

`native-ci.sh` ran before the last edits of the report, the native-ci README, the new results file and the two
provenance files. All other files are the same, byte for byte.

The one new test is the one for links. The tests that another session had changed before this phase were read:
they follow changed behaviour, and none accepts what was refused before.

## 8. Benchmarks

The originals of the three raw logs are unchanged, in a private backup. The published copies have `<home>` and
`<snap>` in the place of local folders. `sanitize.py` changed text in 8 of 1,640 lines: the paths of the toolchains,
and one error message that six failed builds repeat. All 1,542 runs, with every time and size, are identical, and
`analyze.py` makes the same tables, charts and reports from the copies.

| Log | Environment | Valid runs | SHA-256 of the original | SHA-256 as published |
| --- | --- | --- | --- | --- |
| `run_20261220T122928Z.jsonl` | Snap sandbox | 170 of 170 | `5baceb1c0e9f2b648ee0774bb9579f98ac6a31dc3e8673ac287ebc663c59dd63` | `1a5d5c988e6c46cf1d8095cf3a2eab7fdc92b855e8ff5fd5dde7b0ee28138f60` |
| `run_20261220T123938Z.jsonl` | ordinary shell, unused | 686 of 686 | `63204385aafe31117835aa6cbd159cf1fc84621561177ee43c7acbc69ead9553` | `68ace09a90ac8fd32df0d4cc6d37a812814176bf8428f764688fa02094577eb7` |
| `run_20261220T130518Z.jsonl` | ordinary shell | 686 of 686 | `0f197f85cefe93fe2e8e8fb2c826afa629af54245e73ac971acbf37bbe2a05e2` | `a879cfd6dbeed35b5058684df1511edf63769ada10031d28f6443ae746ad72f7` |

- **Two environments, two reports**: five languages in an ordinary shell, and Go with Python in a Snap sandbox.
  `analyze.py` refuses to put several logs into one report. The tables of the first run came out identical.
- **Peak memory of 0**: the audit says that these programs end too soon to be measured. That is not it:
  `collatz_sum` runs for 150 ms and also shows 0. The cause was not established.
- **Wall times** are seen by looking every millisecond. Values under about 5 ms cannot be told apart, so the
  audit's "wins" on `startup` and small sizes say nothing.
- **The rebuild test** adds a comment. Nothing is known about incremental builds of changed code.
- All Rattle programs are unproved builds. Nothing here shows that a language is faster in general.

## 9. Remaining blockers

1. `scripts/native-ci.sh` has to pass on a clean clone of the commit with this report.
2. The workflow has to pass on GitHub, for which there is no repository yet. Creating one, tagging and publishing
   are the owner's decisions.

**Good to have:** Claude Desktop, one benchmark run with all six languages, a rebuild test with changed code.

## 10. Readiness

| | |
| --- | --- |
| Attribution and licences | ready |
| Documentation | ready |
| Checks and tests, on this machine | pass |
| Reproducible from a commit | committed; `native-ci.sh` on that commit follows it |
| Workflow on GitHub | **not verified** |
| **Public release of v0.1.0-rc1** | **not yet** |

## 11. State of the repository

Branch `main`, with one commit for this phase on top of `2557cde5d1619379dfde5bb21d7740fccd2e110a` (10 commits). No
remotes, no tags, no stash. A report cannot name the hash of its own commit: `git log` does. Left out on purpose:
the internal audit and the original raw logs. Before the commit, the first column being what was staged:

```
 M CHANGELOG.md
 M CONTRIBUTING.md
 M NOTICE
 M README.md
 M SECURITY.md
 M docs/MCP.md
 M docs/MCP_REFERENCE_ANALYSIS.md
 M docs/design.md
 M docs/provenance.md
 M docs/provenance.tsv
 M examples/escape-string-regexp/rattle-anything/escape_rt/.gitignore
 M examples/python/rattle-anything/clamp_rt/.gitignore
 M examples/python/rattle-anything/middle_rt/.gitignore
 M examples/python/rattle-anything/quote_csv_field_rt/.gitignore
 M examples/typescript/rattle-anything/text_rt/.gitignore
 M reports/native-ci/README.md
 M scripts/mcp-client.py
 M scripts/mcp-clients.sh
 M scripts/provenance.py
 M src/analyze/typescript.rs
 M src/commands.rs
 M src/gate.rs
 M src/job.rs
 M src/lib.rs
 M src/main.rs
RM src/mcp.rs -> src/mcp/mod.rs
 M src/original.rs
 M src/progress.rs
 M src/proof.rs
 M src/recording.rs
 M src/replay.rs
 M src/scaffold.rs
 M src/unit.rs
 M tests/common/mod.rs
 M tests/mcp.rs
?? benchmarks/
?? docs/MCP_CAPABILITY_MATRIX.md
?? docs/guides/
?? reports/RELEASE_HARDENING_PHASE1.md
?? reports/native-ci/working-tree-20261220.json
?? scripts/mcp-inspector.py
?? scripts/scripted-model.py
?? src/experiments.rs
?? src/inspect.rs
?? src/mcp/tools.rs
?? src/mutants.rs
?? src/prompts.rs
?? src/resources.rs
?? tests/common/server.rs
?? tests/mcp_services.rs
```
