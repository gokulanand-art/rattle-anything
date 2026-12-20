# Benchmark report: Go, Python (Snap sandbox)

Made by `benchmarks/analyze.py` from one raw log. It covers 2 languages, and **not** Rattle, Rust, C, C++: see *Toolchains*.
It says how a few small programs ran on one machine on one day, and not which language is faster.
Runs of other environments have reports of their own, and their numbers cannot be compared with these.

## Environment & Methodology

- **Raw log(s)**: `run_20261220T122928Z.jsonl`
- **Git HEAD**: `2557cde5d1619379dfde5bb21d7740fccd2e110a`
- **Timestamp (UTC)**: `20261220T122928Z`
- **Platform**: `Linux-6.8.0-149-generic-x86_64-with-glibc2.43`
- **CPU**: `Intel(R) Xeon(R) w5-2455X` (24 logical CPUs)
- **RAM**: `125.0 GiB` (loadavg at start: `0.20 0.38 0.44 1/5104 924457`)
- **Trials**: `5` measured rounds after `1` warmup run(s)
- **Wall time**: by the harness, around the whole process, polling for its end every 1 ms
- **CPU time, peak RSS, page faults**: `wait4_from_python`

### Toolchains

| Language | Status | Version | Compiler / Runtime Flags |
| --- | --- | --- | --- |
| Go | measured | `go version go1.26.8 linux/amd64` | `go build (release default, -trimpath)` |
| Python 3 | measured | `Python 3.14.4` | `interpreted (CPython, GIL=on)` |

## Execution Time, Peak RSS & Allocation Behavior (Medium)

Values show **median** with `[min–max]` range across trials.

> [!NOTE]
> Peak RSS in this run was collected via `os.wait4()` from the Python runner (because `/usr/bin/time` was unavailable in Snap confinement). On Linux, `fork()` inherits the parent Python process's RSS high-water mark (~26.5 MiB), so smaller processes show a floor. Compare **minor page faults** for allocation differences in this run, and run on the host shell (with `/usr/bin/time`) for true per-process peak RSS.

| Workload | Language | Wall (ms) | CPU (ms) | Peak RSS (MiB) | Minor Faults | Validated |
| --- | --- | --- | --- | --- | --- | --- |
| `startup` | Go | 2.24 [1.20–2.33] | 1.67 | 26.52 | 324 | 5/5 |
| `startup` | Python 3 | 12.00 [11.82–14.12] | 11.66 | 26.70 | 1107 | 5/5 |
| `collatz_sum` | Go | 51.47 [51.37–53.46] | 51.45 | 26.70 | 323 | 5/5 |
| `collatz_sum` | Python 3 | 1180.78 [1177.13–1192.36] | 1179.59 | 26.70 | 1115 | 5/5 |
| `csv_quote` | Go | 20.42 [19.27–22.49] | 24.95 | 26.70 | 1702 | 5/5 |
| `csv_quote` | Python 3 | 342.52 [339.50–356.05] | 341.58 | 26.70 | 1123 | 5/5 |
| `sieve_sum` | Go | 19.43 [17.28–19.46] | 20.25 | 26.70 | 1552 | 5/5 |
| `sieve_sum` | Python 3 | 127.84 [122.67–130.92] | 126.81 | 26.70 | 3471 | 5/5 |
| `matmul_f64` | Go | 4.45 [2.27–5.39] | 4.05 | 26.70 | 461 | 5/5 |
| `matmul_f64` | Python 3 | 98.00 [96.16–99.32] | 97.41 | 26.70 | 1606 | 5/5 |

## Workload Size Scaling (Median Wall Time, ms)

| Workload | Language | Small | Medium | Large |
| --- | --- | --- | --- | --- |
| `collatz_sum` | Go | 10.84 | 51.47 | 209.78 |
| `collatz_sum` | Python 3 | 215.16 | 1180.78 | 5251.79 |
| `csv_quote` | Go | 4.35 | 20.42 | 70.21 |
| `csv_quote` | Python 3 | 81.19 | 342.52 | 1327.31 |
| `sieve_sum` | Go | 4.41 | 19.43 | 51.48 |
| `sieve_sum` | Python 3 | 37.62 | 127.84 | 290.69 |
| `matmul_f64` | Go | 2.33 | 4.45 | 12.99 |
| `matmul_f64` | Python 3 | 23.68 | 98.00 | 636.88 |

## Compilation Time & Executable Size (`collatz_sum`)

The rebuild follows an edit that only adds a **comment** at the end of the file. It says nothing about a change
of the program: no incremental rebuild of changed code was measured.

| Language | Cold Compile (ms) | Comment-Only Rebuild Mode | Comment-Only Rebuild, Median (ms) | Raw Size | Stripped Size | Source |
| --- | --- | --- | --- | --- | --- | --- |
| Go | 2045.4 | go build (warm GOCACHE) | 123.0 | 2.30 MiB | 1.52 MiB | 566 B |
| Python 3 | n/a (interpreted) | interpreted language | n/a | n/a | n/a | 624 B |

## Multithreaded Scaling (`par_primes`, N=400000)

| Language | Threads | Median Wall (ms) | Speedup vs 1T | Efficiency (%) |
| --- | --- | --- | --- | --- |
| Go | 1 | 27.82 | 1.00x | 100.0% |
| Go | 2 | 18.51 | 1.50x | 75.1% |
| Go | 4 | 10.71 | 2.60x | 64.9% |
| Go | 8 | 6.51 | 4.28x | 53.5% |
| Python 3 | 1 | 438.31 | 1.00x | 100.0% |
| Python 3 | 2 | 478.18 | 0.92x | 45.8% |
| Python 3 | 4 | 494.53 | 0.89x | 22.2% |
| Python 3 | 8 | 503.56 | 0.87x | 10.9% |

## Generated Artifacts

- CSV tables: `benchmarks/results/snap-go-python/csv/summary.csv`, `compile.csv`, `parallel.csv`
- Charts: `benchmarks/results/snap-go-python/charts/*.svg`
- Raw log: `benchmarks/results/raw/run_20261220T122928Z.jsonl`

## Caveats & Limitations

- One machine, one day, small programs. These numbers do not show that a language is faster than another in general.
- The harness looks every 1 ms whether a process has ended, so wall times come in steps of about 1.1 ms. Rows of a few milliseconds (`startup`, `matmul_f64` small and medium, `par_primes` at 8 threads) cannot be told apart.
- Whole-program wall time includes process startup and I/O.
- Peak RSS has a floor of about 26.5 MiB, which is the harness's own: it does not show what Go or a small Python program needs.
- The rebuild test is comment-only. Incremental compilation of changed code is **not verified**.
- Python's `par_primes` uses threads under the GIL, which do not spread work over cores.
