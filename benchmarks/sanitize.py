#!/usr/bin/env python3
"""Takes the local paths out of a raw benchmark log, before it is published.

  python3 benchmarks/sanitize.py LOG COPY

A home folder becomes `<home>` and a Snap's folder `<snap>`. It stops, and writes nothing, if that would change
anything but text with such a path in it.
"""

import json
import re
import sys
from pathlib import Path

PATHS = [(re.compile(r"/(?:home|Users)/[^/\"\s]+"), "<home>"), (re.compile(r"/snap/[^/\"\s]+/[^/\"\s]+"), "<snap>")]


def clean(text):
    for path, name in PATHS:
        text = path.sub(name, text)
    return text


def check(before, after, where):
    """Both have the same form and the same values, except for strings with a path."""
    if type(before) is not type(after):
        raise SystemExit(f"{where}: changed its type")
    if isinstance(before, dict):
        if list(before) != list(after):
            raise SystemExit(f"{where}: changed its keys")
        for key in before:
            check(before[key], after[key], f"{where}.{key}")
    elif isinstance(before, list):
        if len(before) != len(after):
            raise SystemExit(f"{where}: changed its length")
        for i, (b, a) in enumerate(zip(before, after)):
            check(b, a, f"{where}[{i}]")
    elif isinstance(before, str):
        if after != clean(before):
            raise SystemExit(f"{where}: changed more than a path")
        if after != before:
            print(f"  {where}")
    elif before != after:
        raise SystemExit(f"{where}: changed a value")


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    log, copy = map(Path, sys.argv[1:])
    if copy.exists():
        raise SystemExit(f"{copy} is there already")
    before = log.read_bytes().decode().split("\n")
    after = [clean(line) for line in before]
    print(f"{log.name}: text with a path taken out")
    for i, (b, a) in enumerate(zip(before, after), 1):
        if b:
            check(json.loads(b), json.loads(a), f"line {i}")
    copy.write_bytes("\n".join(after).encode())


main()
