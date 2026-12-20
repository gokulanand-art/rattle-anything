#!/bin/bash
# Asks the built core for the verdicts that the host relies on, as the host does.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
core=${1:-$here/../bazel-bin/cli/rattle_anything}

n=0
while IFS=$'\t' read -r kind need rc rb c b p same status complete; do
  [ "$kind" = gate ] || continue
  want="$status $([ "$complete" = 1 ] && echo complete || echo incomplete)"
  got=$("$core" gate-decide "$need" "$rc" "$rb" "$c" "$b" "$p" "$same")
  [ "$got" = "$want" ] || { echo "gate $need $rc $rb $c $b $p $same: $got, not $want" >&2; exit 1; }
  n=$((n + 1))
done < "$here/../decision-vectors.tsv"
[ "$n" = 432 ] || { echo "$n gate vectors, not 432" >&2; exit 1; }

for bad in "" "status" "gate-decide" "gate-decide 1 1 1 P P P" "gate-decide 1 1 1 P P X 1" \
  "gate-decide 1 1 1 P P P 2" "gate-decide 1 1 1 P P P 1 1"; do
  # shellcheck disable=SC2086
  if "$core" $bad > /dev/null; then echo "accepted: $bad" >&2; exit 1; fi
done
echo "native core: $n verdicts, and it refuses what it cannot read"
