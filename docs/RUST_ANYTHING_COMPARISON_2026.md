# Rattle Anything beside Rust Anything, 2026

> Branch: `productization/mcp-usability`, based on `remediation/security-reliability` at `8271621` (21 December 2026).
> Reference: [Rust Anything v6.3.0](https://github.com/erkamyaman/rust-anything) (`main`, read on 21 December 2026).
> This project: [Rattle Anything](https://github.com/gokulanand-art/rattle-anything).

This compares the two products, not the code. No Rust Anything code was copied into this branch. The security
remediation baseline (path confinement, unit locks, atomic writes, secret screening, recording fingerprints,
the native gate core) is unchanged.

## 1. What each product is for

| | Rust Anything | Rattle Anything |
| --- | --- | --- |
| Target | Rust, with bindings that let the original program call it | Rattle (Anthropic's research language), with formal proofs by AnTT |
| Main promise | Rewrite a whole app piece by piece, checked by replay and benchmarks | Move one function at a time, check its behaviour, and prove its contract where the backend supports it |
| Languages analysed | TypeScript/JS, Python, Go, Ruby, Java, C, PHP, C#, Kotlin, PowerShell, Swift | Python and TypeScript/JavaScript |
| Automatic translation | No (agent writes ports) | No (agent or person writes ports) |
| Execution bridge | Yes: bindings, `enable`/`disable`, `shadow`, front door for whole apps | **No**: a port is a standalone `driver@1` subprocess |
| Formal verification | Not a product feature | **Yes**, as a distinct evidence category: Rattle + AnTT, pinned toolchain, native gate verdict |
| Whole-app migration | `app record`, `front-door`, `wire`, `lift`, obligations, shadow replay | Not claimed; design only (see `WHOLE_APPLICATION_ROADMAP.md`) |
| Workload measurement | `profile`, `worth-it`, `go` with measured ceiling and benchmark gating | Implemented here for Python and Node workloads (`profile_workload`); no port timing, no speedup claims |
| Test-suite capture | `record --from-tests` for several languages | Implemented here for Python (`capture_cases`); Node refusal is explicit |
| MCP server | Hand-written JSON-RPC over stdio, 38+ tools | rmcp 3.16 (official Rust SDK), 28 tools, 7 prompts, resources; hand-written prototype kept separate |

## 2. Rust Anything's `go` workflow

From its documentation on 21 December 2026, `rust-anything go --agent <agent> -- <workload>` runs the hot-path
loop end to end:

1. `profile` the workload (language profiler: Node, cProfile, Go pprof, and others), pick the outermost portable
   hot function.
2. `bridge` it into a Rust crate with bindings.
3. `record` generated cases plus calls the run makes (`--from-tests`).
4. Hand `src/port.rs` to an agent (or write `TASK.md` without `--agent`).
5. `build`, `diff`, `gate`, `bench`.
6. `enable` only when every check passes and the port is not slower as callers use it.
7. Re-running keeps finished steps.

It also refuses to switch a port on when a recorded case differs or the gate failed on behaviour. It starts an
external agent by itself. Rattle Anything does not start agents: the client's model is already the agent.
`go` here therefore stops where hand-written code is needed and returns exact edits and next calls. The full
mapping is in `MIGRATION_ORCHESTRATION_DESIGN.md`.

## 3. Workload value without over-claiming

Rust Anything answers "is Rust worth it?" with a measured ceiling from a real run and then benchmarks the
actual bridge. Rattle Anything has no bridge, so it cannot measure a port's speed in a caller. What was
implemented:

- `profile_workload` runs a real Python workload under `sys.setprofile`, or a Node workload under
  `node --cpu-prof`, and maps measured calls/time to the analyzed functions.
- Each function gets separate facts: `can_migrate` (types and shape cross), `safe_to_migrate` (no effects, no
  loops, int/bool shape so a contract proof is possible), `worth_migrating` (exercised and above the measured
  time threshold, run long enough), and `recommendation` (`migrate-first`, `migrate`, `stay`).
- Every result states that times measure the original workload only and promise no speedup. A run under
  300 ms is flagged and never produces `migrate-first`.
- `capture_cases` captures real inputs from Python test suites or workloads, but never their answers: it sends
  the inputs through the existing recording path, which asks the original again and updates the source
  fingerprint. Stale-recording detection therefore still works.

Details and limits: `WORKLOAD_PROFILING_DESIGN.md`.

## 4. Formal verification as the differentiator

Rattle Anything keeps four categories separate in every result:

| Category | Meaning | Where it comes from |
| --- | --- | --- |
| generated | A unit and its build files exist | `generate_unit` / `go` |
| compiled | The port compiles | `compile_unit`, `replay_unit`, `run_gate` |
| tested / compared | Outputs matched on inputs that were tried | `replay_unit`, `search_differences`, `run_gate` behaviour check |
| mutated | Faults in copies were noticed or refused | `mutate_port` |
| proved | The written contract holds for every input allowed by its types | `verify_proofs`, `run_gate` proof check |
| complete_verified | Native Rattle core says compiled, behaviour and proof hold for one executable | `run_gate` only |

A proof is only about the contract, the pinned Rattle/AnTT backend and the proved executable. It says nothing
about unrecorded inputs beyond the contract, side effects, concurrency, or whether the contract describes the
original's intent. The new `go` result repeats this warning and does not set `complete_verified` itself.

## 5. Whole-application support and gradual replacement

Rust Anything has a production-shaped whole-app path: HTTP trace capture, a front door that forwards unported
routes, replay with fallback counts, obligations, and lift. Rattle Anything does not have an execution bridge,
so claiming whole-app migration would be false. This branch adds research and designs only:

- `WHOLE_APPLICATION_ROADMAP.md`: modules, classes, state, dependencies, API boundaries, incremental waves.
- `EXECUTION_ADAPTER_DESIGN.md`: original-versus-Rattle adapter, fallback, shadow comparison, safety rules.

Neither is implemented, and no MCP tool claims them. The `go` orchestration covers single units and
project planning only; it does not run a workload, shadow traffic, or switch an application to a port.

## 6. Hand-written MCP experiment

A separate crate in `experiments/handwritten-mcp/` speaks JSON-RPC 2.0 over stdio by hand with `serde_json`
only. It is not part of the product build and does not replace rmcp. Measured on this host (x86-64 Linux,
release build, 21 December 2026):

| Measure | rmcp product server (pre-existing release binary) | Hand-written experiment |
| --- | --- | --- |
| Binary size | 9,994,152 bytes (9.99 MB) | 364,576 bytes (364 KB) |
| Cargo.lock packages | 181 | 16 |
| Startup + initialize + tools/list, median of 20 | 2.9 ms (2.6–4.1 ms) | 0.8 ms (0.6–2.3 ms) |
| Max RSS for initialize | 6,912 KiB | 1,728 KiB |
| Unknown method / unknown tool | `-32601` / `-32602` | `-32601` / `-32602` |
| Unsupported protocol version | agreed `2025-11-25` | agreed `2025-11-25` |

The measurements show the rmcp layer costs a few milliseconds, about 10 MB of binary and about 5 MiB of
memory. The branch's own release build (with the new tools) is 10,232,720 bytes; startup and memory were not
measured again. That is small beside the native toolchain, and rmcp provides version negotiation, cancellation,
progress, prompts, resources and concurrency that the prototype does not implement. The prototype has no
concurrency, no cancellation, no progress, no prompts or resources and one experiment tool; removing rmcp is
not justified. See `HANDWRITTEN_MCP_EXPERIMENT.md` for the method and limits.

## 7. Resource requirement

The default analysis and MCP path works without Rattle, Node or Bazel beyond `python3` for Python source.
`profile_workload` runs only the user's workload runtime. Compilation, proof and gate need the native x86-64
Linux Rattle toolchain (hours to build, about 32 GiB RAM), which remains optional and can be run remotely:
without it, tools answer `BLOCKED` and claim nothing. The hand-written experiment is tiny, but the product
server's few extra megabytes do not change the 8 GB RAM / 256 GB SSD laptop target.

## 8. Feature parity table (summary)

| Capability | Rust Anything 6.3.0 | Rattle Anything (this branch) |
| --- | --- | --- |
| Workload profiling | Yes, many languages, ceiling estimate | Yes, Python + Node profiling, measured original only |
| Test-suite call capture | Yes, many languages | Python only; Node returns `UNSUPPORTED` |
| Orchestrated `go` | Yes, with agent and auto-enable | Yes, resumable, no agent, stops at hand-written code |
| Bindings / shadow / enable | Yes | Design only |
| Whole-app front door / lift | Yes | Design only |
| Mutation testing | Yes | Yes (`mutate_port`), optional in `go` |
| Formal proof | No | Yes, pinned Rattle/AnTT, distinct evidence |
| MCP server SDK | Hand-written | rmcp; hand-written kept as separate experiment |
| Security baseline | Not compared | Preserved: read-only roots, locks, no edits to generated files, secret screening |

## 9. What was not adopted and why

- **Starting an external agent from `go`**: the MCP client's model is already the agent; the server must not
  spawn another one.
- **Automatic `enable`**: there is no bridge and no caller to switch.
- **Speedup promises**: without a measured port in a real caller, any number would be a guess.
- **Removing rmcp**: parity is not established and the measured cost is acceptable.
- **Whole-app claims**: no execution bridge and no compatibility evidence exist yet.
