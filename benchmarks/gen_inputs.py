#!/usr/bin/env python3
"""Deterministic shared input generator for benchmarks.

Generates CSV quoting input files of configurable sizes using a fixed seed so every
language reads the exact same byte-for-byte input.
"""

from __future__ import annotations

import pathlib
import random
import sys

SPECIAL = [",", '"', "\r", " "]
PLAIN = "abcdefghij0123456789"


def generate_csv_inputs(out_path: pathlib.Path, lines: int, seed: int = 1) -> None:
    rng = random.Random(seed)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with out_path.open("w", encoding="ascii", newline="\n") as fh:
        for _ in range(lines):
            size = rng.randint(1, 60)
            chars = [
                rng.choice(SPECIAL) if rng.random() < 0.08 else rng.choice(PLAIN)
                for _ in range(size)
            ]
            # Avoid literal '\n' inside a line so line-based reading matches across languages.
            fh.write("".join(chars) + "\n")


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(f"usage: {sys.argv[0]} OUT_DIR LINES")
    out_dir = pathlib.Path(sys.argv[1])
    lines = int(sys.argv[2])
    out_path = out_dir / f"csv_{lines}.txt"
    if not out_path.exists():
        generate_csv_inputs(out_path, lines, seed=1)
    print(out_path)


if __name__ == "__main__":
    main()
