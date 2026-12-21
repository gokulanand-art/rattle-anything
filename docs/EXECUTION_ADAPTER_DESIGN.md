# Execution adapter design: original, Rattle, shadow and fallback

> Branch: `productization/mcp-usability`, baseline `8271621` (21 December 2026).
> Status: **design only**. No adapter, shadow mode, mode switch or fallback exists in this branch. This
> document describes the capability and its safety conditions; it is not an MCP feature or a claim.

## 1. Problem

A verified Rattle unit is a standalone `driver@1` program. Python and Node applications cannot call it. Until
they can:

- applications cannot gradually switch calls to Rattle;
- fallback counts cannot be measured;
- port speedup in a real caller cannot be measured;
- whole-application compatibility cannot be shown.

The adapter is the missing execution bridge, not a protocol wrapper. It must keep the original's observable
behaviour and must fail closed.

## 2. Components

```
Application code (Python / Node)
        |
   adapter shim (same function names and signatures)
        |  mode: old | shadow | new
        +--> original implementation (always available)
        +--> Rattle port via bridge (ctypes / N-API / subprocess)
        |
   evidence + audit log (calls, mismatches, fallbacks, mode switches)
```

### 2.1 Bridge

- **Rust/Rattle side**: a library target that exports each gated function with a stable ABI (C ABI for Python
  ctypes, N-API for Node). Arguments and results use a lossless codec matching the recording codec (integers
  64-bit, floats with NaN/-0 handling, strings, flat lists, errors).
- **Caller side**: generated shim with the original signatures. It must not change the original file's source
  unless an explicit, reversible `enable` step is requested.
- **Versions**: the bridge records runtime versions and executable SHA-256. Evidence binds to them.
- **Process model**: in-process library preferred for speed; a subprocess fallback is allowed only as a
  stepping stone and must count its boundary cost.

### 2.2 Modes

| Mode | What runs | Result returned | Use |
| --- | --- | --- | --- |
| `old` | Original | Original | Default; rollback |
| `shadow` | Original and Rattle | **Original** | Compare under real tests/traffic without risk |
| `new` | Rattle only | Rattle; error/fallback policy applies | After gate and shadow evidence |

The default must be `old`. A mode switch is explicit, logged, and reversible byte for byte.

## 3. Fallback rules

- **Fail closed**: any bridge load failure, missing export, decode error, crash, timeout or mismatch returns
  the original's result (in `shadow`) or falls back to the original (in `new`, if fallback is allowed);
  otherwise raises the original error.
- **Side effects first**: functions with unclassified effects must stay in `old`; shadow must not double
  effects. A side-effect allowlist is required before shadowing.
- **No silent fallback**: every fallback increments a counter and writes an audit record with function, reason
  and mode. A zero-fallback claim requires the counter and recorded replay evidence.
- **Timeouts and panics**: a Rattle panic or timeout is a fallback event, never a pass.
- **Inputs outside the port's types** (for example integers beyond 64 bits, dicts) go to the original and are
  counted.

## 4. Shadow comparison

- Call both sides on the same decoded arguments; compare result, error type, mutated arguments and (when
  recorded) stdout, exactly as replay does.
- Sampling (`--sample`) and a time bound may reduce cost; they must be reported so the evidence says how
  much was compared.
- Mismatches are logged and may feed `capture_cases`/`add_cases` as new inputs; the port is then fixed and
  re-gated.
- Shadow mode never changes which result the application sees.

## 5. Evidence and gating

Compatibility evidence before `new` becomes default:

1. Recording trusted, source fingerprint current.
2. `run_gate` SUCCESS with `complete_verified` (or an explicit lower bar named in the result).
3. Shadow run over a representative workload/test suite with zero mismatches and zero fallbacks (or named,
   reviewed exceptions).
4. Benchmark of original versus port **through the adapter**, on the same host and workload, with load
   conditions recorded. Without measurements, no speedup number is published.
5. Rollback tested (`old` mode).

The adapter's evidence categories remain separate: compiled, tested, shadow-compared, benchmarked, proved.
A proof stays a statement about the contract and the proved executable, not about the adapter or caller.

## 6. Security

- Loading a native library into a Python/Node process runs code with that process's rights. The shim must be
  generated, digest-checked and path-confined.
- Mode switches, fallbacks and shadow mismatches go to an append-only audit file that a gate can inspect
  (plain file, not signed).
- The bridge must not weaken `--root` path confinement or the MCP `--read-only` tool set.
- Secrets: recorded arguments/results remain subject to secret screening before being saved.

## 7. Non-goals for the first adapter version

- Whole-app HTTP/CLI front door, obligations registry and `lift` (later; see `WHOLE_APPLICATION_ROADMAP.md`).
- Classes, mutable state, concurrency and async functions.
- Automatic translation or starting external agents.
- Automatic switch to `new` without explicit human/agent action and evidence.

## 8. Implementation order

1. Pure functions, Python ctypes caller, explicit `call` command for tests (no source editing).
2. Shadow mode with mismatch log and fallback counters for Python.
3. `enable`/`disable` reversible source switch in Python, with byte-for-byte restore test.
4. Node N-API bridge and the same modes.
5. Benchmark through the bridge and only then report speed.
6. Side-effect classification and module/class units.

Each step needs its own tests and must not broaden existing proof claims.
