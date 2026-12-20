//! The program itself: exit codes, JSON, and the MCP server.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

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
fn an_agent_can_do_the_same_over_mcp() {
    let scratch = Scratch::new();
    std::fs::write(scratch.join("a.py"), SOURCE).unwrap();
    let mut server = cli()
        .arg("mcp")
        .current_dir(&*scratch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let mut id = 0;
    let mut ask = |method: &str, params: Value| -> Value {
        id += 1;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(input, "{request}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        reply["result"].clone()
    };
    let hello = ask("initialize", json!({"protocolVersion": "2025-06-18"}));
    assert_eq!(hello["serverInfo"]["name"], "rattle-anything");
    assert_eq!(
        ask("tools/list", json!({}))["tools"]
            .as_array()
            .unwrap()
            .len(),
        11
    );
    let mut call = |name: &str, arguments: Value| {
        ask("tools/call", json!({"name": name, "arguments": arguments}))
    };
    let made = call("new", json!({"source": "a.py", "functions": ["count"]}));
    assert_eq!(made["isError"], false, "{made}");
    let unit = made["structuredContent"]["dir"].clone();
    let range = json!({"unit": unit, "cases": 5, "int_low": 0, "int_high": 9});
    assert_eq!(call("record", range)["structuredContent"]["cases"], 5);
    // A gate that is not passed is an error for a client that reads only the flag.
    let state = call("gate", json!({"unit": unit, "held_out_cases": 0}));
    assert_eq!(state["isError"], true);
    assert_ne!(state["structuredContent"]["status"], "PASSED");
    drop(input);
    assert!(server.wait().unwrap().success());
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
