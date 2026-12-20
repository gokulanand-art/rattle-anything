# Every tool of Rust Anything, and what became of it here

Rust Anything 6.1.0 offers 38 tools over MCP. This goes through all of them, as its source at commit `2cdee6d4`
describes them. It is a comparison of purposes: nothing here calls that program, and its code was not used for
these tools. [MCP_REFERENCE_ANALYSIS.md](MCP_REFERENCE_ANALYSIS.md) tells how its server behaves, and
[provenance.md](provenance.md) what this project owes it.

| | Tools |
| --- | --- |
| 1. Done here, for Rattle | 18 |
| 2. Possible with what exists, and not done | 3 |
| 3. Needs a part that does not exist here | 15 |
| 4. Left out on purpose | 2 |

## 1. Done here

| Rust Anything | Here | What is different |
| --- | --- | --- |
| `analyze` | `analyze_project`, `plan_migration` | Python and TypeScript only. Says per function whether a proof is possible |
| `bridge` | `generate_unit` | a Rattle unit with a driver program, and no binding into Python or Node |
| `refresh` | `refresh_unit` | |
| `record` | `record_original`, `add_cases` | inputs are generated, or given. Calls of a test suite are not captured |
| `build` | `compile_unit` | |
| `diff` | `replay_unit` | also tries inputs that were not recorded |
| `gate` | `run_gate` | needs a proof by default, and a core proved in Rattle gives the verdict |
| `map` | `migration_status` | |
| `next` | `explain_gate`, and `next` in every result | |
| `result` | `offset` and `limit` of the tools that read projects | nothing is kept for later |
| `cases`, `coverage` | `inspect_recording` | one tool for both |
| `confidence` | `inspect_evidence` | holds the proof's digests against the files as they are now |
| `fuzz` | `search_differences` | makes the input that differs small |
| `mutate` | `mutate_port` | also asks whether the contracts refuse the fault |
| `selftest` | `self_test` | also plants a weak contract and an edited generated file |
| `report` | `project_report` | Markdown, without a card or a speed |
| `log` | `gate_history` | gates of one unit only, in a plain file that no verdict rests on |

Without a counterpart there: `toolchain_status`, `inspect_unit`, `write_port`, `inspect_contracts`,
`set_contract`, `verify_proofs`, and `check_original`, which asks the original again what was recorded.

## 2. Possible, and not done

| Rust Anything | What it would take |
| --- | --- |
| `rules` | a file of rules that the prompts hand on |
| `bench` | timing the original and the driver program. It could not say what a caller would gain, since none can call the port. `scripts/bench.sh` does it for this repository's examples |
| `profile` | running a workload under a profiler. While no application can call a port, knowing its hottest function helps nobody |

## 3. Needs a part that does not exist here

| Rust Anything | Missing |
| --- | --- |
| `enable`, `disable`, `shadow`, `package`, `go` | a way to call a Rattle port from Python or Node. `go` also starts another agent, which this server would not do by itself |
| `explore` | classes and state. Only functions without effects can move |
| `app_record`, `app_replay`, `app_front_door`, `app_wire`, `app_lift` | whole programs: arguments, files, HTTP and their effects |
| `app_drift` | the same. For the functions of a unit, `check_original` asks again |
| `obligations`, `obligations_check`, `obligations_fallbacks` | whole programs, whose commands and routes these list |

## 4. Left out on purpose

| Rust Anything | Why |
| --- | --- |
| `new`, `spec_check` | they start a new program in Rust, with nothing to migrate and nothing to prove |

Its server also has an extension for skills, which is no tool. The prompts here cover that ground.

## Where this leaves a user

Rattle Anything can tell whether a port answers as its original does on the inputs that were tried, and whether
it meets its contract. It cannot put one into an application, and it has no tool
whose name would suggest so.
