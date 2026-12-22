# Mutation Analysis — Why 2 of 3 `clamp_rt` Faults Survived

## Finding

During Phase 1 release hardening, running `rattle-anything mutate clamp_rt --prove` with real Rattle produced:
- **3 total faults generated** by `src/mutants.rs`
- **1 fault refused** by the contract
- **2 faults allowed** by the contract (and not noticed by replay)

This document explains **why**, without hiding surviving mutations.

## Exact Analysis of `examples/python/rattle-anything/clamp_rt/port/src/lib.rt`

```rust
    if low > high {     // line 14
        return n;
    }
    if n < low {        // line 17
        return low;
    }
    if n > high {       // line 20
        return high;
    }
    n                   // line 23
```

Because `src/mutants.rs` mutates space-delimited binary operators (`>`, `<`, `<=`, `>=`, `==`, `!=`, `&&`, `||`, `+`, `-`, `*`), `true`/`false`, and integer literal `+1`, it generates exactly **3 mutants** for `clamp_rt`:

| # | Line | Original | Mutated | Equivalent Mutant? | Outcome |
| ---: | ---: | --- | --- | --- | --- |
| 1 | 14 | `low > high` | `low >= high` | **No** (differs when `low == high` and `n != low`: returns `n` instead of `low`) | **Refused** by contract (`below`/`above`) |
| 2 | 17 | `n < low` | `n <= low` | **Yes** (when `n == low`, returning `low` produces the exact same value as falling through to `n`) | **Allowed** (mathematically indistinguishable) |
| 3 | 20 | `n > high` | `n >= high` | **Yes** (when `n == high`, returning `high` produces the exact same value as falling through to `n`) | **Allowed** (mathematically indistinguishable) |

So the 2 surviving faults on `clamp_rt` are **equivalent mutants**, not missing test cases and not a weak contract.

## Engine Gaps Identified

While the `clamp_rt` survivors are equivalent, `src/mutants.rs` has real coverage limitations:
1. It only mutates space-delimited binary operators, `true`/`false`, and integer literal `+1`.
2. It does **not** yet generate:
   - return-expression swaps (`return low;` ↔ `return high;` ↔ `return n;`)
   - relational flips (`<` ↔ `>`, `<=` ↔ `>=`)
   - branch condition negation (`if c` → `if !c`)
   - non-whitespace-delimited operators (`a<b`, `a+1`)
   - arithmetic ops `/`, `%`, bitwise ops
3. `go --mutate` previously collapsed `PARTIAL` (survivors present) and `SUCCESS` (all caught) into `evidence.mutated = 1` without surfacing survivor counts or details.

## Improvements Implemented in v0.2

- **`src/commands.rs::go`:**
  - Now records structured `unit_evidence["mutation"]` containing `status`, `noticed`, `not_noticed`, `not_compiled`, `known_faults`, `tried`, and the first 5 `survivors`.
  - Records top-level `mutation_summary` (`units_mutated`, `units_with_survivors`, `surviving_faults`) while keeping `evidence` keys backward-compatible.
  - Emits an explicit warning whenever `not_noticed > 0`, clearly noting that survivors indicate missing cases/weak contracts **or** equivalent mutants.
- **No false claims:** `src/mutants.rs` keeps its exact tested operator table in v0.2; expanding operators requires host `cargo test` updates to `src/mutants.rs`'s exact-count unit tests (`middle_rt` = 3, `only_code_in_bodies_is_changed` = 9) and real Rattle validation.

## Recommended Future Mutation Work

1. Add opt-in extended mutation operators (return swaps, `< ↔ >`, branch negation) behind a dedicated operator flag or v0.3 schema once host tests can run.
2. Add an explicit `"equivalent_mutant_note"` heuristic only when a formal proof confirms equivalence — never auto-hide survivors.
