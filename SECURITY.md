# Security

Report a vulnerability through GitHub's private vulnerability reporting on this repository, and not in a
public issue. Only the newest version gets fixes.

Two kinds matter most here:

- **A gate that passes what it should refuse**: an unproved port reported as proved, a proof about another
  executable than the one that ran, or an edited recording that is accepted.
- **Code that runs, or a file that is read or written, where it should not be**: see below.

## What runs your project's code

These run the original, the port, or a compiler on it, **with your rights and without a sandbox**, by design.
Use them on code that you trust:

| Command | MCP tool |
| --- | --- |
| `record`, `add-cases`, `check-original` | `record_original`, `add_cases`, `check_original` |
| `compile`, `diff`, `replay`, `search`, `mutate` | `compile_unit`, `replay_unit`, `search_differences`, `mutate_port` |
| `verify`, `gate` | `verify_proofs`, `run_gate` |

`selftest` (`self_test`) runs code of its own, in a temporary folder. The others only read sources, write a
unit's files, or both: `analyze` parses a file and never imports it.

## The MCP server

- `--root DIR` names a folder that tools and resources may use, and can be repeated. The default is the folder
  that the server started in; at `/` or in your home folder, the default is none. Links are followed before a
  path is judged, and a unit with a link that leads out of these folders is refused. Both are judged when a call
  begins. **This limits which paths a client can name. It does not limit the code of a project in
  them**, which can read and write whatever you can.
- `--read-only` offers the ten tools that write nothing and run none of the project's code.
- It speaks over standard input and output, and opens no port. Bazel may download Rattle's dependencies.
- Text from a project goes to your client's model, and may try to instruct it. Prompts mark it as data. No
  text can turn into a verdict: only the native core gives one.

## Saved results

`rattle-state.json` and `gate-history.jsonl` are plain files that anyone can edit. For a verdict that you can
rely on, run the gate yourself. Never register a machine of your own as a runner of a public repository:
[docs/native-ci.md](docs/native-ci.md) says why.
