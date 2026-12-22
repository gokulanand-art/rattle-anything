<p align="center">
  <img src="docs/assets/logo.png" width="140" height="140" alt="The Rattle Anything logo: an orange shield with the letter R">
</p>

<h1 align="center">Rattle Anything</h1>

<p align="center"><b>Check a Rattle port against the Python or TypeScript function it replaces.</b></p>

<p align="center">
  <a href="https://github.com/gokulanand-art/rattle-anything/actions/workflows/checks.yml"><img alt="Checks" src="https://github.com/gokulanand-art/rattle-anything/actions/workflows/checks.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-d9531e?labelColor=23272e"></a>
  <a href="CHANGELOG.md"><img alt="Status: 0.2.0 unreleased, experimental" src="https://img.shields.io/badge/status-0.2.0%20unreleased%2C%20experimental-d9531e?labelColor=23272e"></a>
  <a href="Cargo.toml"><img alt="Rust 1.97 or newer" src="https://img.shields.io/badge/rust-1.97%2B-d9531e?labelColor=23272e"></a>
  <a href="docs/MCP.md"><img alt="MCP server with 28 tools" src="https://img.shields.io/badge/MCP-28%20tools-d9531e?labelColor=23272e"></a>
</p>

Rattle Anything records what a function does, replays the same inputs against a port in
[Rattle](https://github.com/anthropics/rattle), and proves the port's contract where it can. Use it from a shell, or
from a coding agent over MCP.

Every result keeps three things apart: the port **compiles**, it **answers as the original did** on the inputs that were
tried, and its **contract is proved** for every input.

> [!IMPORTANT]
> It translates no code: you or your agent write each port. Two small functions, `clamp` and `middle`, are formally
> proved, and every other example is tested only. A port is a program of its own, which Python or Node cannot call yet.
> There is no sandbox.

[Install](#install) · [Quick Start](docs/QUICKSTART.md) · [Try it](#try-it) · [Python tutorial](docs/TUTORIAL_PYTHON.md) · [Move a function](#move-a-function) · [Use it with an agent](#use-it-with-an-agent) · [Results](#results) · [Troubleshooting](docs/TROUBLESHOOTING.md) · [Security](#security)

## Install

```sh
git clone https://github.com/gokulanand-art/rattle-anything
cd rattle-anything
cargo install --locked --path .
rattle-anything doctor
```

This needs Rust 1.97 or newer, and is enough to analyze, plan, generate and record. For the originals you need Python 3.9
or newer, or Node 22.18 or newer. `doctor` reports Python/Node version checks, available `capabilities`, and what is
missing for the rest. See [docs/INSTALL.md](docs/INSTALL.md) for Arch Linux and Ubuntu setup, and
[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for recovery steps.

<details>
<summary><b>Add Rattle, to compile, test and prove ports</b></summary>

This needs x86-64 Linux, and Bazelisk as `bazel`. Rattle has no binary releases. Building its
compiler takes 4 to 6 hours and about 32 GiB of memory. Put its checkout beside this one, at the revision that
[`native/rattle-toolchain.env`](native/rattle-toolchain.env) names:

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

## Try it

Which functions could move? This needs no Rattle:

```sh
cd examples/python
rattle-anything analyze units.py
```

```text
units.py
  prove   clamp:4  (int, int, int) -> int
  prove   middle:15  (int, int, int) -> int
  replay  quote_csv_field:26  (string) -> string
```

`prove` means that the function's types and shape allow a proof, and not that there is one.

Rank a real Python or Node workload before choosing what to move:

```sh
rattle-anything profile /path/to/project -- python3 /path/to/workload.py
```

After making and recording a unit, add real inputs that a Python workload or test suite passes to the
original:

```sh
rattle-anything capture /path/to/project/rattle-anything/larger_rt -- python3 /path/to/tests.py
```

`rattle-anything go /path/to/project` runs the steps in order and stops where a port or contract has to be
written by hand. Add `--no-proof` to skip proofs and `--mutate` to test faults in copies of the port. Times
measure the original only: no port is called and no speedup is promised.

## Move a function

Take `larger(a: int, b: int) -> int` in a file `pick.py`.

1. Generate a unit, and record what the original answers:

   ```sh
   rattle-anything new pick.py --fn larger
   rattle-anything record rattle-anything/larger_rt
   ```

2. Write the port in `rattle-anything/larger_rt/port/src/lib.rt`. You or your agent do this:

   ```rust
   #[total]
   pub fn larger(a: i64, b: i64) -> i64
       ensures left { b ≤ℤ a → result ≡ a }
       ensures right { a ≤ℤ b → result ≡ b }
   {
       if a > b { a } else { b }
   }
   ```

3. State the contract that the gate has to prove, in the unit's `rattle-anything.json`:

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

   [The contracts guide](docs/guides/contracts.md) says how to write one.

4. Ask for the verdict:

   ```sh
   rattle-anything refresh rattle-anything/larger_rt
   rattle-anything gate rattle-anything/larger_rt
   ```

```text
status: PASSED (compilation: passed, behavior: passed, proof: passed, complete verified: true)
compilation  [PASSED] `bazel build //driver:larger_rt_dev` compiled the unproved driver; this says nothing about proofs
behavior     [PASSED] 200/200 recorded cases match the proved executable
held-out     [PASSED] 99/99 inputs that were not recorded match the original (seed 1755645492872156)
proof        [PASSED] port/src/lib.rt is proved to meet its contract, and executable 70c9604e0b4f was compiled from it; 3 trivial bodies were refused
```

A unit without contracts passes only with `--no-proof`, and its result then says that nothing was proved.
[The workflow guide](docs/guides/workflow.md) has every step.

## Use it with an agent

Claude Code:

```sh
claude mcp add rattle-anything -- rattle-anything mcp --root /path/to/project
```

OpenCode, in `opencode.json`:

```json
{
  "mcp": {
    "servers": {
      "rattle-anything": { "type": "local", "command": ["rattle-anything", "mcp", "--root", "/path/to/project"] }
    }
  }
}
```

The server has 28 tools, and an agent's text never becomes a verdict. It was tried with the official Python SDK, MCP
Inspector and Claude Code. OpenCode was driven by a script and not by a model, and **Claude Desktop is not verified**.
[The MCP server](docs/MCP.md) has each tool, and the settings for compiling and proving.

`profile_workload` measures a real Python or Node workload and ranks what can migrate, what is safe for proofs
and what is worth migrating first. `capture_cases` adds real inputs from a Python workload or test suite, and
`go` runs the workflow step by step, stopping where a hand-written port is needed. Times measure the original
only: no port is called and no speedup is promised. [The comparison](docs/RUST_ANYTHING_COMPARISON_2026.md)
and [orchestration design](docs/MIGRATION_ORCHESTRATION_DESIGN.md) have the limits.

## Results

| Evidence | What there is |
| --- | --- |
| Tested | 151 Rust tests (including workload profiling, capture, and orchestration with a stand-in toolchain), and `scripts/mcp-client.py` calls all 28 MCP tools without a Rattle compiler (run locally on 21 December 2026); CI runs the same suite |
| Orchestrated | `go` reached `complete_verified` on `clamp_rt` with the pinned Rattle compiler, including `--mutate`, on this host on 21 December 2026 |
| MCP client | `scripts/mcp-client.py` called all 28 tools with the pinned Rattle compiler (and without it); the real run refused a planted fault (21 December 2026) |
| Proved | 2 functions, and 7 of 7 planted faults refused, [on a local machine](reports/native-ci/README.md) with the real compiler |
| Measured | 686 of 686 benchmark runs gave the right output, in programs compiled without proofs |

**GitHub Actions does not run the proofs**, since building Rattle takes hours.

<details>
<summary><b>The example units</b></summary>

| Unit | Original | Result |
| --- | --- | --- |
| [`clamp_rt`](examples/python/rattle-anything/clamp_rt) | Python | **proved**, and replayed on the proved executable |
| [`middle_rt`](examples/python/rattle-anything/middle_rt) | Python | **proved**, and replayed on the proved executable |
| [`quote_csv_field_rt`](examples/python/rattle-anything/quote_csv_field_rt) | Python | tested, no proof |
| [`text_rt`](examples/typescript/rattle-anything/text_rt) | TypeScript, three functions | tested, no proof |
| [`escape_rt`](examples/escape-string-regexp/rattle-anything/escape_rt) | escape-string-regexp 5.0.0 from npm | tested, no proof |
| [`pricing`](examples/pricing/README.md) | Python (`shipping_fee`, `quote_summary`) | reproducible v0.2 tutorial; `shipping_fee` verified end-to-end (compiled, replayed, mutated, proved, gated) on a host with pinned Rattle (`quote_summary` is replay-only; no generated unit is committed) |

See [docs/MUTATION_ANALYSIS.md](docs/MUTATION_ANALYSIS.md) for why 2 of 3 `clamp_rt` faults survived (equivalent mutants).

Each of these was planted in a copy of `clamp_rt`, and refused with the real compiler for the reason that was planted:
another program in the place of the proved one, an endless loop, a panic, a constant, a missing case, swapped bounds,
and a contract weaker than the one asked for.

</details>

## Benchmarks

Rattle beside Rust, C and C++, in six small programs. Shorter bars are faster.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-host-dark.svg">
  <img alt="Wall times of six programs in Rattle, Rust, C and C++ on the host. The table below has the numbers." src="docs/assets/benchmark-host-light.svg" width="860">
</picture>

Rattle was in the range of Rust, C and C++, and **not the fastest everywhere**: C was faster at quoting CSV, and Rust at
integer arithmetic. This shows how fast compiled Rattle is. It does not measure Rattle Anything, or what an application
would gain from a port.

<details>
<summary><b>The numbers, with Python</b></summary>

Median wall time in ms, from [`summary.csv`](benchmarks/results/csv/summary.csv):

| Program | Rattle | Rust | C | C++ | Python |
| --- | ---: | ---: | ---: | ---: | ---: |
| `collatz_sum` (integer arithmetic) | 156 | 146 | 204 | 213 | 5,300 |
| `csv_quote` (400k lines) | 40.9 | 50.3 | 36.3 | 44.1 | 1,329 |
| `sieve_sum` (arrays) | 39.8 | 39.7 | 45.0 | 43.0 | 307 |
| `matmul_f64` (256 × 256) | 5.7 | 7.7 | 6.5 | 7.9 | 662 |
| `par_primes`, 1 thread | 20.6 | 20.5 | 29.2 | 30.2 | 343 |
| `par_primes`, 8 threads | 4.5 | 4.4 | 6.5 | 7.8 | 415 |

Differences of about 1 ms are below what the harness can tell apart. Go was measured in another environment, so it is
only in [the full report](benchmarks/results/REPORT.md).

</details>

[How the benchmarks were run](benchmarks/README.md).

## How it works

The host is written in Rust: it analyzes, generates, records, compiles and replays. It gathers evidence and never
decides. A small core, itself written in Rattle and proved, gives the verdict, and without it a gate is `BLOCKED`. The
program that is proved and the program that is tested are one file, compared by SHA-256. [The design](docs/design.md)
explains why.

## Limits

- **Only a person can say that the contract is the right one.** Read it before you trust its proof.
- Proofs cover functions over integers and booleans. Loops, strings, lists and floats have no proof here.
- A function can move if its arguments and results are booleans, integers, floats, strings, or flat lists of them.
- Integers have 64 bits in a port. Python's have no bound, and recordings stay inside the range.
- Changed arguments and printed output are not compared.
- A proof rests on Rattle's own trusted base, and Rattle is a research preview.

## Security

> [!WARNING]
> **There is no sandbox.** Recording, compiling, replaying, searching, mutating, proving and gating run the original, the
> port or a compiler on it **with your rights**. Use them on code that you trust.

`analyze` and `plan` parse source files and never import them. `--root` limits the folders that MCP tools can name, but
not the code that they run. `--read-only` leaves the 10 tools that write nothing and run no project code.
[SECURITY.md](SECURITY.md) has the details. Please report a vulnerability
[privately](https://github.com/gokulanand-art/rattle-anything/security/advisories/new).

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) has the checks and the rules. A new way to fool the gate is the most welcome
contribution, as a test that tries it. [What changed](CHANGELOG.md), and
[what is missing](docs/MCP_CAPABILITY_MATRIX.md).

## License

[MIT](LICENSE). [NOTICE](NOTICE) names the third-party parts: code and methods from Rust Anything by Erkam Yaman (MIT), and
Rattle and AnTT by Anthropic (Apache-2.0). [Provenance](docs/provenance.md) says where each file comes from. This is an
independent project: neither Anthropic nor the author of Rust Anything has a part in this project.
