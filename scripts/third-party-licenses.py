#!/usr/bin/env python3
"""Prints the licence and notice files of every crate that is linked into rattle-anything.

A released binary has to carry them. Where a crate ships no licence
file, the one of its repository is in licenses/crates. Fails when there is none there either.

    python3 scripts/third-party-licenses.py [--target TRIPLE] > THIRD-PARTY-LICENSES.txt
"""

import json
import pathlib
import subprocess
import sys

args = ["cargo", "metadata", "--locked", "--format-version", "1"]
if "--target" in sys.argv:
    args += ["--filter-platform", sys.argv[sys.argv.index("--target") + 1]]
meta = json.loads(subprocess.run(args, check=True, capture_output=True, text=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# What the program links: normal dependencies, from the root. Build scripts and tests aren't in it.
seen, todo = set(), [meta["resolve"]["root"]]
while todo:
    current = todo.pop()
    if current in seen:
        continue
    seen.add(current)
    todo += [
        d["pkg"]
        for d in nodes[current]["deps"]
        if any(kind["kind"] is None for kind in d["dep_kinds"])
    ]

# Crates packed without their repository's licence file.
own = pathlib.Path(__file__).parent.parent / "licenses/crates"
fallback = {
    "https://github.com/oxc-project/oxc": own / "oxc",
    "https://github.com/oxc-project/oxc-index-vec": own / "oxc-index-vec",
}

texts, missing = {}, []
for package in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    if package["source"] is None:
        continue
    name = f"{package['name']} {package['version']}"
    folder = pathlib.Path(package["manifest_path"]).parent
    files = sorted(
        f
        for f in folder.iterdir()
        if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE"))
    )
    known = fallback.get(package["repository"])
    if not files and known and known.is_file():
        files = [known]
    authors = folder / "AUTHORS"
    if not files and authors.is_file() and "Permission is hereby granted" in authors.read_text(encoding="utf-8"):
        # r-efi keeps its licence there.
        files = [authors]
    if not files:
        missing.append(f"{name} ({package['license']}, {package['repository']})")
    for file in files:
        text = file.read_text(encoding="utf-8", errors="replace").strip()
        texts.setdefault(text, []).append(f"{name} ({package['license']}): {file.name}")

print("rattle-anything links these crates. Their licences follow.\n")
for text, users in sorted(texts.items(), key=lambda item: item[1]):
    print("=" * 78, *users, "-" * 78, text, "", sep="\n")
print(f"{len(seen) - 1} crates, {len(missing)} without a licence text", file=sys.stderr)
if missing:
    sys.exit("add their licence to licenses/crates:\n" + "\n".join(missing))
