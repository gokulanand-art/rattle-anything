# The MCP server

`rattle-anything mcp` gives an agent the same operations as the command line, over the
[Model Context Protocol](https://modelcontextprotocol.io). It analyzes Python and TypeScript code, plans and
generates Rattle units, inspects and edits ports and contracts, records originals, searches for differences,
tests mutations, compiles, proves, gates, and writes Markdown reports.

It translates no code. The agent, or a person, writes each port and its contracts.

## Install

Building needs Rust 1.97 or newer, and nothing else of this project's.

```sh
cargo install --locked --path .        # in a checkout of this repository
rattle-anything doctor
```

| Tools | Also need |
| --- | --- |
| `toolchain_status`, `analyze_project`, `plan_migration`, `generate_unit`, `inspect_unit`, `write_port`, `inspect_contracts`, `set_contract`, `refresh_unit`, `inspect_recording`, `explain_gate`, `gate_history`, `inspect_evidence`, `migration_status`, `project_report` | `python3` (3.9 or newer) to read Python files |
| `record_original`, `add_cases`, `check_original`, `profile_workload`, `capture_cases` | `python3`, or `node` (22.18 or newer) for TypeScript (`capture_cases` is Python only) |
| `compile_unit`, `replay_unit`, `search_differences`, `mutate_port`, `verify_proofs`, `run_gate`, `go`, `self_test` | x86-64 Linux, Bazelisk as `bazel`, the pinned Rattle compiler, and the native core: see [the README](../README.md#install) (without it, `self_test` still checks that edited recordings are refused, `go` stops where hand-written code or Rattle is needed, and the others answer `BLOCKED`) |

What is missing makes a tool answer `BLOCKED`. Nothing stands in for it.

## Start

A client starts the server itself, as `rattle-anything mcp`. The server speaks over standard input and output,
writes only protocol messages there, and ends when its input does or when it receives `SIGTERM`, `SIGINT` or
`SIGHUP`. Options:

| Option | Meaning |
| --- | --- |
| `--root DIR` | a folder that tools and resources may use (repeatable). Defaults to the current folder; if started at `/` or `$HOME`, no folder is open until you pass `--root` |
| `--read-only` | offer only the tools that write nothing and run none of the project's code |

These environment variables reach it through the client's configuration:

| Variable | Meaning |
| --- | --- |
| `RATTLE_ANYTHING_RATTLE_HOME` | the Rattle checkout |
| `RATTLE_ANYTHING_CORE_BIN` | the native core, `native/bazel-bin/cli/rattle_anything` |
| `RATTLE_ANYTHING_BAZEL_CACHE` | another folder for Bazel's cache, or `off` |
| `PATH` | has to lead to `python3`, `node` and `bazel`. Programs that start from a desktop often have a shorter one |

## Configure a client

Use the full path of `rattle-anything` if the client does not find it.

### Claude Code

```sh
claude mcp add rattle-anything \
  -e RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle \
  -e RATTLE_ANYTHING_CORE_BIN=/path/to/rattle-anything/native/bazel-bin/cli/rattle_anything \
  -- rattle-anything mcp --root /path/to/project
```

Or, for one project, in its `.mcp.json`:

```json
{
  "mcpServers": {
    "rattle-anything": {
      "command": "rattle-anything",
      "args": ["mcp", "--root", "/path/to/project"],
      "env": {
        "RATTLE_ANYTHING_RATTLE_HOME": "/path/to/rattle",
        "RATTLE_ANYTHING_CORE_BIN": "/path/to/rattle-anything/native/bazel-bin/cli/rattle_anything"
      }
    }
  }
}
```

### Claude Desktop

The same `mcpServers` object, in `claude_desktop_config.json` (Settings, Developer, Edit Config). Pass
`--root` pointing at your project folder. Claude Desktop can edit a unit's port with `write_port` and its
contracts with `set_contract`.

### OpenCode

In `opencode.json`, or with `opencode mcp add rattle-anything -- rattle-anything mcp`:

```json
{
  "mcp": {
    "servers": {
      "rattle-anything": { "type": "local", "command": ["rattle-anything", "mcp", "--root", "/path/to/project"] }
    }
  }
}
```

### What was tried

On 20 December 2026, on x86-64 Linux, with the pinned Rattle, against a release build of this version and a copy
of `examples/`:

| Client | What it did |
| --- | --- |
| Official Rust SDK, `rmcp` 3.16.0 | in `cargo test`, with a stand-in for Rattle: tools, prompts, resources, and a gate |
| Official Python SDK, `mcp` 2.4.0 | called every exposed tool and checked each call against its schemas; 7 prompts listed and one read; 37 resources and 8 templates listed and two read; proved `clamp_rt`, and had a planted fault refused. Also without Rattle, as CI runs it |
| MCP Inspector 2.20.0, on the official TypeScript SDK | called 12 of the tools, with a real proof; listed and read prompts, resources and templates; `--read-only`; a path outside of `--root` was refused |
| OpenCode 2.6.4 | connected, and called 7 tools, one of them with a path that was refused. A script stood in for the model, so this shows that OpenCode can use the server, and not how well a model does |
| Claude Code 2.1.353 | a model (Haiku 5.5) called 6 tools, a real proof among them, and was refused a path outside |
| Claude Desktop | **not verified**: it is not on this machine. The configuration above follows its documented form |

`scripts/mcp-clients.sh` repeats all of it but Claude Code, which needs an account.

## Results

Every tool answers in one form, `rattle-anything/result@1`, as `structuredContent` and as the same JSON in a
text block:

| Field | Holds |
| --- | --- |
| `status` | see below |
| `summary` | one line |
| `evidence` | `compiled`, `tested`, `proved`: true, false, or null where this call did not look; and `complete_verified` |
| `result` | the tool's own details |
| `artifacts` | files that the call wrote or built, with their role |
| `warnings` | what the status does not say |
| `next` | tools to call, with arguments that work as they stand, or files to edit |
| `error` | `code` and `message`, or null |
| `execution` | server, version, start and duration |

| Status | Means | `isError` |
| --- | --- | --- |
| `SUCCESS` | all that was asked for was done, and held | false |
| `PARTIAL` | some of it. `result` and `warnings` name the rest | false |
| `FAILED` | it ran and did not hold, or the request was wrong | true |
| `BLOCKED` | it could not run. Nothing is claimed | true |
| `UNSUPPORTED` | this project cannot do it for this input | true |

**Tested is not proved.** `tested` is about the inputs that were tried. `proved` is about the contracts. Only
`run_gate` can set `complete_verified`, and only on the word of the native core.

Stable codes in `error`: `invalid_arguments`, `invalid_contract`, `not_found`, `no_unit`, `no_evidence`,
`outside_roots`, `already_exists`, `changed_meanwhile`, `nothing_to_migrate`, `nothing_to_mutate`,
`nothing_captured`, `workload_failed`, `unreadable_source`, `unsupported_language`, `unsupported_function`,
`missing_program`, `toolchain_missing`, `not_recorded`, `untrusted_recording`, `unseen_inputs_not_run`,
`not_compiled`, `compile_failed`, `behavior_differs`, `not_proved`, `gate_blocked`, `selftest_failed`,
`cancelled`, `timed_out`, and `internal_error`. Unknown tools and prompts return protocol error `-32602`;
unknown or out-of-root resources return `-32002`.

## Tools

The server exposes 28 tools. Unknown arguments are refused. Relative paths start at the folder that the client
started the server in, and every path must stay inside a folder passed with `--root` (or the current folder by
default). `tools/list` has the complete schemas.

### `toolchain_status`

What this machine has: compiler, checkout, Bazel, native core, Python, Node, and whether the compiler is the
pinned one. No arguments. `BLOCKED` when units cannot be proved here. Read-only.

### `analyze_project`

Languages, functions, signatures, and what each function can become: `prove`, `replay`, or `stay` with a reason.
Runs no project code. Read-only.

| Argument | Type | |
| --- | --- | --- |
| `path` | string, required | a source file or a folder |
| `offset` | integer | skip this many files; default 0 |
| `limit` | integer | at most this many files (at least 1); default 50. `PARTIAL` with `page.next_offset` when more are left |

### `plan_migration`

Units to make, the Rattle signature of each function, what is `unsupported` and why, what exists already, and the
`requirements` that someone has to settle. Writes nothing. Read-only. Takes `path`, `offset` and `limit` as above.

### `profile_workload`

Runs a real Python or Node workload under its language profiler, measures the analyzed functions, and ranks
them: `can_migrate`, `safe_to_migrate`, `worth_migrating` (measured share above the threshold, and the run is
long enough) and `recommendation` (`migrate-first`, `migrate` or `stay`). Times measure the original workload
only: no port is called, and no speedup is promised. Runs the workload with your rights.

| Argument | Type | |
| --- | --- | --- |
| `path` | string, required | a source file or a folder |
| `workload` | array of strings, required | the workload command, such as `["python3", "bench.py"]` |
| `seconds` | integer | stop the workload after this many seconds; default 60, from 1 to 600 |
| `min_share` | number | minimum share of the measured run for `migrate-first`; default 0.05, from 0 to 1 |

### `generate_unit`

Makes a unit and returns its code. It is **always `PARTIAL`**: the port is empty, and `result.incomplete` says
what has to be written.

| Argument | Type | |
| --- | --- | --- |
| `source` | string, required | the file that holds the functions |
| `functions` | array of strings | only these; default all that can move |
| `out` | string | the unit's folder; default `rattle-anything/<name>` beside the source |
| `name` | string | the crate's name |
| `prove` | boolean | lay it out for proofs; default decided by its functions |

### `inspect_unit`

Reads a unit: each function with its Rattle signature beside the original code, every file with its role, digest
and whether it is still as generated, and the text of the port or of the files you name. Runs nothing. Read-only.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `files` | array of strings | return the text of these files instead of the port, by their paths in the unit |

### `write_port`

Writes one file of a port: the Rattle implementation, or a spec, proof or lemma in a bound unit (`port/src/*.rt`,
and `*.antt` in `port/specs`, `port/proofs` or `port/lemmas`). Refuses every other file. Compiles and checks
nothing; returns `PARTIAL` while a function body or a contract is still missing.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `content` | string, required | the whole text of the file |
| `path` | string | the file, by its path in the unit (default: the port) |
| `expected_sha256` | string | write only if the file still has this SHA-256, as `inspect_unit` gave it |

### `inspect_contracts`

Reads what a unit's contracts claim: each clause, problems visible without a proof, parameters that no clause
mentions, the trivial bodies that will be tried, and whether the last proof was about these clauses. `PARTIAL`
while a contract is missing or wrong. Proves nothing. Read-only.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `function` | string | only this function |

### `set_contract`

Replaces the contract of one function by named `ensures` clauses, checks them, and writes the generated files
that state them. Reports which earlier clauses are gone. A refused contract changes nothing. Proves nothing.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `function` | string, required | the function whose contract this is |
| `ensures` | array of objects, required | named clauses `{name, clause}` that replace the existing ones |

### `refresh_unit`

Writes the generated files again after a change to `rattle-anything.json`, and returns the code. Never changes
the port. `PARTIAL` while a port or contract is missing.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |

### `record_original`

Runs the original, and keeps what it answers as the cases that the port has to match. Replaces the unit's
recording.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `cases` | integer | generated inputs per function; default 200 |
| `seed` | integer | default 1 |
| `int_low`, `int_high` | integers | the range of generated integers; both or neither |
| `inputs` | string | a file with more inputs, one `{"fn": "name", "args": [...]}` on each line |

### `inspect_recording`

Reads what the recorded cases of a unit cover: per function the number of cases and different answers, errors
by type, range of each parameter, examples, and gaps such as a parameter that is never negative. `FAILED` when
the recording was edited or is about another original. Runs nothing. Read-only.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `examples` | integer | show this many cases of each function; default 3, at most 20 |

### `add_cases`

Asks the original about inputs of your choice and adds its answers to the recording (you give inputs, never
answers). `record_original` replaces them later.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `cases` | array of objects, required | 1 to 1000 inputs, each `{"fn": "name", "args": [...]}` |

### `capture_cases`

Runs a Python workload or test suite, captures the inputs that it passes to a unit's original functions,
deduplicates and sorts them, and adds the original's answers to the recording. Only inputs come from the
workload: the original is asked again through the same recording path, so determinism, source fingerprints
and stale-recording detection stay intact. The unit needs a trusted recording first (`record_original`); a
missing or changed original is refused, not silently re-recorded. Runs the workload and the original with your
rights. `calls_seen` counts all calls seen; if an internal capture cap cut them off, a warning says so and
`calls_kept` gives the smaller number.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `workload` | array of strings, required | the Python workload command, such as `["python3", "tests.py"]` |
| `limit` | integer | keep at most this many new inputs; default 500, from 1 to 5000 |
| `seconds` | integer | stop the workload after this many seconds; default 60, from 1 to 600 |

### `go`

Coordinates the migration of a project folder or one unit, reusing the same application functions as the
other tools: analyze, plan, generate missing units, record originals, then for units whose port and
contracts are written compile, compare, optionally mutate, verify, gate and report. It stops and names the
edits where hand-written code is missing, and starts no agent. It refreshes stale generated files of a proof
unit before compiling, and optional mutation is reported but never a gate blocker. `SUCCESS` only when every
unit is completely verified; `PARTIAL` while a port or contract still has to be written; `FAILED` if any step
failed; `BLOCKED` when a missing toolchain (or other blocked prerequisite) stops the workflow. Runs project code
and the toolchain with your rights.

| Argument | Type | |
| --- | --- | --- |
| `path` | string, required | a project folder or a unit folder |
| `require_proof` | boolean | default true. With false, a pass is `PARTIAL` and proves nothing |
| `mutate` | boolean | also test mutations in copies of each port; default false |

### `check_original`

Asks the original every recorded input again and compares with what it answered when it was recorded. `FAILED`
lists answers that changed. `PARTIAL` when only its files changed. Changes nothing.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |

### `compile_unit`

Compiles the port without proofs. Takes `unit` (string, required).

### `replay_unit`

Compiles the port as it is now, and compares it with the original. Passed, failed and skipped cases are counted
apart, for recorded and for unseen inputs. A skipped case is one whose answer the port's types cannot hold.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `unseen_inputs` | integer | new inputs per function, and up to as many recorded ones with one argument changed; default 50, 0 for none |
| `unseen_seed` | integer | try the inputs of an earlier run again |

### `search_differences`

Compiles the port and tries new inputs round after round until it differs from the original or the time is up,
then shrinks the differing input. `FAILED` holds that input with both answers; `SUCCESS` is still no proof.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `seconds` | integer | look for this long after compiling; default 30, from 1 to 600 |
| `inputs` | integer | new inputs per function in each round; default 200, from 1 to 2000 |
| `seed` | integer | begin with the inputs of an earlier search |
| `keep` | boolean | add the inputs that differ to the recording; default false |

### `mutate_port`

Puts one small fault at a time in a copy of a port that matches its original, and checks whether the recorded
cases notice it and, with `prove`, whether the contracts refuse it. `PARTIAL` when any fault gets through. The
unit itself is not modified.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `limit` | integer | try at most this many faults; default 20, from 1 to 200 |
| `prove` | boolean | also try to prove each faulty port, which takes much longer; default false |

### `verify_proofs`

Proves the contracts with the pinned Rattle and AnTT, and checks that trivial bodies fail them. `SUCCESS` returns
the evidence: contracts, digests of sources and executable, toolchain. Takes `unit` (string, required).

### `run_gate`

The verdict: compiles, proves, and compares the proved executable with the original. `SUCCESS` only for a
complete verified migration. Takes `unit`, `unseen_inputs` and `unseen_seed` as above, and:

| Argument | Type | |
| --- | --- | --- |
| `require_proof` | boolean | default true. With false, a pass is `PARTIAL` and proves nothing |

### `explain_gate`

Reads why the last gate of a unit did not pass: each open check with the words of the compiler, prover or
comparison, whether it is still about the current code, and which tool to call next. Runs nothing. Read-only.
Takes `unit` (string, required).

### `gate_history`

Reads the results of a unit's earlier gates from `gate-history.jsonl`, newest first: what was compiled, tested
and proved, open checks, and digests. It is a plain editable log, not a verdict. Read-only.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `limit` | integer | show at most this many gates; default 20, at least 1 |

### `inspect_evidence`

Holds the saved proof evidence and last gate of a unit against the files as they are now: recording, sources,
contracts, proved executable, toolchain, trivial bodies. `SUCCESS` when every check still holds, `PARTIAL` with
the ones that do not, `BLOCKED` when there is no evidence. Runs nothing. Read-only. Takes `unit` (string,
required).

### `migration_status`

How far each unit below a folder is: `stage`, `blockers`, the last gate's result, whether that is still about the
current code, and what to do next. Runs nothing. Read-only. Takes `path`, a unit or a folder above several
(string, required).

### `project_report`

Writes up every unit of a folder as Markdown for a reviewer: what is compiled, tested and proved, the contracts,
what is open, and what proofs do not establish. Runs nothing.

| Argument | Type | |
| --- | --- | --- |
| `path` | string, required | a unit's folder, or a folder with units below it |
| `out` | string | also write the report to this `.md` file, which must not exist or be an earlier report |

### `self_test`

Creates a small unit in a temporary folder, plants known faults (edited recordings, wrong ports, and with `prove`
a weak contract and an edited generated file), and checks that each is refused for the right reason. Touches no
project.

| Argument | Type | |
| --- | --- | --- |
| `prove` | boolean | also test the proofs and the gate, which needs Rattle and takes minutes; default false |

## Prompts

The server advertises 7 prompts. Each wraps project text in non-escapable fenced data blocks with a prompt
injection warning, and runs no project code:

| Prompt | Arguments | Purpose |
| --- | --- | --- |
| `analyze_for_migration` | `path` (required) | decide which functions are worth moving, in what order, and what stays |
| `plan_unit` | `source` (required), `function` | plan one unit's signatures, contract clauses, inputs and risks |
| `implement_port` | `unit` (required) | guide writing and checking a unit's port |
| `review_contract` | `unit` (required), `function` | review whether a contract describes the original |
| `investigate_replay` | `unit` (required) | diagnose a replay difference from the smallest input |
| `investigate_gate` | `unit` (required) | diagnose each open check from the last gate |
| `review_evidence` | `unit` (required) | summarize compiled/tested/proved evidence for human approval |

## Resources

The server advertises read-only resources and templates under `rattle-anything://`:

| URI | MIME type | Content |
| --- | --- | --- |
| `rattle-anything://guide/{name}` | `text/markdown` | `workflow`, `contracts`, `types`, `results` |
| `rattle-anything://toolchain` | `application/json` | same output as `toolchain_status` |
| `rattle-anything://unit/{path}/{view}` | `application/json` | `status`, `files`, `contracts`, `recording`, `evidence`, `history` (`{path}` percent-encoded) |
| `rattle-anything://project/{path}/{view}` | `application/json` or `text/markdown` | `status` (JSON), `report` (Markdown) (`{path}` percent-encoded) |

`resources/list` enumerates the guides, `toolchain`, and views for up to 50 discovered units inside the
server's allowed roots. `resources/templates/list` publishes the parameterized `unit` and `project` templates.

## An example

A request, and the answer with some fields left out:

```json
{"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "run_gate",
  "arguments": {"unit": "/project/rattle-anything/clamp_rt"}}}
```

```json
{
  "schema": "rattle-anything/result@1",
  "tool": "run_gate",
  "status": "FAILED",
  "evidence": {"compiled": true, "tested": true, "proved": false, "complete_verified": false},
  "error": {"code": "gate_failed", "message": "status: FAILED (compilation: passed, behavior: passed, proof: failed, ..."}
}
```

The port compiled and gave every right answer, and the migration is still refused.

## Long calls

The first proof on a machine also proves Rattle's library, and can take many minutes. Calls run side by side;
those on one unit take turns. A client that sends a `progressToken` hears every five seconds that the call is
still there, and at which stage. A cancelled call ends the programs that it started, and a cancelled gate
leaves the last result as it was. Some clients give up after a minute: raise their limit (`MCP_TOOL_TIMEOUT`,
in milliseconds, for Claude Code), or run `rattle-anything verify` once in a terminal, which fills the cache.

## Security

- **`record_original`, `add_cases`, `capture_cases`, `check_original`, `profile_workload`, `go`,
  `compile_unit`, `replay_unit`, `search_differences`, `mutate_port`, `verify_proofs` and `run_gate` run project
  code, or a compiler on it, with your rights.** There is
  no OS sandbox: `--root` limits the paths that a client can name, and not what that code does. `self_test` runs
  code of its own. All are marked `openWorldHint`.
- Tool and resource paths are confined to the folders passed with `--root` (or the current folder by default).
  Links are followed before a path is judged, and a unit that holds a link to a place outside is refused.
  When started in `/` or `$HOME` without `--root`, no folder is open. `--read-only` removes all tools that write
  files or run project code.
- The server opens no network port and sends nothing. Bazel may download Rattle's dependencies.
- It refuses to record an answer that holds the value of an environment variable named like a secret.
- Results and prompts hold source code, paths and compiler output, which your client passes to its model.
- A unit comes from the project, so text in it can try to instruct the agent. Prompts fence project text and
  warn that it is data, and the verdict never depends on what an agent believes: the native core gives it.

## Troubleshooting

| You see | Do |
| --- | --- |
| the client cannot start the server | give the full path that `command -v rattle-anything` prints |
| `FAILED`, `outside_roots` | pass `--root /path/to/project` when starting `rattle-anything mcp` |
| `BLOCKED`, `toolchain_missing` | call `toolchain_status`; set the variables above in the client's configuration |
| `BLOCKED`, `missing_program` | the client's `PATH` lacks `python3` or `node` |
| `FAILED`, `untrusted_recording` | the original or its cases changed: call `record_original` |
| "edited, or the manifest changed after it" | call `refresh_unit` |
| stage `in_progress` after a pass | something changed since the last gate: call `run_gate` |
| OpenCode lists no server at first | list again; its service reads the configuration in the background |
| a timeout in the client | see *Long calls* |

## Limits

- Python and TypeScript functions over booleans, integers, floats, strings and flat lists. `analyze_project`
  says why another one stays.
- Proofs have been done for functions over integers and booleans, and for two examples.
- The server speaks stdio only: no HTTP transport.
- When the input ends or a signal arrives, calls that still run get three seconds, and are then stopped.
- `rattle-state.json` and `gate-history.jsonl` are plain files that anyone can edit. Only a gate gives a verdict.

How this server came to be is in [MCP_REFERENCE_ANALYSIS.md](MCP_REFERENCE_ANALYSIS.md), and
[MCP_CAPABILITY_MATRIX.md](MCP_CAPABILITY_MATRIX.md) holds its tools against those of Rust Anything.
