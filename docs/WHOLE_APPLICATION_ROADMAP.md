# Whole-application roadmap (research and design only)

> Branch: `productization/mcp-usability`, baseline `8271621` (21 December 2026).
> Status: **design only**. No whole-application capture, front door, lift, or adapter is implemented. No tool
> claims whole-application migration.

## 1. Where Rattle Anything stands

Today a unit is one source file's top-level, non-async, non-decorated functions over booleans, integers,
floats, strings, unit and flat lists. Ports are standalone `driver@1` programs in Rattle. Python and Node
applications cannot call them. Classes, methods, module state, global state, imports between modules, default
arguments, exceptions, files, sockets and processes are not supported.

Therefore the honest position is:

- Per-function unit migration: supported, with compile/test/gate/proof evidence.
- Whole-application migration: **not claimed**. It needs an execution bridge and compatibility evidence first.

## 2. Architecture needed

### 2.1 Unit model: modules, classes, state

| Concern | Current | Needed |
| --- | --- | --- |
| Scope | Top-level functions | Functions, classes, methods, constructors |
| State | None; pure arguments to result | Object state, module globals, class statics |
| Definitions | One file | Module graph with imports, re-exports, package boundaries |
| Call graph | Not modelled | Which functions call which; order of porting |
| Effects | Only stdout/argument changes are recorded; effects keep a function in `stay` | Explicit side-effect model and recording of selected effects |
| Errors | Error type only; Rattle driver emits `Protocol`/`UnknownFunction` | A defined error mapping (typed errors, messages when required) |

Design direction:

- A **module unit** groups functions and classes that share mutable state. Moving one method of a stateful
  class without the class is generally unsound.
- A **state model** must be explicit: fields and their types, invariants, initialization and lifetime. Rattle
  supports structured data and contracts, but proof support for mutable state and loops is not established
  here; until it is, stateful units can only be replay-tested, never proved.
- **Effect classification** is required before capture: pure, prints, mutates arguments, reads clock/random,
  reads/writes files, network, process. Pure and input-mutating functions can be replayed; effects need
  environment isolation and recording.

### 2.2 Dependencies and API boundaries

- Build a dependency graph per module and across packages, including runtime imports (not only type imports).
- Define the **API boundary** of a unit: exported names, signatures, error behaviour, observable side effects,
  initialization order.
- Port in waves: leaves of the runtime dependency graph first. A unit whose dependencies are still in the
  original language needs a call boundary until they are ported.
- Detect cycles and shared mutable modules early; they force larger units or an explicit state service.

### 2.3 Incremental replacement

Incremental replacement needs four layers:

1. **Capture** real calls at the boundary (HTTP requests, CLI invocations, exported function calls).
2. **Routing**: a front door or adapter that sends some calls to Rattle and the rest to the original.
3. **Observation**: count Rust-handled and fallback calls; compare shadow results; fail closed to the original.
4. **Compatibility evidence**: recorded replay at 100% with zero fallbacks before a unit is made the default,
   and a tested rollback to the original.

## 3. Phased roadmap

| Phase | Deliverable | Exit criterion | Proof/test scope |
| --- | --- | --- | --- |
| 0. Now | Per-function units, workload profile/capture, `go`, proof evidence | Done in this branch | Python/TS pure functions |
| 1. Execution bridge v1 | Callable Rattle library + Python ctypes and Node N-API adapters for pure functions; `adapter call` | An application can call a gated port with matching results | Replay + gate evidence; no whole-app claim |
| 2. Gradual replacement | Shadow adapter and mode switch (`old`/`shadow`/`new`), fallback counts, audit log | A unit can run in shadow under real tests; fallback counted | Shadow comparisons against original |
| 3. Module units | Import graph, multi-function modules, initialization order | Module-level pure functions migrate as one unit | Replay; proofs where shape allows |
| 4. State and classes | Class/state model, serialization of state, method dispatch | One class with explicit state passes recorded method sequences | Replay only until a proof backend exists |
| 5. Effects | Effect classes, environment isolation, stdout/stderr/files/clock recording | Side-effecting unit replay with recorded environment | Replay evidence |
| 6. App front door | HTTP/CLI capture and routing, obligations, replay with fallback counts | Recorded app workload replays with zero fallbacks | Compatibility evidence; no `lift` claim |
| 7. Whole-app lift (optional) | Standalone Rattle binary | Zero fallbacks, every unit gated, rollback tested | Evidence-backed only |

Each phase must land with tests and a non-claiming limit statement. Phases 1–2 are prerequisites for anything
that benefits from profiling: without a caller, a measured speedup is impossible.

## 4. What not to do

- Do not add MCP tools named `app_*`, `shadow`, `enable`, `lift` or `obligations` before the bridge exists.
- Do not treat a replay pass as whole-app compatibility; unrecorded inputs and effects remain unknown.
- Do not extend the meaning of a formal proof from a pure contract to stateful or side-effecting behaviour
  unless the proof backend actually models it.
- Do not require the native Rattle toolchain for analysis, profiling or capture.

## 5. Risks

- Rattle/AnTT is a research preview; proof support for loops, strings, floats, lists, state and concurrency may
  never arrive for many functions. Those functions can be tested only; the product must keep saying so.
- A bridge is ABI- and runtime-sensitive (Python versions, Node versions, struct layouts). Compatibility
  evidence must include runtime versions.
- Shadow execution doubles side effects unless effects are classified and routed carefully.
- Whole-app migration multiplies security exposure (HTTP, files, processes); the no-sandbox warning stays true.
