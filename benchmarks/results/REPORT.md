# Benchmark report: Rattle, Rust, C, C++, Python (host shell)

Made by `benchmarks/analyze.py` from one raw log. It covers 5 languages, and **not** Go: see *Toolchains*.
It says how a few small programs ran on one machine on one day, and not which language is faster.
Runs of other environments have reports of their own, and their numbers cannot be compared with these.

## Environment & Methodology

- **Raw log(s)**: `run_20261220T130518Z.jsonl`
- **Git HEAD**: `2557cde5d1619379dfde5bb21d7740fccd2e110a`
- **Timestamp (UTC)**: `20261220T130518Z`
- **Platform**: `Linux-6.8.0-149-generic-x86_64-with-glibc2.35`
- **CPU**: `Intel(R) Xeon(R) w5-2455X` (24 logical CPUs)
- **RAM**: `125.0 GiB` (loadavg at start: `0.72 0.55 0.57 1/5115 1009950`)
- **Trials**: `7` measured rounds after `1` warmup run(s)
- **Wall time**: by the harness, around the whole process and the GNU `time` that starts it, polling for its end every 1 ms
- **CPU time, peak RSS, page faults**: `gnu_time` (CPU time in steps of 10 ms)

### Toolchains

| Language | Status | Version | Compiler / Runtime Flags |
| --- | --- | --- | --- |
| Rattle (-O3) | measured | `rattle rev 3237c1496` | `build --unproved -O3 --whole-program` |
| Rust (-O3 LTO) | measured | `rustc 1.99.1 (58cf8f9c3 2026-10-13)` | `-C opt-level=3 -C lto=fat -C codegen-units=1` |
| C (-O3) | measured | `gcc (Ubuntu 11.4.0-1ubuntu1~22.04.5) 11.4.0` | `-O3 -std=c17 -pthread` |
| C++ (-O3) | measured | `g++ (Ubuntu 12.3.0-1ubuntu1~22.04.5) 12.3.0` | `-O3 -std=c++20 -pthread` |
| Go | **NOT MEASURED** | — | go not found on PATH |
| Python 3 | measured | `Python 3.14.9` | `interpreted (CPython, GIL=on)` |

> [!WARNING]
> Some requested languages were unavailable in this environment and are **not** included in the charts:
> `go` (go not found on PATH)

## Execution Time, Peak RSS & Allocation Behavior (Medium)

Values show **median** with `[min–max]` range across trials.

| Workload | Language | Wall (ms) | CPU (ms) | Peak RSS (MiB) | Minor Faults | Validated |
| --- | --- | --- | --- | --- | --- | --- |
| `startup` | Rattle (-O3) | 2.27 [1.16–2.45] | 0.00 | not measured (0) | 26 | 7/7 |
| `startup` | Rattle (dev) | 1.19 [1.18–2.42] | 0.00 | not measured (0) | 26 | 7/7 |
| `startup` | Rust (-O3 LTO) | 2.26 [1.18–3.35] | 0.00 | 1.69 | 78 | 7/7 |
| `startup` | C (-O3) | 1.21 [1.18–3.46] | 0.00 | 1.12 | 67 | 7/7 |
| `startup` | C++ (-O3) | 2.27 [2.23–3.42] | 0.00 | 3.38 | 135 | 7/7 |
| `startup` | Python 3 | 12.15 [10.95–14.19] | 0.00 | 9.38 | 953 | 7/7 |
| `collatz_sum` | Rattle (-O3) | 39.64 [37.66–40.95] | 30.00 | not measured (0) | 46 | 7/7 |
| `collatz_sum` | Rattle (dev) | 54.72 [54.53–56.80] | 50.00 | 2.06 | 147 | 7/7 |
| `collatz_sum` | Rust (-O3 LTO) | 37.59 [35.28–38.79] | 30.00 | 1.69 | 78 | 7/7 |
| `collatz_sum` | C (-O3) | 52.31 [49.20–52.70] | 40.00 | 1.31 | 71 | 7/7 |
| `collatz_sum` | C++ (-O3) | 52.57 [52.20–55.85] | 40.00 | 3.38 | 133 | 7/7 |
| `collatz_sum` | Python 3 | 1194.01 [1185.47–1204.34] | 1180.00 | 9.75 | 968 | 7/7 |
| `csv_quote` | Rattle (-O3) | 11.94 [10.92–14.05] | 0.00 | 3.00 | 822 | 7/7 |
| `csv_quote` | Rattle (dev) | 16.18 [14.09–17.42] | 10.00 | 3.00 | 821 | 7/7 |
| `csv_quote` | Rust (-O3 LTO) | 15.46 [14.02–17.50] | 10.00 | 4.69 | 850 | 7/7 |
| `csv_quote` | C (-O3) | 13.04 [9.84–15.45] | 0.00 | 1.50 | 71 | 7/7 |
| `csv_quote` | C++ (-O3) | 16.46 [14.09–18.46] | 10.00 | 3.38 | 137 | 7/7 |
| `csv_quote` | Python 3 | 346.55 [342.72–356.94] | 340.00 | 9.75 | 989 | 7/7 |
| `sieve_sum` | Rattle (-O3) | 14.13 [11.92–15.13] | 10.00 | 0.94 | 291 | 7/7 |
| `sieve_sum` | Rattle (dev) | 18.48 [17.45–19.73] | 10.00 | 0.94 | 291 | 7/7 |
| `sieve_sum` | Rust (-O3 LTO) | 13.12 [12.91–15.23] | 0.00 | 2.74 | 567 | 7/7 |
| `sieve_sum` | C (-O3) | 15.36 [14.38–16.32] | 10.00 | 2.53 | 559 | 7/7 |
| `sieve_sum` | C++ (-O3) | 15.21 [14.16–16.38] | 10.00 | 4.32 | 622 | 7/7 |
| `sieve_sum` | Python 3 | 134.42 [132.25–137.48] | 120.00 | 11.62 | 3336 | 7/7 |
| `matmul_f64` | Rattle (-O3) | 2.27 [1.18–3.47] | 0.00 | 0.38 | 141 | 7/7 |
| `matmul_f64` | Rattle (dev) | 4.38 [3.32–5.50] | 0.00 | 0.38 | 146 | 7/7 |
| `matmul_f64` | Rust (-O3 LTO) | 3.32 [2.25–4.33] | 0.00 | 2.06 | 209 | 7/7 |
| `matmul_f64` | C (-O3) | 3.30 [2.21–4.50] | 0.00 | 1.88 | 202 | 7/7 |
| `matmul_f64` | C++ (-O3) | 3.52 [2.27–5.60] | 0.00 | 3.75 | 236 | 7/7 |
| `matmul_f64` | Python 3 | 100.15 [95.99–100.42] | 90.00 | 11.44 | 1463 | 7/7 |

