# The reference MCP server, and the plan for ours

Rust Anything is a separate project by Erkam Yaman. Its MCP server was read and run to learn how such a
server behaves with real clients. Nothing here depends on it, and no code was taken from it for the server
described in part 2. Part 1 is what was **observed**. Part 2 is what Rattle Anything **does instead**, and
why. [MCP.md](MCP.md) describes the result.

> **This is the record of the first version**, which had 11 tools, and no prompts or resources. Part 2 is what was
> planned then. The server now has 28 tools, 7 prompts and resources, in `src/mcp/`, `src/prompts.rs` and
> `src/resources.rs`: [MCP_CAPABILITY_MATRIX.md](MCP_CAPABILITY_MATRIX.md) goes through all 38 tools of Rust
> Anything again and says what became of each.

## 1. Observed in Rust Anything

Source read: the fork this project grew in, at `7f9c68be`, whose `src/mcp.rs` holds Rust Anything's server.
Program run: Rust Anything 6.1.0, built from its commit `2cdee6d4` outside its repository. Where its
documentation and its code differ, the code counts.

### Protocol

| | Observed |
| --- | --- |
| SDK | none: JSON-RPC 2.0 by hand, over `serde_json` |
| Transport | standard input and output only, one message on each line; no HTTP |
| Start | `rust-anything mcp` |
| Versions | 2025-06-18 (offered by default), 2025-03-26, 2024-11-05; also the 2026-07-28 form without a handshake |
| Methods | `initialize`, `server/discover`, `ping`, `tools/list`, `tools/call`, `prompts/list`, `prompts/get`, `resources/list`, `resources/read`, `skills/list`, `skills/get` |
| Capabilities | tools, prompts, resources, and a skills extension; no `listChanged`, no subscriptions |
| Errors | `-32700` for text that is no JSON, `-32601` for an unknown method, `-32002` for an unknown resource, `-32603` for a panic |

### Lifecycle

- Each `tools/call` runs on a thread of its own, and one thread owns standard output, so a `ping` is
  answered during a long call.
- `notifications/cancelled` ends the call's process groups, and that request gets no answer.
- With a `progressToken`, a call sends one notification when it starts and one when it ends.
- At the end of input, running calls may finish; cancelled ones get up to five seconds.

### Tools

- 38 tools, or 48 in the fork. Names are short verbs (`analyze`, `bridge`, `record`, `gate`) and families
  (`app_*`, `obligations_*`).
- Registration is one JSON literal with every schema, a second table with the annotations, and a `match` on
  the name that reads each argument by hand.
- Schemas name types, descriptions and required arguments. None of the 38 sets `additionalProperties`, and
  none has an `outputSchema`.
- **An unknown argument is ignored**: `analyze` with `"surprise": true` runs. A missing or mistyped one is
  refused by name ("`crate` must be a string, not 5").
- An unknown tool is a tool result with `isError`, not a protocol error.

### Results

- The result's JSON stands both as text and as `structuredContent`. Its shape differs for each tool.
- Tools with a verdict add `verdict` (`pass`, `fail`, `pending`) and `ok`, and set `isError` for a verdict
  that is not a pass.
- A failure has `{code, message, retryable, next}`. The code is found by matching the words of the message
  against an ordered table. The project's own list of pitfalls records a case where the words of one
  failure matched the rule of another.
- An answer of more than 32,768 bytes becomes a summary, and a tool named `result` reads the rest.

### Clients

- `setup` writes the configuration of Claude Code, Codex, Cursor, Gemini CLI and OpenCode. The documentation
  shows `.mcp.json` and OpenCode's form by hand.
- `server.json` describes the npm package for the MCP registry, with the stdio transport.

### Tests

- Unit tests speak JSON lines to the server's functions: negotiation, cancellation, a ping during a slow
  call, argument types, the shape of failures.
- `tests/tools.rs` starts the real program, and holds the tool list, the command line and a generated
  document to each other.
- No test was found that connects an official MCP client.

## 2. Planned for Rattle Anything

| Question | Rust Anything (observed) | Rattle Anything (planned) |
| --- | --- | --- |
| Protocol | by hand | `rmcp`, the official Rust SDK (Apache-2.0) |
| Transport | stdio | stdio. Nothing needs a network port, and opening one to a program that runs code is a risk of its own |
| Tools | 38, for Rust | 11, for Rattle and AnTT |
| Prompts, resources, skills | yes | no, and not advertised |
| Input schema | by hand, beside the code that reads it | derived from the types that the arguments are read into, closed to unknown names |
| Output schema | none | one, for every tool |
| Outcome | `ok` and `verdict`, on some tools | `status` on every result: `SUCCESS`, `FAILED`, `BLOCKED`, `UNSUPPORTED` or `PARTIAL` |
| Failure codes | from the words of a message | attached where the failure arises |
| Claims | in each tool's own form | `evidence` on every result: compiled, tested, proved and complete are four answers |
| Unknown argument | ignored | refused |
| Unknown tool | tool error | protocol error `-32602`, as the specification says |
| Large answers | budget and a paging tool | `offset` and `limit` on the two tools that read whole projects |
| Cancellation | kills process groups | the same behaviour, also when the client leaves or sends SIGTERM |
| Progress | start and end | every five seconds, with the stage, so that a client's time limit can wait for a proof |

### Audit of what existed

The first server here had 11 tools, its own JSON-RPC, one thread, and no way to cancel. It could not say
that a result was blocked except inside a tool's own JSON, and errors were only text. Three things that an
agent needs did not exist at all: a plan, the generated code in the answer, and the state of more than one
unit.

### Layers

```
MCP client
  -> src/mcp.rs       protocol: rmcp, the tool registry, argument types, the envelope
  -> src/commands.rs  application: one function for each operation, also behind the command line
  -> src/analyze, plan, scaffold, recording, replay, gate, progress, proof
  -> src/process.rs   execution: Python, Node, Rattle, Bazel, the native core
```

`mcp.rs` holds no rule about migrations. The command line calls the same functions, and the native core in
Rattle still gives every verdict.

### Tools

| Tool | Command line | Does |
| --- | --- | --- |
| `toolchain_status` | `doctor` | what this machine has |
| `analyze_project` | `analyze` | languages, functions, signatures, what can move |
| `plan_migration` | `plan` (new) | units to make, what is unsupported, what is unresolved |
| `generate_unit` | `new` | writes a unit, and returns its code |
| `refresh_unit` | `refresh` | writes the generated files again, and returns them |
| `record_original` | `record` | runs the original, keeps its answers |
| `compile_unit` | `compile` | compiles without proofs |
| `replay_unit` | `replay` (new) | compiles, then compares on recorded and on unseen inputs |
| `verify_proofs` | `verify` | proves the contracts |
| `run_gate` | `gate` | all of it, with the native core's verdict |
| `migration_status` | `status` | every unit's state, blockers and next steps |

### Rules

1. `isError` is true for `FAILED`, `BLOCKED` and `UNSUPPORTED`. `PARTIAL` names what is missing.
2. Code that nobody has ported yet is `PARTIAL`, never `SUCCESS`.
3. A pass without proofs is `PARTIAL`, and `evidence.proved` is then `null`.
4. `evidence` holds what this very call established. What an earlier call found is in `result`.
5. Only protocol messages go to standard output.

### Stages

1. This document.
2. Application: typed failures, outcomes, plan, replay, status of many units, cancellation.
3. Protocol: `rmcp`, registry, schemas, envelope, progress, shutdown.
4. Tests: each tool over the protocol, with its blocked and failed forms; then real clients.
5. Documentation, provenance, and every earlier check again, the native proofs included.
