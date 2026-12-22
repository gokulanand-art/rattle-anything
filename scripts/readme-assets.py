#!/usr/bin/env python3
"""Draws the figures in docs/assets/, once for a light page and once for a dark one.

  python3 scripts/readme-assets.py          # write them
  python3 scripts/readme-assets.py --check  # or say which are not what the sources give

Every measurement comes from benchmarks/results/**/csv, the proofs and refusals from reports/native-ci, the tools
from docs/MCP.md, and the runs from the raw log. The counts in COUNTED were printed by the checks that it names.
"""

import csv
import json
import re
import sys
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs/assets"
RESULTS = ROOT / "benchmarks/results"
NATIVE = ROOT / "reports/native-ci/working-tree-20261220.json"
HOST_LOG = RESULTS / "raw/run_20261220T130518Z.jsonl"

# By `cargo test --locked` and scripts/mcp-client.py, in the workflow run that README.md links to.
COUNTED = {"tests": 127, "prompts": 7, "resources": 37, "templates": 8, "read_only": 10}

THEMES = {
    "light": dict(bg="#ffffff", panel="#f6f8fa", line="#d0d7de", grid="#e6e9ed", ink="#191919", soft="#59636e",
                  blue="#257de0", orange="#f47230", aqua="#00b894", gray="#8c959f"),
    "dark": dict(bg="#0d1117", panel="#161b22", line="#30363d", grid="#21262d", ink="#efefef", soft="#9aa4af",
                 blue="#338ced", orange="#e76624", aqua="#00a888", gray="#6e7681"),
}
SANS = "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'Noto Sans', Helvetica, Arial, sans-serif"
MONO = "ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', monospace"
WIDTH = 860


class Svg:
    def __init__(self, theme, height, title, text):
        self.c, self.height, self.title, self.about, self.parts = THEMES[theme], height, title, text, []

    def add(self, part):
        self.parts.append(part)

    def box(self, x, y, w, h, fill="panel", line="line", r=8, dash=False):
        dash = ' stroke-dasharray="5 4"' if dash else ""
        self.add(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{self.c[fill]}" '
                 f'stroke="{self.c[line]}"{dash}/>')

    def rect(self, x, y, w, h, fill, r=0):
        self.add(f'<rect x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="{r}" fill="{self.c[fill]}"/>')

    def text(self, x, y, text, size=14, ink="ink", weight=400, anchor="start", mono=False):
        family = ' font-family="' + MONO + '"' if mono else ""
        self.add(f'<text x="{x:g}" y="{y:g}" font-size="{size}" font-weight="{weight}" fill="{self.c[ink]}" '
                 f'text-anchor="{anchor}"{family}>{escape(text)}</text>')

    def line(self, x1, y1, x2, y2, ink="soft", width=1.5, start=False, end=False):
        marks = (' marker-start="url(#a)"' if start else "") + (' marker-end="url(#a)"' if end else "")
        self.add(f'<line x1="{x1:g}" y1="{y1:g}" x2="{x2:g}" y2="{y2:g}" stroke="{self.c[ink]}" '
                 f'stroke-width="{width}"{marks}/>')

    def path(self, d):
        self.add(f'<path d="{d}" fill="none" stroke="{self.c["soft"]}" stroke-width="1.5" marker-end="url(#a)"/>')

    def card(self, x, y, w, h, head, lines, accent=None, dash=False, size=13):
        self.box(x, y, w, h, fill="bg", dash=dash)
        if accent:
            self.rect(x + 12, y + 14, 4, 16, accent, 2)
        self.text(x + (24 if accent else 14), y + 27, head, 15, weight=600)
        for i, line in enumerate(lines):
            self.text(x + 14, y + 49 + i * 18, line, size, "soft")

    def done(self):
        c = self.c
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {self.height}" width="{WIDTH}" '
            f'height="{self.height}" role="img" aria-labelledby="t d" font-family="{SANS}">\n'
            f'<title id="t">{escape(self.title)}</title>\n<desc id="d">{escape(self.about)}</desc>\n'
            '<defs><marker id="a" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" '
            f'orient="auto-start-reverse"><path d="M0 0L8 4L0 8z" fill="{c["soft"]}"/></marker></defs>\n'
            f'<rect x="0.5" y="0.5" width="{WIDTH - 1}" height="{self.height - 1}" rx="10" fill="{c["bg"]}" '
            f'stroke="{c["line"]}"/>\n' + "\n".join(self.parts) + "\n</svg>\n")


