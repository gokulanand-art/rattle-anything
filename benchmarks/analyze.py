#!/usr/bin/env python3
"""Analyze raw benchmark JSONL logs into CSV tables, pure-SVG charts, and a Markdown report.

Usage:
  python3 benchmarks/analyze.py benchmarks/results/raw/run_*.jsonl
  python3 benchmarks/analyze.py --latest
  python3 benchmarks/analyze.py benchmarks/results/raw/run_20261220T122928Z.jsonl \
      --out benchmarks/results/snap-go-python --environment "Snap sandbox" --langs go,python

One report is about one log: runs of different environments are never put into one table.
"""

from __future__ import annotations

import argparse
import csv
import html
import json
import pathlib
import statistics
from collections import defaultdict
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parent
RESULTS = ROOT / "results"
RAW_DIR = RESULTS / "raw"

LANG_ORDER = ["rattle", "rattle_dev", "rust", "c", "cpp", "go", "python"]
LANG_COLORS = {
    "rattle": "#D97706",
    "rattle_dev": "#F59E0B",
    "rust": "#B45309",
    "c": "#2563EB",
    "cpp": "#4F46E5",
    "go": "#0891B2",
    "python": "#16A34A",
}
LANG_LABEL = {
    "rattle": "Rattle (-O3)",
    "rattle_dev": "Rattle (dev)",
    "rust": "Rust (-O3 LTO)",
    "c": "C (-O3)",
    "cpp": "C++ (-O3)",
    "go": "Go",
    "python": "Python 3",
}

LANG_NAME = {"rattle": "Rattle", "rattle_dev": "Rattle (dev)", "rust": "Rust", "c": "C", "cpp": "C++", "go": "Go", "python": "Python"}


def quantile(xs: list[float], q: float) -> float:
    s = sorted(xs)
    if not s:
        return 0.0
    if len(s) == 1:
        return s[0]
    pos = (len(s) - 1) * q
    lo = int(pos)
    hi = min(lo + 1, len(s) - 1)
    frac = pos - lo
    return s[lo] * (1.0 - frac) + s[hi] * frac


def stats(xs: list[float]) -> dict[str, float]:
    if not xs:
        return {"median": 0.0, "min": 0.0, "max": 0.0, "iqr": 0.0, "n": 0}
    return {
        "median": statistics.median(xs),
        "min": min(xs),
        "max": max(xs),
        "iqr": quantile(xs, 0.75) - quantile(xs, 0.25),
        "n": len(xs),
    }


def fmt_bytes(b: int | None) -> str:
    if b is None:
        return "n/a"
    if b >= 1_048_576:
        return f"{b / 1_048_576:.2f} MiB"
    if b >= 1024:
        return f"{b / 1024:.1f} KiB"
    return f"{b} B"


def rss_cell(kib: float) -> str:
    return f"{kib / 1024:.2f}" if kib else "not measured (0)"


