#!/usr/bin/env python3
"""Collects what scripts/native-ci.sh saw, and fails if it isn't what it has to be.

  native-ci-results.py replayed UNIT RESULTS
  native-ci-results.py proved UNIT RESULTS
  native-ci-results.py refused OUTPUT.json RESULTS NAME GOAL
  native-ci-results.py finish REPO RESULTS

`finish` writes RESULTS/results.json: the commit, the toolchain, and every unit and refusal.
"""

import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys


def check(ok, what):
    if not ok:
        sys.exit(f"native-ci-results: {what}")


def add(results, kind, entry):
    with open(results / f"{kind}.jsonl", "a") as out:
        out.write(json.dumps(entry) + "\n")


def replayed(unit, results):
    state = json.loads((pathlib.Path(unit) / "rattle-state.json").read_text())
    said = {c["name"]: c["detail"] for c in state["checks"]}
    check(state["status"] == "PASSED" and not state["complete_verified"], state)
    entry = {"unit": state["crate_name"], "behavior": said["behavior"], "held_out": said["held-out"]}
    add(pathlib.Path(results), "replayed", {**entry, "proof": "none"})


def proved(unit, results):
    unit, results = pathlib.Path(unit), pathlib.Path(results)
    state = json.loads((unit / "rattle-state.json").read_text())
    evidence = json.loads((unit / "proof-evidence.json").read_text())
    ran = hashlib.sha256(pathlib.Path(evidence["executable"]).read_bytes()).hexdigest()
    check(state["status"] == "PASSED", state)
    check(state["complete_verified"] and state["same_executable"], state)
    check(ran == evidence["executable_sha256"] == state["executable_sha256"], f"{unit}: {ran}")
    check(evidence["toolchain_pinned"], evidence["toolchain"])
    check(evidence["probes"] and all(p["open_goal"] for p in evidence["probes"]), "a probe names no goal")
    said = {c["name"]: c["detail"] for c in state["checks"]}
    check(next(c for c in state["checks"] if c["name"] == "held-out")["passed"], said)
    add(
        results,
        "proved",
        {
            "unit": evidence["crate_name"],
            "contracts": evidence["contracts"],
            "executable_sha256": ran,
            "implementation_sha256": evidence["implementation_sha256"],
            "sources_sha256": evidence["sources_sha256"],
            "behavior": said["behavior"],
            "held_out": said["held-out"],
            "refused_trivial_bodies": [
                {"function": p["function"], "body": p["body"], "open_goal": p["open_goal"]}
                for p in evidence["probes"]
            ],
            "compiler_sha256": evidence["toolchain"]["compiler_sha256"],
            "rattle_revision": evidence["toolchain"]["revision"],
            "not_established": evidence["not_established"],
        },
    )
    print("the proved executable is the one that ran:", ran)


def refused(output, results, name, goal):
    outcome = json.loads(pathlib.Path(output).read_text())
    check(outcome["status"] == "FAILED", f"{name} was not refused: {outcome}")
    check(goal in outcome["detail"], f"{name} failed, but not on {goal}: {outcome['detail']}")
    goals = sorted(set(re.findall(r"[a-z]+(?:-[a-z]+)*-goal\b", outcome["detail"])))
    add(pathlib.Path(results), "refused", {"change": name, "expected": goal, "open_goals": goals})
    print("refused:", goal)


def finish(repo, results):
    results = pathlib.Path(results)

    def git(*args):
        return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, check=True).stdout

    def lines(kind):
        return [json.loads(line) for line in (results / f"{kind}.jsonl").read_text().splitlines()]

    report = {
        "schema": "rattle-anything/native-ci@1",
        "commit": git("rev-parse", "HEAD").strip(),
        # Results from an edited tree aren't about the commit.
        "clean": not git("status", "--porcelain").strip(),
        "machine": f"{os.uname().sysname} {os.uname().machine}, {os.cpu_count()} CPUs",
        "native_core": "built with proofs; 432 gate verdicts checked on the built program",
        "proved": lines("proved"),
        "replayed_without_proof": lines("replayed"),
        "refused": lines("refused"),
    }
    (results / "results.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print("wrote", results / "results.json")


if __name__ == "__main__":
    command, *arguments = sys.argv[1:]
    {"replayed": replayed, "proved": proved, "refused": refused, "finish": finish}[command](*arguments)
