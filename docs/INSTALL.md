# Installing Rattle Anything

> Works on **x86-64 Linux** (native Rattle proofs require x86-64 Linux). Nothing here installs system packages automatically.

## What You Need

| Capability | Prerequisites |
| --- | --- |
| Analyze, plan, generate units, inspect | Rust `>= 1.97`, Git |
| Record, replay originals, profile & capture Python | Python `>= 3.9` (must load `sitecustomize`; avoid `-I`/`-S` when profiling) |
| Record, replay originals, profile Node/TypeScript | Node.js `>= 22.18` |
| Compile, verify proofs, and gate ports | Pinned Rattle checkout (`3237c1496bb7566637d2bacf51c67d8c984d4e56`), Bazelisk as `bazel` (`9.3.1`), `native/` core binary |
| MCP client testing (`scripts/mcp-clients.sh`) | `uv` and `npx` (bundled with `npm`) |

## 1. Clean Arch Linux

```sh
sudo pacman -S --needed base-devel git python nodejs npm rustup uv
rustup toolchain install stable
rustup default stable
rustup component add rustfmt clippy
```

If Arch's `nodejs` package is older than `22.18`, install Node `22.18+` with `nvm`/`fnm`.

## 2. Clean Ubuntu (22.04 / 24.04)

```sh
sudo apt-get update
sudo apt-get install -y build-essential git python3 python3-venv curl ca-certificates
# Rust >= 1.97 via rustup:
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup component add rustfmt clippy
# Node >= 22.18 (e.g. via nvm or NodeSource) and uv (https://docs.astral.sh/uv/)
```

## 3. Build & Install `rattle-anything`

```sh
git clone https://github.com/gokulanand-art/rattle-anything
cd rattle-anything
cargo install --locked --path .
rattle-anything doctor
```

Make sure `~/.cargo/bin` is on your `PATH`. Until the Rattle toolchain is installed, CLI `doctor` exits `1` and lists what is `missing:` (over MCP, `toolchain_status` returns `status: BLOCKED`) — that is expected for analyze/plan/generate/record-only setups. Check `capabilities` in `rattle-anything doctor --json` to see exactly what works on your machine.

## 4. Optional: Add Pinned Rattle, AnTT, and Native Core

Rattle has no binary releases. Building its compiler takes **4–6 hours** and **~32 GiB RAM** on x86-64 Linux.

1. Install Bazelisk as `bazel` (e.g., AUR `bazelisk`, or download `bazelisk-linux-amd64` to `~/.local/bin/bazel` and `chmod +x`). Inside `native/`, Bazelisk auto-selects **Bazel 9.3.1** (`native/.bazelversion`).
2. Clone and build Rattle at the exact pinned revision (`native/rattle-toolchain.env`):

```sh
# Default layout: clone beside this repository at ../rattle
git clone https://github.com/anthropics/rattle ../rattle
git -C ../rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
export RATTLE_ANYTHING_RATTLE_HOME="$(realpath ../rattle)"
(cd "$RATTLE_ANYTHING_RATTLE_HOME/rattle" && ./bootstrap.sh)
(cd "$RATTLE_ANYTHING_RATTLE_HOME/rattle" && bazel build --output_groups=code \
  //library/core //library/os //library/access //library/heap //library/global //library/alloc //library/std)

# Build the native core (uses ../rattle/rattle by default):
(cd native && bazel build //cli:rattle_anything)
```

If you already have a Rattle checkout elsewhere (do **not** clone into `../rattle`), point `RATTLE_ANYTHING_RATTLE_HOME` at it and pass `--override_module`:

```sh
export RATTLE_ANYTHING_RATTLE_HOME="/path/to/rattle"
(cd native && bazel build --override_module=rattle="$RATTLE_ANYTHING_RATTLE_HOME/rattle" //cli:rattle_anything)
```

3. Verify the compiler SHA-256 and export `RATTLE_ANYTHING_CORE_BIN`:

```sh
echo "f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0  $RATTLE_ANYTHING_RATTLE_HOME/rattle/build/rattle" | sha256sum -c -
export RATTLE_ANYTHING_CORE_BIN=$PWD/native/bazel-bin/cli/rattle_anything
rattle-anything doctor
```

## Environment Variables

| Variable | Purpose | Behavior if Invalid |
| --- | --- | --- |
| `RATTLE_ANYTHING_RATTLE_HOME` | Root of the Rattle checkout (holding `rattle/` and `antt/`) | Notes missing `.rti`/binary |
| `RATTLE_ANYTHING_RATTLE_BIN` | Explicit path to `rattle` executable | **Fails loud** (no fallback to `PATH`) |
| `RATTLE_ANYTHING_CORE_BIN` | Explicit path to `native/bazel-bin/cli/rattle_anything` | **Fails loud** (gate becomes `BLOCKED`) |
| `RATTLE_ANYTHING_BAZEL_BIN` | Explicit path to `bazel`/Bazelisk | **Fails loud** (no fallback to `PATH`) |
| `ANTT` | Optional explicit path to `antt` binary (unset or `""` falls back to `PATH`) | **Fails loud** (`doctor` exits `1`, prints `fix:` guidance, no fallback to `PATH`) |
| `RATTLE_ANYTHING_BAZEL_CACHE` | Shared Bazel disk cache folder, or `off` | Defaults to `$XDG_CACHE_HOME/rattle-anything/bazel` (20 GiB cap) |
| `RATTLE_ANYTHING_ALLOW_UNPINNED_RATTLE` | Set to `1` to allow unpinned Rattle (never for release gates) | Evidence explicitly marks `toolchain_pinned: false` |
