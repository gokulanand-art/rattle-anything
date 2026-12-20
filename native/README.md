# The native core

`core/` decides whether a gate passed. It is plain Rattle, so the compiler proves that each function is
safe, and `gate::complete` carries a contract that it can only be true when the port compiled, matched
every case, is proved, and all of that is about one executable. `cli/` is the program that the host asks.

```sh
cd native
bazel build //cli:rattle_anything
bazel test //core:rattle_anything_core_test
cli/check-output.sh
```

Rattle is expected in `../../rattle`. For another place, add
`--override_module=rattle=/path/to/rattle/rattle`. `rattle-toolchain.env` names the revision and the digest
of the compiler.

`decision-vectors.tsv` lists the answer for every combination of evidence. `core/src/vectors.rt` is made
from it by `scripts/vectors.py`, `cli/check-output.sh` asks the built program, and the host's tests read it.
