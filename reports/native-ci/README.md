# Native results

[`results.json`](results.json) is what `scripts/native-ci.sh` wrote on 22 December 2026 on a clean working tree
at release-candidate commit `98860b11f30e9e7be7c030283024ce958c9348ce` (`"clean": true`), with an empty proof
cache and Bazel `9.3.1`. Because committing this report advances `HEAD` beyond the commit it validates, it is
recorded in a separate follow-up evidence commit (see
[`docs/RELEASE_READINESS.md`](../../docs/RELEASE_READINESS.md)). Rattle was at revision `3237c149`, its compiler
had the digest `f33002fb…`, and the machine was x86-64 Linux with 24 CPUs.

> **Earlier run, retained for history.** [`working-tree-20261220.json`](working-tree-20261220.json) is from
> 20 December 2026 on an uncommitted working tree atop `2557cde5` (`"clean": false`), with the same two proved
> executables.

## Proved

| Unit | Contract | Executable | Recorded | Not recorded | Trivial bodies |
| --- | --- | --- | --- | --- | --- |
| `clamp_rt` | 4 clauses | `98a0730ec5d7` | 200 of 200 | 99 of 99 | 4 refused |
| `middle_rt` | 6 clauses | `e5192e2fbc26` | 200 of 200 | 100 of 100 | 4 refused |

Both counts are from runs of the proved executable itself. The native core was built with its proofs, its
tests passed, and the built program gave the right verdict for all 432 combinations of evidence.

## Replayed, with no proof

| Unit | Recorded | Not recorded |
| --- | --- | --- |
| `quote_csv_field_rt` | 200 of 200 | 72 of 72 |
| `text_rt` | 600 of 600 | 222 of 222 |
| `escape_rt` | 203 of 203 | 71 of 71 |

Each of them was refused by a gate that asks for a proof.

## Broken on purpose

Seven changes to a copy of `clamp_rt`, given to the real compiler. Each was refused for the reason that was
planted. The unchanged copy passed, with the same executable byte for byte.

| Change | What refused it |
| --- | --- |
| another program in the place of the proved one | it is not Bazel's link |
| `loop {}` | `clamp-loop-init-goal` |
| `panic!()` | `abort-allowed-goal` |
| the constant `0` | `clamp-returns-clause-inverted-goal` |
| the upper bound forgotten | `clamp-returns-clause-inverted-goal` |
| the two bounds swapped | `clamp-returns-clause-inverted-goal` |
| the right body, under a weaker contract than the manifest's | `clamp-returns-clause-above-goal` |

A change can break several clauses, and the compiler names the first that stays open.

## What this does not show

Two functions over integers are proved, and nothing larger. `not_established` in the results lists what a
proof leaves open.
