# Complete Python Migration Tutorial (`shipping_fee`)

This tutorial walks an independent developer through every stage of migrating `shipping_fee(weight_grams: int, express: bool) -> int` from [examples/pricing/pricing.py](../examples/pricing/pricing.py) into Rattle.

> **Verification note:** Verified end-to-end (steps 1–5 including `compile`, `replay`, `mutate` 9/9 noticed, `verify`, `gate` `complete verified: true`, `report`, and `go` for `shipping_fee`) on a native Linux host at `efbeb79` with Python `3.14.9`, Bazel `9.3.1`, and pinned Rattle (`3237c149`). `quote_summary` remains replay-only (returns `str`), and no generated `rattle-anything/` unit is committed inside `examples/pricing/`. Proofs establish conformance to the written contract under Rattle's trusted base, not intent equivalence, unbounded Python integers, or stack/memory exhaustion.

## Step 1 — Check Your Environment

```sh
cd examples/pricing
rattle-anything doctor
```

Without Rattle, CLI `doctor` exits `1`, lists what is `missing:`, and prints `capabilities` indicating that `analyze_and_plan`, `record_python`, `profile_python`, and `capture_python` are ready while `compile_unproved` and `prove_and_gate` need Rattle (over MCP, `toolchain_status` returns `status: BLOCKED`).

## Step 2 — Analyze & Profile Before Migrating

```sh
rattle-anything analyze .
rattle-anything profile . -- python3 workload.py --bench
```

- `analyze` reads Python's AST without running project code:
  - `shipping_fee` → `prove` (pure `int` + `bool`, no loops, overflow-free)
  - `quote_summary` → `replay` (returns `str`)
- `profile` runs `workload.py --bench` under `sys.setprofile`, ranks `shipping_fee` as `migrate-first` (when run ≥ 300 ms and share ≥ 5%), and warns that timings measure the **original Python only**.

## Step 3 — Generate a Unit & Capture Real Inputs

```sh
rattle-anything new pricing.py --fn shipping_fee --prove
rattle-anything record rattle-anything/shipping_fee_rt
rattle-anything capture rattle-anything/shipping_fee_rt -- python3 workload.py
rattle-anything cases rattle-anything/shipping_fee_rt
```

`capture` extracts real `(weight_grams, express)` arguments from `workload.py`, deduplicates them, and **re-asks the original** through `recording::add` so source fingerprints and SHA-256 checksums stay intact.

## Step 4 — Write the Port and Contracts (Human or Agent)

Rattle Anything translates no code automatically. Copy the reference port [shipping_fee.rt](../examples/pricing/shipping_fee.rt) and set the 5 `ensures` clauses from [contracts.json](../examples/pricing/contracts.json):

```sh
cp shipping_fee.rt rattle-anything/shipping_fee_rt/port/src/lib.rt
rattle-anything contract rattle-anything/shipping_fee_rt shipping_fee \
  --ensures "non_positive=weight_grams ≤ℤ pos 0 → result ≡ pos 0" \
  --ensures "std_light=pos 0 <ℤ weight_grams → weight_grams ≤ℤ pos 1000 → express ≡ false → result ≡ pos 500" \
  --ensures "std_heavy=pos 1000 <ℤ weight_grams → express ≡ false → result ≡ pos 1200" \
  --ensures "exp_light=pos 0 <ℤ weight_grams → weight_grams ≤ℤ pos 1000 → express ≡ true → result ≡ pos 1500" \
  --ensures "exp_heavy=pos 1000 <ℤ weight_grams → express ≡ true → result ≡ pos 2500"
rattle-anything refresh rattle-anything/shipping_fee_rt
```

Always read the contract clauses yourself: a formal proof guarantees the port satisfies the **written contract**, never that the written contract captured your intent.

## Step 5 — Compile, Replay, Mutate, Prove, and Gate

Requires `RATTLE_ANYTHING_RATTLE_HOME` and `RATTLE_ANYTHING_CORE_BIN` (see [INSTALL.md](INSTALL.md)):

```sh
rattle-anything compile rattle-anything/shipping_fee_rt
rattle-anything replay rattle-anything/shipping_fee_rt
rattle-anything mutate rattle-anything/shipping_fee_rt
rattle-anything verify rattle-anything/shipping_fee_rt
rattle-anything gate rattle-anything/shipping_fee_rt
rattle-anything report .
```

Or run the orchestrated workflow in one command:

```sh
rattle-anything go . --mutate
```

`go` keeps `generated`, `recorded`, `compiled`, `tested`, `mutated`, `proved`, and `complete_verified` strictly apart, warns loudly if any mutation survives (`mutation_summary`), and trusts only the native proved core inside `gate` for `complete_verified`.
