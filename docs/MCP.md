# The MCP server

`rattle-anything mcp` gives an agent the same operations as the command line, over the
[Model Context Protocol](https://modelcontextprotocol.io). It analyzes Python and TypeScript code, plans and
generates Rattle units, records originals, compares ports with them, compiles, proves, and gates.

It translates no code. The agent, or a person, writes each port and its contracts.

## Install

Building needs Rust 1.97 or newer, and nothing else of this project's.

```sh
cargo install --locked --path .        # in a checkout of this repository
rattle-anything doctor
```

| Tools | Also need |
| --- | --- |
| `analyze_project`, `plan_migration`, `generate_unit`, `refresh_unit`, `migration_status`, `toolchain_status` | `python3` (3.9 or newer) to read Python files |
| `record_original` | `python3`, or `node` (22.18 or newer) for TypeScript |
| `compile_unit`, `replay_unit`, `verify_proofs`, `run_gate` | x86-64 Linux, Bazelisk as `bazel`, the pinned Rattle compiler, and the native core: see [the README](../README.md#install) |

What is missing makes a tool answer `BLOCKED`. Nothing stands in for it.

## Start

A client starts the server itself, as `rattle-anything mcp`. There are no options. The server speaks over
standard input and output, writes only protocol messages there, and ends when its input does. These
environment variables reach it through the client's configuration:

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
  -- rattle-anything mcp
```

Or, for one project, in its `.mcp.json`:

```json
{
  "mcpServers": {
    "rattle-anything": {
      "command": "rattle-anything",
      "args": ["mcp"],
      "env": {
        "RATTLE_ANYTHING_RATTLE_HOME": "/path/to/rattle",
        "RATTLE_ANYTHING_CORE_BIN": "/path/to/rattle-anything/native/bazel-bin/cli/rattle_anything"
      }
    }
  }
}
```

### Claude Desktop

The same `mcpServers` object, in `claude_desktop_config.json` (Settings, Developer, Edit Config). Claude
Desktop needs another server, or you, to edit files: this one does not write ports.

### OpenCode

In `opencode.json`, or with `opencode mcp add rattle-anything -- rattle-anything mcp`:

```json
{
  "mcp": {
    "servers": {
      "rattle-anything": { "type": "local", "command": ["rattle-anything", "mcp"] }
    }
  }
}
```

### What was tried

On 20 December 2026, on Linux:

| Client | Result |
| --- | --- |
| Official Rust SDK, `rmcp` 3.16.0 | connects and gates a unit, in every run of `cargo test` |
| Official Python SDK, `mcp` 2.4.0 | calls all 11 tools, also with the real Rattle, and checks each schema |
| MCP Inspector 2.20.0, on the official TypeScript SDK | lists the tools and calls one |
| Claude Code 2.1.353 | connects, lists the tools, and a model called `analyze_project` |
| OpenCode 2.6.4 | connects and finds 11 tools; no model was asked |
| Claude Desktop | **not tried**: it is not on this machine. The configuration is the one Claude Code reads |

`scripts/mcp-clients.sh` repeats the second, third and fifth.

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

Stable codes in `error`: `invalid_arguments`, `not_found`, `no_unit`, `already_exists`, `nothing_to_migrate`,
`unreadable_source`, `unsupported_language`, `unsupported_function`, `missing_program`, `toolchain_missing`,
`not_recorded`, `untrusted_recording`, `unseen_inputs_not_run`, `compile_failed`, `behavior_differs`,
`not_proved`, `gate_failed`, `gate_blocked`, `timed_out`, `internal_error`, and `failed` for the rest. A tool
that does not exist is a protocol error, `-32602`.

## Tools

Unknown arguments are refused. Relative paths start at the folder that the client started the server in, so
give full ones. `tools/list` has the complete schemas.

### `toolchain_status`

What this machine has: compiler, checkout, Bazel, native core, Python, Node, and whether the compiler is the
pinned one. No arguments. `BLOCKED` when units cannot be proved here.

### `analyze_project`

Languages, functions, signatures, and what each function can become: `prove`, `replay`, or `stay` with a reason.
Runs no project code.

| Argument | Type | |
| --- | --- | --- |
| `path` | string, required | a source file or a folder |
| `offset` | integer | skip this many files; default 0 |
| `limit` | integer | at most this many files; default 50. `PARTIAL` with `page.next_offset` when more are left |

### `plan_migration`

Units to make, the Rattle signature of each function, what is `unsupported` and why, what exists already, and the
`requirements` that someone has to settle. Writes nothing. Takes `path`, `offset` and `limit` as above.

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

### `refresh_unit`

Writes the generated files again after a change to `rattle-anything.json`, and returns the code. Takes `unit`,
the unit's folder (string, required).

### `record_original`

Runs the original, and keeps what it answers as the cases that the port has to match.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `cases` | integer | generated inputs per function; default 200 |
| `seed` | integer | default 1 |
| `int_low`, `int_high` | integers | the range of generated integers; both or neither |
| `inputs` | string | a file with more inputs, one `{"fn": "name", "args": [...]}` on each line |

### `compile_unit`

Compiles the port without proofs. Takes `unit`.

### `replay_unit`

Compiles the port as it is now, and compares it with the original. Passed, failed and skipped cases are counted
apart, for recorded and for unseen inputs. A skipped case is one whose answer the port's types cannot hold.

| Argument | Type | |
| --- | --- | --- |
| `unit` | string, required | the unit's folder |
| `unseen_inputs` | integer | new inputs per function, and up to as many recorded ones with one argument changed; default 50, 0 for none |
| `unseen_seed` | integer | try the inputs of an earlier run again |

### `verify_proofs`

Proves the contracts with the pinned Rattle and AnTT, and checks that trivial bodies fail them. `SUCCESS` returns
the evidence: contracts, digests of sources and executable, toolchain. Takes `unit`.

### `run_gate`

The verdict: compiles, proves, and compares the proved executable with the original. `SUCCESS` only for a
complete verified migration. Takes `unit`, `unseen_inputs` and `unseen_seed` as above, and:

| Argument | Type | |
| --- | --- | --- |
| `require_proof` | boolean | default true. With false, a pass is `PARTIAL` and proves nothing |

### `migration_status`

How far each unit below a folder is: `stage`, `blockers`, the last gate's result, whether that is still about the
current code, and what to do next. Runs nothing. Takes `path`, a unit or a folder above several (string,
required).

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

- **`record_original`, `replay_unit` and `run_gate` run the project's code** with your rights, and
  `compile_unit` and `verify_proofs` run Bazel on it. There is no sandbox. Use them on code that you trust, and
  let the client ask before them: they are marked `openWorldHint`.
- The server reads and writes wherever your account can, at the paths that a client names.
- It opens no network port and sends nothing. Bazel may download Rattle's dependencies.
- It refuses to record an answer that holds the value of an environment variable named like a secret.
- Results hold source code, paths and compiler output, which your client passes to its model.
- A unit comes from the project, so text in it can try to instruct the agent. The verdict does not depend on what
  an agent believes: the native core gives it.

## Troubleshooting

| You see | Do |
| --- | --- |
| the client cannot start the server | give the full path that `command -v rattle-anything` prints |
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
- The server has tools only: no prompts, no resources, and no HTTP transport.
- It has no tool that writes a port or a contract.
- When the input ends, calls that still run get five seconds, and are then stopped.
- The file that `migration_status` reads is a plain one that anyone can edit. Only a gate gives a verdict.

How this server came to be is in [MCP_REFERENCE_ANALYSIS.md](MCP_REFERENCE_ANALYSIS.md).
