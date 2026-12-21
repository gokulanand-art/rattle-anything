//! Workload profiling, real-call capture and the `go` workflow, as an MCP client meets them.
//! These tests use the real `python3`; no Rattle toolchain is needed.
#![cfg(unix)]

mod common;

use common::server::Server;
use common::{REFUSED, Scratch, clamp, environment};
use serde_json::{Value, json};

const PICK: &str = r#"
def larger(a: int, b: int) -> int:
    return a if a > b else b

def shade(n: int) -> int:
    return n * 2 + 1

def words(text: str) -> str:
    return text.strip().upper()

def clock(n: int) -> int:
    import time
    return n + int(time.time() * 0.0) + 1
"#;

fn of(result: &Value) -> (&str, &str) {
    let code = result["error"]["code"].as_str().unwrap_or("");
    (result["status"].as_str().unwrap(), code)
}

#[test]
fn profile_workload_ranks_functions_by_measured_workload() {
    let scratch = Scratch::new();
    std::fs::write(scratch.join("pick.py"), PICK).unwrap();
    std::fs::write(
        scratch.join("workload.py"),
        "from pick import larger, shade, words\nacc = 0\nfor i in range(600000):\n    acc += shade(i % 100)\nfor i in range(200):\n    acc += larger(i, i + 1)\nwords(' hello ')\n",
    )
    .unwrap();
    let mut server = Server::new(&[]);
    let profiled = server.call(
        "profile_workload",
        json!({
            "path": *scratch,
            "workload": ["python3", scratch.join("workload.py")],
            "seconds": 60,
        }),
    );
    assert_eq!(of(&profiled), ("SUCCESS", ""), "{profiled}");
    let result = &profiled["result"];
    assert_eq!(result["schema"], "rattle-anything/profile@1");
    assert_eq!(result["language"], "python");
    let functions = result["functions"].as_array().unwrap();
    let find = |name: &str| {
        functions
            .iter()
            .find(|f| f["function"] == name)
            .unwrap_or_else(|| panic!("{name}: {profiled}"))
    };
    let shade = find("shade");
    assert_eq!(shade["can_migrate"], true);
    assert_eq!(shade["safe_to_migrate"], true);
    assert!(
        shade["measured"]["calls"].as_u64().unwrap() >= 600000,
        "{shade}"
    );
    // A long enough run with most time here ranks it first.
    if result["run_ms"].as_f64().unwrap() >= 300.0 {
        assert_eq!(shade["worth_migrating"], true, "{shade}");
        assert_eq!(shade["recommendation"], "migrate-first", "{shade}");
    }
    let words = find("words");
    assert_eq!(words["can_migrate"], true);
    assert_eq!(words["safe_to_migrate"], false, "{words}");
    let clock = find("clock");
    assert_eq!(clock["can_migrate"], false);
    assert_eq!(clock["recommendation"], "stay");
    // The ranking puts the hottest migratable function first.
    let first = &functions[0];
    assert_eq!(first["recommendation"], "migrate-first", "{first}");
    // No speedup is promised from a measurement of the original.
    let warnings = profiled["warnings"].to_string();
    assert!(warnings.contains("no speedup is promised"), "{warnings}");
    // An unsupported workload runtime is refused, not guessed.
    let refused = server.call(
        "profile_workload",
        json!({"path": *scratch, "workload": ["sh", "-c", "true"]}),
    );
    assert_eq!(
        of(&refused),
        ("UNSUPPORTED", "unsupported_language"),
        "{refused}"
    );
    let broken = server.call(
        "profile_workload",
        json!({"path": *scratch, "workload": ["python3", "-c", "import sys; sys.exit(3)"]}),
    );
    assert_eq!(of(&broken), ("FAILED", "workload_failed"), "{broken}");
    // A Python that skips sitecustomize writes no report; that is not "no function called".
    let silent = server.call(
        "profile_workload",
        json!({"path": *scratch, "workload": ["python3", "-S", "-c", "import pick"]}),
    );
    assert_eq!(of(&silent), ("FAILED", "workload_failed"), "{silent}");
    // Argument ranges are refused the same way on every entry point.
    let share = server.call(
        "profile_workload",
        json!({"path": *scratch, "workload": ["python3", scratch.join("workload.py")], "min_share": 2.0}),
    );
    assert_eq!(of(&share), ("FAILED", "invalid_arguments"), "{share}");
    let zero = server.call(
        "profile_workload",
        json!({"path": *scratch, "workload": ["python3", scratch.join("workload.py")], "seconds": 0}),
    );
    assert_eq!(of(&zero), ("FAILED", "invalid_arguments"), "{zero}");
    server.close();
}

