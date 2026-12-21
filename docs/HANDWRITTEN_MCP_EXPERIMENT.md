# Hand-written MCP experiment

> Separate experiment: `experiments/handwritten-mcp/`. Not part of the main product build, not wired into
> `rattle-anything mcp`, and not a replacement for `rmcp`.

## Purpose

Compare a hand-written JSON-RPC 2.0 MCP stdio server with the product server built on `rmcp` 3.16, on:

- protocol compatibility and correctness on the shared basics;
- dependency footprint;
- binary size;
- startup time;
- memory use.

## What the prototype implements

`experiments/handwritten-mcp/src/main.rs` (~120 lines) speaks newline-delimited JSON-RPC over stdio using only
`serde_json`:

- `initialize` (protocol versions 2025-11-25, 2025-06-18, 2024-11-05; unknown version falls back to
  2025-11-25);
- `notifications/initialized` (ignored, no answer);
- `ping`;
- `tools/list` with one closed-schema experiment tool, `echo`;
- `tools/call` for `echo`, refusing unknown tools and unknown or missing arguments with `-32602`;
- unknown method `-32601`, malformed JSON `-32700`.

It has no concurrency, cancellation, progress, prompts, resources, tasks, or project operations. That is the
point: it isolates the protocol layer from the product logic.

## Measurements

Host: x86-64 Linux, 21 December 2026, release builds, same machine. The product binary measured is the
pre-existing release binary at `target/release/rattle-anything` (built from the remediation baseline); the
branch adds no new dependency. After the productization changes, the branch's release binary is 10,232,720
bytes (about 0.24 MB larger); its startup time and memory were not measured again.

| Measure | rmcp product server | Hand-written experiment |
| --- | --- | --- |
| Binary size | 9,994,152 bytes (9.99 MB) | 364,576 bytes (364 KB) |
| Cargo.lock packages | 181 | 16 |
| Startup + initialize + tools/list (median of 20) | 2.9 ms (min 2.6, max 4.1) | 0.8 ms (min 0.6, max 2.3) |
| Max RSS for initialize (KiB, `/usr/bin/time -v`) | 6,912 | 1,728 |
| Unknown method | `-32601` | `-32601` |
| Unknown tool | `-32602` | `-32602` |
| Unknown protocol version asked `1999-01-01` | agreed `2025-11-25` | agreed `2025-11-25` |

Method: a Python script spawned each server 20 times with piped `initialize`, `notifications/initialized`,
`tools/list`; wall time includes process start and protocol exchange; RSS is the maximum resident set size
reported by `/usr/bin/time -v` for one `initialize` request. No port, disk or model work was involved.

## Observations

- The rmcp layer costs about 9.6 MB of binary, about 165 extra lockfile packages, about 2 ms at startup and
  about 5 MiB of RSS on this host. That is small compared with the Rattle toolchain (hours to build, 32 GiB
  RAM recommended) and does not affect 8 GB laptop viability.
- The hand-written prototype matches the product on the four basic protocol behaviours checked. It does not
  match the product's real feature set: rmcp supplies cancellation, progress, prompts, resources, version
  negotiation and concurrent calls, and `src/mcp/mod.rs` relies on them.
- The original reason Rust Anything's server is hand-written is a smaller footprint and no SDK. Rattle
  Anything gains more from rmcp's protocol correctness than it loses in size.

## Decision

- **Keep rmcp.** Full required feature parity is not established and the measured cost is acceptable.
- Keep the prototype only as an experiment under `experiments/`; it is excluded from the main package build
  and its tests.
- Revisit only if a future requirement demands a much smaller server binary or a platform where rmcp cannot
  build.

## Re-run

```sh
cd experiments/handwritten-mcp
cargo build --release --offline
# then send JSON-RPC lines over stdin, for example:
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
  | ./target/release/handwritten-mcp
```
