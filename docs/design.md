# Design

## Who does what

| Part | Written in | Does |
| --- | --- | --- |
| `native/core` | Rattle, proved | decides whether a gate passed, and whether a unit is completely verified |
| `native/cli` | Rattle | the program that the host asks for that decision |
| `src/` | Rust | reads sources, runs originals, compilers and ports, writes files, speaks to people and agents |
| a unit's port | Rattle | the moved functions |

Rattle's standard library cannot start a process, so the host is in Rust. The host gathers evidence and
never decides. Without the native core, a gate is `BLOCKED`.

The host has three layers. `src/mcp/` (`mod.rs` and `tools.rs`), `src/prompts.rs`, `src/resources.rs` and
`src/main.rs` speak to agents and people, and hold no rule about migrations. `src/commands.rs`, `src/inspect.rs`
and `src/experiments.rs` hold the operations, whose answers say how each ended and what it established. Under
them, the analysis, the units, the recording, mutation testing (`src/mutants.rs`) and the gate call other
programs only through `src/process.rs`, which limits their time and ends them when a call is cancelled.
`src/job.rs` carries cancellation, stage reporting and optional `--root` folder confinement.

## A unit

`rattle-anything new` makes a folder for functions of one source file. Its `rattle-anything.json`
(`rattle-anything/unit@1`) holds their signatures, and perhaps contracts. Contracts decide the layout.

**With contracts**, for proofs:

```
port/       the implementation, with its contract and proofs: the only part you write
contract/   generated: wrappers that state the manifest's contracts over calls to port/
driver/     generated: the program, which calls contract/
probe/      generated: trivial bodies under the same contracts, which all have to be refused
```

**Without**, for replay only: `src/port.rt`, which you write, and the generated `src/main.rs`.

`cases.jsonl` holds what the original answered. `recorded-from.json` holds its hash, the hash of every
source file that the original loaded from its own folder, and the runtime.

## Why a proof is about the program that ran

A proof of one file and a test of another say nothing about each other. So:

- **One implementation.** Rattle compiles the proved executable from what its checker accepted. The cases
  run on that file, and the gate compares SHA-256 digests.
- **No way around it.** Build files are generated and compared byte for byte, and a file that does not
  belong is refused. `proved = False`, an axiom or a second implementation has nowhere to go.
- **No stubs.** Each function is `#[total]`, which an endless loop or a panic cannot be.
- **No empty contracts.** A constant, or an argument handed back, must fail the same contract.
- **One toolchain.** The compiler's digest and the checkout's revision have to be those in
  `native/rattle-toolchain.env`, and the checkout unmodified. A unit cannot name another one.
  `RATTLE_ANYTHING_ALLOW_UNPINNED_RATTLE=1` allows it, and the evidence says so.

## Why a replay is worth something

- An edited recording is refused, and so is one whose original changed.
- Every function needs a recorded case.
- The gate draws inputs that were not recorded, and asks the original for their answers. Off means
  `--held-out-cases 0`, and the result says so.
- A port that answers fewer lines, or more, or dies, fails. Cases share a process, with a marker after
  each that the port has to answer too.
- A recording that holds the value of an environment variable named like a secret is not written.

## The driver protocol, `rattle-anything/driver@1`

A request is one line: the function's name and its arguments, separated by tabs. An answer is one line: the
result, or `error`, a tab, and the kind of error.

| Type | Python | TypeScript | Rattle | Written as |
| --- | --- | --- | --- | --- |
| `int` | `int` | none | `i64` | decimal |
| `float` | `float` | `number` | `f64` | decimal, `NaN`, `inf`, `-inf` |
| `bool` | `bool` | `boolean` | `bool` | `true`, `false` |
| `string` | `str` | `string` | `&str`, `String` | with the escapes below |
| `list<T>` | `list[T]` | `T[]` | `Vec<T>` | items separated by commas |
| `unit` | `None` | `void` | `()` | `unit` |

Escapes are `\\`, `\t`, `\n`, `\r`, `\c` for a comma, and `\e` for an empty string.

## The verdict

Compilation, behavior and proof are separate claims, each passed, failed or not run. `gate::complete` in
`native/core/src/gate.rt` carries a proved contract: it answers true exactly when all three passed on one
executable. `native/decision-vectors.tsv` lists the answer for all 432 combinations, and the native tests,
the built core and the host's tests are each held to it.

| Status | Means |
| --- | --- |
| `PASSED` | everything that was asked for held; `complete_verified` says whether that was everything |
| `FAILED` | something that was asked for ran and did not hold |
| `BLOCKED` | something that was asked for could not run |

Commands exit with 0 for a good answer, 1 for a bad one (`BLOCKED` is one), and 2 for an error, such as a
folder that holds no unit. The MCP server has a status of its own for each of these: see [MCP.md](MCP.md#results).

## What is not established

- That a contract says what the original does. A person has to read it.
- That Rattle is right. Its [threat model][tm] lists what it trusts, its front end included.
- That inputs nobody tried behave the same, where no contract speaks of them.
- That the original had no effect besides its result.

[tm]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md