def svg_bar_chart(
    title: str,
    subtitle: str,
    unit: str,
    groups: list[tuple[str, list[tuple[str, float]]]],
    out_path: pathlib.Path,
) -> None:
    """Render a crisp grouped horizontal/vertical SVG bar chart using pure Python."""
    width = 880
    bar_h = 22
    gap_in_group = 6
    gap_between_groups = 24
    left_pad = 175
    right_pad = 130
    top_pad = 72
    bottom_pad = 40
    plot_w = width - left_pad - right_pad

    max_val = max((v for _, bars in groups for _, v in bars), default=1.0)
    if max_val <= 0:
        max_val = 1.0

    total_h = top_pad + bottom_pad
    for _, bars in groups:
        total_h += len(bars) * (bar_h + gap_in_group) + gap_between_groups

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{total_h}" viewBox="0 0 {width} {total_h}" font-family="ui-sans-serif, system-ui, -apple-system, sans-serif">',
        f'<rect width="{width}" height="{total_h}" fill="#FFFFFF"/>',
        f'<text x="24" y="32" font-size="18" font-weight="700" fill="#111827">{html.escape(title)}</text>',
        f'<text x="24" y="52" font-size="12" fill="#4B5563">{html.escape(subtitle)}</text>',
    ]
    # Grid lines
    for i in range(5):
        x = left_pad + (plot_w * i) / 4.0
        val = (max_val * i) / 4.0
        lines.append(f'<line x1="{x:.1f}" y1="{top_pad - 8}" x2="{x:.1f}" y2="{total_h - bottom_pad}" stroke="#E5E7EB" stroke-width="1"/>')
        lines.append(f'<text x="{x:.1f}" y="{total_h - 16}" font-size="11" text-anchor="middle" fill="#6B7280">{val:.3g} {html.escape(unit)}</text>')

    y = top_pad
    for gname, bars in groups:
        lines.append(f'<text x="24" y="{y + 15}" font-size="13" font-weight="600" fill="#1F2937">{html.escape(gname)}</text>')
        for lang, val in bars:
            w = max(2.0, (val / max_val) * plot_w) if val > 0 else 0.0
            color = LANG_COLORS.get(lang, "#6B7280")
            lbl = LANG_LABEL.get(lang, lang)
            lines.append(f'<text x="{left_pad - 10}" y="{y + 15}" font-size="11" text-anchor="end" fill="#374151">{html.escape(lbl)}</text>')
            lines.append(f'<rect x="{left_pad}" y="{y}" width="{w:.1f}" height="{bar_h}" rx="3" fill="{color}"/>')
            lines.append(f'<text x="{left_pad + w + 8:.1f}" y="{y + 15}" font-size="11" fill="#111827">{val:.4g} {html.escape(unit)}</text>')
            y += bar_h + gap_in_group
        y += gap_between_groups

    lines.append("</svg>")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def svg_line_chart(
    title: str,
    subtitle: str,
    x_labels: list[str],
    series: list[tuple[str, list[float | None]]],
    y_unit: str,
    out_path: pathlib.Path,
) -> None:
    width, height = 880, 420
    left, right, top, bottom = 78, 170, 74, 54
    pw, ph = width - left - right, height - top - bottom
    vals = [v for _, pts in series for v in pts if v is not None]
    max_y = max(vals, default=1.0) * 1.12
    if max_y <= 0:
        max_y = 1.0
    n = max(len(x_labels), 2)

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="ui-sans-serif, system-ui, -apple-system, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="#FFFFFF"/>',
        f'<text x="24" y="32" font-size="18" font-weight="700" fill="#111827">{html.escape(title)}</text>',
        f'<text x="24" y="52" font-size="12" fill="#4B5563">{html.escape(subtitle)}</text>',
    ]
    for i in range(5):
        y = top + ph - (ph * i) / 4.0
        val = (max_y * i) / 4.0
        lines.append(f'<line x1="{left}" y1="{y:.1f}" x2="{left + pw}" y2="{y:.1f}" stroke="#E5E7EB"/>')
        lines.append(f'<text x="{left - 8}" y="{y + 4:.1f}" font-size="11" text-anchor="end" fill="#6B7280">{val:.2g}{html.escape(y_unit)}</text>')
    for idx, xl in enumerate(x_labels):
        x = left + (pw * idx) / (n - 1) if len(x_labels) > 1 else left + pw / 2
        lines.append(f'<text x="{x:.1f}" y="{top + ph + 22}" font-size="12" text-anchor="middle" fill="#374151">{html.escape(xl)}</text>')

    ly = top + 12
    for lang, pts in series:
        color = LANG_COLORS.get(lang, "#6B7280")
        lbl = LANG_LABEL.get(lang, lang)
        coords = []
        for idx, v in enumerate(pts):
            if v is None:
                continue
            x = left + (pw * idx) / (n - 1) if len(x_labels) > 1 else left + pw / 2
            y = top + ph - (v / max_y) * ph
            coords.append((x, y, v))
        if len(coords) >= 2:
            d = " ".join(f"{'M' if i == 0 else 'L'}{x:.1f},{y:.1f}" for i, (x, y, _) in enumerate(coords))
            lines.append(f'<path d="{d}" fill="none" stroke="{color}" stroke-width="2.5"/>')
        for x, y, v in coords:
            lines.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="4" fill="{color}"/>')
            lines.append(f'<text x="{x:.1f}" y="{y - 8:.1f}" font-size="10" text-anchor="middle" fill="#111827">{v:.2f}{html.escape(y_unit)}</text>')
        lines.append(f'<rect x="{left + pw + 18}" y="{ly - 9}" width="12" height="12" rx="2" fill="{color}"/>')
        lines.append(f'<text x="{left + pw + 36}" y="{ly + 1}" font-size="12" fill="#1F2937">{html.escape(lbl)}</text>')
        ly += 22

    lines.append("</svg>")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("files", nargs="*", help="Raw JSONL files to analyze")
    parser.add_argument("--latest", action="store_true", help="Analyze the latest raw JSONL file")
    parser.add_argument("--out", default=str(RESULTS), help="Folder for csv/, charts/ and REPORT.md")
    parser.add_argument("--environment", default="host shell", help="Where the log was made, for the report's title")
    parser.add_argument("--langs", default="", help="Languages the run was meant to measure; others go unlisted")
    args = parser.parse_args()
    out = pathlib.Path(args.out).resolve()
    csv_dir, chart_dir, report_path = out / "csv", out / "charts", out / "REPORT.md"
    shown = out.relative_to(ROOT.parent) if out.is_relative_to(ROOT.parent) else out
    wanted = [x.strip() for x in args.langs.split(",") if x.strip()] or LANG_ORDER

    paths = [pathlib.Path(f) for f in args.files]
    if args.latest or not paths:
        all_raw = sorted(RAW_DIR.glob("run_*.jsonl"))
        if not all_raw:
            raise SystemExit("No raw benchmark logs found in benchmarks/results/raw/")
        paths = [all_raw[-1]]
    if len(paths) != 1:
        raise SystemExit("One log at a time: runs of different environments do not belong into one table")

    meta: dict[str, Any] = {}
    missing_langs: dict[str, str] = {}
    builds: dict[tuple[str, str], dict[str, Any]] = {}
    runs: dict[tuple[str, str, str, int], list[dict[str, Any]]] = defaultdict(list)

    for p in paths:
        for line in p.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            rec = json.loads(line)
            t = rec.get("type")
            if t == "meta":
                meta = rec
            elif t == "toolchain_missing":
                missing_langs[rec["lang"]] = rec["reason"]
            elif t == "build":
                builds[(rec["lang"], rec["workload"])] = rec
            elif t == "run":
                runs[(rec["lang"], rec["workload"], rec["size"], rec["threads"])].append(rec)

    csv_dir.mkdir(parents=True, exist_ok=True)
    chart_dir.mkdir(parents=True, exist_ok=True)

    # 1. summary.csv
    summary_rows: list[dict[str, Any]] = []
    for (lang, wl, sz, thr), trials in sorted(runs.items()):
        ok_trials = [r for r in trials if r["ok"]]
        val_trials = [r for r in trials if r["validated"]]
        ws = stats([r["wall_s"] for r in ok_trials])
        cs = stats([r["cpu_s"] for r in ok_trials])
        ms = stats([r["peak_rss_kib"] for r in ok_trials])
        mf = stats([r["minor_faults"] for r in ok_trials])
        summary_rows.append({
            "lang": lang,
            "workload": wl,
            "size": sz,
            "threads": thr,
            "trials": len(trials),
            "ok": len(ok_trials),
            "validated": len(val_trials),
            "wall_median_s": round(ws["median"], 6),
            "wall_min_s": round(ws["min"], 6),
            "wall_max_s": round(ws["max"], 6),
            "wall_iqr_s": round(ws["iqr"], 6),
            "cpu_median_s": round(cs["median"], 6),
            "peak_rss_median_kib": round(ms["median"], 1),
            "minor_faults_median": round(mf["median"], 1),
        })

    with (csv_dir / "summary.csv").open("w", newline="", encoding="utf-8") as fh:
        if summary_rows:
            w = csv.DictWriter(fh, fieldnames=list(summary_rows[0].keys()))
            w.writeheader()
            w.writerows(summary_rows)

    # 2. compile.csv
    compile_rows: list[dict[str, Any]] = []
    for (lang, wl), b in sorted(builds.items()):
        cc = b.get("cold_compile") or {}
        inc = b.get("incremental_compile") or {}
        inc_med = statistics.median(inc["wall_s_samples"]) if inc.get("ok") and inc.get("wall_s_samples") else None
        compile_rows.append({
            "lang": lang,
            "workload": wl,
            "ok": b["ok"],
            "opt_mode": b.get("opt_mode"),
            "cold_wall_s": round(cc["wall_s"], 6) if cc.get("wall_s") is not None else "",
            "cold_cpu_s": round(cc["cpu_s"], 6) if cc.get("cpu_s") is not None else "",
            "cold_peak_rss_kib": cc.get("peak_rss_kib", ""),
            "inc_mode": inc.get("mode", ""),
            "inc_median_s": round(inc_med, 6) if inc_med is not None else "",
            "source_bytes": b.get("source_bytes", ""),
            "binary_bytes": b.get("binary_bytes") if b.get("binary_bytes") is not None else "",
            "stripped_bytes": b.get("stripped_bytes") if b.get("stripped_bytes") is not None else "",
        })

    with (csv_dir / "compile.csv").open("w", newline="", encoding="utf-8") as fh:
        if compile_rows:
            w = csv.DictWriter(fh, fieldnames=list(compile_rows[0].keys()))
            w.writeheader()
            w.writerows(compile_rows)

    # 3. parallel.csv
    par_by_lang: dict[str, dict[int, float]] = defaultdict(dict)
    for row in summary_rows:
        if row["workload"] == "par_primes" and row["ok"] > 0:
            par_by_lang[row["lang"]][row["threads"]] = row["wall_median_s"]
    par_rows: list[dict[str, Any]] = []
    for lang in [l for l in LANG_ORDER if l in par_by_lang]:
        t1 = par_by_lang[lang].get(1)
        for t in sorted(par_by_lang[lang]):
            med = par_by_lang[lang][t]
            speedup = (t1 / med) if (t1 and med > 0) else None
            par_rows.append({
                "lang": lang,
                "threads": t,
                "wall_median_s": round(med, 6),
                "speedup_vs_1t": round(speedup, 3) if speedup is not None else "",
                "efficiency_pct": round((speedup / t) * 100.0, 1) if speedup is not None else "",
            })
    with (csv_dir / "parallel.csv").open("w", newline="", encoding="utf-8") as fh:
        if par_rows:
            w = csv.DictWriter(fh, fieldnames=list(par_rows[0].keys()))
            w.writeheader()
            w.writerows(par_rows)

    present_langs = [l for l in LANG_ORDER if any(r["lang"] == l for r in summary_rows)]
    index = {(r["lang"], r["workload"], r["size"], r["threads"]): r for r in summary_rows}

    # Charts
    medium_groups = []
    rss_groups = []
    for wl in ["collatz_sum", "csv_quote", "sieve_sum", "matmul_f64"]:
        bars_t = [(l, index[(l, wl, "medium", 1)]["wall_median_s"] * 1000.0) for l in present_langs if (l, wl, "medium", 1) in index]
        bars_m = [(l, index[(l, wl, "medium", 1)]["peak_rss_median_kib"] / 1024.0) for l in present_langs if (l, wl, "medium", 1) in index]
        if bars_t:
            medium_groups.append((f"{wl} (medium)", bars_t))
        if bars_m:
            rss_groups.append((f"{wl} (medium)", bars_m))
    if medium_groups:
        svg_bar_chart(
            "Median Execution Time — Medium Workloads (lower is better)",
            f"Raw log(s): {', '.join(p.name for p in paths)} | Measured languages: {', '.join(present_langs)}",
            "ms",
            medium_groups,
            chart_dir / "runtime_medium.svg",
        )
    if rss_groups:
        svg_bar_chart(
            "Median Peak RSS — Medium Workloads (lower is better)",
            ("Maximum resident set by GNU time | 0 is what it printed, not a measurement of no memory"
             if meta.get("rss_source") == "gnu_time"
             else "ru_maxrss by os.wait4() | has a floor of the harness's own ~26.5 MiB"),
            "MiB",
            rss_groups,
            chart_dir / "peak_rss_medium.svg",
        )

    startup_bars = [(l, index[(l, "startup", "trivial", 1)]["wall_median_s"] * 1000.0) for l in present_langs if (l, "startup", "trivial", 1) in index]
    if startup_bars:
        svg_bar_chart(
            "Startup Time — Minimal 'ok' Program (lower is better)",
            "Whole-process wall time, seen by polling every 1 ms: differences of 1-2 ms mean nothing",
            "ms",
            [("startup", startup_bars)],
            chart_dir / "startup_time.svg",
        )

    cold_bars = []
    size_bars = []
    for l in present_langs:
        b = builds.get((l, "collatz_sum"))
        if b and b.get("ok"):
            if b.get("cold_compile"):
                cold_bars.append((l, b["cold_compile"]["wall_s"] * 1000.0))
            if b.get("binary_bytes") is not None:
                size_bars.append((l, b["binary_bytes"] / 1024.0))
    if cold_bars:
        svg_bar_chart(
            "Cold Compilation Time — collatz_sum (lower is better)",
            "Release flags per language; Python is interpreted (omitted)",
            "ms",
            [("collatz_sum", cold_bars)],
            chart_dir / "compile_cold.svg",
        )
    if size_bars:
        svg_bar_chart(
            "Unstripped Executable Size — collatz_sum (lower is better)",
            "Raw ELF binary bytes; stripped sizes reported in CSV and report table",
            "KiB",
            [("collatz_sum", size_bars)],
            chart_dir / "binary_size.svg",
        )

    if par_by_lang:
        all_threads = sorted({t for d in par_by_lang.values() for t in d})
        series = []
        for l in present_langs:
            if l not in par_by_lang or 1 not in par_by_lang[l]:
                continue
            t1 = par_by_lang[l][1]
            pts = [t1 / par_by_lang[l][t] if t in par_by_lang[l] and par_by_lang[l][t] > 0 else None for t in all_threads]
            series.append((l, pts))
        if series:
            svg_line_chart(
                "Multithreaded Scaling — par_primes (higher is better)",
                f"Speedup vs 1 thread for N={meta.get('par_limit', '400000')} (Python uses ThreadPoolExecutor under GIL)",
                [f"{t}T" for t in all_threads],
                series,
                "x",
                chart_dir / "parallel_scaling.svg",
            )

    # Generate REPORT.md
    mach = meta.get("machine", {})
    measured = [LANG_NAME[l] for l in LANG_ORDER if l in present_langs and l != "rattle_dev"]
    absent = [LANG_NAME[l] for l in LANG_ORDER if l not in present_langs and l != "rattle_dev"]
    mem_gib = f"{mach['mem_total_kib'] / 1048576:.1f} GiB" if mach.get("mem_total_kib") else "unknown"
    rss_src = meta.get("rss_source", "wait4_from_python")
    report = [
        f"# Benchmark report: {', '.join(measured)} ({args.environment})",
        "",
        f"Made by `benchmarks/analyze.py` from one raw log. It covers {len(measured)} languages"
        + (f", and **not** {', '.join(absent)}: see *Toolchains*." if absent else "."),
        "It says how a few small programs ran on one machine on one day, and not which language is faster.",
        "Runs of other environments have reports of their own, and their numbers cannot be compared with these.",
        "",
        "## Environment & Methodology",
        "",
        f"- **Raw log(s)**: {', '.join(f'`{p.name}`' for p in paths)}",
        f"- **Git HEAD**: `{meta.get('git_head', 'unknown')}`",
        f"- **Timestamp (UTC)**: `{meta.get('timestamp_utc', 'unknown')}`",
        f"- **Platform**: `{meta.get('platform', 'unknown')}`",
        f"- **CPU**: `{mach.get('model', 'unknown')}` ({mach.get('logical_cpus', '?')} logical CPUs)",
        f"- **RAM**: `{mem_gib}` (loadavg at start: `{mach.get('loadavg', 'unknown')}`)",
        f"- **Trials**: `{meta.get('rounds', '?')}` measured rounds after `{meta.get('warmup', '?')}` warmup run(s)",
        "- **Wall time**: by the harness, around the whole process"
        + (" and the GNU `time` that starts it" if rss_src == "gnu_time" else "")
        + ", polling for its end every 1 ms",
        f"- **CPU time, peak RSS, page faults**: `{rss_src}`"
        + (" (CPU time in steps of 10 ms)" if rss_src == "gnu_time" else ""),
        "",
        "### Toolchains",
        "",
        "| Language | Status | Version | Compiler / Runtime Flags |",
        "| --- | --- | --- | --- |",
    ]
    for lang in LANG_ORDER:
        tc = meta.get("toolchains", {}).get(lang)
        if lang not in wanted:
            continue
        if not tc:
            if lang == "rattle_dev":
                continue
            report.append(f"| {LANG_LABEL.get(lang, lang)} | **NOT REQUESTED / PENDING** | — | — |")
        elif lang not in present_langs:
            report.append(f"| {LANG_LABEL.get(lang, lang)} | **NOT MEASURED** | — | {tc.get('reason', 'its programs did not build')} |")
        elif tc.get("available"):
            report.append(f"| {LANG_LABEL.get(lang, lang)} | measured | `{tc.get('version', 'unknown')}` | `{tc.get('flags', '')}` |")
        else:
            report.append(f"| {LANG_LABEL.get(lang, lang)} | **MISSING / BLOCKED** | — | {tc.get('reason', 'unavailable')} |")

    missing_langs = {k: v for k, v in missing_langs.items() if k in wanted}
    if missing_langs:
        report.extend([
            "",
            "> [!WARNING]",
            "> Some requested languages were unavailable in this environment and are **not** included in the charts:",
            "> " + ", ".join(f"`{k}` ({v})" for k, v in sorted(missing_langs.items())),
        ])

    # Build/compile failures
    failed_builds = [b for b in builds.values() if not b["ok"] and b["lang"] in wanted]
    if failed_builds:
        report.extend(["", "### Compilation Failures", ""])
        for b in failed_builds:
            last = (b.get("stderr") or "").strip().splitlines()[-1:] or ["unknown error"]
            report.append(f"- `{b['lang']}/{b['workload']}`: `{last[0]}`")

    # Execution summary (medium)
    report.extend([
        "",
        "## Execution Time, Peak RSS & Allocation Behavior (Medium)",
        "",
        "Values show **median** with `[min–max]` range across trials.",
        "",
    ])
    if rss_src == "wait4_from_python":
        report.extend([
            "> [!NOTE]",
            "> Peak RSS in this run was collected via `os.wait4()` from the Python runner (because `/usr/bin/time` was unavailable in Snap confinement). On Linux, `fork()` inherits the parent Python process's RSS high-water mark (~26.5 MiB), so smaller processes show a floor. Compare **minor page faults** for allocation differences in this run, and run on the host shell (with `/usr/bin/time`) for true per-process peak RSS.",
            "",
        ])
    report.extend([
        "| Workload | Language | Wall (ms) | CPU (ms) | Peak RSS (MiB) | Minor Faults | Validated |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ])
    for wl in ["startup", "collatz_sum", "csv_quote", "sieve_sum", "matmul_f64"]:
        sz = "trivial" if wl == "startup" else "medium"
        for lang in present_langs:
            r = index.get((lang, wl, sz, 1))
            if not r:
                continue
            report.append(
                f"| `{wl}` | {LANG_LABEL.get(lang, lang)} | "
                f"{r['wall_median_s']*1000:.2f} [{r['wall_min_s']*1000:.2f}–{r['wall_max_s']*1000:.2f}] | "
                f"{r['cpu_median_s']*1000:.2f} | {rss_cell(r['peak_rss_median_kib'])} | "
                f"{r['minor_faults_median']:.0f} | {r['validated']}/{r['trials']} |"
            )

    # Size scaling
    report.extend([
        "",
        "## Workload Size Scaling (Median Wall Time, ms)",
        "",
        "| Workload | Language | Small | Medium | Large |",
        "| --- | --- | --- | --- | --- |",
    ])
    for wl in ["collatz_sum", "csv_quote", "sieve_sum", "matmul_f64"]:
        for lang in present_langs:
            cells = []
            has_any = False
            for sz in ["small", "medium", "large"]:
                r = index.get((lang, wl, sz, 1))
                if r:
                    cells.append(f"{r['wall_median_s']*1000:.2f}")
                    has_any = True
                else:
                    cells.append("—")
            if has_any:
                report.append(f"| `{wl}` | {LANG_LABEL.get(lang, lang)} | {' | '.join(cells)} |")

    # Compile & binary size
    report.extend([
        "",
        "## Compilation Time & Executable Size (`collatz_sum`)",
        "",
        "The rebuild follows an edit that only adds a **comment** at the end of the file. It says nothing about a change",
        "of the program: no incremental rebuild of changed code was measured.",
        "",
        "| Language | Cold Compile (ms) | Comment-Only Rebuild Mode | Comment-Only Rebuild, Median (ms) | Raw Size | Stripped Size | Source |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ])
    for lang in present_langs:
        b = builds.get((lang, "collatz_sum"))
        if not b or not b["ok"]:
            continue
        cc = b.get("cold_compile")
        cc_s = f"{cc['wall_s']*1000:.1f}" if cc else "n/a (interpreted)"
        inc = b.get("incremental_compile") or {}
        if inc.get("ok") and inc.get("wall_s_samples"):
            inc_mode = inc.get("mode", "")
            inc_s = f"{statistics.median(inc['wall_s_samples'])*1000:.2g}" if statistics.median(inc['wall_s_samples']) < 0.001 else f"{statistics.median(inc['wall_s_samples'])*1000:.1f}"
        elif inc.get("supported") is False:
            inc_mode = inc.get("reason", "n/a")
            inc_s = "n/a"
        else:
            inc_mode = inc.get("mode", "not measured")
            inc_s = "failed/n/a"
        report.append(
            f"| {LANG_LABEL.get(lang, lang)} | {cc_s} | {inc_mode} | {inc_s} | "
            f"{fmt_bytes(b.get('binary_bytes'))} | {fmt_bytes(b.get('stripped_bytes'))} | {fmt_bytes(b.get('source_bytes'))} |"
        )

    # Multithreaded scaling
    if par_rows:
        report.extend([
            "",
            f"## Multithreaded Scaling (`par_primes`, N={meta.get('par_limit', '400000')})",
            "",
            "| Language | Threads | Median Wall (ms) | Speedup vs 1T | Efficiency (%) |",
            "| --- | --- | --- | --- | --- |",
        ])
        for pr in par_rows:
            sp = f"{pr['speedup_vs_1t']:.2f}x" if pr["speedup_vs_1t"] != "" else "—"
            ef = f"{pr['efficiency_pct']:.1f}%" if pr["efficiency_pct"] != "" else "—"
            report.append(
                f"| {LANG_LABEL.get(pr['lang'], pr['lang'])} | {pr['threads']} | "
                f"{pr['wall_median_s']*1000:.2f} | {sp} | {ef} |"
            )

    report.extend([
        "",
        "## Generated Artifacts",
        "",
        f"- CSV tables: `{shown}/csv/summary.csv`, `compile.csv`, `parallel.csv`",
        f"- Charts: `{shown}/charts/*.svg`",
        "- Raw log: " + ", ".join(f"`benchmarks/results/raw/{p.name}`" for p in paths),
        "",
        "## Caveats & Limitations",
        "",
        "- One machine, one day, small programs. These numbers do not show that a language is faster than another in general.",
        "- The harness looks every 1 ms whether a process has ended, so wall times come in steps of about 1.1 ms. Rows of a few milliseconds (`startup`, `matmul_f64` small and medium, `par_primes` at 8 threads) cannot be told apart.",
        "- Whole-program wall time includes process startup and I/O.",
    ])
    if rss_src == "gnu_time":
        report.append("- GNU `time` reads CPU time in steps of 10 ms: a CPU time of 0.00 means less than that.")
    else:
        report.append("- Peak RSS has a floor of about 26.5 MiB, which is the harness's own: it does not show what Go or a small Python program needs.")
    if rss_src == "gnu_time" and {"rattle", "rattle_dev"} & set(present_langs):
        report.append("- For `startup`, `collatz_sum` and `par_primes`, GNU `time` reports a peak RSS of 0 for Rattle's programs. No process needs no memory: read it as *not measured*. Why it happens was not established. It is not that they end too soon, since runs of 150 ms show it too. Their minor page faults were counted.")
    if any((b.get("incremental_compile") or {}).get("ok") for b in builds.values()):
        report.append("- The rebuild test is comment-only. " + ("Rattle answers it in well under a millisecond because nothing that it compiles has changed, and `-O3` refuses `--incremental` altogether, so that number belongs to unoptimized builds. " if "rattle_dev" in present_langs else "") + "Incremental compilation of changed code is **not verified**.")
    if "rattle" in present_langs:
        report.extend([
            "- **No proof**: every Rattle program here was compiled with `--unproved`. These times are not about proved executables, and the proofs in `reports/native-ci/` are not about these programs.",
            "- Rattle's cold build links prebuilt interfaces of its standard library, as Rust's and Go's link theirs. Building Rattle's compiler itself takes hours and is left out.",
            "- Rattle checks overflow, division by zero and bounds while running. C and C++ do not, and Rust's release builds check no overflow.",
            "- `csv_quote` reads the whole file in Rust and Rattle, and line by line in the others, which shows in peak RSS.",
        ])
    if "python" in present_langs:
        report.append("- Python's `par_primes` uses threads under the GIL, which do not spread work over cores.")
    report.append("")

    report_path.write_text("\n".join(report), encoding="utf-8")
    print(f"Wrote {csv_dir}/summary.csv, compile.csv, parallel.csv")
    print(f"Wrote charts in {chart_dir}/")
    print(f"Wrote {report_path}")


if __name__ == "__main__":
    main()
