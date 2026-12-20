<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/rattle-wordmark-dark.svg">
    <img alt="Rattle Anything" src="docs/assets/rattle-wordmark-light.svg" width="600">
  </picture>
</h1>

<p align="center">
  <b>Move Python and TypeScript functions to Rattle, and know what was tested and what was proved.</b>
</p>

<p align="center">
  <a href="https://github.com/gokulanand-art/rattle-anything/actions/workflows/checks.yml"><img alt="Checks" src="https://github.com/gokulanand-art/rattle-anything/actions/workflows/checks.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-d9531e?labelColor=23272e"></a>
  <a href="CHANGELOG.md"><img alt="Status: 0.1.0-rc1, experimental" src="https://img.shields.io/badge/status-0.1.0--rc1%2C%20experimental-d9531e?labelColor=23272e"></a>
  <a href="Cargo.toml"><img alt="Rust 1.97 or newer" src="https://img.shields.io/badge/rust-1.97%2B-d9531e?labelColor=23272e"></a>
  <a href="docs/MCP.md"><img alt="MCP server with 25 tools" src="https://img.shields.io/badge/MCP-25%20tools-d9531e?labelColor=23272e"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#for-ai-agents-mcp">Use with an agent</a> ·
  <a href="#evidence">Evidence</a> ·
  <a href="docs/design.md">Design</a>
</p>

Rewriting a function in another language is the easy half. The hard half is knowing that it still does what the
original did. You or your agent write the port, and Rattle Anything checks it in three separate ways, and never mixes
them up:

1. it **compiles**;
2. it **answers as the original did**, on recorded inputs and on new ones;
3. its **contract is proved**, about the same executable that gave those answers.

