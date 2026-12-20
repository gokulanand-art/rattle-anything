#!/usr/bin/env bash
# Connects real MCP clients to the server: the official Python SDK, which calls every tool, the MCP
# Inspector, which uses the official TypeScript SDK, and OpenCode where it is installed. OpenCode gets a
# configuration of its own in a temporary folder, and no model is asked anything.
#
#   scripts/mcp-clients.sh [SERVER]        needs uv and npx; SERVER defaults to target/debug/rattle-anything
#
# With RATTLE_ANYTHING_RATTLE_HOME and RATTLE_ANYTHING_CORE_BIN set, the proofs are real ones.
set -euo pipefail

cd "$(dirname "$0")/.."
server=$(realpath "${1:-target/debug/rattle-anything}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git archive HEAD examples | tar -x -C "$work"
mkdir "$work/home"

real=()
if "$server" doctor > /dev/null 2>&1; then real=(real); fi

echo "== Python SDK"
uv run --quiet --no-project --with mcp==2.4.0 --with jsonschema \
  python scripts/mcp-client.py "$server" "$work/examples" "${real[@]}"

echo "== MCP Inspector (TypeScript SDK)"
inspect() { npx -y @modelcontextprotocol/inspector@2.20.0 --cli "$server" mcp "$@" 2> "$work/inspector.txt"; }
inspect --method tools/list > "$work/tools.json"
python3 - "$work/tools.json" <<'PY'
import json, sys
print(" ", len(json.load(open(sys.argv[1]))["tools"]), "tools")
PY
inspect --method tools/call --tool-name analyze_project --tool-arg "path=$work/examples/python" > "$work/call.json"
python3 - "$work/call.json" <<'PY'
import json, sys
result = json.load(open(sys.argv[1]))["structuredContent"]
print(" ", result["status"], result["summary"])
assert result["status"] == "SUCCESS"
PY

# OpenCode keeps a service on one fixed port. In a network of its own, this one meets no other.
if command -v opencode > /dev/null && unshare -rnpf --mount-proc true 2> /dev/null; then
  echo "== OpenCode $(opencode --version)"
  mkdir "$work/project"
  cat > "$work/project/opencode.json" <<JSON
{"mcp": {"servers": {"rattle-anything": {"type": "local", "command": ["$server", "mcp"]}}}}
JSON
  cat > "$work/opencode.sh" <<'SH'
ip link set lo up
cd "$1/project"
export XDG_CONFIG_HOME=$1/home/config XDG_DATA_HOME=$1/home/data XDG_STATE_HOME=$1/home/state XDG_CACHE_HOME=$1/home/cache
for _ in 1 2 3 4 5 6; do
  # The first list comes before the service has read the configuration.
  opencode mcp list < /dev/null 2>&1 | grep 'rattle-anything *connected' && exit 0
  sleep 2
done
exit 1
SH
  unshare -rnpf --mount-proc timeout 120 bash "$work/opencode.sh" "$work"
fi
echo "PASS"
