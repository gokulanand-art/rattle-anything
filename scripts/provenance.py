#!/usr/bin/env python3
"""Writes docs/provenance.tsv, which says for every file where it comes from, or checks it.

  provenance.py --check                 every file has a row with the origin that ORIGIN gives it, and no row
                                        lacks its file
  provenance.py FORK                    write it again, counting lines against FORK

FORK is a clone of the fork that this project grew in. It isn't public; its part up to the commit UPSTREAM
is Rust Anything. `lines` counts the lines of at least 25 characters. `upstream` is how many of them stand
anywhere in Rust Anything, and `fork` how many stand only in what this project had added to the fork.
A new file needs a rule in ORIGIN.
"""

import fnmatch
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TABLE = ROOT / "docs/provenance.tsv"
UPSTREAM = "2cdee6d424a3ea3a0601bc24a46236bf4d9f3b14"

OWN, MADE, ADAPTED, COPIED, TERMS = "own", "generated", "adapted", "copied", "licence"
MIT, YAMAN = "MIT, Gokulanand", "MIT, Erkam Yaman and Gokulanand"
# The first rule that matches a path decides: pattern, class, origin, licence.
ORIGIN = [
    ("src/process.rs", ADAPTED, "Rust Anything, src/process.rs", YAMAN),
    ("src/original.rs", ADAPTED, "`Scratch`: Rust Anything, src/harness.rs; the rest is own", YAMAN),
    ("tests/common/mod.rs", ADAPTED, "Scratch: Rust Anything, tests/common/mod.rs; the rest is own", YAMAN),
    ("src/inputs.rs", OWN, "new; its generator is the SplitMix64 algorithm by Sebastiano Vigna", MIT),
    ("src/proof.rs", OWN, "moved from the fork's src/rattle_proof.rs", MIT),
    ("src/gate.rs", OWN, "parts moved from the fork's src/rattle.rs", MIT),
    ("src/toolchain.rs", OWN, "moved from the fork's src/rattle.rs", MIT),
    ("src/status.rs", OWN, "parts moved from the fork's src/rattle.rs", MIT),
    ("src/replay.rs", OWN, "parts moved from the fork's src/rattle_diff.rs; reads Rust Anything's `$num` notation", MIT),
    ("src/driver.rs", OWN, "parts moved from the fork's src/codegen_rattle.rs", MIT),
    ("src/mcp/*", OWN, "new, over the official Rust SDK; its tools were designed after observing Rust Anything's server", MIT),
    ("src/prompts.rs", OWN, "new; that a server offers prompts was seen in Rust Anything", MIT),
    ("src/resources.rs", OWN, "new; that a server offers resources was seen in Rust Anything", MIT),
    ("src/experiments.rs", OWN, "new; searching for differences, mutating and a self-test are ideas of Rust Anything's", MIT),
    ("src/mutants.rs", OWN, "new; mutating ports is an idea of Rust Anything's", MIT),
    ("src/inspect.rs", OWN, "new", MIT),
    ("src/*", OWN, "new", MIT),
    ("tests/mcp.rs", OWN, "new", MIT),
    ("tests/mcp_services.rs", OWN, "new", MIT),
    ("tests/mcp_workflow.rs", OWN, "new", MIT),
    ("tests/common/server.rs", OWN, "new", MIT),
    ("tests/*", OWN, "new, with cases from the fork's tests/rattle.rs", MIT),
    ("native/MODULE.bazel.lock", MADE, "by Bazel", MIT),
    ("native/core/src/vectors.rt", MADE, "by scripts/vectors.py", MIT),
    ("native/*", OWN, "moved from the fork's native/, then reduced", MIT),
    ("examples/escape-string-regexp/inputs.jsonl", OWN, "moved from the fork", MIT),
    ("examples/escape-string-regexp/license", TERMS, "escape-string-regexp 5.0.0", "MIT, Sindre Sorhus"),
    ("examples/escape-string-regexp/rattle-anything/escape_rt/src/port.rt", ADAPTED,
     "a port of index.js of escape-string-regexp 5.0.0", "MIT, Sindre Sorhus and Gokulanand"),
    ("examples/*/rattle-anything/*/port/src/lib.rt", OWN, "moved from the fork's demo/", MIT),
    ("examples/*/rattle-anything/*/src/port.rt", OWN, "moved from the fork's demo/", MIT),
    ("examples/*/rattle-anything/*/rattle-anything.json", OWN, "made by `new`; its contracts are written by hand", MIT),
    ("examples/*/rattle-anything/*/cases.jsonl", MADE, "by `record`", MIT),
    ("examples/*/rattle-anything/*", MADE, "by `new`, `record` and `refresh`", MIT),
    ("examples/escape-string-regexp/*", COPIED, "escape-string-regexp 5.0.0, unchanged", "MIT, Sindre Sorhus"),
    ("examples/pricing/*", OWN, "new", MIT),
    ("examples/*", OWN, "moved from the fork's demo/", MIT),
    ("licenses/rattle/*", TERMS, "Rattle and AnTT", "Apache-2.0, Anthropic"),
    ("licenses/rust-anything/*", TERMS, "Rust Anything", "MIT, Erkam Yaman"),
    ("licenses/crates/*", TERMS, "the oxc crates", "MIT, their authors"),
    ("LICENSE", TERMS, "this project, and Rust Anything", YAMAN),
    ("Cargo.lock", MADE, "by Cargo; it names the same public crates as other projects do", MIT),
    ("docs/provenance.tsv", MADE, "by scripts/provenance.py", MIT),
    ("reports/native-ci/*.json", MADE, "by scripts/native-ci.sh", MIT),
    ("reports/performance/results.jsonl", MADE, "by scripts/bench.sh", MIT),
    ("reports/RELEASE_HARDENING_PHASE1.md", OWN, "new; written with AI assistance", MIT),
    ("benchmarks/results/raw/*.jsonl", MADE, "by benchmarks/harness.py; local paths taken out by benchmarks/sanitize.py", MIT),
    ("benchmarks/results/*", MADE, "by benchmarks/analyze.py, from results/raw", MIT),
    ("benchmarks/src/*/csv_quote*", OWN, "new; the algorithm is quote_csv_field of examples/python/units.py", MIT),
    ("benchmarks/*", OWN, "new", MIT),
    ("scripts/native-ci*", OWN, "moved from the fork's scripts/, then adapted", MIT),
    ("scripts/third-party-licenses.py", OWN, "moved from the fork's scripts/", MIT),
    ("docs/assets/logo.png", OWN, "a picture by Gokulanand, cropped", MIT),
    ("docs/assets/rattle-*.svg", MADE, "by scripts/logo.py; the symbol and the letters are drawn there", MIT),
    ("docs/assets/*.svg", MADE, "by scripts/readme-assets.py", MIT),
    ("scripts/*", OWN, "new", MIT),
    ("*", OWN, "new", MIT),
]


