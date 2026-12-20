# Benchmarks

Six small programs, each written in Rattle, Rust, C, C++, Go and Python, with the harness that runs them. They
show roughly where compiled Rattle stands. They do not show that one language is faster than another in general,
and they have nothing to do with proofs: every Rattle program here is compiled with `--unproved`.

Nothing here measures RATTLE ANYTHING itself. [`reports/performance/`](../reports/performance/README.md) does.

## What was measured

Two environments on one machine, with a report for each. **Their numbers cannot be put side by side.**

| Report | Environment | Languages | Raw log |
| --- | --- | --- | --- |
| [`results/REPORT.md`](results/REPORT.md) | ordinary shell | Rattle, Rust, C, C++, Python; **no Go** | `run_20261220T130518Z.jsonl`, 686 of 686 runs valid |
| [`results/snap-go-python/REPORT.md`](results/snap-go-python/REPORT.md) | inside a Snap sandbox | Go, Python | `run_20261220T122928Z.jsonl`, 170 of 170 runs valid |

`run_20261220T123938Z.jsonl` is an earlier run in the ordinary shell, with the same languages as the first. No
report uses it. No single run has all six languages, since Go was not on the shell's `PATH`.

**The published logs have no local paths.** [`sanitize.py`](sanitize.py) put `<home>` for the home folder and
`<snap>` for the Snap's, in the paths of the toolchains and in one error message of Rattle's, which six failed
builds in the Snap repeat. It compares every other value and changes none, so all 1,542 runs are as the harness
wrote them. The originals are kept privately. The model of the CPU, the memory size and the kernel stay, since the
numbers mean nothing without them.

The logs name commit `2557cde5` as Git's `HEAD`. This folder was not yet part of it.

## How to read the numbers

- **Times of a few milliseconds mean little.** The harness looks every millisecond whether a program has ended,
  so wall times come in steps of about 1.1 ms. GNU `time` reads CPU time in steps of 10 ms.
- **A peak memory of 0 is no measurement.** GNU `time` reports 0 for several of Rattle's programs, also for
  some that run for 150 ms. Why was not established. Minor page faults were counted for them.
- **Peak memory in the Snap run has a floor** of about 26.5 MiB, the harness's own, because GNU `time` was not
  there.
- **The rebuild test only adds a comment.** Rattle's 0.16 ms is the time to see that nothing changed. Incremental
  compilation of changed code was not measured, in any language.
- `csv_quote` reads the whole file in Rust and Rattle, and line by line in the others.
- Rattle checks overflow and bounds while running. C and C++ do not, and Rust's release builds check no overflow.

## The programs

| Program | Does | `small` / `medium` / `large` |
| --- | --- | --- |
| `startup` | prints `ok` | one size |
| `collatz_sum` | integer arithmetic and branches | up to 50k / 250k / 1M |
| `csv_quote` | quotes CSV fields as `quote_csv_field` in the examples does, and hashes them | 20k / 100k / 400k lines |
| `sieve_sum` | allocates, fills and frees arrays | 200k, 5 times / 1M, 5 times / 4M, 3 times |
| `matmul_f64` | multiplies matrices | 64 / 128 / 256 |
| `par_primes` | trial division over threads | up to 400k, on 1, 2, 4 and 8 threads |

| Language | Compiled with |
| --- | --- |
| Rattle | `build --unproved -O3 --whole-program`; also without optimization, as `rattle_dev` |
| Rust | `-C opt-level=3 -C lto=fat -C codegen-units=1` |
| C, C++ | `-O3 -pthread`, `-std=c17` and `-std=c++20` |
| Go | `go build -trimpath`, with an empty cache for the cold build |
| Python | not compiled |

All read the same arguments and the same generated input file. Every run's output has to equal that of the
first language, up to a relative 1e-6 for `matmul_f64`. The reports give medians with the range. What could not
be built or found is in the log and the report.

## Run it

From an ordinary shell, with the compilers on `PATH`:

```sh
export RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle
ROUNDS=7 THREADS=1,2,4,8 benchmarks/run_all.sh
```

Or for some languages:

```sh
python3 benchmarks/harness.py --langs go,python --rounds 5 --threads 1,2,4
python3 benchmarks/analyze.py --latest
```

The harness writes `results/raw/run_<time>.jsonl`, and the paths of the compilers on your machine with it. Before
a log is published, `sanitize.py LOG COPY` takes the home folder out. Nothing else in a log is ever edited. `analyze.py` makes the tables, charts and `REPORT.md` from one log, and never from several;
`--out` gives another environment a folder of its own:

```sh
python3 benchmarks/analyze.py benchmarks/results/raw/run_20261220T122928Z.jsonl \
  --out benchmarks/results/snap-go-python --environment "Snap sandbox" --langs go,python
```