[Rattle](https://github.com/anthropics/rattle) is Anthropic's language with machine-checked contracts, and AnTT is its
proof checker. This is an independent project, in which Anthropic has no part.

> [!IMPORTANT]
> **What it does not do.** It translates no code: you or your agent write each port. Two small functions, `clamp`
> and `middle`, are formally proved, and every other example is tested only. A port is a program of its own, which
> Python or Node cannot call yet. There is no sandbox.

## What it can do

- **Find** the functions that could move, and say why the others cannot.
- **Generate** everything around a port: build files, a driver, contract wrappers. The port is left empty.
- **Record** what the original answers, and refuse a recording that was edited or whose original changed.
- **Compare** port and original on recorded and fresh inputs, and shrink an input on which they differ.
- **Challenge** a port's tests and contracts with small planted faults.
- **Prove** contracts with Rattle, and leave the verdict to a small core that is itself written in Rattle and proved.
- **Serve agents** over MCP with the same operations that people have on the command line.

## Architecture

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/architecture-dark.svg">
  <img alt="Architecture: an agent over MCP and a developer in a shell use the same Rust host. It analyzes, generates, records, compiles, replays and verifies, starts the original and the Rattle tools without a sandbox, and passes the evidence to a proved native core, which gives the verdict." src="docs/assets/architecture-light.svg" width="860">
</picture>

The host is written in Rust. It gathers evidence and never decides: without the native core, a gate is `BLOCKED`.
The program that is proved and the program that is tested are one file, compared by SHA-256.
[The design](docs/design.md) explains why a proof is about the program that ran.

## How a migration goes

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/lifecycle-dark.svg">
  <img alt="Ten steps: analyze, plan, generate, record, write the port, compile, replay, verify, gate, result. A person or an agent writes the port." src="docs/assets/lifecycle-light.svg" width="860">
</picture>

Record the original before you write the port, so that its answers are there to compare with. `gate` compiles, replays
and verifies again by itself.

## Evidence

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/evidence-dark.svg">
  <img alt="Tested: 127 Rust tests, 25 MCP tools called, 3 more units replayed. Formally proved: 2 functions, 7 of 7 planted faults refused, run locally. Measured: 686 of 686 host benchmark runs with the right output." src="docs/assets/evidence-light.svg" width="860">
</picture>

These are three kinds of evidence, and none stands in for another:

- **Tested.** The Rust tests and the official Python MCP client run in
  [CI](https://github.com/gokulanand-art/rattle-anything/actions/runs/50640080524). There is no Rattle compiler there:
  scripts stand in for it in the tests, and the tools that need it have to answer `BLOCKED`.
- **Proved.** `clamp_rt` and `middle_rt`, on a local machine with the real compiler. **GitHub Actions does not run the
  proofs**, since building Rattle takes hours. [The native results](reports/native-ci/README.md) say how to repeat them.
- **Measured.** The benchmark programs are compiled without proofs. Their runs are checked for the right output.

<details>
<summary><b>The five example units, and the seven planted faults</b></summary>

| Unit | Original | Result |
| --- | --- | --- |
| [`clamp_rt`](examples/python/rattle-anything/clamp_rt) | Python | **proved**, and replayed on the proved executable |
| [`middle_rt`](examples/python/rattle-anything/middle_rt) | Python | **proved**, and replayed on the proved executable |
| [`quote_csv_field_rt`](examples/python/rattle-anything/quote_csv_field_rt) | Python | tested, no proof |
| [`text_rt`](examples/typescript/rattle-anything/text_rt) | TypeScript, three functions | tested, no proof |
| [`escape_rt`](examples/escape-string-regexp/rattle-anything/escape_rt) | escape-string-regexp 5.0.0 from npm | tested, no proof |

Each of these was planted in a copy of `clamp_rt`, and refused with the real compiler for the reason that was planted:
another program in the place of the proved one, an endless loop, a panic, a constant, a missing case, swapped bounds,
and a contract weaker than the one asked for.

</details>

## Benchmarks

How fast is compiled Rattle itself? These small programs give a rough idea. They do not measure Rattle Anything, or
what an application would gain from a port.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-host-dark.svg">
  <img alt="Wall times of six programs in Rattle, Rust, C and C++ on the host. The table below has the numbers." src="docs/assets/benchmark-host-light.svg" width="860">
</picture>

In this run Rattle was in the range of Rust, C and C++, and **not the fastest everywhere**: C was faster at quoting CSV,
and Rust at integer arithmetic. On arrays and primes, Rattle and Rust were level. A cold release build took 31 to 52 ms
in C, 75 to 137 ms in Rattle, and 1.8 to 2.2 s in Rust.

<details>
<summary><b>The numbers, and the separate run with Go</b></summary>

Median wall time in ms, from [`summary.csv`](benchmarks/results/csv/summary.csv). 686 of 686 runs gave the right output.

| Program | Rattle | Rust | C | C++ | Python |
| --- | ---: | ---: | ---: | ---: | ---: |
| `collatz_sum` (integer arithmetic) | 156 | 146 | 204 | 213 | 5,300 |
| `csv_quote` (400k lines) | 40.9 | 50.3 | 36.3 | 44.1 | 1,329 |
| `sieve_sum` (arrays) | 39.8 | 39.7 | 45.0 | 43.0 | 307 |
| `matmul_f64` (256 × 256) | 5.7 | 7.7 | 6.5 | 7.9 | 662 |
| `par_primes`, 1 thread | 20.6 | 20.5 | 29.2 | 30.2 | 343 |
| `par_primes`, 8 threads | 4.5 | 4.4 | 6.5 | 7.8 | 415 |

Differences of about 1 ms are below what the harness can tell apart. Peak memory was reported as 0 for several Rattle
programs, which is no measurement. The rebuild test only adds a comment, so nothing is known about incremental builds.

Go was not available in that shell. It was measured in a Snap sandbox, with another Python, so these numbers **cannot be
compared** with those above:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-snap-go-python-dark.svg">
  <img alt="Wall times of four programs in Go and Python in a Snap sandbox. The table below has the numbers." src="docs/assets/benchmark-snap-go-python-light.svg" width="860">
</picture>

Median wall time in ms, from [its own `summary.csv`](benchmarks/results/snap-go-python/csv/summary.csv). 170 of 170 runs
gave the right output.

| Program | Go | Python |
| --- | ---: | ---: |
| `collatz_sum` (integer arithmetic) | 210 | 5,252 |
| `csv_quote` (400k lines) | 70.2 | 1,327 |
| `sieve_sum` (arrays) | 51.5 | 291 |
| `matmul_f64` (256 × 256) | 13.0 | 637 |

</details>

[How the benchmarks were run](benchmarks/README.md), and [the full report](benchmarks/results/REPORT.md).

## For AI agents: MCP

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/mcp-dark.svg">
  <img alt="An MCP client starts the server and speaks JSON-RPC over stdio. The server offers 25 tools in six groups, 7 prompts and resources, and answers with a status, evidence and next steps." src="docs/assets/mcp-light.svg" width="860">
</picture>

Every answer keeps `compiled`, `tested` and `proved` apart, and only a gate can set `complete_verified`. No text turns into
a verdict: the native core alone gives one. [The MCP server](docs/MCP.md) documents each tool, prompt and resource.

| Client | Tried with this server |
| --- | --- |
| Official Python SDK | all 25 tools called, with a real proof; again in CI without Rattle |
| MCP Inspector | 12 tools called, with a real proof |
| Claude Code | a model called 6 tools, with a real proof |
| OpenCode | connected and called 7 tools, **driven by a script** and not by a model |
| Claude Desktop | **not verified** |

## Install

```sh
git clone https://github.com/gokulanand-art/rattle-anything
cd rattle-anything
cargo install --locked --path .
rattle-anything doctor
```

That is enough to analyze, plan, generate and record. `doctor` says what is missing for the rest.

<details>
<summary><b>Add Rattle, to compile, test and prove ports</b></summary>

Rattle has no binary releases. Building its compiler takes 4 to 6 hours and about 32 GiB of memory. Put its checkout
beside this one, at the revision that [`native/rattle-toolchain.env`](native/rattle-toolchain.env) names:

```sh
git clone https://github.com/anthropics/rattle ../rattle
git -C ../rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
(cd ../rattle/rattle && ./bootstrap.sh)      # hours
(cd ../rattle/rattle && bazel build --output_groups=code //library/core //library/os \
  //library/access //library/heap //library/global //library/alloc //library/std)
(cd native && bazel build //cli:rattle_anything)

export RATTLE_ANYTHING_RATTLE_HOME=$(realpath ../rattle)
export RATTLE_ANYTHING_CORE_BIN=$PWD/native/bazel-bin/cli/rattle_anything
rattle-anything doctor
```

</details>

## Quick start

This needs no Rattle:

```sh
cd examples/python
rattle-anything analyze units.py
```

```
units.py
  prove   clamp:4  (int, int, int) -> int
  prove   middle:15  (int, int, int) -> int
  replay  quote_csv_field:26  (string) -> string
```

`prove` means that the function's types and shape allow a proof, and not that there is one. `rattle-anything status .`
shows where the units in a folder stand, and `rattle-anything --help` lists all 26 commands.

### Connect Claude Code

```sh
claude mcp add rattle-anything -- rattle-anything mcp --root /path/to/project
```

### Connect OpenCode

In `opencode.json`:

```json
{
  "mcp": {
    "servers": {
      "rattle-anything": { "type": "local", "command": ["rattle-anything", "mcp", "--root", "/path/to/project"] }
    }
  }
}
```

To compile and prove, the server also needs the two `RATTLE_ANYTHING_` variables from above in its environment.
[The MCP server](docs/MCP.md#configure-a-client) shows where they go.

## A migration from start to end

Take `larger(a: int, b: int) -> int` in a file `pick.py`:

```python
def larger(a: int, b: int) -> int:
    if a > b:
        return a
    return b
```

**1. Generate a unit, and record the original.**

```sh
rattle-anything new pick.py --fn larger          # makes rattle-anything/larger_rt/
rattle-anything record rattle-anything/larger_rt
```

**2. Write the port**, with its contract, in the unit's `port/src/lib.rt`. You or your agent do this:

```rust
#[total]
pub fn larger(a: i64, b: i64) -> i64
    ensures left { b ≤ℤ a → result ≡ a }
    ensures right { a ≤ℤ b → result ≡ b }
{
    if a > b { a } else { b }
}
```

**3. State the contract** that the gate has to prove, in `rattle-anything.json`:

```json
"contracts": {
  "larger": {
    "ensures": [
      { "name": "left", "clause": "b ≤ℤ a → result ≡ a" },
      { "name": "right", "clause": "a ≤ℤ b → result ≡ b" }
    ]
  }
}
```

**4. Ask for the verdict.**

```sh
rattle-anything refresh rattle-anything/larger_rt
rattle-anything gate rattle-anything/larger_rt
```

```
status: PASSED (compilation: passed, behavior: passed, proof: passed, complete verified: true)
compilation  [PASSED] `bazel build //driver:larger_rt_dev` compiled the unproved driver; this says nothing about proofs
behavior     [PASSED] 200/200 recorded cases match the proved executable
held-out     [PASSED] 99/99 inputs that were not recorded match the original (seed 1755645492872156)
proof        [PASSED] port/src/lib.rt is proved to meet its contract, and executable 70c9604e0b4f was compiled from it; 3 trivial bodies were refused
```

A unit without contracts passes only with `--no-proof`, and its result then says that nothing was proved.
[The workflow guide](docs/guides/workflow.md) has the same steps as MCP tools.

## What a proof says, and what it does not

A proof says that the program meets its contract for **every** input of its types. A replay says that it agreed with the
original on the inputs that were tried.

- **Only a person can say that the contract is the right one.** Read it before you trust its proof. The tool refuses
  contracts that a trivial body would meet, and cannot tell whether the others say what you meant.
- Proofs cover functions over integers and booleans. Loops, strings, lists and floats have no proof here.
- Integers have 64 bits in a port. Python's have no bound, and recordings stay inside the range.
- A proof rests on Rattle's own trusted base, and Rattle is a research preview.

## Security

> [!WARNING]
> **There is no sandbox.** Recording, compiling, replaying, searching, mutating, proving and gating run the original, the
> port or a compiler on it **with your rights**. Use them on code that you trust.

- `analyze` and `plan` parse source files and never import them.
- `--root` limits the folders that MCP tools can name, also through links. It does not limit the code that they run.
- `--read-only` leaves the 10 tools that write nothing and run no project code.

[SECURITY.md](SECURITY.md) lists the commands that run code. Please report a vulnerability
[privately](https://github.com/gokulanand-art/rattle-anything/security/advisories/new).

## What you need

| For | You need |
| --- | --- |
| building the tool | Rust 1.97 or newer |
| analyzing and recording | Python 3.9 or newer for Python, Node 22.18 or newer for TypeScript |
| compiling, replaying and proving | x86-64 Linux, Bazelisk as `bazel`, and Rattle built from source at the pinned revision |

What is missing makes a command answer `BLOCKED`, and nothing stands in for it.

A function can move if its arguments and results are booleans, integers, floats, strings, or flat lists of them. Objects,
classes, async functions, callbacks and optional arguments stay in the original. Changed arguments and printed output are
not compared.

## Roadmap

What is missing most, without dates:

- a way to call a port from Python or Node, without which no application can use one;
- proofs for more than integers and booleans without loops;
- Claude Desktop, and OpenCode with a real model;
- a benchmark run with all six languages in one environment, and rebuilds of changed code.

[The capability matrix](docs/MCP_CAPABILITY_MATRIX.md) says what each missing tool would take.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) has the checks and the rules. The first rule: do not weaken a check to make something
pass. A new way to fool the gate is the most welcome contribution, as a test that tries it.

More to read: [design](docs/design.md), guides to [contracts](docs/guides/contracts.md), [types](docs/guides/types.md) and
[results](docs/guides/results.md), [running the native checks](docs/native-ci.md),
[performance of the tool](reports/performance/README.md), [release hardening](reports/RELEASE_HARDENING_PHASE1.md), and
[what changed](CHANGELOG.md).

## License

[MIT](LICENSE). [NOTICE](NOTICE) names the third-party parts: code and methods from Rust Anything by Erkam Yaman (MIT), and
Rattle and AnTT by Anthropic (Apache-2.0). [Provenance](docs/provenance.md) says where each file comes from. Neither
Anthropic nor the author of Rust Anything has a part in this project.