def architecture(theme):
    s = Svg(theme, 670, "Architecture of Rattle Anything",
            "An agent or a person calls the host. The host runs the original, the port and Rattle's tools, gathers "
            "evidence, and asks a proved native core for the verdict. A person or an agent writes the port.")
    s.card(24, 24, 396, 74, "AI agent in an MCP client", ["writes ports and contracts, reads the results"])
    s.card(440, 24, 396, 74, "Developer in a shell", ["the same operations, as commands"])
    s.line(222, 98, 222, 150, start=True, end=True)
    s.text(234, 129, "MCP over stdio", 13, "soft")
    s.line(638, 98, 638, 150, start=True, end=True)
    s.text(650, 129, "command line", 13, "soft")

    s.box(24, 152, 812, 284)
    s.text(40, 180, "Rattle Anything host", 17, weight=600)
    s.text(820, 180, "Rust. Gathers evidence, and never decides", 13, "soft", anchor="end")
    s.card(40, 196, 380, 44, "MCP server", [], "blue")
    s.text(404, 223, f"{len(tools())} tools, {COUNTED['prompts']} prompts, resources", 13, "soft", anchor="end")
    s.card(440, 196, 380, 44, "Command line", [], "blue")
    s.text(804, 223, "26 commands", 13, "soft", anchor="end")
    cards = [("Analyze and plan", ["parses Python and TypeScript;", "says what can move, and why not"]),
             ("Generate a unit", ["build files, driver, contracts;", "the port itself is left empty"]),
             ("Record", ["runs the original, and keeps", "its answers with their hash"]),
             ("Compile", ["builds the port with Rattle;", "says nothing about proofs"]),
             ("Replay and search", ["port against original, on", "recorded and on new inputs"]),
             ("Verify", ["Rattle and AnTT check the port", "against its contract"])]
    for i, (head, lines) in enumerate(cards):
        s.card(40 + i % 3 * 263, 252 + i // 3 * 92, 254, 78, head, lines)

    s.line(150, 436, 150, 482, end=True)
    s.text(162, 464, "starts, with your rights: no sandbox", 13, "soft")
    s.line(638, 436, 638, 482, end=True)
    s.text(650, 464, "evidence", 13, "soft")
    s.card(24, 484, 396, 84, "Programs outside of the host",
           ["the original, in Python or Node; the compiled port;", "Bazel with the Rattle compiler and the AnTT checker"],
           dash=True)
    s.card(440, 484, 396, 84, "Native core: the gate",
           ["written in Rattle, and itself proved;", "turns the evidence into the verdict"], "aqua")
    s.line(638, 568, 638, 600, end=True)
    s.card(24, 602, 812, 44, "Result", [], "aqua")
    s.text(820, 629, "a status; compiled, tested and proved, each on its own; what to do next", 13, "soft", anchor="end")
    return s.done()


def lifecycle(theme):
    s = Svg(theme, 352, "The life of a migration",
            "Analyze, plan, generate, record, write the port, compile, replay, verify, gate, result. Writing the "
            "port is done by a person or an agent. The gate repeats compiling, replaying and verifying.")
    steps = [("1", "Analyze", ["which functions", "could move"]), ("2", "Plan", ["signatures, and", "why others stay"]),
             ("3", "Generate", ["a unit with an", "empty port"]), ("4", "Record", ["what the original", "answers"]),
             ("5", "Write the port", ["you or your agent;", "never automatic"]), ("6", "Compile", ["the port builds", "with Rattle"]),
             ("7", "Replay", ["same answers on", "old, new inputs"]), ("8", "Verify", ["the contract is", "proved, if any"]),
             ("9", "Gate", ["repeats 6 to 8, and", "the core decides"]), ("10", "Result", ["PASSED only if all", "asked for holds"])]
    w, gap = 146, 20.5
    for i, (n, head, lines) in enumerate(steps):
        row, col = divmod(i, 5)
        x, y = 24 + col * (w + gap), 24 + row * 148
        s.card(x, y, w, 100, f"{n} {head}", [], "orange" if n == "5" else "aqua" if n in ("8", "9", "10") else "blue", n == "5")
        s.text(x + 14, y + 56, lines[0], 13, "soft")
        s.text(x + 14, y + 74, lines[1], 13, "soft")
        if col < 4:
            s.line(x + w + 2, y + 50, x + w + gap - 2, y + 50, end=True)
    s.path(f"M{24 + 4 * (w + gap) + w / 2:g} 124V148H{24 + w / 2:g}V170")
    for x, color, text in ((24, "blue", "done by the tool"), (190, "orange", "done by a person or an agent"),
                           (430, "aqua", "proof and decision; a unit without contracts skips 8")):
        s.rect(x, 303, 4, 16, color, 2)
        s.text(x + 12, 316, text, 13, "soft")
    return s.done()


def facts():
    native = json.loads(NATIVE.read_text())
    runs = [r for r in map(json.loads, HOST_LOG.read_text().splitlines()) if r["type"] == "run"]
    return dict(COUNTED, tools=len(tools()), proved=[u["unit"] for u in native["proved"]],
                replayed=[u["unit"] for u in native["replayed_without_proof"]], refused=len(native["refused"]),
                runs=len(runs), valid=sum(bool(r["ok"] and r["validated"]) for r in runs))


def tools():
    """The tools in docs/MCP.md's table of what each needs, which a test holds to the server."""
    text = (ROOT / "docs/MCP.md").read_text()
    table = text[text.index("| Tools | Also need |"):text.index("What is missing makes a tool")]
    found = [t for row in table.splitlines()[2:] for t in re.findall(r"`([a-z][a-z0-9_]*)`", row.split("|")[1] if "|" in row else "")]
    assert len(found) == len(set(found)), found
    return found


def evidence(theme):
    f = facts()
    s = Svg(theme, 392, "Evidence, by what it shows",
            f"Tested: {f['tests']} Rust tests, {f['tools']} MCP tools called. Proved: {len(f['proved'])} functions, "
            f"{f['refused']} planted faults refused. Measured: {f['valid']} of {f['runs']} benchmark runs with the right output.")
    groups = [
        ("blue", "Tested", "right on the inputs that were tried",
         [(str(f["tests"]), "Rust tests passed", "in CI, with a stand-in for Rattle"),
          (str(f["tools"]), "MCP tools, each called", f"{f['prompts']} prompts, {f['resources']} resources*, {f['templates']} templates"),
          (str(len(f["replayed"])), "more units replayed", "compared with the original, no proof")]),
        ("aqua", "Formally proved", "holds for every input in range",
         [(str(len(f["proved"])), "functions proved", " and ".join(u.removesuffix("_rt") for u in f["proved"]) + ", over integers"),
          (f"{f['refused']} of {f['refused']}", "planted faults refused", "by the real gate and compiler"),
          ("Local", "not run in GitHub CI", "Rattle takes hours to build")]),
        ("orange", "Measured", "one machine, unproved builds",
         [(f"{f['valid']}/{f['runs']}", "host runs, right output", "checks the programs, not the speed"),
          ("5", "languages in that run", "Rattle, Rust, C, C++ and Python"),
          ("Apart", "Go, in a Snap sandbox", "not comparable with the host run")]),
    ]
    for g, (color, head, sub, rows) in enumerate(groups):
        x = 24 + g * 274
        s.box(x, 24, 264, 316)
        s.rect(x, 24, 264, 5, color, 2)
        s.text(x + 18, 58, head, 17, weight=600)
        s.text(x + 18, 78, sub, 13, "soft")
        for i, (number, label, note) in enumerate(rows):
            y = 118 + i * 76
            s.text(x + 18, y, number, 26, weight=600)
            s.text(x + 18, y + 20, label, 14)
            s.text(x + 18, y + 37, note, 12.5, "soft")
    s.text(24, 370, "* Listed by the server for the example units of this repository. The number follows the units in a project.",
           13, "soft")
    return s.done()


def table(path):
    with open(path, newline="") as f:
        return {(r["lang"], r["workload"], r["size"], int(r["threads"])): r for r in csv.DictReader(f)}


def ms(seconds):
    value = float(seconds) * 1000
    return f"{value:,.0f}" if value >= 100 else f"{value:.1f}"


def bars(s, x, y, width, head, sub, rows, top):
    """One panel: a bar from zero for each median, and a thin line from the fastest to the slowest run."""
    s.text(x, y, head, 15, weight=600)
    s.text(x, y + 18, sub, 13, "soft")
    start, room = x + 56, width - 56 - 62
    at = lambda seconds: start + float(seconds) * 1000 / top * room
    for i, (name, row, color) in enumerate(rows):
        middle = y + 42 + i * 24
        s.text(x, middle + 5, name, 13, weight=600 if color == "blue" else 400)
        end = at(row["wall_median_s"])
        s.add(f'<path d="M{start:g} {middle - 7:g}H{end - 3:.1f}q3 0 3 3v8q0 3 -3 3H{start:g}z" fill="{s.c[color]}"/>')
        low, high = at(row["wall_min_s"]), at(row["wall_max_s"])
        s.line(low, middle, high, middle, "ink", 1.5)
        s.text(max(end, high) + 7, middle + 5, ms(row["wall_median_s"]), 13, weight=600 if color == "blue" else 400)
    s.line(start, y + 30, start, y + 42 + len(rows) * 24 - 10, "line", 1)


PANELS = [("collatz_sum", "large", 1, "Integer arithmetic"), ("csv_quote", "large", 1, "CSV quoting, 400k lines"),
          ("sieve_sum", "large", 1, "Arrays, 4M items"), ("matmul_f64", "large", 1, "Matrices, 256 x 256"),
          ("par_primes", "N=400000", 1, "Primes, 1 thread"), ("par_primes", "N=400000", 8, "Primes, 8 threads")]


def slowest(rows):
    return max(float(r["wall_max_s"]) for r in rows) * 1000


def host(theme):
    data = table(RESULTS / "csv/summary.csv")
    names = [("rattle", "Rattle"), ("rust", "Rust"), ("c", "C"), ("cpp", "C++")]
    s = Svg(theme, 516, "Host benchmark: compiled languages",
            "Median wall time in milliseconds for six programs in Rattle, Rust, C and C++. README.md has the numbers as a table.")
    s.text(24, 38, "Wall time in ms, shorter is faster", 17, weight=600)
    s.text(24, 60, "Host shell, x86-64 Linux, Xeon w5-2455X. Bar: median of 7 runs. Thin line: fastest to slowest run.", 13, "soft")
    s.text(24, 78, "Each panel has its own scale. Rattle is an unproved -O3 build.", 13, "soft")
    for i, (work, size, threads, head) in enumerate(PANELS):
        rows = [(name, data[lang, work, size, threads], "blue" if lang == "rattle" else "gray") for lang, name in names]
        python = ms(data["python", work, size, threads]["wall_median_s"])
        bars(s, 24 + i % 3 * 276, 118 + i // 3 * 190, 260, head, f"Python: {python} ms", rows, slowest(r for _, r, _ in rows))
    s.text(24, 480, "Wall times come in steps of about 1.1 ms, so panels under about 10 ms rank nothing. Single programs on one", 13, "soft")
    s.text(24, 498, "machine. Go was not on this shell's PATH, and is in a run of its own.", 13, "soft")
    return s.done()


def snap(theme):
    data = table(RESULTS / "snap-go-python/csv/summary.csv")
    s = Svg(theme, 330, "Separate benchmark in a Snap sandbox: Go and Python",
            "Median wall time in milliseconds for four programs in Go and Python. Not comparable with the host benchmark.")
    s.text(24, 38, "A separate run in a Snap sandbox: Go and Python, wall time in ms", 17, weight=600)
    s.text(24, 60, "Bar: median of 5 runs. Thin line: fastest to slowest run. Each panel has its own scale.", 13, "soft")
    s.text(24, 78, "Another environment and another Python than the host run: do not compare the two.", 13, "soft")
    for i, (work, size, threads, head) in enumerate(PANELS[:4]):
        rows = [(name, data[lang, work, size, threads], color) for lang, name, color in
                (("go", "Go", "orange"), ("python", "Python", "gray"))]
        bars(s, 24 + i % 2 * 414, 118 + i // 2 * 106, 398, head, f"{work}, large", rows, slowest(r for _, r, _ in rows))
    return s.done()


GROUPS = [("Find and plan", ["toolchain_status", "self_test", "analyze_project", "plan_migration", "profile_workload"]),
          ("Record the original", ["record_original", "add_cases", "check_original", "inspect_recording", "capture_cases"]),
          ("Try the port", ["compile_unit", "replay_unit", "search_differences", "mutate_port"]),
          ("Make and edit a unit", ["generate_unit", "inspect_unit", "write_port", "inspect_contracts", "set_contract", "refresh_unit"]),
          ("Prove and decide", ["verify_proofs", "run_gate", "explain_gate", "go"]),
          ("See where it stands", ["gate_history", "inspect_evidence", "migration_status", "project_report"])]


def mcp(theme):
    assert sorted(t for _, names in GROUPS for t in names) == sorted(tools())
    f = facts()
    s = Svg(theme, 660, "How an agent uses Rattle Anything over MCP",
            "An MCP client starts the server as a child process and speaks JSON-RPC over stdio. The server offers "
            f"{f['tools']} tools in six groups, {f['prompts']} prompts and resources. Every tool answers in one structured form.")
    s.card(24, 24, 812, 44, "MCP client with a model", [])
    s.text(820, 51, "starts the server as its own child process", 13, "soft", anchor="end")
    s.line(222, 68, 222, 128, start=True, end=True)
    s.text(234, 103, "JSON-RPC over stdin and stdout; no port is opened", 13, "soft")
    s.box(24, 130, 812, 372)
    s.text(40, 158, "rattle-anything mcp --root /path/to/project", 14, weight=600, mono=True)
    s.text(40, 184, f"{f['tools']} tools", 15, weight=600)
    s.text(820, 184, f"with --read-only, the {f['read_only']} that write nothing and run no project code", 13, "soft", anchor="end")
    for i, (head, names) in enumerate(GROUPS):
        row = i // 3
        x, y, h = 40 + i % 3 * 263, 196 + row * 130, (120, 138)[row]
        s.box(x, y, 254, h, fill="bg")
        s.rect(x + 12, y + 12, 4, 16, "aqua" if head == "Prove and decide" else "blue", 2)
        s.text(x + 24, y + 25, head, 14, weight=600)
        for j, name in enumerate(names):
            s.text(x + 14, y + 44 + j * 17, name, 12.5, "soft", mono=True)
    s.text(40, 488, f"{f['prompts']} prompts", 14, weight=600)
    s.text(122, 488, "for steps that need judgement", 13, "soft")
    s.text(440, 488, "Resources", 14, weight=600)
    s.text(518, 488, "guides, toolchain, state of each unit", 13, "soft")
    s.line(222, 502, 222, 538, end=True)
    s.text(234, 525, "one form of answer for every tool", 13, "soft")
    s.box(24, 540, 812, 96)
    for x, head, lines in ((40, "status", ["SUCCESS, PARTIAL, FAILED,", "BLOCKED or UNSUPPORTED"]),
                           (303, "evidence", ["compiled, tested, proved:", "true, false, or not looked at"]),
                           (566, "next, warnings, error", ["what to call now, and what", "the status does not say"])):
        s.text(x, 566, head, 14, weight=600, mono=True)
        for i, line in enumerate(lines):
            s.text(x, 589 + i * 18, line, 13, "soft")
    return s.done()


FIGURES = {"architecture": architecture, "lifecycle": lifecycle, "evidence": evidence, "benchmark-host": host,
           "benchmark-snap-go-python": snap, "mcp": mcp}


def main():
    made = {f"{name}-{theme}.svg": draw(theme) for name, draw in FIGURES.items() for theme in THEMES}
    if "--check" in sys.argv[1:]:
        there = {p.name: p.read_text() for p in OUT.glob("*.svg") if not p.name.startswith("rattle-")}
        wrong = sorted(n for n in made.keys() | there.keys() if made.get(n) != there.get(n))
        raise SystemExit(f"not what the sources give: {', '.join(wrong)}" if wrong else 0)
    OUT.mkdir(exist_ok=True)
    for name, text in made.items():
        (OUT / name).write_text(text)
    print(f"{len(made)} figures in docs/assets")


main()