## Workload Size Scaling (Median Wall Time, ms)

| Workload | Language | Small | Medium | Large |
| --- | --- | --- | --- | --- |
| `collatz_sum` | Rattle (-O3) | 8.77 | 39.64 | 156.05 |
| `collatz_sum` | Rattle (dev) | 14.01 | 54.72 | 219.30 |
| `collatz_sum` | Rust (-O3 LTO) | 9.84 | 37.59 | 145.99 |
| `collatz_sum` | C (-O3) | 11.98 | 52.31 | 204.31 |
| `collatz_sum` | C++ (-O3) | 12.00 | 52.57 | 212.79 |
| `collatz_sum` | Python 3 | 218.90 | 1194.01 | 5300.36 |
| `csv_quote` | Rattle (-O3) | 4.40 | 11.94 | 40.87 |
| `csv_quote` | Rattle (dev) | 5.43 | 16.18 | 53.60 |
| `csv_quote` | Rust (-O3 LTO) | 4.59 | 15.46 | 50.28 |
| `csv_quote` | C (-O3) | 4.37 | 13.04 | 36.34 |
| `csv_quote` | C++ (-O3) | 5.45 | 16.46 | 44.10 |
| `csv_quote` | Python 3 | 81.25 | 346.55 | 1329.28 |
| `sieve_sum` | Rattle (-O3) | 5.47 | 14.13 | 39.83 |
| `sieve_sum` | Rattle (dev) | 5.56 | 18.48 | 50.21 |
| `sieve_sum` | Rust (-O3 LTO) | 4.51 | 13.12 | 39.74 |
| `sieve_sum` | C (-O3) | 5.40 | 15.36 | 44.98 |
| `sieve_sum` | C++ (-O3) | 4.63 | 15.21 | 42.98 |
| `sieve_sum` | Python 3 | 37.85 | 134.42 | 307.29 |
| `matmul_f64` | Rattle (-O3) | 2.24 | 2.27 | 5.72 |
| `matmul_f64` | Rattle (dev) | 2.25 | 4.38 | 22.88 |
| `matmul_f64` | Rust (-O3 LTO) | 2.26 | 3.32 | 7.75 |
| `matmul_f64` | C (-O3) | 2.35 | 3.30 | 6.52 |
| `matmul_f64` | C++ (-O3) | 2.30 | 3.52 | 7.87 |
| `matmul_f64` | Python 3 | 25.92 | 100.15 | 662.34 |

## Compilation Time & Executable Size (`collatz_sum`)

The rebuild follows an edit that only adds a **comment** at the end of the file. It says nothing about a change
of the program: no incremental rebuild of changed code was measured.

