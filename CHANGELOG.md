# Changelog

## 0.1.0-rc1 (not released)

The first version of RATTLE ANYTHING as a repository of its own.

- Finds Python and TypeScript functions that can move, records them, and generates a Rattle unit.
- Compares a port with the recording and with inputs that were not recorded.
- Proves contracts about the same executable that gave the answers.
- A native core in Rattle, proved, gives the verdict.
- The same operations for people and, over MCP, for agents: 11 tools on the official Rust SDK, each with a closed
  schema and one form of result that keeps tested and proved apart. See docs/MCP.md.
- `plan` says what a migration would take, `replay` compares a port as it is now, and `status` covers every unit
  in a folder and notices changes since the last gate.

`clamp` and `middle` are proved. The other examples are replayed only.
