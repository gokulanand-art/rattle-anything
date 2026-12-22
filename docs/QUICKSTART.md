# Quick Start

After installing `rattle-anything` (see [INSTALL.md](INSTALL.md)), try the workflow in two minutes.

## Without Rattle (Analysis, Profiling, Scaffolding, Recording)

```sh
cd examples/pricing

# 1. Inspect available capabilities
rattle-anything doctor

# 2. Static analysis (executes no project code)
rattle-anything analyze .

# 3. Profile a real Python workload (measures original only; no speedup promised)
rattle-anything profile . -- python3 workload.py --bench

# 4. Run the orchestrator (stops honestly where a hand-written port is needed;
#    creates 3 units under examples/pricing/rattle-anything/)
rattle-anything go .

# Optional cleanup of generated units
rm -rf rattle-anything/
```

## With Pinned Rattle & Native Core (Compile, Replay, Mutate, Prove, Gate)

Follow [TUTORIAL_PYTHON.md](TUTORIAL_PYTHON.md) or [examples/pricing/README.md](../examples/pricing/README.md) to copy the handwritten port (`shipping_fee.rt`), set contracts, and run `compile`, `replay`, `mutate`, `verify`, `gate`, and `report`.

## With an AI Coding Agent (MCP)

```sh
claude mcp add rattle-anything -- rattle-anything mcp --root /path/to/project
```

The MCP server exposes **28 tools** with closed schemas and one unified result envelope (`rattle-anything/result@1`). See [MCP.md](MCP.md) for every tool, prompt, resource, `--root`, and `--read-only`.

## Reading Results Honestly

| Claim | Means | Does NOT Mean |
| --- | --- | --- |
| `compiled` | Port compiled (unproved dev build) | Matches original or meets contract |
| `tested` / `replayed` | Port matched original on tried inputs | Holds for all inputs |
| `mutated` | Faults were injected in copies; check `not_noticed` | All surviving faults are bugs (some are equivalent) |
| `proved` | Rattle/AnTT proved manifest contract for exact hashed binary | Contract matches human intent |
| `complete_verified` | Native proved core confirmed compiled + tested + proved on the **same executable** | Host FFI bridge exists or sandboxed |