| Language | Cold Compile (ms) | Comment-Only Rebuild Mode | Comment-Only Rebuild, Median (ms) | Raw Size | Stripped Size | Source |
| --- | --- | --- | --- | --- | --- | --- |
| Rattle (-O3) | 114.0 | rattle -O3 rejects --incremental (measured on rattle_dev) | n/a | 154.9 KiB | 138.7 KiB | 766 B |
| Rattle (dev) | 15.0 | rattle --incremental (dev) | 0.16 | 169.3 KiB | 148.9 KiB | 766 B |
| Rust (-O3 LTO) | 1894.1 | rustc (single-file full rebuild) | 1883.7 | 1.88 MiB | 286.9 KiB | 762 B |
| C (-O3) | 40.5 | gcc (single-file full rebuild) | 37.4 | 15.6 KiB | 14.1 KiB | 775 B |
| C++ (-O3) | 255.3 | g++ (single-file full rebuild) | 253.3 | 16.0 KiB | 14.1 KiB | 753 B |
| Python 3 | n/a (interpreted) | interpreted language | n/a | n/a | n/a | 624 B |

## Multithreaded Scaling (`par_primes`, N=400000)

| Language | Threads | Median Wall (ms) | Speedup vs 1T | Efficiency (%) |
| --- | --- | --- | --- | --- |
| Rattle (-O3) | 1 | 20.59 | 1.00x | 100.0% |
| Rattle (-O3) | 2 | 14.19 | 1.45x | 72.5% |
| Rattle (-O3) | 4 | 9.74 | 2.12x | 52.9% |
| Rattle (-O3) | 8 | 4.54 | 4.54x | 56.7% |
| Rust (-O3 LTO) | 1 | 20.51 | 1.00x | 100.0% |
| Rust (-O3 LTO) | 2 | 14.14 | 1.45x | 72.5% |
| Rust (-O3 LTO) | 4 | 8.71 | 2.36x | 58.9% |
| Rust (-O3 LTO) | 8 | 4.41 | 4.65x | 58.1% |
| C (-O3) | 1 | 29.23 | 1.00x | 100.0% |
| C (-O3) | 2 | 21.66 | 1.35x | 67.5% |
| C (-O3) | 4 | 13.03 | 2.24x | 56.1% |
| C (-O3) | 8 | 6.53 | 4.48x | 56.0% |
| C++ (-O3) | 1 | 30.16 | 1.00x | 100.0% |
| C++ (-O3) | 2 | 22.71 | 1.33x | 66.4% |
| C++ (-O3) | 4 | 14.08 | 2.14x | 53.6% |
| C++ (-O3) | 8 | 7.75 | 3.89x | 48.6% |
| Python 3 | 1 | 342.68 | 1.00x | 100.0% |
| Python 3 | 2 | 390.31 | 0.88x | 43.9% |
| Python 3 | 4 | 409.55 | 0.84x | 20.9% |
| Python 3 | 8 | 415.27 | 0.82x | 10.3% |

## Generated Artifacts

- CSV tables: `benchmarks/results/csv/summary.csv`, `compile.csv`, `parallel.csv`
- Charts: `benchmarks/results/charts/*.svg`
- Raw log: `benchmarks/results/raw/run_20261220T130518Z.jsonl`

## Caveats & Limitations

- One machine, one day, small programs. These numbers do not show that a language is faster than another in general.
- The harness looks every 1 ms whether a process has ended, so wall times come in steps of about 1.1 ms. Rows of a few milliseconds (`startup`, `matmul_f64` small and medium, `par_primes` at 8 threads) cannot be told apart.
- Whole-program wall time includes process startup and I/O.
- GNU `time` reads CPU time in steps of 10 ms: a CPU time of 0.00 means less than that.
- For `startup`, `collatz_sum` and `par_primes`, GNU `time` reports a peak RSS of 0 for Rattle's programs. No process needs no memory: read it as *not measured*. Why it happens was not established. It is not that they end too soon, since runs of 150 ms show it too. Their minor page faults were counted.
- The rebuild test is comment-only. Rattle answers it in well under a millisecond because nothing that it compiles has changed, and `-O3` refuses `--incremental` altogether, so that number belongs to unoptimized builds. Incremental compilation of changed code is **not verified**.
- **No proof**: every Rattle program here was compiled with `--unproved`. These times are not about proved executables, and the proofs in `reports/native-ci/` are not about these programs.
- Rattle's cold build links prebuilt interfaces of its standard library, as Rust's and Go's link theirs. Building Rattle's compiler itself takes hours and is left out.
- Rattle checks overflow, division by zero and bounds while running. C and C++ do not, and Rust's release builds check no overflow.
- `csv_quote` reads the whole file in Rust and Rattle, and line by line in the others, which shows in peak RSS.
- Python's `par_primes` uses threads under the GIL, which do not spread work over cores.
