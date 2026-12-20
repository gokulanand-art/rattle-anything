#!/usr/bin/env bash
# Connects real MCP clients to the server: the official Python SDK, which calls every tool; the MCP Inspector,
# which uses the official TypeScript SDK; and OpenCode where it is installed. OpenCode gets a home of its own in a
# temporary folder, no network, and a script in the place of a model, so it needs no account.
#
#   scripts/mcp-clients.sh [SERVER]        needs uv and npx; SERVER defaults to target/release/rattle-anything
#
# With RATTLE_ANYTHING_RATTLE_HOME and RATTLE_ANYTHING_CORE_BIN set, the proofs are real ones.
set -euo pipefail

cd "$(dirname "$0")/.."
server=$(realpath "${1:-target/release/rattle-anything}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The examples as they are now, committed or not, without what builds left in them.
git ls-files -z --cached --others --exclude-standard examples | tar --null -T - -c | tar -x -C "$work"
mkdir "$work/home"

real=()
if "$server" doctor > /dev/null 2>&1; then real=(real); fi
echo "$("$server" --version), sha256 $(sha256sum "$server" | cut -c1-12), Rattle: ${real[0]:-none}"

echo "== Python SDK"
uv run --quiet --no-project --with mcp==2.4.0 --with jsonschema \
  python scripts/mcp-client.py "$server" "$work/examples" "${real[@]}"

echo "== MCP Inspector 2.20.0 (TypeScript SDK)"
python3 scripts/mcp-inspector.py "$server" "$work/examples" "${real[@]}"

# OpenCode keeps a service on one fixed port. In a network of its own, this one meets no other.
if command -v opencode > /dev/null && unshare -rnpf --mount-proc true 2> /dev/null; then
  echo "== OpenCode $(opencode --version)"
  mkdir "$work/project"
  cat > "$work/project/opencode.json" <<JSON
{"model": "scripted/scripted",
 "provider": {"scripted": {"npm": "@ai-sdk/openai-compatible", "name": "Scripted",
   "options": {"baseURL": "http://127.0.0.1:18765/v1", "apiKey": "none"}, "models": {"scripted": {"name": "Scripted"}}}},
 "mcp": {"servers": {"rattle-anything": {"type": "local", "command": ["$server", "mcp", "--root", "$work/examples"]}}}}
JSON
  cat > "$work/code.js" <<JS
const rattle = tools["rattle-anything"], python = "$work/examples/python", answers = {};
const call = async (name, input) => {
  try { answers[name + JSON.stringify(input).slice(0, 12)] = await rattle[name](input) }
  catch (e) { answers[name + " refused"] = String(e && e.message || e) }
};
await call("toolchain_status", {});
await call("analyze_project", {path: python});
await call("generate_unit", {source: python + "/units.py", functions: ["middle"], name: "opencode_rt"});
await call("record_original", {unit: python + "/rattle-anything/opencode_rt", cases: 20});
await call("inspect_contracts", {unit: python + "/rattle-anything/clamp_rt"});
await call("replay_unit", {unit: python + "/rattle-anything/quote_csv_field_rt"});
await call("migration_status", {path: "/etc"});
return answers;
JS
  cat > "$work/opencode.sh" <<'SH'
ip link set lo up
python3 "$2/scripts/scripted-model.py" 18765 "$1/code.js" "$1/seen.json" &
cd "$1/project"
export HOME=$1/home XDG_CONFIG_HOME=$1/home/config XDG_DATA_HOME=$1/home/data XDG_STATE_HOME=$1/home/state XDG_CACHE_HOME=$1/home/cache
for _ in 1 2 3 4 5 6; do
  # The first list comes before the service has read the configuration.
  opencode mcp list < /dev/null 2>&1 | grep 'rattle-anything *connected' && break
  sleep 2
done
opencode run --standalone --auto --format json -m scripted/scripted "Use the tools" < /dev/null > "$1/run.json" 2>&1
SH
  opencode=$(command -v opencode)
  PATH=$(dirname "$opencode"):$PATH unshare -rnpf --mount-proc timeout 240 bash "$work/opencode.sh" "$work" "$PWD" || cat "$work/run.json"
  python3 - "$work/seen.json" "${real[@]}" <<'PY'
import json, sys
seen, real = json.load(open(sys.argv[1])), sys.argv[2:] == ["real"]
text = seen if isinstance(seen, str) else "".join(part.get("text", "") for part in seen)
native = "SUCCESS" if real else "BLOCKED"
answers = json.loads(text[text.index("{"): text.rindex("}") + 1])
for name, answer in answers.items():
    print(" ", name, "->", json.dumps(answer)[:110])
everything = json.dumps(answers)
for tool, status in (("toolchain_status", native), ("analyze_project", "SUCCESS"), ("generate_unit", "PARTIAL"),
                     ("record_original", "SUCCESS"), ("inspect_contracts", "SUCCESS"), ("replay_unit", native)):
    assert any(k.startswith(tool) and status in json.dumps(v) for k, v in answers.items()), (tool, status)
assert "outside_roots" in everything, "a path outside of --root was not refused"
PY
else
  echo "== OpenCode: not tried, since it or an unprivileged network namespace is missing"
fi
echo "PASS"
