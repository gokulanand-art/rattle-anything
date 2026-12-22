# End-to-End Python Migration Example: `shipping_fee`

A self-contained example demonstrating the full v0.2 developer workflow on a pure Python function (`pricing.py`), from profiling and real-input capture through compilation, replay, mutation testing, contract proof, and gating.

> **Verification status:** Verified end-to-end on a native Linux host at `efbeb79` with pinned Rattle (`3237c149`) and Bazel `9.3.1`: `analyze`, `profile`, `new`, `record` (200 cases), `capture` (13 calls / 13 distinct inputs, 201 total), `contract` (`pos N` syntax), `refresh`, `compile`, `replay`, `mutate` (9/9 noticed), `verify`, `gate` (`complete verified: true`), `report`, and `go` for `shipping_fee`. `quote_summary` remains replay-only (returns `str`), and no generated `rattle-anything/` unit is committed here. Proofs establish conformance to the written contract under Rattle's trusted base, not intent equivalence, unbounded Python integers, or stack/memory exhaustion.

## Files

- `pricing.py` — original Python functions:
  - `shipping_fee(weight_grams: int, express: bool) -> int` (`prove` candidate: `int` + `bool`, no loops, overflow-free)
  - `quote_summary(weight_grams: int, express: bool) -> str` (`replay` candidate: returns `string`)
- `workload.py` — functional test suite (`python3 workload.py`) and profiling workload (`python3 workload.py --bench`)
- `shipping_fee.rt` — reference handwritten Rattle port with `#[total]` and 5 `ensures` clauses
- `contracts.json` — matching manifest contract clauses for `rattle-anything.json`

## Exact Reproduction Commands

Run from `examples/pricing/` after installing `rattle-anything` (see [docs/INSTALL.md](../../docs/INSTALL.md)):

```sh
# 1. Check what this machine can do
rattle-anything doctor

# 2. Analyze the project (no code executed)
rattle-anything analyze .

# 3. Profile the real Python workload (measures original only; no speedup promised)
rattle-anything profile . -- python3 workload.py --bench

# 4. Generate a fresh unit scaffold and record generated inputs
rattle-anything new pricing.py --fn shipping_fee --prove
rattle-anything record rattle-anything/shipping_fee_rt

# 5. Capture real inputs from the test suite (re-asks original to keep recording deterministic)
rattle-anything capture rattle-anything/shipping_fee_rt -- python3 workload.py

# 6. Copy the handwritten Rattle port and set the manifest contracts
cp shipping_fee.rt rattle-anything/shipping_fee_rt/port/src/lib.rt
rattle-anything contract rattle-anything/shipping_fee_rt shipping_fee \
  --ensures "non_positive=weight_grams ≤ℤ pos 0 → result ≡ pos 0" \
  --ensures "std_light=pos 0 <ℤ weight_grams → weight_grams ≤ℤ pos 1000 → express ≡ false → result ≡ pos 500" \
  --ensures "std_heavy=pos 1000 <ℤ weight_grams → express ≡ false → result ≡ pos 1200" \
  --ensures "exp_light=pos 0 <ℤ weight_grams → weight_grams ≤ℤ pos 1000 → express ≡ true → result ≡ pos 1500" \
  --ensures "exp_heavy=pos 1000 <ℤ weight_grams → express ≡ true → result ≡ pos 2500"
rattle-anything refresh rattle-anything/shipping_fee_rt

# 7. Compile and replay (requires pinned Rattle)
rattle-anything compile rattle-anything/shipping_fee_rt
rattle-anything replay rattle-anything/shipping_fee_rt

# 8. Optional mutation check (see docs/MUTATION_ANALYSIS.md for equivalent mutants)
rattle-anything mutate rattle-anything/shipping_fee_rt

# 9. Verify contract proofs, run the native gate, and write a review report
rattle-anything verify rattle-anything/shipping_fee_rt
rattle-anything gate rattle-anything/shipping_fee_rt
rattle-anything report .
```

## Expected Outcomes

- `analyze`: `shipping_fee` classified as `prove`; `quote_summary` classified as `replay`.
- `profile`: ranks `shipping_fee` ahead of `quote_summary` (when run ≥ 300 ms and share ≥ 5%), warning that times measure the original only.
- `capture`: captures all 13 `shipping_fee` calls from `workload.py` (11 direct plus 2 via `quote_summary`), deduplicates, and asks the original again so `recorded-from.json` stays valid.
- `gate` (with pinned Rattle + native core): `status: PASSED`, `complete_verified: true`, proving `port/src/lib.rt` against all 5 clauses and refusing trivial bodies on the exact hashed executable.
- Without Rattle: steps 7–9 return `BLOCKED` (`toolchain_missing`) rather than faking a pass.

## Cleanup

```sh
rm -rf rattle-anything/
```
