#!/bin/bash
# Times the tool's steps, and the ported programs against the originals. Needs the Rattle toolchain.
#
#   scripts/bench.sh [rounds] > results.jsonl
#
# It works on a copy of the committed examples. Each line has a step, its seconds, the CPU seconds, the
# largest process in KiB and the exit status.
set -euo pipefail
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
rounds=${1:-5}
export RATTLE_ANYTHING_RATTLE_HOME=${RATTLE_ANYTHING_RATTLE_HOME:-$repo/../rattle}
export RATTLE_ANYTHING_CORE_BIN=${RATTLE_ANYTHING_CORE_BIN:-$repo/native/bazel-bin/cli/rattle_anything}
work=$(mktemp -d)
cleanup() {
  (cd "$work/examples/python/rattle-anything/middle_rt" 2> /dev/null && bazel clean --expunge > /dev/null 2>&1)
  rm -rf "$work"
}
trap cleanup EXIT
(cd "$repo" && cargo build --release --locked --quiet)
tool=$repo/target/release/rattle-anything
git -C "$repo" archive HEAD examples | tar -x -C "$work"
cd "$work/examples"

step() {
  local name=$1 status=0
  shift
  /usr/bin/time -o "$work/time" -f '%e %U %S %M' "$@" > "$work/out" 2>&1 || status=$?
  tail -1 "$work/time" | awk -v n="$name" -v s="$status" \
    '{printf "{\"step\":\"%s\",\"seconds\":%s,\"cpu\":%.2f,\"peak_kib\":%s,\"exit\":%s}\n",n,$1,$2+$3,$4,s}'
  [ "$status" = 0 ] || { tail -20 "$work/out" >&2; exit 1; }
}

quote=python/rattle-anything/quote_csv_field_rt
escape="escape-string-regexp/rattle-anything/escape_rt"
middle=python/rattle-anything/middle_rt
step compile-first "$tool" compile $quote
"$tool" compile $escape > "$work/out"
step proved-gate-first "$tool" gate $middle
for _ in $(seq "$rounds"); do
  step analyze "$tool" analyze .
  step record-200 "$tool" record $quote
  step compile "$tool" compile $quote
  step diff-200 "$tool" diff $quote
  step gate-without-proof "$tool" gate $quote --no-proof
  step proved-gate "$tool" gate $middle
done

# One process, many calls: each program reads the same lines and writes the same answers.
python3 - "$work" << 'PY'
import random, sys
draw = random.Random(1)
for name, special in (("quote_csv_field", ["\\c", '"', "\\n", " "]), ("default", list("|{}()[]^$+*?.-"))):
    with open(f"{sys.argv[1]}/{name}", "w") as out:
        for _ in range(200_000):
            size = draw.randint(1, 60)
            text = "".join(draw.choice(special) if draw.random() < 0.1 else draw.choice("abcdefgh") for _ in range(size))
            out.write(f"{name}\t{text}\n")
PY
cat > "$work/original.py" << 'PY'
import sys
sys.path.insert(0, "python")
from units import quote_csv_field
escapes = str.maketrans({"\\": "\\\\", "\t": "\\t", "\n": "\\n", "\r": "\\r", ",": "\\c"})
out = []
for line in sys.stdin:
    text = line.rstrip("\n").split("\t")[1].replace("\\c", ",").replace("\\n", "\n")
    out.append(quote_csv_field(text).translate(escapes))
sys.stdout.write("\n".join(out) + "\n")
PY
cat > "$work/original.mjs" << 'JS'
import { readFileSync, writeFileSync } from 'node:fs'
const { default: escape } = await import(`file://${process.cwd()}/escape-string-regexp/index.js`)
const out = []
for (const line of readFileSync(0, 'utf8').trimEnd().split('\n')) {
  out.push(escape(line.split('\t')[1]).replaceAll('\\', '\\\\'))
}
writeFileSync(1, out.join('\n') + '\n')
JS
for _ in $(seq "$rounds"); do
  step calls-quote-python sh -c "python3 '$work/original.py' < '$work/quote_csv_field' > '$work/a'"
  step calls-quote-rattle sh -c "$quote/build/quote_csv_field_rt < '$work/quote_csv_field' > '$work/b'"
  cmp "$work/a" "$work/b" >&2
  step calls-escape-node sh -c "node '$work/original.mjs' < '$work/default' > '$work/a'"
  step calls-escape-rattle sh -c "$escape/build/escape_rt < '$work/default' > '$work/b'"
  cmp "$work/a" "$work/b" >&2
done
