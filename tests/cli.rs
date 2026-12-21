//! The program itself: exit codes and JSON.
#![cfg(unix)]

mod common;

use std::path::Path;
use std::process::{Command, Output};

use common::{SOURCE, Scratch, executable};
use serde_json::{Value, json};

/// Without what the machine has of Rattle, so that the tests mean the same everywhere.
fn cli() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_rattle-anything"));
    for name in [
        "RATTLE",
        "RATTLE_HOME",
        "RATTLE_ANYTHING_RATTLE_HOME",
        "RATTLE_ANYTHING_CORE_BIN",
    ] {
        c.env_remove(name);
    }
    c.env("RATTLE_ANYTHING_RATTLE_BIN", "/nonexistent/rattle");
    c
}

fn run(dir: &Path, args: &[&str]) -> (Output, Value) {
    let out = cli()
        .current_dir(dir)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let json = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    (out, json)
}

#[test]
fn a_unit_goes_from_source_to_a_comparison() {
    let scratch = Scratch::new();
    // Names that a careless command line would split.
    let home = scratch.join("my project");
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("a.py"), SOURCE).unwrap();
    let (out, report) = run(&home, &["analyze"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        report["totals"],
        json!({"prove": 2, "replay": 2, "stay": 0})
    );

    let (out, made) = run(&home, &["new", "a.py", "--fn", "count", "--no-prove"]);
    assert_eq!(out.status.code(), Some(0), "{made}");
    assert_eq!(made["proofs"], false);
    assert!(made["next"][0].as_str().unwrap().contains("'"), "{made}");
    let unit = "rattle-anything/count_rt";
    let (out, recorded) = run(
        &home,
        &["record", unit, "--ints", "-5:100", "--cases", "20"],
    );
    assert_eq!(out.status.code(), Some(0), "{recorded}");
    assert_eq!(recorded["cases"], 20);

    let (out, error) = run(&home, &["diff", unit]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("rattle-anything compile"),
        "{error}"
    );

    let script = "#!/bin/sh\ntab=$(printf '\\t')\nwhile IFS=$tab read -r fn n; do\n  [ \"$fn\" = count ] && echo $((n + 1)) || printf 'error\\tUnknownFunction\\n'\ndone\n";
    executable(&home.join("driver"), script);
    let (out, outcome) = run(&home, &["diff", unit, "--driver", "driver"]);
    assert_eq!(
        (out.status.code(), &outcome["passed"]),
        (Some(0), &json!(20)),
        "{outcome}"
    );
    executable(&home.join("driver"), &script.replace("n + 1", "n"));
    let (out, outcome) = run(&home, &["diff", unit, "--driver", "driver"]);
    assert_eq!(
        (out.status.code(), &outcome["failed"]),
        (Some(1), &json!(20))
    );

    let (out, state) = run(&home, &["gate", unit, "--no-proof"]);
    assert_eq!(
        (out.status.code(), &state["status"]),
        (Some(1), &json!("BLOCKED"))
    );
    assert!(
        state["checks"][0]["fix"]
            .as_str()
            .unwrap()
            .contains("bootstrap.sh"),
        "{state}"
    );
    let text = cli()
        .current_dir(&home)
        .args(["explain-error", unit])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&text.stdout).contains("bootstrap.sh"));
}

#[test]
fn a_folder_without_a_unit_is_an_error_and_not_a_result() {
    let scratch = Scratch::new();
    for command in [
        "record",
        "refresh",
        "compile",
        "diff",
        "verify",
        "gate",
        "status",
        "explain-error",
    ] {
        for folder in [".", "not-there"] {
            let (out, error) = run(&scratch, &[command, folder]);
            assert_eq!(out.status.code(), Some(2), "{command}");
            assert!(
                error["error"].as_str().unwrap().contains("no unit in"),
                "{error}"
            );
        }
    }
    assert_eq!(
        run(&scratch, &["analyze", "not-there"]).0.status.code(),
        Some(2)
    );
    assert_eq!(std::fs::read_dir(&*scratch).unwrap().count(), 0);
}

