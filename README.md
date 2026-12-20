# RATTLE ANYTHING

RATTLE ANYTHING moves functions from Python and TypeScript to
[Rattle](https://github.com/anthropics/rattle), Anthropic's language with machine-checked contracts, and
checks each move in three separate ways:

1. the port **compiles**;
2. it **answers as the original did**, on recorded inputs and on new ones;
3. a **contract is proved** about the same executable that gave those answers.

A person or an agent writes the port. The tool finds the functions, records the original, generates
everything around the port, and refuses what does not hold. The decision comes from a small core that is
itself written in Rattle and proved.

> **Version 0.1.0-rc1 is experimental.** Two small functions, `clamp` and `middle`, are formally proved.
> Every other migration here is compiled and replayed, which is testing and not proof. There is no
> automatic translation, and a Rattle port is a separate program that Python or Node cannot load.

This is an independent project. Anthropic and the authors of Rust Anything have no part in it.

## What you need

| For | You need |
| --- | --- |
| finding, planning, generating, recording and inspecting | Rust 1.97 or newer to build the tool; Python 3.9 or newer for Python, Node 22.18 or newer for TypeScript |
| `compile`, `diff`, `replay`, `search`, `mutate`, `verify`, `gate`, `selftest` | also x86-64 Linux, Bazelisk as `bazel`, and a Rattle compiler built from source at the pinned revision |

Rattle has no binary releases. Building its compiler takes 4 to 6 hours and about 32 GiB of memory.
Without it, those commands answer `BLOCKED` and say what is missing. They never pretend.

## Install

From a checkout of this repository:

```sh
cargo install --locked --path .
rattle-anything doctor
```

For the steps that need Rattle, put its checkout beside this one, at the revision that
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

## Move a function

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

`prove` means that the function's types and shape allow a proof, and not that there is one.

For a function of your own, here `larger(a: int, b: int) -> int` in `pick.py`:

```sh
rattle-anything new pick.py --fn larger          # makes rattle-anything/larger_rt/
rattle-anything record rattle-anything/larger_rt
```

Write the port, with its contract, in the unit's `port/src/lib.rt`:

```rust
#[total]
pub fn larger(a: i64, b: i64) -> i64
    ensures left { b ≤ℤ a → result ≡ a }
    ensures right { a ≤ℤ b → result ≡ b }
{
    if a > b { a } else { b }
}
```

State the same contract in `rattle-anything.json`. What the gate proves is this one:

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

Then write the generated files again, and ask for the verdict:

```sh
rattle-anything refresh rattle-anything/larger_rt
rattle-anything gate rattle-anything/larger_rt
```

```
status: PASSED (compilation: passed, behavior: passed, proof: passed, complete verified: true)
compilation  [PASSED] `bazel build //driver:larger_rt_dev` compiled the unproved driver; this says nothing about proofs
behavior     [PASSED] 200/200 recorded cases match the proved executable
held-out     [PASSED] 100/100 inputs that were not recorded match the original (seed 1755627643155250)
proof        [PASSED] port/src/lib.rt is proved to meet its contract, and executable 70c9604e0b4f was compiled from it; 3 trivial bodies were refused
```

A unit without contracts passes only when you ask for less, with `--no-proof`, and its result then says
that nothing was proved. Run `rattle-anything explain-error` after a gate that fails.

Read a contract before you trust its proof. The tool checks that the program meets the contract. Only a
person can say that the contract describes what the original should do.

## All commands

| To | Commands |
| --- | --- |
| see what this machine has | `doctor`, `selftest` |
| find what can move | `analyze`, `plan` |
| make a unit and look at it | `new`, `refresh`, `inspect`, `contracts`, `contract` |
| record the original | `record`, `cases`, `add-cases`, `check-original` |
| try a port | `compile`, `diff`, `replay`, `search`, `mutate` |
| prove and decide | `verify`, `gate`, `explain-error` |
| see how far it is | `status`, `evidence`, `history`, `report` |
| serve an agent | `mcp` |

`search` tries new inputs until the port differs, and makes the one that does small. `mutate` puts small
faults in copies of a port, to see whether the cases or the contracts notice. `selftest` plants known faults in
a unit of its own, and checks that each is refused. `rattle-anything <command> --help` has the options, and
`--json` prints the whole result.

**There is no sandbox.** `record`, `add-cases`, `check-original`, `compile`, `diff`, `replay`, `search`,
`mutate`, `verify` and `gate` run the original, the port or a compiler on it with your rights. Use them on code
that you trust. [SECURITY.md](SECURITY.md) has more.

## With an agent

`rattle-anything mcp` is an MCP server with the same operations: 25 tools, 7 prompts for the steps that need
judgement, and resources with guides and the state of each unit. For Claude Code:

```sh
claude mcp add rattle-anything -- rattle-anything mcp --root /path/to/project
```

Tools can name files only in the folders that `--root` gives, and by default in the one that the server starts
in. `--read-only` leaves the ten tools that write nothing and run no project code.

Each result says `SUCCESS`, `FAILED`, `BLOCKED`, `UNSUPPORTED` or `PARTIAL`, and keeps what was tested apart
from what was proved. [The MCP server](docs/MCP.md) has every tool, the configuration of other clients, and
what was tried with them.

## Examples

| Unit | Original | Result |
| --- | --- | --- |
| [`clamp_rt`](examples/python/rattle-anything/clamp_rt) | Python | proved, and replayed on the proved executable |
| [`middle_rt`](examples/python/rattle-anything/middle_rt) | Python | proved, and replayed on the proved executable |
| [`quote_csv_field_rt`](examples/python/rattle-anything/quote_csv_field_rt) | Python | replayed, no proof |
| [`text_rt`](examples/typescript/rattle-anything/text_rt) | TypeScript, three functions | replayed, no proof |
| [`escape_rt`](examples/escape-string-regexp/rattle-anything/escape_rt) | escape-string-regexp 5.0.0 from npm | replayed, no proof |

## Limits

- Arguments and results are booleans, integers, floats, strings, and flat lists of them. Objects, classes,
  async functions, callbacks and optional arguments stay in the original, and `analyze` says why.
- Integers have 64 bits in the port. Python's have no bound. Recordings stay inside the range.
- Proofs cover functions over integers and booleans. Loops, strings, lists and floats have no proof here.
- A change to an argument and printed output are not compared. Only results and the kind of error are.
- Ports are not called from the application yet. Nothing here claims to make one faster; see
  [the measurements](reports/performance/README.md) of this tool and its examples.
- [The benchmarks](benchmarks/README.md) compare small programs in Rattle and other languages. They are unproved
  builds on one machine, and no ranking of languages.
- A proof rests on Rattle's own trusted base, and Rattle is a research preview.

## More

- [The MCP server](docs/MCP.md), [the analysis behind it](docs/MCP_REFERENCE_ANALYSIS.md), and
  [its tools beside Rust Anything's](docs/MCP_CAPABILITY_MATRIX.md)
- Guides: [the workflow](docs/guides/workflow.md), [contracts](docs/guides/contracts.md),
  [types](docs/guides/types.md) and [results](docs/guides/results.md)
- [Design](docs/design.md): the unit, the protocol, and why a proof is about the program that ran
- [Building and testing](CONTRIBUTING.md), and [running the native checks](docs/native-ci.md)
- [Provenance](docs/provenance.md): where each part comes from
- [Native results](reports/native-ci/README.md), [performance](reports/performance/README.md),
  [benchmarks](benchmarks/README.md) and [what changed](CHANGELOG.md)

## License

[MIT](LICENSE). [NOTICE](NOTICE) names the third-party parts: code and methods from Rust Anything by Erkam
Yaman (MIT), and Rattle and AnTT by Anthropic (Apache-2.0).
