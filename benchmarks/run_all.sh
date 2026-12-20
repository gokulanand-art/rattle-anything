#!/usr/bin/env bash
# Runs the benchmark suite in six languages, as far as their compilers are on PATH. Run it from an ordinary
# shell: inside a sandbox such as Snap's, most compilers and GNU time are out of reach.
#
# Usage:
#   benchmarks/run_all.sh
#   ROUNDS=7 THREADS=1,2,4,8,16 benchmarks/run_all.sh
set -euo pipefail

cd "$(dirname "$0")/.."
ROUNDS=${ROUNDS:-5}
THREADS=${THREADS:-1,2,4,8}
export RATTLE_ANYTHING_RATTLE_HOME=${RATTLE_ANYTHING_RATTLE_HOME:-$PWD/../rattle}

echo "=== Toolchain check ==="
for c in rustc gcc g++ go python3 strip; do
  if command -v "$c" >/dev/null 2>&1; then
    echo "  $c: $($c --version 2>&1 | head -n1 || $c version 2>&1 | head -n1)"
  else
    echo "  $c: MISSING"
  fi
done
if [ -x "$RATTLE_ANYTHING_RATTLE_HOME/rattle/build/rattle" ]; then
  echo "  rattle: $RATTLE_ANYTHING_RATTLE_HOME/rattle/build/rattle (rev $(git -C "$RATTLE_ANYTHING_RATTLE_HOME" rev-parse --short HEAD 2>/dev/null || echo unknown))"
else
  echo "  rattle: MISSING"
fi

echo "=== Running 6-language benchmark harness ==="
python3 benchmarks/harness.py \
  --langs rattle,rust,c,cpp,go,python \
  --include-rattle-dev \
  --rounds "$ROUNDS" \
  --threads "$THREADS"

echo "=== Generating CSV tables, SVG charts, and REPORT.md ==="
python3 benchmarks/analyze.py --latest
echo "Done. Review benchmarks/results/REPORT.md"