#[test]
fn capture_cases_adds_real_inputs_and_keeps_the_recording_trusted() {
    let scratch = Scratch::new();
    std::fs::write(scratch.join("pick.py"), PICK).unwrap();
    std::fs::write(
        scratch.join("calls.py"),
        "from pick import larger\nassert larger(1234567, -7654321) == 1234567\nassert larger(-424242, 313131) == 313131\n",
    )
    .unwrap();
    let mut server = Server::new(&[]);
    let made = server.call(
        "generate_unit",
        json!({"source": scratch.join("pick.py"), "functions": ["larger"], "prove": false}),
    );
    assert_eq!(made["status"], "PARTIAL", "{made}");
    let unit = made["result"]["dir"].clone();
    let recorded = server.call(
        "record_original",
        json!({"unit": unit, "cases": 50, "int_low": 0, "int_high": 99}),
    );
    assert_eq!(of(&recorded), ("SUCCESS", ""), "{recorded}");
    let captured = server.call(
        "capture_cases",
        json!({
            "unit": unit,
            "workload": ["python3", scratch.join("calls.py")],
            "limit": 50,
        }),
    );
    assert_eq!(of(&captured), ("SUCCESS", ""), "{captured}");
    let result = &captured["result"];
    assert_eq!(result["schema"], "rattle-anything/capture@1");
    assert_eq!(result["calls_seen"], 2);
    assert_eq!(result["inputs_unique"], 2);
    assert_eq!(result["added"], 2);
    assert_eq!(result["recording"]["cases"], 52);
    // The recording still checks out, and its source fingerprint was updated.
    let inspected = server.call("inspect_recording", json!({"unit": unit, "examples": 20}));
    assert_eq!(of(&inspected), ("SUCCESS", ""), "{inspected}");
    let cases = std::fs::read_to_string(
        std::path::PathBuf::from(unit.as_str().unwrap()).join("cases.jsonl"),
    )
    .unwrap();
    assert!(cases.contains("1234567"), "{cases}");
    assert!(cases.contains("-424242"), "{cases}");
    // Inputs that do not fit the unit's types are left out, not recorded as answers.
    std::fs::write(
        scratch.join("bad_calls.py"),
        "from pick import larger\ntry:\n    larger('text', 1)\nexcept TypeError:\n    pass\nlarger(9, 4)\n",
    )
    .unwrap();
    let second = server.call(
        "capture_cases",
        json!({
            "unit": unit,
            "workload": ["python3", scratch.join("bad_calls.py")],
        }),
    );
    assert_eq!(second["result"]["skipped_invalid"], 1, "{second}");
    // A workload that calls none of the unit's functions captures nothing, with a clear code.
    let nothing = server.call(
        "capture_cases",
        json!({"unit": unit, "workload": ["python3", "-c", "pass"]}),
    );
    assert_eq!(of(&nothing), ("FAILED", "nothing_captured"), "{nothing}");
    // A changed original is still detected as a stale recording.
    std::fs::write(
        scratch.join("pick.py"),
        format!("{PICK}\n# changed after capture\n"),
    )
    .unwrap();
    let stale = server.call("inspect_recording", json!({"unit": unit}));
    assert_eq!(of(&stale), ("FAILED", "untrusted_recording"), "{stale}");
    // Node capture is refused with a clear code, not guessed.
    let unsupported = server.call(
        "capture_cases",
        json!({"unit": unit, "workload": ["node", "-e", "1"]}),
    );
    assert_eq!(
        of(&unsupported),
        ("UNSUPPORTED", "unsupported_language"),
        "{unsupported}"
    );
    server.close();
}

