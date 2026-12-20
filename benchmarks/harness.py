#!/usr/bin/env python3
"""Reproducible 6-language benchmark harness: Rattle vs Rust vs C vs C++ vs Go vs Python.

Uses only Python stdlib and Linux os.wait4() so it collects exact wall time, user/system CPU
time, peak RSS (KiB), minor/major page faults, and context switches without requiring /usr/bin/time.

Usage:
  python3 benchmarks/harness.py --langs go,python --rounds 5
  python3 benchmarks/harness.py --langs rattle,rust,c,cpp,go,python --rounds 7 --threads 1,2,4,8
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import math
import os
import pathlib
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from typing import Any

import gen_inputs

ROOT = pathlib.Path(__file__).resolve().parent
REPO = ROOT.parent
SRC = ROOT / "src"
RESULTS_RAW = ROOT / "results" / "raw"

ALL_LANGS = ["rattle", "rust", "c", "cpp", "go", "python"]
STD_CRATES = ["core", "os", "access", "heap", "global", "alloc", "std"]

WORKLOADS: dict[str, dict[str, list[str]]] = {
    "collatz_sum": {
        "small": ["50000"],
        "medium": ["250000"],
        "large": ["1000000"],
    },
    "csv_quote": {
        "small": ["csv:20000"],
        "medium": ["csv:100000"],
        "large": ["csv:400000"],
    },
    "sieve_sum": {
        "small": ["200000", "5"],
        "medium": ["1000000", "5"],
        "large": ["4000000", "3"],
    },
    "matmul_f64": {
        "small": ["64"],
        "medium": ["128"],
        "large": ["256"],
    },
}

PAR_DEFAULT_LIMIT = "400000"


def read_cpu_info() -> dict[str, Any]:
    info: dict[str, Any] = {"logical_cpus": os.cpu_count()}
    try:
        cpuinfo = pathlib.Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="replace")
        for line in cpuinfo.splitlines():
            if line.startswith("model name"):
                info["model"] = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    try:
        meminfo = pathlib.Path("/proc/meminfo").read_text(encoding="utf-8", errors="replace")
        for line in meminfo.splitlines():
            if line.startswith("MemTotal:"):
                info["mem_total_kib"] = int(line.split()[1])
                break
    except OSError:
        pass
    try:
        info["loadavg"] = pathlib.Path("/proc/loadavg").read_text(encoding="utf-8").strip()
    except OSError:
        pass
    return info


def git_head() -> str | None:
    try:
        out = subprocess.run(
            ["git", "-C", str(REPO), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            timeout=5,
            check=True,
        )
        return out.stdout.strip()
    except Exception:
        return None


def discover_rattle() -> dict[str, Any] | None:
    explicit = os.environ.get("RATTLE_ANYTHING_RATTLE_BIN") or os.environ.get("RATTLE")
    rattle_bin: pathlib.Path | None = None
    if explicit:
        p = pathlib.Path(explicit)
        if p.is_file() and os.access(p, os.X_OK):
            rattle_bin = p
    else:
        for var in ("RATTLE_ANYTHING_RATTLE_HOME", "RATTLE_HOME"):
            base = os.environ.get(var)
            if base:
                for cand in (pathlib.Path(base) / "rattle/build/rattle", pathlib.Path(base) / "build/rattle"):
                    if cand.is_file() and os.access(cand, os.X_OK):
                        rattle_bin = cand
                        break
            if rattle_bin:
                break
        if rattle_bin is None:
            for cand in (REPO.parent / "rattle/rattle/build/rattle",):
                if cand.is_file() and os.access(cand, os.X_OK):
                    rattle_bin = cand
                    break
        if rattle_bin is None:
            found = shutil.which("rattle")
            if found:
                rattle_bin = pathlib.Path(found)
    if rattle_bin is None:
        return None
    # Locate checkout root for standard library .rti files
    checkout: pathlib.Path | None = None
    build_dir = rattle_bin.parent
    if build_dir.name == "build":
        inner = build_dir.parent
        checkout = inner.parent if inner.name == "rattle" else inner
    if checkout is None:
        return None
    rtis: dict[str, str] = {}
    for crate in STD_CRATES:
        rti = checkout / "rattle/bazel-bin/library" / crate / f"{crate}.rti"
        if not rti.is_file():
            return None
        rtis[crate] = str(rti)
    return {"bin": str(rattle_bin), "checkout": str(checkout), "rtis": rtis}


def cmd_version(cmd: list[str]) -> str | None:
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=5)
        text = (out.stdout or out.stderr).strip()
        return text.splitlines()[0] if text else None
    except Exception:
        return None


def detect_toolchains(requested: list[str]) -> dict[str, dict[str, Any]]:
    tc: dict[str, dict[str, Any]] = {}
    for lang in requested:
        if lang == "rattle":
            found = discover_rattle()
            if found:
                rev = cmd_version(["git", "-C", found["checkout"], "rev-parse", "--short", "HEAD"])
                tc[lang] = {
                    "available": True,
                    "bin": found["bin"],
                    "checkout": found["checkout"],
                    "rtis": found["rtis"],
                    "version": f"rattle rev {rev}" if rev else "rattle (revision unknown)",
                    "flags": "build --unproved -O3 --whole-program",
                    "dev_flags": "build --unproved",
                }
            else:
                tc[lang] = {"available": False, "reason": "rattle binary or stdlib .rti files not found"}
        elif lang == "rust":
            exe = shutil.which("rustc")
            if exe:
                tc[lang] = {
                    "available": True,
                    "bin": exe,
                    "version": cmd_version([exe, "--version"]),
                    "flags": "-C opt-level=3 -C lto=fat -C codegen-units=1",
                }
            else:
                tc[lang] = {"available": False, "reason": "rustc not found on PATH"}
        elif lang == "c":
            exe = shutil.which("gcc")
            if exe:
                tc[lang] = {
                    "available": True,
                    "bin": exe,
                    "version": cmd_version([exe, "--version"]),
                    "flags": "-O3 -std=c17 -pthread",
                }
            else:
                tc[lang] = {"available": False, "reason": "gcc not found on PATH"}
        elif lang == "cpp":
            exe = shutil.which("g++")
            if exe:
                tc[lang] = {
                    "available": True,
                    "bin": exe,
                    "version": cmd_version([exe, "--version"]),
                    "flags": "-O3 -std=c++20 -pthread",
                }
            else:
                tc[lang] = {"available": False, "reason": "g++ not found on PATH"}
        elif lang == "go":
            exe = shutil.which("go")
            if exe:
                tc[lang] = {
                    "available": True,
                    "bin": exe,
                    "version": cmd_version([exe, "version"]),
                    "flags": "go build (release default, -trimpath)",
                }
            else:
                tc[lang] = {"available": False, "reason": "go not found on PATH"}
        elif lang == "python":
            exe = shutil.which("python3") or sys.executable
            gil = getattr(sys, "_is_gil_enabled", lambda: True)()
            tc[lang] = {
                "available": True,
                "bin": exe,
                "version": cmd_version([exe, "--version"]),
                "flags": f"interpreted (CPython, GIL={'on' if gil else 'off'})",
                "gil_enabled": gil,
            }
    return tc


GNU_TIME = "/usr/bin/time" if (os.path.isfile("/usr/bin/time") and os.access("/usr/bin/time", os.X_OK)) else None


def run_measured(
    argv: list[str],
    cwd: pathlib.Path | None = None,
    env: dict[str, str] | None = None,
    stdin_data: bytes | None = None,
    timeout_s: float = 180.0,
) -> dict[str, Any]:
    """Run a child command and capture exact wall time + resource usage.

    Prefers /usr/bin/time (GNU time) when executable so ru_maxrss is not inflated by the
    parent Python process's RSS on fork(); falls back to os.wait4() and tags rss_source.
    """
    with tempfile.TemporaryFile() as out_f, tempfile.TemporaryFile() as err_f:
        in_f = None
        if stdin_data is not None:
            in_f = tempfile.TemporaryFile()
            in_f.write(stdin_data)
            in_f.seek(0)
        time_file_path: pathlib.Path | None = None
        exec_argv = argv
        rss_source = "wait4_from_python"
        if GNU_TIME is not None:
            fd, tf_name = tempfile.mkstemp(prefix="rattle_time_")
            os.close(fd)
            time_file_path = pathlib.Path(tf_name)
            exec_argv = [GNU_TIME, "-o", str(time_file_path), "-f", "%e %U %S %M %R %F %w %c", *argv]
            rss_source = "gnu_time"
        t0 = time.perf_counter_ns()
        proc = subprocess.Popen(
            exec_argv,
            cwd=str(cwd) if cwd else None,
            env=env,
            stdin=in_f if in_f is not None else subprocess.DEVNULL,
            stdout=out_f,
            stderr=err_f,
            close_fds=True,
        )
        status = -1
        rusage = None
        timed_out = False
        deadline = time.monotonic() + timeout_s
        while True:
            pid, st, ru = os.wait4(proc.pid, os.WNOHANG)
            if pid == proc.pid:
                status = st
                rusage = ru
                break
            if time.monotonic() >= deadline:
                timed_out = True
                proc.kill()
                _, st, ru = os.wait4(proc.pid, 0)
                status = st
                rusage = ru
                break
            time.sleep(0.001)
        t1 = time.perf_counter_ns()
        if in_f is not None:
            in_f.close()
        out_f.seek(0)
        err_f.seek(0)
        stdout = out_f.read().decode("utf-8", errors="replace")
        stderr = err_f.read().decode("utf-8", errors="replace")
    exit_code = os.waitstatus_to_exitcode(status) if status >= 0 else -1
    user_s = rusage.ru_utime if rusage else 0.0
    sys_s = rusage.ru_stime if rusage else 0.0
    peak_rss_kib = rusage.ru_maxrss if rusage else 0
    minor_faults = rusage.ru_minflt if rusage else 0
    major_faults = rusage.ru_majflt if rusage else 0
    nvcsw = rusage.ru_nvcsw if rusage else 0
    nivcsw = rusage.ru_nivcsw if rusage else 0
    if time_file_path is not None:
        try:
            lines = time_file_path.read_text(encoding="utf-8", errors="replace").strip().splitlines()
            if lines:
                parts = lines[-1].split()
                if len(parts) == 8:
                    user_s = float(parts[1])
                    sys_s = float(parts[2])
                    peak_rss_kib = int(parts[3])
                    minor_faults = int(parts[4])
                    major_faults = int(parts[5])
                    nvcsw = int(parts[6])
                    nivcsw = int(parts[7])
        except Exception:
            rss_source = "wait4_from_python"
        finally:
            try:
                time_file_path.unlink()
            except OSError:
                pass
    return {
        "wall_s": (t1 - t0) / 1e9,
        "user_s": user_s,
        "sys_s": sys_s,
        "cpu_s": user_s + sys_s,
        "peak_rss_kib": peak_rss_kib,
        "minor_faults": minor_faults,
        "major_faults": major_faults,
        "nvcsw": nvcsw,
        "nivcsw": nivcsw,
        "rss_source": rss_source,
        "exit_code": exit_code,
        "timed_out": timed_out,
        "stdout": stdout,
        "stderr": stderr,
    }


def rattle_argv(tc: dict[str, Any], crate_name: str, src_rel: str, out_bin: pathlib.Path, opt_flags: list[str]) -> list[str]:
    argv = [
        tc["bin"],
        "build",
        "--unproved",
        *opt_flags,
        "--crate-name",
        crate_name,
        "--output",
        str(out_bin),
        "--library-crates",
        ",".join(STD_CRATES),
    ]
    for crate in STD_CRATES:
        argv.append(f"{crate}={tc['rtis'][crate]}")
    argv.append(f"{crate_name}={src_rel},core,std")
    return argv


def binary_sizes(exe: pathlib.Path) -> dict[str, int | None]:
    raw_size = exe.stat().st_size if exe.is_file() else None
    stripped_size: int | None = None
    strip_bin = shutil.which("strip")
    if strip_bin and exe.is_file():
        with tempfile.TemporaryDirectory() as td:
            copy_path = pathlib.Path(td) / exe.name
            shutil.copy2(exe, copy_path)
            r = subprocess.run([strip_bin, str(copy_path)], capture_output=True)
            if r.returncode == 0 and copy_path.is_file():
                stripped_size = copy_path.stat().st_size
    return {"binary_bytes": raw_size, "stripped_bytes": stripped_size}


def compile_workload(
    lang: str,
    tc: dict[str, Any],
    workload: str,
    build_dir: pathlib.Path,
    opt_mode: str = "release",
) -> tuple[bool, dict[str, Any]]:
    """Cold compile a workload and return (ok, info dict with bin_path, compile metrics, size)."""
    if lang == "python":
        src = SRC / "python" / f"{workload}.py"
        return True, {
            "run_argv": [tc["bin"], str(src)],
            "source_bytes": src.stat().st_size,
            "binary_bytes": None,
            "stripped_bytes": None,
            "cold_compile": None,
        }

    work_dir = build_dir / f"{lang}_{workload}_{opt_mode}"
    work_dir.mkdir(parents=True, exist_ok=True)
    out_bin = work_dir / workload
    env = os.environ.copy()

    if lang == "rattle":
        src_dir = SRC / "rattle" / workload
        dst_dir = work_dir / "crate"
        shutil.copytree(src_dir, dst_dir, dirs_exist_ok=True)
        opt_flags = ["-O3", "--whole-program"] if opt_mode == "release" else []
        argv = rattle_argv(tc, workload, "src/main.rs", out_bin, opt_flags)
        res = run_measured(argv, cwd=dst_dir, env=env, timeout_s=300.0)
        src_bytes = (dst_dir / "src/main.rs").stat().st_size
        run_argv = [str(out_bin)]
        cwd_inc = dst_dir
    elif lang == "rust":
        src = SRC / "rust" / f"{workload}.rs"
        dst = work_dir / f"{workload}.rs"
        shutil.copy2(src, dst)
        opt_flags = ["-C", "opt-level=3", "-C", "lto=fat", "-C", "codegen-units=1"] if opt_mode == "release" else []
        argv = [tc["bin"], *opt_flags, "-o", str(out_bin), str(dst)]
        res = run_measured(argv, cwd=work_dir, env=env, timeout_s=180.0)
        src_bytes = dst.stat().st_size
        run_argv = [str(out_bin)]
        cwd_inc = work_dir
    elif lang == "c":
        src = SRC / "c" / f"{workload}.c"
        dst = work_dir / f"{workload}.c"
        shutil.copy2(src, dst)
        argv = [tc["bin"], "-O3", "-std=c17", "-pthread", "-o", str(out_bin), str(dst)]
        res = run_measured(argv, cwd=work_dir, env=env, timeout_s=120.0)
        src_bytes = dst.stat().st_size
        run_argv = [str(out_bin)]
        cwd_inc = work_dir
    elif lang == "cpp":
        src = SRC / "cpp" / f"{workload}.cpp"
        dst = work_dir / f"{workload}.cpp"
        shutil.copy2(src, dst)
        argv = [tc["bin"], "-O3", "-std=c++20", "-pthread", "-o", str(out_bin), str(dst)]
        res = run_measured(argv, cwd=work_dir, env=env, timeout_s=120.0)
        src_bytes = dst.stat().st_size
        run_argv = [str(out_bin)]
        cwd_inc = work_dir
    elif lang == "go":
        src_dir = SRC / "go" / workload
        dst_dir = work_dir / "mod"
        shutil.copytree(src_dir, dst_dir, dirs_exist_ok=True)
        (dst_dir / "go.mod").write_text(f"module bench/{workload}\n\ngo 1.22\n", encoding="utf-8")
        # Isolated GOCACHE inside work_dir for true cold build measurement.
        cold_cache = work_dir / "gocache"
        cold_cache.mkdir(parents=True, exist_ok=True)
        env["GOCACHE"] = str(cold_cache)
        argv = [tc["bin"], "build", "-trimpath", "-o", str(out_bin), "."]
        res = run_measured(argv, cwd=dst_dir, env=env, timeout_s=180.0)
        src_bytes = (dst_dir / "main.go").stat().st_size
        run_argv = [str(out_bin)]
        cwd_inc = dst_dir
    else:
        raise ValueError(lang)

    ok = res["exit_code"] == 0 and not res["timed_out"] and out_bin.is_file()
    sizes = binary_sizes(out_bin) if ok else {"binary_bytes": None, "stripped_bytes": None}
    info: dict[str, Any] = {
        "run_argv": run_argv,
        "source_bytes": src_bytes,
        "cold_compile": {k: res[k] for k in ("wall_s", "cpu_s", "peak_rss_kib", "exit_code")},
        "compile_stderr": res["stderr"][-2000:] if not ok else "",
        "work_dir": str(work_dir),
        "inc_cwd": str(cwd_inc),
        "out_bin": str(out_bin),
        "build_env": {"GOCACHE": env.get("GOCACHE")} if lang == "go" else {},
        **sizes,
    }
    return ok, info


def measure_incremental(
    lang: str,
    tc: dict[str, Any],
    workload: str,
    info: dict[str, Any],
    rounds: int,
    opt_mode: str = "release",
) -> dict[str, Any]:
    """Measure incremental rebuild after touching a trailing comment in the source."""
    if lang == "python":
        return {"supported": False, "reason": "interpreted language"}
    cwd = pathlib.Path(info["inc_cwd"])
    out_bin = pathlib.Path(info["out_bin"])
    env = os.environ.copy()
    if lang == "go" and info["build_env"].get("GOCACHE"):
        env["GOCACHE"] = info["build_env"]["GOCACHE"]

    samples: list[float] = []
    if lang == "rattle":
        if opt_mode == "release":
            return {"supported": False, "reason": "rattle -O3 rejects --incremental (measured on rattle_dev)"}
        # Use Rattle's native --incremental daemon mode (first rebuild runs immediately, then one line per rebuild).
        src_file = cwd / "src/main.rs"
        base = src_file.read_text(encoding="utf-8")
        argv = rattle_argv(tc, workload, "src/main.rs", out_bin, [])
        argv.insert(2, "--incremental")
        proc = subprocess.Popen(
            argv,
            cwd=str(cwd),
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        try:
            assert proc.stdin and proc.stdout
            # Rattle runs the initial rebuild immediately and writes "ok" / "failed" to stdout.
            first = proc.stdout.readline().strip()
            if first != "ok":
                err = proc.stderr.read() if proc.stderr else ""
                proc.kill()
                return {"supported": True, "ok": False, "error": f"warmup failed: {first!r} {err.strip()[-300:]}"}
            for i in range(rounds):
                src_file.write_text(base + f"// touch {i}\n", encoding="utf-8")
                t0 = time.perf_counter_ns()
                proc.stdin.write("\n")
                proc.stdin.flush()
                line = proc.stdout.readline().strip()
                t1 = time.perf_counter_ns()
                if line != "ok":
                    return {"supported": True, "ok": False, "error": f"round {i} failed: {line!r}"}
                samples.append((t1 - t0) / 1e9)
            proc.stdin.close()
            proc.wait(timeout=10)
        finally:
            src_file.write_text(base, encoding="utf-8")
            if proc.poll() is None:
                proc.kill()
        return {"supported": True, "ok": True, "mode": "rattle --incremental (dev)", "wall_s_samples": samples}

    if lang == "go":
        src_file = cwd / "main.go"
        argv = [tc["bin"], "build", "-trimpath", "-o", str(out_bin), "."]
        mode = "go build (warm GOCACHE)"
    elif lang == "rust":
        src_file = cwd / f"{workload}.rs"
        argv = [tc["bin"], "-C", "opt-level=3", "-C", "lto=fat", "-C", "codegen-units=1", "-o", str(out_bin), str(src_file)]
        mode = "rustc (single-file full rebuild)"
    elif lang == "c":
        src_file = cwd / f"{workload}.c"
        argv = [tc["bin"], "-O3", "-std=c17", "-pthread", "-o", str(out_bin), str(src_file)]
        mode = "gcc (single-file full rebuild)"
    elif lang == "cpp":
        src_file = cwd / f"{workload}.cpp"
        argv = [tc["bin"], "-O3", "-std=c++20", "-pthread", "-o", str(out_bin), str(src_file)]
        mode = "g++ (single-file full rebuild)"
    else:
        return {"supported": False, "reason": "unknown language"}

    base = src_file.read_text(encoding="utf-8")
    try:
        for i in range(rounds):
            src_file.write_text(base + f"// touch {i}\n", encoding="utf-8")
            res = run_measured(argv, cwd=cwd, env=env, timeout_s=180.0)
            if res["exit_code"] != 0 or res["timed_out"]:
                return {"supported": True, "ok": False, "error": res["stderr"][-500:]}
            samples.append(res["wall_s"])
    finally:
        src_file.write_text(base, encoding="utf-8")
    return {"supported": True, "ok": True, "mode": mode, "wall_s_samples": samples}


def validate_output(workload: str, expected: str, actual: str) -> bool:
    exp = expected.strip()
    act = actual.strip()
    if exp == act:
        return True
    if workload == "matmul_f64":
        ep = exp.split()
        ap = act.split()
        if len(ep) != 2 or len(ap) != 2:
            return False
        try:
            for e_s, a_s in zip(ep, ap):
                e_v, a_v = float(e_s), float(a_s)
                if not math.isclose(e_v, a_v, rel_tol=1e-6, abs_tol=1e-4):
                    return False
            return True
        except ValueError:
            return False
    return False


def main() -> None:
    parser = argparse.ArgumentParser(description="Run 6-language benchmark suite.")
    parser.add_argument("--langs", default=",".join(ALL_LANGS), help="Comma-separated languages")
    parser.add_argument("--workloads", default="startup,collatz_sum,csv_quote,sieve_sum,matmul_f64,par_primes")
    parser.add_argument("--sizes", default="small,medium,large")
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--warmup", type=int, default=1)
    parser.add_argument("--threads", default="1,2,4,8")
    parser.add_argument("--par-limit", default=PAR_DEFAULT_LIMIT)
    parser.add_argument("--include-rattle-dev", action="store_true", help="Also compile/measure Rattle without -O3 (labeled rattle_dev)")
    parser.add_argument("--timeout", type=float, default=180.0)
    parser.add_argument("--out", default="", help="Explicit raw JSONL output path")
    parser.add_argument("--quick", action="store_true", help="Run reduced rounds/sizes for smoke check")
    args = parser.parse_args()

    langs = [x.strip() for x in args.langs.split(",") if x.strip()]
    workloads = [x.strip() for x in args.workloads.split(",") if x.strip()]
    sizes = [x.strip() for x in args.sizes.split(",") if x.strip()]
    threads_list = [int(x.strip()) for x in args.threads.split(",") if x.strip()]
    rounds = 3 if args.quick else args.rounds
    if args.quick:
        sizes = ["small", "medium"]
        threads_list = [1, 2, 4]

    toolchains = detect_toolchains(langs)
    ts = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    RESULTS_RAW.mkdir(parents=True, exist_ok=True)
    out_path = pathlib.Path(args.out) if args.out else RESULTS_RAW / f"run_{ts}.jsonl"

    meta = {
        "type": "meta",
        "timestamp_utc": ts,
        "git_head": git_head(),
        "platform": platform.platform(),
        "machine": read_cpu_info(),
        "requested_langs": langs,
        "workloads": workloads,
        "sizes": sizes,
        "threads": threads_list,
        "par_limit": args.par_limit,
        "rounds": rounds,
        "warmup": args.warmup,
        "rss_source": "gnu_time" if GNU_TIME else "wait4_from_python",
        "toolchains": {
            k: {fk: fv for fk, fv in v.items() if fk != "rtis"} for k, v in toolchains.items()
        },
    }

    with out_path.open("w", encoding="utf-8") as log:
        def emit(rec: dict[str, Any]) -> None:
            log.write(json.dumps(rec) + "\n")
            log.flush()

        emit(meta)
        print(f"Writing raw results to {out_path}")
        for lang in langs:
            tc = toolchains[lang]
            print(f"  toolchain {lang:7}: {'OK ' + str(tc.get('version')) if tc['available'] else 'MISSING (' + tc['reason'] + ')'}")

        with tempfile.TemporaryDirectory(prefix="rattle_bench_") as tmp_s:
            tmp = pathlib.Path(tmp_s)
            inputs_dir = tmp / "inputs"
            build_dir = tmp / "builds"
            inputs_dir.mkdir()
            build_dir.mkdir()

            # Pre-generate shared deterministic CSV input files.
            csv_files: dict[str, pathlib.Path] = {}
            if "csv_quote" in workloads:
                for sz in sizes:
                    token = WORKLOADS["csv_quote"][sz][0]
                    nlines = int(token.split(":", 1)[1])
                    p = inputs_dir / f"csv_{nlines}.txt"
                    gen_inputs.generate_csv_inputs(p, nlines, seed=1)
                    csv_files[token] = p

            # Build all requested available language/workload pairs (plus optional rattle_dev).
            built: dict[tuple[str, str], dict[str, Any]] = {}
            run_variants: list[tuple[str, str, str]] = []  # (label, base_lang, opt_mode)
            for lang in langs:
                if not toolchains[lang]["available"]:
                    emit({"type": "toolchain_missing", "lang": lang, "reason": toolchains[lang]["reason"]})
                    continue
                run_variants.append((lang, lang, "release"))
                if lang == "rattle" and args.include_rattle_dev:
                    run_variants.append(("rattle_dev", "rattle", "dev"))

            for label, base_lang, opt_mode in run_variants:
                tc = toolchains[base_lang]
                for wl in workloads:
                    ok, info = compile_workload(base_lang, tc, wl, build_dir, opt_mode=opt_mode)
                    rec: dict[str, Any] = {
                        "type": "build",
                        "lang": label,
                        "base_lang": base_lang,
                        "opt_mode": opt_mode,
                        "workload": wl,
                        "ok": ok,
                        "source_bytes": info["source_bytes"],
                        "binary_bytes": info["binary_bytes"],
                        "stripped_bytes": info["stripped_bytes"],
                        "cold_compile": info["cold_compile"],
                    }
                    if not ok:
                        rec["stderr"] = info["compile_stderr"]
                        emit(rec)
                        print(f"  BUILD FAIL {label}/{wl}: {info['compile_stderr'].splitlines()[-1] if info['compile_stderr'] else 'error'}")
                        continue
                    built[(label, wl)] = info
                    if wl == "collatz_sum":
                        inc = measure_incremental(base_lang, tc, wl, info, rounds=min(rounds, 3), opt_mode=opt_mode)
                        rec["incremental_compile"] = inc
                    emit(rec)
                    cc = info["cold_compile"]["wall_s"] if info["cold_compile"] else None
                    bs = info["binary_bytes"]
                    print(f"  built {label:10} {wl:12} cold={f'{cc:.3f}s' if cc is not None else 'n/a':>7} size={f'{bs:,}B' if bs is not None else 'n/a':>10}")

            # Run startup workload.
            if "startup" in workloads:
                for label, _, _ in run_variants:
                    info = built.get((label, "startup"))
                    if not info:
                        continue
                    argv = info["run_argv"]
                    for _ in range(args.warmup):
                        run_measured(argv, timeout_s=args.timeout)
                    for trial in range(rounds):
                        res = run_measured(argv, timeout_s=args.timeout)
                        ok = res["exit_code"] == 0 and res["stdout"].strip() == "ok"
                        emit({
                            "type": "run",
                            "lang": label,
                            "workload": "startup",
                            "size": "trivial",
                            "threads": 1,
                            "trial": trial,
                            "ok": ok,
                            "validated": ok,
                            **{k: res[k] for k in ("wall_s", "user_s", "sys_s", "cpu_s", "peak_rss_kib", "minor_faults", "major_faults", "nvcsw", "nivcsw", "exit_code", "timed_out")},
                        })

            # Run main workloads across sizes.
            for wl in workloads:
                if wl not in WORKLOADS:
                    continue
                for sz in sizes:
                    raw_args = WORKLOADS[wl][sz]
                    resolved_args = [str(csv_files[a]) if a in csv_files else a for a in raw_args]
                    expected: str | None = None
                    ref_lang: str | None = None
                    for label, _, _ in run_variants:
                        info = built.get((label, wl))
                        if not info:
                            continue
                        argv = [*info["run_argv"], *resolved_args]
                        for _ in range(args.warmup):
                            wres = run_measured(argv, timeout_s=args.timeout)
                            if wres["exit_code"] == 0 and not wres["timed_out"] and expected is None:
                                expected = wres["stdout"].strip()
                                ref_lang = label
                        times = []
                        for trial in range(rounds):
                            res = run_measured(argv, timeout_s=args.timeout)
                            run_ok = res["exit_code"] == 0 and not res["timed_out"]
                            if run_ok and expected is None:
                                expected = res["stdout"].strip()
                                ref_lang = label
                            validated = run_ok and expected is not None and validate_output(wl, expected, res["stdout"])
                            emit({
                                "type": "run",
                                "lang": label,
                                "workload": wl,
                                "size": sz,
                                "threads": 1,
                                "trial": trial,
                                "ok": run_ok,
                                "validated": validated,
                                "ref_lang": ref_lang,
                                "output": res["stdout"].strip(),
                                "expected": expected if not validated else None,
                                **{k: res[k] for k in ("wall_s", "user_s", "sys_s", "cpu_s", "peak_rss_kib", "minor_faults", "major_faults", "nvcsw", "nivcsw", "exit_code", "timed_out")},
                            })
                            times.append(res["wall_s"])
                        med = sorted(times)[len(times) // 2]
                        print(f"  run {label:10} {wl:12} {sz:6} med={med:.4f}s ref={ref_lang}")

            # Run multithreaded scaling workload.
            if "par_primes" in workloads:
                for t in threads_list:
                    expected = None
                    ref_lang = None
                    for label, _, _ in run_variants:
                        if label == "rattle_dev":
                            continue
                        info = built.get((label, "par_primes"))
                        if not info:
                            continue
                        argv = [*info["run_argv"], args.par_limit, str(t)]
                        for _ in range(args.warmup):
                            wres = run_measured(argv, timeout_s=args.timeout)
                            if wres["exit_code"] == 0 and not wres["timed_out"] and expected is None:
                                expected = wres["stdout"].strip()
                                ref_lang = label
                        times = []
                        for trial in range(rounds):
                            res = run_measured(argv, timeout_s=args.timeout)
                            run_ok = res["exit_code"] == 0 and not res["timed_out"]
                            if run_ok and expected is None:
                                expected = res["stdout"].strip()
                                ref_lang = label
                            validated = run_ok and expected is not None and validate_output("par_primes", expected, res["stdout"])
                            emit({
                                "type": "run",
                                "lang": label,
                                "workload": "par_primes",
                                "size": f"N={args.par_limit}",
                                "threads": t,
                                "trial": trial,
                                "ok": run_ok,
                                "validated": validated,
                                "ref_lang": ref_lang,
                                "output": res["stdout"].strip(),
                                **{k: res[k] for k in ("wall_s", "user_s", "sys_s", "cpu_s", "peak_rss_kib", "minor_faults", "major_faults", "nvcsw", "nivcsw", "exit_code", "timed_out")},
                            })
                            times.append(res["wall_s"])
                        med = sorted(times)[len(times) // 2]
                        print(f"  par {label:10} T={t:<2} med={med:.4f}s")

    print(f"Done. Raw log: {out_path}")


if __name__ == "__main__":
    main()
