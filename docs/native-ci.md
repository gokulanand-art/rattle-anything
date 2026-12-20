# Running the native checks

The proofs need Rattle's compiler, which GitHub's runners cannot build: it takes hours and about 32 GiB of
memory. They run on a machine that has it:

```sh
export RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle
scripts/native-ci.sh
```

The script starts from an empty proof cache. It

1. checks the Rattle revision, the compiler's digest, and that the checkout is unmodified;
2. builds the native core with its proofs, runs its tests, and asks the built program for all 432 verdicts;
3. gates the three replayed examples, and checks that each is refused when a proof is asked for;
4. gates `clamp` and `middle` with proofs, and checks that the proved executable is the one that ran;
5. breaks `clamp` in seven ways and checks that each is refused, for the reason that was planted.

It writes `target/native-ci/results.json`. `reports/native-ci/` holds a copy with the commit that it
belongs to.

**Never register a machine of your own as a runner of a public repository.** Anyone can open a pull request
that brings its own workflow file, and it would run there. Run the script by hand, and commit its result.
