# Reading a result

| `status` | Means |
| --- | --- |
| `SUCCESS` | all that was asked for was done, and held |
| `PARTIAL` | some of it; `result` and `warnings` name the rest |
| `FAILED` | it ran and did not hold, or the request was wrong |
| `BLOCKED` | it could not run; nothing is claimed |
| `UNSUPPORTED` | this project cannot do it for this input |

`evidence` keeps four claims apart, and is `null` where the call did not look:

- `compiled`: the port compiles. It says nothing about what it does.
- `tested`: the port answered as the original on every input that was tried. It is no proof.
- `proved`: Rattle and AnTT proved the contracts. It says nothing about inputs of the original.
- `complete_verified`: all three held for one executable, on the word of the native core. Only `run_gate` sets it.

Never report a port that compiled, or passed a replay, as proved. Never report `BLOCKED` as a pass.

`next` holds calls that work as they stand, and files to edit.
