# Moving a function to Rattle

0. `profile_workload` runs a real workload and ranks what can migrate, what is safe and what is worth migrating
   first. `capture_cases` adds real inputs from a Python workload or test suite. `go` runs steps 2 to 8 in order
   and stops where hand-written code is needed.
1. `toolchain_status`: what this machine can do. `BLOCKED` says what to install.
2. `plan_migration`: which functions can move, with their Rattle signatures, and why others stay.
3. `generate_unit`: makes the unit. Its port is empty, so this is `PARTIAL`.
4. `record_original`: runs the original and keeps its answers. Read `inspect_recording` for what was never
   tried, and add it with `add_cases`.
5. Write the port, with `write_port` or an editor. `compile_unit` says whether it compiles.
6. `replay_unit`, then `search_differences`, which looks longer and returns a small input that differs.
7. For a unit with proofs: `set_contract` for each function, `ensures` clauses in the port that imply it, and
   `verify_proofs`.
8. `run_gate` gives the verdict. `explain_gate` says what it refused and why.
9. `mutate_port` shows whether the cases and the contracts would notice a fault. `inspect_evidence` shows what
   the verdict rests on, and whether that is still about the current files.

Edit only the port, its specs and proofs, and the contracts. The other files are generated, and a gate refuses
an edited one. Do not change the recording to make a port pass: a gate refuses that too.

Only `SUCCESS` from `run_gate` with `complete_verified` is a verified migration.
