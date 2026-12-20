# Performance

Measured on 20 December 2026 at commit `5720343d`: Intel Xeon w5-2455X, 24 CPUs, 125 GiB of memory, x86-64
Linux, Python 3.14.9, Node 26.8.1. The load average was about 8 at the start, from the checks that had just
ended. [`scripts/bench.sh`](../../scripts/bench.sh) makes the numbers again, and
[`results.jsonl`](results.jsonl) has every sample. Medians of 5 rounds, with the range in brackets.

## The tool

| Step | Seconds | Largest process |
| --- | --- | --- |
| `analyze` the examples | 0.02 | 13 MiB |
| `record` 200 cases from Python | 0.06 (0.05–0.06) | 13 MiB |
| `compile` without a proof | 0.02 | 36 MiB |
| `diff` 200 cases | under 0.01 | 4 MiB |
| `gate --no-proof` | 0.08 (0.08–0.10) | 36 MiB |
| `gate` with a proof, `middle` unchanged | 5.11 (5.03–5.15) | 111 MiB |
| `gate` with a proof, the first of a unit | 19.99, once | 110 MiB |

The first proved gate found the proofs of Rattle's library in the shared cache. On a machine that has none,
they are checked first, which takes minutes and about 7 GB of disk. Bazel's server stays behind as a process
of its own, and the memory above leaves it out.

## The ported programs

200,000 calls on texts of 1 to 60 characters. Each program starts, reads the calls from a file, and writes
the answers, which were the same byte for byte.

| Function | Original | Port |
| --- | --- | --- |
| `quote_csv_field` | Python 0.36 (0.36–0.37) | Rattle 0.18 (0.16–0.18) |
| `escape-string-regexp` | Node 0.37 (0.37–0.38) | Rattle 0.18 (0.17–0.18) |

**This is not the speed of a function.** It times whole programs, including their start, reading and
writing. The scripts around the originals are ours and not tuned. The ports
were compiled without proofs. Nothing calls a port from Python or Node yet, so no application gets faster.
