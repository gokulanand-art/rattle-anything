#!/usr/bin/env python3
"""Drives the MCP Inspector's command line, which uses the official TypeScript SDK, through every kind of request
that the server answers. Run it with scripts/mcp-clients.sh.

  mcp-inspector.py SERVER EXAMPLES [real]
"""

import json
import os
import pathlib
import subprocess
import sys
import urllib.parse

server, work, real = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3:] == ["real"]
INSPECTOR = "@modelcontextprotocol/inspector@2.20.0"
# The TypeScript SDK starts a server with a reduced environment, so what it needs is named.
ENVIRONMENT = [x for k, v in os.environ.items() if k.startswith("RATTLE_ANYTHING_") for x in ("-e", f"{k}={v}")]


def ask(method, *options, options_of_server=()):
    command = ["npx", "-y", INSPECTOR, "--cli", server, "mcp", "--root", str(work), *options_of_server]
    run = subprocess.run([*command, *ENVIRONMENT, "--method", method, *options], capture_output=True, text=True, timeout=600)
    # The Inspector may end with an error when a tool's result says isError; its output holds the result then.
    try:
        return json.loads(run.stdout)
    except ValueError:
        return {"refused": (run.stderr or run.stdout).strip(), "exit": run.returncode}


def call(tool, expected, **arguments):
    pairs = [f"{k}={v if isinstance(v, str) else json.dumps(v)}" for k, v in arguments.items()]
    given = ["--tool-arg", *pairs] if pairs else []
    reply = ask("tools/call", "--tool-name", tool, *given)
    result = reply.get("structuredContent")
    assert result, (tool, reply)
    print(f"  tools/call {tool:18} {result['status']:8} {result['summary'][:80]}")
    assert result["status"] == expected, result
    assert bool(reply.get("isError")) == (expected in ("FAILED", "BLOCKED", "UNSUPPORTED")), reply
    return result


tools = {t["name"]: t for t in ask("tools/list")["tools"]}
prompts = ask("prompts/list")["prompts"]
resources = ask("resources/list")["resources"]
templates = ask("resources/templates/list")["resourceTemplates"]
print(f"  {len(tools)} tools, {len(prompts)} prompts, {len(resources)} resources, {len(templates)} templates")
assert (len(tools), len(prompts), len(templates)) == (28, 7, 8)
assert all(t["inputSchema"]["additionalProperties"] is False and t["outputSchema"] for t in tools.values())
reading = {t["name"] for t in ask("tools/list", options_of_server=["--read-only"])["tools"]}
print(f"  --read-only leaves {len(reading)} tools")
assert len(reading) == 10 and reading == {n for n, t in tools.items() if t["annotations"]["readOnlyHint"]}

python = work / "python"
clamp, csv = (str(python / "rattle-anything" / name) for name in ("clamp_rt", "quote_csv_field_rt"))
native = "SUCCESS" if real else "BLOCKED"
call("toolchain_status", native)
call("analyze_project", "SUCCESS", path=str(python))
call("plan_migration", "SUCCESS", path=str(work / "typescript"))
unit = call("generate_unit", "PARTIAL", source=str(python / "units.py"), functions=["middle"], name="inspected_rt")
unit = unit["result"]["dir"]
call("record_original", "SUCCESS", unit=unit, cases=20)
call("add_cases", "SUCCESS", unit=unit, cases=[{"fn": "middle", "args": [1, 2, 3]}])
call("inspect_recording", "SUCCESS", unit=unit)
call("inspect_unit", "SUCCESS", unit=clamp)
call("inspect_contracts", "SUCCESS", unit=clamp)
call("replay_unit", native, unit=csv)
gated = call("run_gate", native, unit=clamp)
assert gated["evidence"]["complete_verified"] is real
call("migration_status", "PARTIAL", path=str(python))
outside = call("analyze_project", "FAILED", path="/etc")
assert outside["error"]["code"] == "outside_roots", outside

text = ask("prompts/get", "--prompt-name", "review_contract", "--prompt-args", f"unit={clamp}")["messages"][0]["content"]["text"]
assert "ensures" in text or "inverted" in text
guide = ask("resources/read", "--uri", "rattle-anything://guide/workflow")["contents"][0]
assert guide["mimeType"] == "text/markdown" and "run_gate" in guide["text"]
view = ask("resources/read", "--uri", f"rattle-anything://unit/{urllib.parse.quote(clamp, safe='-._~')}/contracts")
assert "clamp" in view["contents"][0]["text"]
refused = ask("resources/read", "--uri", "rattle-anything://unit/%2Fetc/status")
assert "refused" in refused, refused
print("  prompts/get, resources/read of a guide and of a unit: right; resources/read outside of --root: refused")
