#!/usr/bin/env python3
import sys

FNV_OFFSET = 14695981039346656037
FNV_PRIME = 1099511628211
MASK64 = (1 << 64) - 1


def quote_csv_field(text: str) -> tuple[str, bool]:
    needs_quotes = ("," in text) or ('"' in text) or ("\n" in text) or ("\r" in text)
    if not needs_quotes:
        return text, False
    out = ['"']
    for ch in text:
        if ch == '"':
            out.append('"')
        out.append(ch)
    out.append('"')
    return "".join(out), True


def fnv1a_update(h: int, data: bytes) -> int:
    for b in data:
        h ^= b
        h = (h * FNV_PRIME) & MASK64
    return h


def main() -> None:
    path = sys.argv[1]
    h = FNV_OFFSET
    total_bytes = 0
    quoted_count = 0
    with open(path, "r", encoding="utf-8", newline="\n") as fh:
        for line in fh:
            if line.endswith("\n"):
                line = line[:-1]
            res, was_quoted = quote_csv_field(line)
            if was_quoted:
                quoted_count += 1
            raw = res.encode("utf-8")
            total_bytes += len(raw)
            h = fnv1a_update(h, raw)
            h ^= 10
            h = (h * FNV_PRIME) & MASK64
    print(f"{quoted_count} {total_bytes} {h}")


if __name__ == "__main__":
    main()
