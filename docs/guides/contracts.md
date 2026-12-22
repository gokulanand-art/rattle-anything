# Writing a contract

A contract is a list of named `ensures` clauses for one function, in `rattle-anything.json`. Each clause is an
AnTT proposition over the parameters and `result`. `set_contract` writes it. The port needs `ensures` clauses of
its own that imply it, because a caller sees only a callee's contract.

This one has been proved, for `clamp(n, low, high)` in `examples/python`:

```
ensures inverted { high <ℤ low → result ≡ n }
ensures below { low ≤ℤ high → n <ℤ low → result ≡ low }
ensures above { low ≤ℤ high → high <ℤ n → result ≡ high }
ensures inside { low ≤ℤ n → n ≤ℤ high → result ≡ n }
```

- `≤ℤ` and `<ℤ` compare integers, `≡` is equality, and `A → B` reads "if A then B". `P → Q → R` needs both.
- Write integer constants at `ℤ` with `pos N` (for example, `pos 0`, `pos 1000`), not bare numerals.
- Cover every case of the original, with one clause for each. Say what the result **is**, not only its range.
- A clause has to mention `result`, stand on one line, and hold no brace, comment or `?`.
- Trivial bodies (a constant, or an argument handed back) are tried under each contract. If one meets it, the
  contract says too little, and the proof is refused.
- The port's integers have 64 bits. Every function is `#[total]`, so an overflow, a bad index, a panic or an
  endless loop is a proof goal too. Python's integers have no bound.

Derive the contract from the original and from what people expect of it, never from the port. Nothing here can
tell whether a contract describes the original: the recorded cases test that, and a person has to read it.

Functions over integers and booleans without a loop are the kind that has been proved so far. Others can be
compared with the original, and a proof about them may need lemmas in `port/proofs`.