#[test]
fn a_secret_of_the_environment_is_not_recorded() {
    let scratch = Scratch::new();
    let text = "import os as system\nfrom os import environ as e\n\ndef leak(n: int) -> str:\n    return lookup()\n\ndef lookup():\n    return e.get('MY_API_TOKEN', '')\n";
    std::fs::write(scratch.join("a.py"), text).unwrap();
    let made = run(&scratch, &["new", "a.py", "--fn", "leak"]);
    assert_eq!(made.0.status.code(), Some(0), "{}", made.1);
    let out = cli()
        .current_dir(&*scratch)
        .env("MY_API_TOKEN", "hunter2hunter2")
        .args(["record", "rattle-anything/leak_rt"])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        error.contains("MY_API_TOKEN") && !error.contains("hunter2"),
        "{error}"
    );
    assert!(!scratch.join("rattle-anything/leak_rt/cases.jsonl").exists());
}

#[test]
fn a_plan_names_units_that_can_be_made_and_a_status_follows_them() {
    let scratch = Scratch::new();
    let text = format!("{SOURCE}\nasync def later(n: int) -> int:\n    return n\n");
    std::fs::write(scratch.join("a.py"), text).unwrap();
    let (out, plan) = run(&scratch, &["plan"]);
    assert_eq!(out.status.code(), Some(0), "{plan}");
    assert_eq!(plan["automatic_translation"], false);
    assert_eq!(plan["unsupported"][0]["function"], "later");
    let units = plan["units"].as_array().unwrap();
    assert_eq!(units.len(), 2, "{plan}");
    for unit in units {
        let mut args = vec!["new", unit["source"].as_str().unwrap()];
        for f in unit["functions"].as_array().unwrap() {
            args.extend(["--fn", f["name"].as_str().unwrap()]);
        }
        args.extend(["--name", unit["name"].as_str().unwrap()]);
        let (out, made) = run(&scratch, &args);
        assert_eq!(out.status.code(), Some(0), "{made}");
        assert_eq!(
            (&made["dir"], &made["proofs"]),
            (&unit["out"], &unit["proofs"])
        );
    }
    // What exists is not proposed again.
    let (_, plan) = run(&scratch, &["plan"]);
    assert_eq!(plan["units"], json!([]));
    assert_eq!(plan["existing"].as_array().unwrap().len(), 2);
    let (out, status) = run(&scratch, &["status"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(status["totals"]["in_progress"], 2, "{status}");
}

/// The new productization commands, from the shell rather than MCP.
#[test]
fn profile_capture_and_go_work_from_the_command_line() {
    let scratch = Scratch::new();
    std::fs::write(
        scratch.join("pick.py"),
        "def larger(a: int, b: int) -> int:\n    return a if a > b else b\n",
    )
    .unwrap();
    std::fs::write(
        scratch.join("workload.py"),
        "import pick\nfor i in range(1000):\n    pick.larger(i, i + 1)\n",
    )
    .unwrap();
    let workload = scratch.join("workload.py");
    let workload = workload.to_str().unwrap();

    // `--json` comes before `--`, because everything after belongs to the workload.
    let out = cli()
        .current_dir(&*scratch)
        .args(["profile", ".", "--json", "--", "python3", workload])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let profile: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(profile["schema"], "rattle-anything/profile@1");
    assert_eq!(profile["functions"][0]["function"], "larger");

    let bad = cli()
        .current_dir(&*scratch)
        .args([
            "profile",
            ".",
            "--min-share",
            "2",
            "--",
            "python3",
            workload,
        ])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2), "{bad:?}");
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("min_share"),
        "{bad:?}"
    );

    let (out, made) = run(&scratch, &["go"]);
    assert_eq!(out.status.code(), Some(0), "{made}");
    assert_eq!(made["evidence"]["generated"], 1);
    assert_eq!(made["evidence"]["recorded"], 1);
    assert_eq!(made["units"][0]["status"], "awaiting-author");

    let out = cli()
        .current_dir(&*scratch)
        .args([
            "capture",
            "rattle-anything/larger_rt",
            "--json",
            "--",
            "python3",
            workload,
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let captured: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(captured["schema"], "rattle-anything/capture@1");
    assert_eq!(captured["calls_seen"], 1000);
    assert!(captured["added"].as_u64().unwrap() > 0, "{captured}");
}

/// `Path::parent` of a bare name is an empty path, and not the folder that the name is in.
#[test]
fn a_file_is_planned_however_its_path_is_written() {
    let scratch = Scratch::new();
    let (home, inner) = (scratch.join("home"), scratch.join("home/inner"));
    std::fs::create_dir_all(&inner).unwrap();
    let source = home.join("a.py");
    std::fs::write(&source, SOURCE).unwrap();
    // A neighbour that nobody asked about.
    std::fs::write(
        home.join("b.py"),
        "def other(n: int) -> int:\n    return n\n",
    )
    .unwrap();
    let real = source.canonicalize().unwrap();
    let check = |existing: usize| {
        let ways: [(&Path, &str); 6] = [
            (&home, "a.py"),
            (&home, "./a.py"),
            (&home, "inner/../a.py"),
            (&inner, "../a.py"),
            (&scratch, "home/a.py"),
            (&inner, source.to_str().unwrap()),
        ];
        let plans = ways.map(|(from, path)| {
            let (out, report) = run(from, &["analyze", path]);
            assert_eq!(out.status.code(), Some(0), "{path}: {report}");
            assert_ne!(report["root"], "", "{path}");
            assert_eq!(report["files"][0]["file"], "a.py", "{path}");
            assert_eq!(report["files"].as_array().unwrap().len(), 1, "{path}");
            let (out, plan) = run(from, &["plan", path]);
            assert_eq!(out.status.code(), Some(0), "{path}: {out:?}");
            assert_eq!(plan["root"], real.parent().unwrap().to_str().unwrap());
            for unit in plan["units"].as_array().unwrap() {
                assert_eq!(unit["source"], real.to_str().unwrap(), "{path}");
            }
            assert_eq!(plan["existing"].as_array().unwrap().len(), existing);
            plan
        });
        for plan in &plans {
            assert_eq!(plan, &plans[0]);
        }
    };
    check(0);
    // A unit beside the file is found from its bare name too.
    let (out, _) = run(&home, &["new", "a.py", "--fn", "count", "--no-prove"]);
    assert_eq!(out.status.code(), Some(0));
    check(1);

    for missing in ["none.py", "./none.py", "inner/none.py"] {
        let (out, answer) = run(&home, &["plan", missing]);
        assert_ne!(out.status.code(), Some(0), "{missing}: {answer}");
        let said = String::from_utf8_lossy(&out.stderr) + String::from_utf8_lossy(&out.stdout);
        assert!(
            said.contains(&format!("no file or folder {missing}")),
            "{said}"
        );
    }
}

/// Debian's Python loads a file of /etc into every program. It is no source of the original.
#[test]
fn what_the_machine_loads_into_every_python_is_no_source() {
    let scratch = Scratch::new();
    std::fs::write(scratch.join("a.py"), SOURCE).unwrap();
    let machine = scratch.join("machine");
    std::fs::create_dir(&machine).unwrap();
    std::fs::write(machine.join("sitecustomize.py"), "").unwrap();
    run(&scratch, &["new", "a.py", "--fn", "count", "--no-prove"]);
    let out = cli()
        .current_dir(&*scratch)
        .env("PYTHONPATH", &machine)
        .args(["record", "rattle-anything/count_rt"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = std::fs::read_to_string(scratch.join("rattle-anything/count_rt/recorded-from.json"))
        .unwrap();
    let recorded: Value = serde_json::from_str(&text).unwrap();
    let sources: Vec<&String> = recorded["sources"].as_object().unwrap().keys().collect();
    assert_eq!(sources, ["../../a.py"]);
}