#[test]
fn go_generates_units_records_and_stops_where_a_port_is_missing() {
    let scratch = Scratch::new();
    std::fs::write(
        scratch.join("pick.py"),
        "def larger(a: int, b: int) -> int:\n    return a if a > b else b\n",
    )
    .unwrap();
    let mut server = Server::new(&[]);
    let gone = server.call("go", json!({"path": *scratch}));
    assert_eq!(of(&gone), ("PARTIAL", ""), "{gone}");
    let result = &gone["result"];
    assert_eq!(result["schema"], "rattle-anything/go@1");
    assert_eq!(result["evidence"]["generated"], 1);
    assert_eq!(result["evidence"]["recorded"], 1);
    assert_eq!(result["evidence"]["compiled"], 0);
    assert_eq!(result["evidence"]["tested"], 0);
    assert_eq!(result["evidence"]["proved"], 0);
    assert_eq!(result["evidence"]["complete_verified"], 0);
    let unit = &result["units"][0];
    assert_eq!(unit["status"], "awaiting-author");
    assert_eq!(unit["evidence"]["complete_verified"], false);
    let unit_dir = std::path::PathBuf::from(unit["unit"].as_str().unwrap());
    assert!(unit_dir.join("rattle-anything.json").is_file());
    assert!(unit_dir.join("cases.jsonl").is_file());
    let steps: Vec<&str> = result["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    assert!(steps.contains(&"analyze"), "{steps:?}");
    assert!(steps.contains(&"plan"), "{steps:?}");
    assert!(
        steps.iter().any(|s| s.starts_with("generate:")),
        "{steps:?}"
    );
    assert!(steps.iter().any(|s| s.starts_with("record:")), "{steps:?}");
    assert!(
        steps.iter().any(|s| s.starts_with("awaiting-author:")),
        "{steps:?}"
    );
    assert!(steps.contains(&"report"), "{steps:?}");
    assert!(
        result["report"]
            .as_str()
            .unwrap()
            .contains("Migration to Rattle"),
        "{result}"
    );
    // It asks for the hand-written port and claims no gate result.
    let next = gone["next"].to_string();
    assert!(next.contains("port"), "{next}");
    let warnings = gone["warnings"].to_string();
    assert!(warnings.contains("complete_verified"), "{warnings}");
    assert!(warnings.contains("execution bridge"), "{warnings}");
    // Running it again is safe: it finds the unit, keeps it, and does not fail on "already exists".
    let again = server.call("go", json!({"path": *scratch}));
    assert_eq!(of(&again), ("PARTIAL", ""), "{again}");
    assert_eq!(again["result"]["units"][0]["status"], "awaiting-author");
    // A file is not a workflow root.
    let refused = server.call("go", json!({"path": scratch.join("pick.py")}));
    assert_eq!(of(&refused), ("FAILED", "invalid_arguments"), "{refused}");
    server.close();
}

#[test]
fn go_blocks_at_compile_without_a_toolchain() {
    let c = clamp("", REFUSED);
    let mut server = Server::new(&[]);
    let blocked = server.call("go", json!({"path": c.unit}));
    assert_eq!(of(&blocked), ("BLOCKED", "toolchain_missing"), "{blocked}");
    let result = &blocked["result"];
    assert_eq!(result["evidence"]["complete_verified"], 0);
    assert_eq!(result["units"][0]["status"], "compile-blocked");
    assert_eq!(result["units"][0]["evidence"]["compiled"], Value::Null);
    let steps: Vec<&str> = result["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    assert!(steps.contains(&"compile:clamp_rt"), "{steps:?}");
    assert!(!steps.iter().any(|s| s.starts_with("gate:")), "{steps:?}");
    assert!(
        blocked["warnings"]
            .to_string()
            .contains("no execution bridge"),
        "{blocked}"
    );
    server.close();
}

#[test]
fn go_reaches_complete_verified_with_a_stand_in_toolchain() {
    let c = clamp("", REFUSED);
    let env = environment(&c.tc);
    let mut server = Server::new(&env);
    let done = server.call("go", json!({"path": c.unit, "mutate": true}));
    assert_eq!(of(&done), ("SUCCESS", ""), "{done}");
    let result = &done["result"];
    assert_eq!(
        result["evidence"],
        json!({"generated": 1, "recorded": 1, "compiled": 1, "tested": 1,
               "mutated": 1, "proved": 1, "complete_verified": 1}),
        "{result}"
    );
    assert_eq!(result["units"][0]["status"], "verified");
    let steps: Vec<&str> = result["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    for wanted in [
        "compile:clamp_rt",
        "replay:clamp_rt",
        "mutate:clamp_rt",
        "verify:clamp_rt",
        "gate:clamp_rt",
        "report",
    ] {
        assert!(steps.contains(&wanted), "{wanted}: {steps:?}");
    }
    server.close();
}

#[test]
fn go_fails_the_workflow_when_the_proof_fails() {
    let c = clamp("echo 'open goal' >&2; exit 1", REFUSED);
    let env = environment(&c.tc);
    let mut server = Server::new(&env);
    let failed = server.call("go", json!({"path": c.unit}));
    assert_eq!(of(&failed), ("FAILED", "gate_failed"), "{failed}");
    let result = &failed["result"];
    assert_eq!(result["units"][0]["status"], "gate-failed");
    assert_eq!(
        result["units"][0]["evidence"],
        json!({"recorded": true, "compiled": true, "tested": true,
               "mutated": null, "proved": false, "complete_verified": false}),
        "{result}"
    );
    let steps: Vec<&str> = result["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    assert!(steps.contains(&"verify:clamp_rt"), "{steps:?}");
    assert!(steps.contains(&"gate:clamp_rt"), "{steps:?}");
    server.close();
}

#[test]
fn go_refreshes_stale_generated_files_before_compiling() {
    let c = clamp("", REFUSED);
    let manifest = c.unit.join("rattle-anything.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let changed = text.replacen("\"name\": \"inside\"", "\"name\": \"inside_range\"", 1);
    assert_ne!(changed, text);
    std::fs::write(&manifest, changed).unwrap();
    let env = environment(&c.tc);
    let mut server = Server::new(&env);
    let done = server.call("go", json!({"path": c.unit}));
    assert_eq!(of(&done), ("SUCCESS", ""), "{done}");
    let steps: Vec<&str> = done["result"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    assert!(steps.contains(&"refresh:clamp_rt"), "{steps:?}");
    assert_eq!(done["result"]["units"][0]["status"], "verified");
    server.close();
}
