#!/bin/bash
# Everything that needs the real Rattle: the native core with its tests, the examples, and units that are
# broken on purpose and have to be refused.
#
#   RATTLE_ANYTHING_RATTLE_HOME=/path/to/rattle scripts/native-ci.sh
#
# It starts from an empty proof cache, so nothing that an earlier run left vouches for this one. What it
# saw goes to target/native-ci/results.json, without a path of this machine.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# shellcheck source=../native/rattle-toolchain.env
source "$repo/native/rattle-toolchain.env"
rattle_home=$(cd "${RATTLE_ANYTHING_RATTLE_HOME:-$repo/../rattle}" && pwd)
checkout=$rattle_home/rattle
export RATTLE_ANYTHING_RATTLE_HOME=$rattle_home
export PATH="$HOME/.local/bin:$PATH"

fail() {
  echo "native-ci: $*" >&2
  exit 1
}

[ "$(git -C "$rattle_home" rev-parse HEAD)" = "$RATTLE_REVISION" ] ||
  fail "the Rattle checkout is not at $RATTLE_REVISION"
[ -z "$(git -C "$rattle_home" status --porcelain)" ] || fail "the Rattle checkout was modified"
echo "$RATTLE_COMPILER_SHA256  $checkout/build/rattle" | sha256sum -c -
cmp "$repo/licenses/rattle/LICENSE" "$rattle_home/LICENSE"
cmp "$repo/licenses/rattle/NOTICE" "$rattle_home/NOTICE"
cmp "$repo/licenses/rattle/NOTICE-rattle" "$rattle_home/rattle/NOTICE"
cmp "$repo/licenses/rattle/NOTICE-antt.md" "$rattle_home/antt/NOTICE.md"

results=$repo/target/native-ci
rm -rf "$results"
mkdir -p "$results"
cache=$(mktemp -d "$repo/target/native-ci-cache.XXXX")
export RATTLE_ANYTHING_BAZEL_CACHE=$cache
scratch=$(mktemp -d)
cleanup() {
  (cd "$scratch/python/rattle-anything/clamp_rt" 2> /dev/null && bazel clean --expunge > /dev/null 2>&1)
  chmod -R u+w "$cache"
  rm -rf "$scratch" "$cache"
}
trap cleanup EXIT
collect() { python3 "$repo/scripts/native-ci-results.py" "$@"; }

echo "== the native core"
python3 "$repo/scripts/vectors.py" --check
(cd "$checkout" && bazel build --output_groups=code \
  //library/core //library/os //library/access //library/heap //library/global //library/alloc //library/std)
cd "$repo/native"
bazel clean
over=--override_module=rattle=$checkout
bazel build "$over" "--disk_cache=$cache" //cli:rattle_anything
bazel test "$over" "--disk_cache=$cache" --nocache_test_results //core:rattle_anything_core_test
./cli/check-output.sh
export RATTLE_ANYTHING_CORE_BIN=$repo/native/bazel-bin/cli/rattle_anything
cd "$repo"

cargo build --locked
host=$repo/target/debug/rattle-anything

for unit in \
  examples/python/rattle-anything/quote_csv_field_rt \
  examples/typescript/rattle-anything/text_rt \
  examples/escape-string-regexp/rattle-anything/escape_rt
do
  echo "== $unit: replayed"
  rm -rf "$unit/build"
  "$host" gate "$unit" --no-proof
  collect replayed "$repo/$unit" "$results"
  if "$host" gate "$unit" --held-out-cases 0 > /dev/null; then
    fail "$unit has no proof, and passed a gate that requires one"
  fi
  rm -f "$unit/rattle-state.json"
done

for unit in examples/python/rattle-anything/clamp_rt examples/python/rattle-anything/middle_rt; do
  echo "== $unit: proved"
  (cd "$unit" && bazel clean "$over")
  "$host" gate "$unit"
  collect proved "$repo/$unit" "$results"
done

# Break a copy of the real unit, and check that the real compiler refuses it.
clamp=$repo/examples/python/rattle-anything/clamp_rt
(cd "$repo/examples" && tar --exclude='bazel-*' -cf - python) | tar -xf - -C "$scratch"
unit=$scratch/python/rattle-anything/clamp_rt

# refuse NAME GOAL: it must fail, and say GOAL. A refusal for another reason says nothing.
refuse() {
  echo "== clamp with $1: must fail"
  if "$host" verify "$unit" --json > "$scratch/$1.json"; then
    cat "$scratch/$1.json"
    fail "a unit with $1 was proved"
  fi
  collect refused "$scratch/$1.json" "$results" "$1" "$2"
}
# body NAME GOAL BODY: the port with another body.
body() {
  python3 - "$clamp/port/src/lib.rt" "$unit/port/src/lib.rt" "$3" << 'PY'
import pathlib, sys
text = pathlib.Path(sys.argv[1]).read_text()
pathlib.Path(sys.argv[2]).write_text(text[: text.index("\n{\n") + 1] + "{\n    " + sys.argv[3] + "\n}\n")
PY
  refuse "$1" "$2"
}

mkdir -p "$unit/bazel-bin/driver"
printf '#!/bin/sh\necho 42\n' > "$unit/bazel-bin/driver/clamp_rt_driver"
chmod +x "$unit/bazel-bin/driver/clamp_rt_driver"
refuse a-planted-program "is not Bazel's link"
rm -r "$unit/bazel-bin"

echo "== the unedited copy: must pass, or the refusals below mean nothing"
"$host" verify "$unit"
cmp "$clamp/bazel-bin/driver/clamp_rt_driver" "$unit/bazel-bin/driver/clamp_rt_driver" ||
  fail "two builds of one unit in two folders gave two programs"

body an-endless-loop clamp-loop-init-goal 'loop {}'
body a-panic allowed-goal 'panic!("not ported")'
body a-constant clamp-returns-clause-inverted-goal '0'
body a-missing-case clamp-returns-clause- 'if n < low { low } else { n }'
body swapped-bounds clamp-returns-clause- 'if n < low { high } else if n > high { low } else { n }'

# The right body, with a contract of its own that says less than the manifest's.
sed '/ensures above/d' "$clamp/port/src/lib.rt" > "$unit/port/src/lib.rt"
refuse a-weaker-contract clamp-returns-clause-above-goal

collect finish "$repo" "$results"
echo "native-ci: PASS"