def git(*args, at=ROOT):
    run = subprocess.run(["git", "-C", at, *args], capture_output=True, check=True)
    return run.stdout.decode("utf-8", "replace")


def lines(text):
    text = re.sub("rust-anything|rattle-anything|Rust Anything", "X", text)
    return [re.sub(r"\s+", " ", line.strip()) for line in text.splitlines()]


def all_lines(fork, commit):
    names = git("ls-tree", "-r", "--name-only", commit, at=fork).splitlines()
    found = set()
    for name in names:
        blob = subprocess.run(["git", "-C", fork, "show", f"{commit}:{name}"], capture_output=True).stdout
        if b"\0" not in blob[:8000]:
            found.update(lines(blob.decode("utf-8", "replace")))
    return found


def origin(name):
    return next(rule[1:] for rule in ORIGIN if fnmatch.fnmatch(name, rule[0]))


def main():
    names = git("ls-files", "--cached", "--others", "--exclude-standard").splitlines()
    names = sorted({*names, "docs/provenance.tsv"})
    if sys.argv[1:] == ["--check"]:
        rows = [row.split("\t") for row in TABLE.read_text().splitlines()[1:]]
        listed = [row[0] for row in rows]
        if listed != names:
            sys.exit(f"docs/provenance.tsv is stale: {sorted(set(listed) ^ set(names))}")
        other = [row[0] for row in rows if tuple(row[1:4]) != origin(row[0])]
        if other:
            sys.exit(f"docs/provenance.tsv and ORIGIN tell different origins: {other}")
        print(f"docs/provenance.tsv: {len(rows)} files, each with its origin")
        return
    fork = sys.argv[1]
    upstream = all_lines(fork, UPSTREAM)
    ours = all_lines(fork, "HEAD") - upstream
    rows = ["file\tclass\torigin\tlicence\tlines\tupstream\tfork"]
    for name in names:
        kind, source, terms = origin(name)
        if name == "docs/provenance.tsv" or name.endswith(".png"):
            counts = ["-"] * 3
        else:
            long = [line for line in lines((ROOT / name).read_text()) if len(line) >= 25]
            counts = [len(long), sum(x in upstream for x in long), sum(x in ours for x in long)]
        rows.append("\t".join(map(str, [name, kind, source, terms, *counts])))
    TABLE.write_text("\n".join(rows) + "\n")


main()
