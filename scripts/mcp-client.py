"""Uses the MCP server through the official Python SDK: discovers tools, prompts and resources, checks their
schemas, and calls each of them on a copy of the examples. Run it with scripts/mcp-clients.sh.

  mcp-client.py SERVER WORK [real]

With `real`, the machine has Rattle, and the proofs have to hold. Without it, what needs Rattle has to be
BLOCKED. The SDK itself checks each result against the tool's output schema.
"""

import asyncio
import os
import pathlib
import sys
import urllib.parse

import jsonschema
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import get_default_environment, stdio_client

server, work, real = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3:] == ["real"]
environment = get_default_environment() | {k: v for k, v in os.environ.items() if k.startswith("RATTLE_ANYTHING_")}


def field(thing, snake, camel):
    return getattr(thing, snake) if hasattr(thing, snake) else getattr(thing, camel)


async def main():
    called = set()
    parameters = StdioServerParameters(command=server, args=["mcp", "--root", str(work)], env=environment, cwd=work)
    async with stdio_client(parameters) as (read, write), ClientSession(read, write) as session:
        hello = await session.initialize()
        info = field(hello, "server_info", "serverInfo")
        print(f"connected to {info.name} {info.version}, protocol {field(hello, 'protocol_version', 'protocolVersion')}")
        tools = {t.name: t for t in (await session.list_tools()).tools}
        for tool in tools.values():
            for schema in (field(tool, "input_schema", "inputSchema"), field(tool, "output_schema", "outputSchema")):
                jsonschema.Draft202012Validator.check_schema(schema)

        prompts = {p.name: p for p in (await session.list_prompts()).prompts}
        print(f"  {len(tools)} tools, {len(prompts)} prompts")
        assert len(tools) == 28, sorted(tools)
        assert len(prompts) == 7, sorted(prompts)

        resources = (await session.list_resources()).resources
        templates = field(await session.list_resource_templates(), "resource_templates", "resourceTemplates")
        print(f"  {len(resources)} resources, {len(templates)} resource templates")
        assert any(str(r.uri) == "rattle-anything://guide/workflow" for r in resources)
        assert any(str(r.uri) == "rattle-anything://toolchain" for r in resources)

        guide = await session.read_resource("rattle-anything://guide/workflow")
        assert "run_gate" in guide.contents[0].text
        clamp = str(work / "python/rattle-anything/clamp_rt")
        csv = str(work / "python/rattle-anything/quote_csv_field_rt")
        encoded_clamp = urllib.parse.quote(clamp, safe="-._~")
        unit_status = await session.read_resource(f"rattle-anything://unit/{encoded_clamp}/status")
        assert "clamp_rt" in unit_status.contents[0].text

        prompt_res = await session.get_prompt("review_contract", {"unit": clamp})
        assert "clamp" in prompt_res.messages[0].content.text

        async def call(name, expected, /, **arguments):
            called.add(name)
            jsonschema.validate(arguments, field(tools[name], "input_schema", "inputSchema"))
            reply = await session.call_tool(name, arguments)
            result = field(reply, "structured_content", "structuredContent")
            jsonschema.validate(result, field(tools[name], "output_schema", "outputSchema"))
            print(f"  {name:20} {result['status']:11} {result['summary'][:100]}")
            if isinstance(expected, tuple):
                assert result["status"] in expected, result
            else:
                assert result["status"] == expected, result
            good = result["status"] in ("SUCCESS", "PARTIAL")
            assert field(reply, "is_error", "isError") == (not good)
            return result

        native = "SUCCESS" if real else "BLOCKED"
        await call("toolchain_status", native)
        await call("analyze_project", "SUCCESS", path=str(work / "python"))
        await call("plan_migration", "SUCCESS", path=str(work / "typescript"))
        await call(
            "profile_workload",
            "SUCCESS",
            path=str(work / "python"),
            workload=["python3", "-c", "import units\nfor i in range(200): units.clamp(i, 0, 3)"],
        )
        made = await call("generate_unit", "PARTIAL", source=str(work / "python/units.py"), functions=["middle"], name="again_rt")
        unit = made["result"]["dir"]
        await call("inspect_unit", "SUCCESS", unit=unit)
        await call("inspect_contracts", ("SUCCESS", "PARTIAL"), unit=clamp)
        await call("record_original", "SUCCESS", unit=unit, cases=20)
        await call("inspect_recording", "SUCCESS", unit=unit, examples=2)
        await call("add_cases", "SUCCESS", unit=unit, cases=[{"fn": "middle", "args": [1, 2, 3]}])
        await call(
            "capture_cases",
            "SUCCESS",
            unit=unit,
            workload=["python3", "-c", "import units\nunits.middle(7, 8, 9)\nunits.middle(2, 5, 6)"],
        )
        await call("check_original", "SUCCESS", unit=unit)
        port_path = pathlib.Path(unit, "port/src/lib.rt")
        port_text = port_path.read_text()
        await call("write_port", "PARTIAL", unit=unit, content=port_text)
        await call(
            "set_contract",
            "PARTIAL",
            unit=unit,
            function="middle",
            ensures=[{"name": "eq", "clause": "a ≡ b → result ≡ a"}],
        )
        await call("refresh_unit", "PARTIAL", unit=unit)
        await call("go", "PARTIAL", path=unit)
        await call("run_gate", "FAILED" if real else "BLOCKED", unit=unit)
        await call("explain_gate", ("SUCCESS", "PARTIAL"), unit=unit)
        await call("gate_history", "SUCCESS", unit=unit, limit=5)
        await call("inspect_evidence", ("BLOCKED", "PARTIAL", "SUCCESS"), unit=unit)
        await call("generate_unit", "FAILED", source=str(work / "python/units.py"), functions=["nope"])
        await call("compile_unit", native, unit=clamp)
        replayed = await call("replay_unit", native, unit=csv)
        await call("search_differences", native, unit=csv, seconds=2, inputs=20)
        await call("mutate_port", ("SUCCESS", "PARTIAL") if real else "BLOCKED", unit=csv, limit=3)
        await call("verify_proofs", native, unit=clamp)
        gated = await call("run_gate", native, unit=clamp)
        tested = await call("run_gate", "PARTIAL" if real else "BLOCKED", unit=csv, require_proof=False)
        assert gated["evidence"]["complete_verified"] is real and not tested["evidence"]["complete_verified"]
        await call("project_report", "PARTIAL", path=str(work / "python"))
        await call("self_test", "SUCCESS" if real else "BLOCKED", prove=real)
        if real:
            counts = replayed["result"]
            print("  replay:", counts["recorded"], {k: counts["unseen"][k] for k in ("passed", "failed", "skipped")})
            port = pathlib.Path(clamp, "port/src/lib.rt")
            good = port.read_text()
            wrong = good.replace("return low;", "return high;", 1)
            assert wrong != good, "the planted fault has to change the port"
            port.write_text(wrong)
            refused = await call("verify_proofs", "FAILED", unit=clamp)
            assert refused["evidence"]["proved"] is False
            refused = await call("run_gate", "FAILED", unit=clamp)
            assert refused["evidence"]["complete_verified"] is False
            port.write_text(good)
        status = await call("migration_status", "PARTIAL", path=str(work / "python"))
        print("  stages:", {pathlib.Path(u["unit"]).name: u["stage"] for u in status["result"]["units"]})
    missed = set(tools) - called
    assert not missed, f"not called: {missed}"
    print(f"every tool was called: {len(tools)}")


asyncio.run(main())
