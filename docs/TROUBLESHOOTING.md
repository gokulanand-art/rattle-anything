# Troubleshooting

## `doctor` Reports `BLOCKED` or Missing Tools

- **No `rattle` executable:** Set `RATTLE_ANYTHING_RATTLE_HOME` to the folder containing `rattle/` and `antt/`. Build Rattle from source if you haven't (see [INSTALL.md](INSTALL.md)).
- **`RATTLE_ANYTHING_BAZEL_BIN` / `ANTT` / `RATTLE_ANYTHING_CORE_BIN` / `RATTLE_ANYTHING_RATTLE_BIN` invalid:** Explicit overrides **fail loud** and never fall back to `PATH`. Fix or `unset` the variable.
- **Unpinned Rattle checkout:** `native/rattle-toolchain.env` pins revision `3237c1496bb7566637d2bacf51c67d8c984d4e56` and compiler SHA-256 `f33002fb…`. Confirm `git -C "$RATTLE_ANYTHING_RATTLE_HOME" status --porcelain` is empty.
- **Python < 3.9 or Node < 22.18 warning:** Upgrade Python or Node for full recording/profiling support.

## `profile` or `capture` Fails

- **`the Python profiler wrote no report`:** Your command used Python `-I` or `-S` (which skips `sitecustomize.py`), or wasn't a Python process. Run without `-I`/`-S`.
- **`the Node workload wrote no CPU profile`:** Check that the command runs Node `>= 22.18` directly (not a shell wrapper that exits without writing `.cpuprofile`).
- **`workload capture of real calls is implemented for Python only`:** Expected — Node supports `profile`, not `capture`.
- **`no input was captured`:** The workload never called the unit's target functions, or all calls had unsupported argument types (dicts, objects, keyword args, ints outside `i64`).
- **`workload ran for < 300 ms` warning:** Short runs cannot rank hot spots reliably; run more iterations (e.g., `workload.py --bench`).

## `record` or `replay` Fails

- **`untrusted_recording`:** `cases.jsonl` was edited, or the original (or an imported file) changed since recording. Run `check-original` to inspect drift, then `record` if intentional.
- **`holds the value of the environment variable ...`:** Secret guard refused to write a matching env var value (length ≥ 8) into `cases.jsonl`. Unset it (`env -u VAR`) before recording.
- **Custom `{"$num": ...}` float input fails:** Fixed in `remediation/security-reliability` (`python.py` and `node.mjs` decode `NaN`, `±Infinity`, `-0`).
- **Missing or hanging driver:** `replay` stops the batch cleanly instead of retrying every line individually for 10 s.

## `compile`, `verify`, or `gate` Fails

- **`the unit is not what its manifest describes`:** `compile_dev()` and `verify()` check `layout_problems()`. Run `rattle-anything refresh <unit>` after editing `rattle-anything.json`, and remove stray files or symlinks inside the unit.
- **`bazel-* is not Bazel's link`:** Only `bazel-bin`, `bazel-out`, `bazel-testlogs`, and `bazel-<unit_dir>` are exempted as symlinks at the unit root.
- **`clause ... says nothing` / `holds a brace, a line break, a comment, a control character or a hole`:** Ensure each `ensures` clause is single-line, mentions the exact identifier `result`, and contains no `{`, `}`, `?`, `;`, `--`, `//`, `/*`, `*/`, `{-`, or `-}`.
- **Native core missing:** Build `native/` with `cd native && bazel build //cli:rattle_anything` and export `RATTLE_ANYTHING_CORE_BIN`.

## MCP Issues

- **`outside_roots`:** Pass `--root /path/to/project` explicitly. Starting `rattle-anything mcp` in `/`, `$HOME`, `/tmp`, `/etc`, `/var`, etc., without `--root` opens **no** folder by design.
- **In-root symlink refused:** `job::unlinked()` recurses into symlinked directories inside `--root` and rejects any nested link leaving `--root`.
- **Tool call refused with `-32602`:** Either unknown/out-of-range argument (`cases` `1..=10000`, `unseen_inputs` `0..=5000`, `limit` `1..=500`/`1..=1000`), or the server was started with `--read-only`.
