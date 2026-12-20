//! The MCP server as a client meets it: the real program, over its standard input and output. Most tests
//! speak the protocol line by line, and one connects the client of the official SDK. Scripts take the
//! place of Rattle, as in the other tests; `scripts/mcp-clients.sh` runs other clients, and the real one.
#![cfg(unix)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use common::{REFUSED, SOURCE, Scratch, clamp, environment, executable, replay_unit, toolchain};
use serde_json::{Value, json};

/// Long enough for a busy machine. Nothing waits for it unless a test fails.
const PATIENCE: Duration = Duration::from_secs(60);

const TOOLS: [&str; 11] = [
    "toolchain_status",
    "analyze_project",
    "plan_migration",
    "generate_unit",
    "refresh_unit",
    "record_original",
    "compile_unit",
    "replay_unit",
    "verify_proofs",
    "run_gate",
    "migration_status",
];

fn command(env: &[(&str, PathBuf)]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_rattle-anything"));
    c.arg("mcp").current_dir("/");
    for name in [
        "RATTLE",
        "RATTLE_HOME",
        "RATTLE_ANYTHING_RATTLE_HOME",
        "RATTLE_ANYTHING_CORE_BIN",
    ] {
        c.env_remove(name);
    }
    c.env("RATTLE_ANYTHING_RATTLE_BIN", "/nonexistent/rattle");
    c.envs(env.iter().map(|(k, v)| (k, v)));
    c
}

struct Server {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
    /// Answers and notifications that came while another was awaited.
    early: Vec<Value>,
    id: u64,
}

impl Server {
    /// Started, and not yet greeted.
    fn start(env: &[(&str, PathBuf)]) -> Server {
        let mut child = command(env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in output.lines() {
                if send.send(line.unwrap()).is_err() {
                    return;
                }
            }
        });
        let input = child.stdin.take();
        Server {
            child,
            input,
            lines,
            early: Vec::new(),
            id: 0,
        }
    }

    fn new(env: &[(&str, PathBuf)]) -> Server {
        let mut server = Server::start(env);
        server.greet("2025-06-18");
        server
    }

    fn greet(&mut self, version: &str) -> Value {
        let hello = self.ask(
            "initialize",
            json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
        );
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string());
        hello["result"].clone()
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.id += 1;
        let id = self.id;
        self.send(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
        id
    }

    /// The next message. Every line of standard output has to be one.
    fn message(&mut self) -> Value {
        let line = self
            .lines
            .recv_timeout(PATIENCE)
            .expect("the server said nothing");
        let message: Value =
            serde_json::from_str(&line).expect("standard output holds only messages");
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
        message
    }

    fn find(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.early.iter().position(&wanted) {
            return self.early.remove(at);
        }
        loop {
            let message = self.message();
            if wanted(&message) {
                return message;
            }
            self.early.push(message);
        }
    }

    fn answer(&mut self, id: u64) -> Value {
        self.find(|m| m["id"] == id)
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.request(method, params);
        self.answer(id)
    }

    /// Calls a tool, and gives its result after holding it to what every result promises.
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.ask("tools/call", json!({"name": name, "arguments": arguments}));
        checked(name, &reply["result"])
    }

    /// Closes the input, and waits for the server to end by itself.
    fn close(mut self) {
        drop(self.input.take());
        assert_eq!(wait(&mut self.child), Some(0));
        let mut log = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut log)
            .unwrap();
        assert_eq!(log, "");
        while let Ok(line) = self.lines.try_recv() {
            serde_json::from_str::<Value>(&line).expect("standard output holds only messages");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn wait(child: &mut Child) -> Option<i32> {
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the server did not end");
}

fn checked(name: &str, result: &Value) -> Value {
    let structured = result["structuredContent"].clone();
    let text = result["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{result}"));
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), structured);
    assert_eq!(structured["tool"], name);
    let status = structured["status"].as_str().unwrap();
    let good = match status {
        "SUCCESS" | "PARTIAL" => true,
        "FAILED" | "BLOCKED" | "UNSUPPORTED" => false,
        other => panic!("{other} is no status"),
    };
    assert_eq!(result["isError"], !good, "{structured}");
    assert_eq!(structured["error"].is_null(), good, "{structured}");
    if !good {
        assert!(structured["error"]["code"].is_string());
        assert_ne!(structured["error"]["message"], "");
    }
    // Only a gate that verified everything may say so.
    if structured["evidence"]["complete_verified"] == true {
        assert_eq!((name, status), ("run_gate", "SUCCESS"));
    }
    structured
}

/// Source, and a unit of `count`, recorded on small numbers. Its port is nobody's yet.
fn count_unit(server: &mut Server, scratch: &Path) -> Value {
    std::fs::write(scratch.join("a.py"), SOURCE).unwrap();
    let arguments = json!({"source": scratch.join("a.py"), "functions": ["count"], "prove": false});
    let made = server.call("generate_unit", arguments);
    assert_eq!(made["status"], "PARTIAL", "{made}");
    let unit = made["result"]["dir"].clone();
    let recorded = server.call(
        "record_original",
        json!({"unit": unit, "cases": 20, "int_low": 0, "int_high": 99}),
    );
    assert_eq!(recorded["status"], "SUCCESS", "{recorded}");
    assert_eq!(recorded["result"]["cases"], 20);
    unit
}

/// A driver for `count` that adds `step`.
fn counter(step: &str) -> String {
    format!(
        "#!/bin/sh\ntab=$(printf '\\t')\nwhile IFS=$tab read -r fn n; do\n  [ \"$fn\" = count ] && echo $((n + {step})) || printf 'error\\tUnknownFunction\\n'\ndone\n"
    )
}

#[test]
fn the_handshake_agrees_on_a_version_and_names_this_project() {
    for (asked, agreed) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2024-11-05", "2024-11-05"),
        ("1999-01-01", "2025-11-25"),
    ] {
        let mut server = Server::start(&[]);
        let hello = server.greet(asked);
        assert_eq!(hello["protocolVersion"], agreed);
        assert_eq!(hello["serverInfo"]["name"], "rattle-anything");
        assert_eq!(hello["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        // What is not there is not advertised.
        assert_eq!(hello["capabilities"], json!({"tools": {}}));
        assert!(hello["instructions"].as_str().unwrap().contains("run_gate"));
        assert_eq!(server.ask("ping", json!({}))["result"], json!({}));
        server.close();
    }
}

#[test]
fn discovery_lists_every_tool_with_closed_schemas() {
    let mut server = Server::new(&[]);
    let listed = server.ask("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, TOOLS);
    for tool in tools {
        assert!(tool["description"].is_string() && tool["title"].is_string());
        let schema = &tool["inputSchema"];
        assert_eq!(
            (&schema["type"], &schema["additionalProperties"]),
            (&json!("object"), &json!(false))
        );
        let known = schema["properties"].as_object().unwrap();
        for name in schema["required"].as_array().into_iter().flatten() {
            assert!(known.contains_key(name.as_str().unwrap()), "{tool}");
        }
        assert_eq!(
            tool["outputSchema"]["properties"]["status"]["enum"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        for hint in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(tool["annotations"][hint].is_boolean(), "{hint}");
        }
    }
    server.close();
}

#[test]
fn the_documentation_names_every_tool_and_argument() {
    let text = std::fs::read_to_string(common::repository().join("docs/MCP.md")).unwrap();
    let mut server = Server::new(&[]);
    let listed = server.ask("tools/list", json!({}));
    let sections: BTreeMap<&str, &str> = text
        .split("\n### `")
        .skip(1)
        .map(|s| s.split_once('`').unwrap())
        .collect();
    assert_eq!(sections.len(), TOOLS.len());
    for tool in listed["result"]["tools"].as_array().unwrap() {
        let section = sections[tool["name"].as_str().unwrap()];
        for name in tool["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
        {
            assert!(section.contains(&format!("`{name}`")), "{name}: {section}");
        }
    }
    server.close();
}

/// The newest revision has no handshake: each request says what it speaks.
#[test]
fn a_client_without_a_handshake_is_served() {
    let mut server = Server::start(&[]);
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "0"},
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let found = server.ask("server/discover", json!({"_meta": meta}));
    assert!(
        found["result"]["supportedVersions"]
            .as_array()
            .unwrap()
            .contains(&json!("2026-07-28")),
        "{found}"
    );
    let call = json!({"name": "toolchain_status", "arguments": {}, "_meta": meta});
    let reply = server.ask("tools/call", call);
    assert_eq!(
        checked("toolchain_status", &reply["result"])["status"],
        "BLOCKED"
    );
    server.close();
}

#[test]
fn what_the_protocol_does_not_know_is_a_protocol_error() {
    let mut server = Server::new(&[]);
    assert_eq!(server.ask("no/such", json!({}))["error"]["code"], -32601);
    let unknown = server.ask("tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(unknown["error"]["code"], -32602);
    server.send("this is no JSON");
    // It goes on after that.
    assert!(server.ask("tools/list", json!({}))["result"]["tools"].is_array());
    server.close();
}

#[test]
fn every_tool_refuses_wrong_arguments_and_unknown_ones() {
    let mut server = Server::new(&[]);
    for name in TOOLS {
        let refused = server.call(name, json!({"surprise": 1}));
        assert_eq!(refused["status"], "FAILED");
        assert_eq!(refused["error"]["code"], "invalid_arguments", "{refused}");
        assert!(
            refused["error"]["message"]
                .as_str()
                .unwrap()
                .contains("surprise")
        );
        if name != "toolchain_status" {
            let refused = server.call(name, json!({}));
            assert_eq!(refused["error"]["code"], "invalid_arguments", "{refused}");
        }
    }
    let nowhere = "/nonexistent/x.py";
    for (name, arguments, status, code) in [
        (
            "analyze_project",
            json!({"path": nowhere}),
            "FAILED",
            "not_found",
        ),
        (
            "plan_migration",
            json!({"path": nowhere}),
            "FAILED",
            "not_found",
        ),
        (
            "generate_unit",
            json!({"source": nowhere}),
            "FAILED",
            "not_found",
        ),
        (
            "refresh_unit",
            json!({"unit": nowhere}),
            "FAILED",
            "no_unit",
        ),
        (
            "record_original",
            json!({"unit": nowhere}),
            "FAILED",
            "no_unit",
        ),
        (
            "compile_unit",
            json!({"unit": nowhere}),
            "FAILED",
            "no_unit",
        ),
        ("replay_unit", json!({"unit": nowhere}), "FAILED", "no_unit"),
        (
            "verify_proofs",
            json!({"unit": nowhere}),
            "FAILED",
            "no_unit",
        ),
        ("run_gate", json!({"unit": nowhere}), "FAILED", "no_unit"),
        (
            "migration_status",
            json!({"path": nowhere}),
            "FAILED",
            "no_unit",
        ),
    ] {
        let refused = server.call(name, arguments);
        assert_eq!(
            (&refused["status"], &refused["error"]["code"]),
            (&json!(status), &json!(code)),
            "{refused}"
        );
    }
    server.close();
}

#[test]
fn analysis_and_plan_say_what_moves_and_what_cannot() {
    let scratch = Scratch::new();
    let text = "def add(a: int, b: int) -> int:\n    return a + b\n\ndef shout(s: str) -> str:\n    return s.upper()\n\nasync def later(n: int) -> int:\n    return n\n";
    std::fs::write(scratch.join("a.py"), text).unwrap();
    std::fs::write(
        scratch.join("b.ts"),
        "export function not(a: boolean): boolean { return !a; }\n",
    )
    .unwrap();
    let mut server = Server::new(&[]);
    let found = server.call("analyze_project", json!({"path": *scratch}));
    assert_eq!(found["status"], "SUCCESS", "{found}");
    assert_eq!(
        found["result"]["totals"],
        json!({"prove": 2, "replay": 1, "stay": 1})
    );
    let add = &found["result"]["files"][0]["functions"][0];
    assert_eq!(
        (&add["name"], &add["line"], &add["returns"]),
        (&json!("add"), &json!(1), &json!("int"))
    );
    assert_eq!(found["result"]["files"][1]["language"], "typescript");
    // A page that is not all says so.
    let page = server.call("analyze_project", json!({"path": *scratch, "limit": 1}));
    assert_eq!(
        (&page["status"], &page["result"]["page"]["next_offset"]),
        (&json!("PARTIAL"), &json!(1))
    );

    let plan = server.call("plan_migration", json!({"path": *scratch}));
    assert_eq!(plan["status"], "PARTIAL", "{plan}");
    assert_eq!(plan["result"]["automatic_translation"], false);
    assert_eq!(plan["result"]["unsupported"][0]["function"], "later");
    assert_eq!(
        plan["result"]["units"][0]["functions"][0]["rattle"],
        "pub fn add(a: i64, b: i64) -> i64"
    );
    let kinds: BTreeSet<_> = plan["result"]["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, BTreeSet::from(["contract", "port", "toolchain"]));
    // Its steps are calls that work as they stand.
    let steps = plan["next"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    for step in steps {
        let made = server.call(step["tool"].as_str().unwrap(), step["arguments"].clone());
        assert_eq!(made["status"], "PARTIAL", "{made}");
    }

    for (name, text) in [("c.rb", "def x; end"), ("empty.py", "X = 1\n")] {
        std::fs::write(scratch.join(name), text).unwrap();
        for tool in ["analyze_project", "plan_migration"] {
            let refused = server.call(tool, json!({"path": scratch.join(name)}));
            assert_eq!(refused["status"], "UNSUPPORTED", "{tool} {name}: {refused}");
        }
    }
    std::fs::write(scratch.join("bad.py"), "def (:\n").unwrap();
    let failed = server.call("analyze_project", json!({"path": scratch.join("bad.py")}));
    assert_eq!(failed["error"]["code"], "unreadable_source", "{failed}");
    let no_python = [("PATH", scratch.join("nothing"))];
    let mut server = Server::new(&no_python);
    for tool in ["analyze_project", "plan_migration"] {
        let blocked = server.call(tool, json!({"path": scratch.join("a.py")}));
        assert_eq!(blocked["status"], "BLOCKED", "{blocked}");
        assert_eq!(blocked["error"]["code"], "missing_program");
    }
    server.close();
}

#[test]
fn a_generated_unit_is_incomplete_and_its_code_comes_back() {
    let scratch = Scratch::new();
    std::fs::write(
        scratch.join("a.py"),
        format!("{SOURCE}\nasync def later(n: int) -> int:\n    return n\n"),
    )
    .unwrap();
    let mut server = Server::new(&[]);
    let source = scratch.join("a.py");
    let made = server.call(
        "generate_unit",
        json!({"source": source, "functions": ["count"]}),
    );
    assert_eq!(made["status"], "PARTIAL", "{made}");
    let incomplete = made["result"]["incomplete"].to_string();
    assert!(
        incomplete.contains("`count` is not ported") && incomplete.contains("no contract"),
        "{incomplete}"
    );
    let files: BTreeMap<&str, &str> = made["result"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["path"].as_str().unwrap(), f["content"].as_str().unwrap()))
        .collect();
    assert!(files["port/src/lib.rt"].contains("pub fn count(n: i64) -> i64"));
    let unit = PathBuf::from(made["result"]["dir"].as_str().unwrap());
    for (path, content) in &files {
        assert_eq!(&std::fs::read_to_string(unit.join(path)).unwrap(), content);
    }
    let again = server.call(
        "generate_unit",
        json!({"source": source, "functions": ["count"]}),
    );
    assert_eq!(again["error"]["code"], "already_exists", "{again}");
    for (functions, status, code) in [
        ("later", "UNSUPPORTED", "unsupported_function"),
        ("nope", "FAILED", "invalid_arguments"),
    ] {
        let refused = server.call(
            "generate_unit",
            json!({"source": source, "functions": [functions]}),
        );
        assert_eq!(
            (&refused["status"], &refused["error"]["code"]),
            (&json!(status), &json!(code)),
            "{refused}"
        );
    }

    // With a contract and a port, nothing is open any more.
    assert_eq!(
        server.call("refresh_unit", json!({"unit": unit}))["status"],
        "PARTIAL"
    );
    let manifest = std::fs::read_to_string(unit.join("rattle-anything.json")).unwrap();
    let mut manifest: Value = serde_json::from_str(&manifest).unwrap();
    manifest["contracts"]["count"]["ensures"] =
        json!([{"name": "next", "clause": "result ≡ n +ℤ 1"}]);
    std::fs::write(unit.join("rattle-anything.json"), manifest.to_string()).unwrap();
    std::fs::write(
        unit.join("port/src/lib.rt"),
        "pub fn count(n: i64) -> i64 { n + 1 }\n",
    )
    .unwrap();
    let refreshed = server.call("refresh_unit", json!({"unit": unit}));
    assert_eq!(refreshed["status"], "SUCCESS", "{refreshed}");
    assert!(
        refreshed["result"]["files"]
            .to_string()
            .contains("result ≡ n +ℤ 1")
    );
    server.close();
}

#[test]
fn without_rattle_everything_that_needs_it_is_blocked() {
    let scratch = Scratch::new();
    let mut server = Server::new(&[]);
    let tools = server.call("toolchain_status", json!({}));
    assert_eq!(
        (&tools["status"], &tools["error"]["code"]),
        (&json!("BLOCKED"), &json!("toolchain_missing"))
    );
    assert!(
        tools["result"]["missing"]
            .to_string()
            .contains("bootstrap.sh"),
        "{tools}"
    );
    assert!(
        tools["result"]["runtimes"]["python"]
            .as_str()
            .unwrap()
            .starts_with("Python 3")
    );
    let unit = count_unit(&mut server, &scratch);
    for name in ["compile_unit", "replay_unit", "run_gate"] {
        let blocked = server.call(name, json!({"unit": unit}));
        assert_eq!(blocked["status"], "BLOCKED", "{blocked}");
        assert_eq!(
            blocked["evidence"],
            json!({"compiled": null, "tested": null, "proved": blocked["evidence"]["proved"], "complete_verified": false})
        );
        assert_ne!(blocked["evidence"]["proved"], true);
    }
    let bound = clamp("", "");
    let blocked = server.call("verify_proofs", json!({"unit": bound.unit}));
    assert_eq!(
        (&blocked["status"], &blocked["evidence"]["proved"]),
        (&json!("BLOCKED"), &json!(null))
    );
    let status = server.call("migration_status", json!({"path": *scratch}));
    assert_eq!(status["status"], "PARTIAL");
    server.close();
}

#[test]
fn a_replay_counts_what_passed_failed_and_was_skipped() {
    let scratch = Scratch::new();
    let env = environment(&toolchain(&scratch, Some(&counter("1"))));
    let mut server = Server::new(&env);
    let unit = count_unit(&mut server, &scratch);
    let compiled = server.call("compile_unit", json!({"unit": unit}));
    assert_eq!(compiled["status"], "SUCCESS", "{compiled}");
    assert_eq!(
        compiled["evidence"],
        json!({"compiled": true, "tested": null, "proved": null, "complete_verified": false})
    );
    assert_eq!(
        compiled["result"]["program_sha256"].as_str().unwrap().len(),
        64
    );

    let replayed = server.call(
        "replay_unit",
        json!({"unit": unit, "unseen_inputs": 10, "unseen_seed": 5}),
    );
    assert_eq!(replayed["status"], "SUCCESS", "{replayed}");
    assert_eq!(
        replayed["result"]["recorded"],
        json!({"passed": 20, "failed": 0, "skipped": 0})
    );
    assert!(
        replayed["result"]["unseen"]["passed"].as_u64() >= Some(10),
        "{replayed}"
    );
    assert_eq!(replayed["result"]["unseen"]["failed"], 0);
    assert_eq!(replayed["result"]["unseen"]["seed"], 5);
    assert_eq!(
        (
            &replayed["evidence"]["tested"],
            &replayed["evidence"]["proved"]
        ),
        (&json!(true), &json!(null))
    );

    // A pass without proofs is no success, and says that nothing is proved.
    let gated = server.call("run_gate", json!({"unit": unit, "require_proof": false}));
    assert_eq!(
        (&gated["status"], &gated["result"]["status"]),
        (&json!("PARTIAL"), &json!("PASSED")),
        "{gated}"
    );
    assert_eq!(gated["evidence"]["proved"], json!(null));
    // With them, the same unit fails: it has no contract.
    let gated = server.call("run_gate", json!({"unit": unit}));
    assert_eq!(
        (
            &gated["status"],
            &gated["evidence"]["tested"],
            &gated["evidence"]["proved"]
        ),
        (&json!("FAILED"), &json!(true), &json!(false)),
        "{gated}"
    );

    let cases = Path::new(unit.as_str().unwrap()).join("cases.jsonl");
    let text = std::fs::read_to_string(&cases).unwrap();
    std::fs::write(
        &cases,
        text.lines()
            .skip(1)
            .map(|l| format!("{l}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let refused = server.call("replay_unit", json!({"unit": unit}));
    assert_eq!(
        (&refused["status"], &refused["error"]["code"]),
        (&json!("FAILED"), &json!("untrusted_recording")),
        "{refused}"
    );
    std::fs::remove_file(&cases).unwrap();
    let refused = server.call("replay_unit", json!({"unit": unit}));
    assert_eq!(
        (&refused["status"], &refused["error"]["code"]),
        (&json!("BLOCKED"), &json!("not_recorded"))
    );
    server.close();
}

#[test]
fn a_wrong_port_and_one_that_does_not_compile_fail() {
    let scratch = Scratch::new();
    let env = environment(&toolchain(&scratch, Some(&counter("2"))));
    let mut server = Server::new(&env);
    let unit = count_unit(&mut server, &scratch);
    let replayed = server.call("replay_unit", json!({"unit": unit, "unseen_inputs": 3}));
    assert_eq!(
        (&replayed["status"], &replayed["error"]["code"]),
        (&json!("FAILED"), &json!("behavior_differs"))
    );
    assert_eq!(replayed["evidence"]["tested"], false);
    assert_eq!(replayed["result"]["recorded"]["failed"], 20);
    let unseen = &replayed["result"]["unseen"];
    assert_eq!(unseen["passed"], 0);
    let failed = unseen["failed"].as_u64().unwrap();
    assert!(failed >= 3, "{replayed}");
    assert_eq!(
        replayed["result"]["mismatches"].as_array().unwrap().len() as u64,
        20 + failed
    );

    let broken = Scratch::new();
    let env = environment(&toolchain(&broken, None));
    let mut server = Server::new(&env);
    let unit = count_unit(&mut server, &broken);
    for name in ["compile_unit", "replay_unit", "run_gate"] {
        let failed = server.call(name, json!({"unit": unit}));
        assert_eq!(
            (&failed["status"], &failed["evidence"]["compiled"]),
            (&json!("FAILED"), &json!(false)),
            "{failed}"
        );
        assert!(
            failed.to_string().contains("error: no"),
            "the compiler's words are there: {failed}"
        );
    }
    let status = server.call("migration_status", json!({"path": unit}));
    assert!(
        status["result"]["units"][0]["blockers"]
            .to_string()
            .contains("not ported"),
        "{status}"
    );
    server.close();
}

#[test]
fn a_proof_is_a_success_only_when_everything_held() {
    let c = clamp("", REFUSED);
    let env = environment(&c.tc);
    let mut server = Server::new(&env);
    let proved = server.call("verify_proofs", json!({"unit": c.unit}));
    assert_eq!(proved["status"], "SUCCESS", "{proved}");
    assert_eq!(
        proved["evidence"],
        json!({"compiled": null, "tested": null, "proved": true, "complete_verified": false})
    );
    assert_eq!(
        proved["result"]["proof"]["executable_sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    assert_eq!(proved["result"]["proof"]["toolchain_pinned"], false);

    let gated = server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}));
    assert_eq!(gated["status"], "SUCCESS", "{gated}");
    assert_eq!(
        gated["evidence"],
        json!({"compiled": true, "tested": true, "proved": true, "complete_verified": true})
    );
    let status = server.call("migration_status", json!({"path": c.unit}));
    assert_eq!(
        (&status["status"], &status["result"]["units"][0]["stage"]),
        (&json!("SUCCESS"), &json!("complete")),
        "{status}"
    );

    // The result does not outlive a change to the port.
    let port = c.unit.join("port/src/lib.rt");
    let text = std::fs::read_to_string(&port).unwrap();
    std::fs::write(&port, text + "\n// changed\n").unwrap();
    let status = server.call("migration_status", json!({"path": c.unit}));
    assert_eq!(
        (&status["status"], &status["result"]["units"][0]["stage"]),
        (&json!("PARTIAL"), &json!("in_progress")),
        "{status}"
    );
    assert_eq!(status["next"][0]["tool"], "run_gate");
    server.close();
}

#[test]
fn a_failed_proof_fails_although_the_port_compiles_and_answers() {
    for (proofs, probe, says) in [
        ("echo 'open goal' >&2; exit 1", REFUSED, "open goal"),
        ("", "", "too weak"),
    ] {
        let c = clamp(proofs, probe);
        let mut server = Server::new(&environment(&c.tc));
        let failed = server.call("verify_proofs", json!({"unit": c.unit}));
        assert_eq!(
            (&failed["status"], &failed["error"]["code"]),
            (&json!("FAILED"), &json!("not_proved")),
            "{failed}"
        );
        assert!(
            failed["error"]["message"].as_str().unwrap().contains(says),
            "{failed}"
        );
        assert_eq!(failed["evidence"]["proved"], false);
        let replayed = server.call("replay_unit", json!({"unit": c.unit, "unseen_inputs": 5}));
        assert_eq!(replayed["status"], "SUCCESS", "{replayed}");
        let gated = server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}));
        assert_eq!(gated["status"], "FAILED", "{gated}");
        assert_eq!(
            gated["evidence"],
            json!({"compiled": true, "tested": true, "proved": false, "complete_verified": false})
        );
        let status = server.call("migration_status", json!({"path": c.unit}));
        assert_eq!(status["result"]["units"][0]["stage"], "failed", "{status}");
        server.close();
    }
}

/// An original that is slow to answer, and says when it is at work.
fn slow_unit(scratch: &Path) -> (PathBuf, PathBuf) {
    let unit = replay_unit(scratch);
    let mark = scratch.join("running");
    let text = format!(
        "{SOURCE}\nimport os, time\nopen({mark:?}, 'w').write(str(os.getpid()))\ntime.sleep(120)\n"
    );
    std::fs::write(scratch.join("a.py"), text).unwrap();
    (unit, mark)
}

fn running(mark: &Path) -> u32 {
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        if let Ok(id) = std::fs::read_to_string(mark).unwrap_or_default().parse() {
            return id;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the original did not start");
}

fn gone(id: u32) {
    let end = Instant::now() + PATIENCE;
    while Path::new(&format!("/proc/{id}")).exists() {
        assert!(Instant::now() < end, "process {id} is still there");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_long_call_reports_progress_can_be_cancelled_and_stops_nobody_else() {
    let scratch = Scratch::new();
    let (unit, mark) = slow_unit(&scratch);
    let before = std::fs::read(unit.join("cases.jsonl")).unwrap();
    let mut server = Server::new(&[]);
    let slow = server.request(
        "tools/call",
        json!({"name": "record_original", "arguments": {"unit": unit}, "_meta": {"progressToken": "t"}}),
    );
    let id = running(&mark);
    let progress = server.find(|m| m["method"] == "notifications/progress");
    assert_eq!(progress["params"]["progressToken"], "t");
    // Others are answered meanwhile, also about another unit.
    assert_eq!(server.ask("ping", json!({}))["result"], json!({}));
    let found = server.call("analyze_project", json!({"path": scratch.join("a.py")}));
    assert_eq!(found["status"], "SUCCESS");
    server.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": slow}}).to_string());
    gone(id);
    assert_eq!(server.ask("ping", json!({}))["result"], json!({}));
    assert!(
        server.early.iter().all(|m| m["id"] != slow),
        "a cancelled request has no answer"
    );
    assert_eq!(std::fs::read(unit.join("cases.jsonl")).unwrap(), before);
    server.close();
}

#[test]
fn a_cancelled_gate_leaves_the_last_result() {
    let scratch = Scratch::new();
    let mut tc = toolchain(&scratch, Some(&counter("1")));
    let mark = scratch.join("compiling");
    let slow = scratch.join("bin/slow");
    executable(
        &slow,
        &format!(
            "#!/bin/sh\necho $$ > {0}.x; printf %s $$ > {0}\nexec sleep 120\n",
            mark.display()
        ),
    );
    let good = environment(&tc);
    let mut server = Server::new(&good);
    let unit = count_unit(&mut server, &scratch);
    server.call(
        "run_gate",
        json!({"unit": unit, "require_proof": false, "unseen_inputs": 0}),
    );
    server.close();
    let state = Path::new(unit.as_str().unwrap()).join("rattle-state.json");
    let before = std::fs::read(&state).unwrap();
    tc.rattle = Some(slow);
    let mut server = Server::new(&environment(&tc));
    let call = server.request(
        "tools/call",
        json!({"name": "run_gate", "arguments": {"unit": unit}}),
    );
    let id = running(&mark);
    server.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": call}}).to_string());
    gone(id);
    // The next command on the unit waits for the first one to let go of it.
    let status = server.call("compile_unit", json!({"unit": "/nonexistent"}));
    assert_eq!(status["status"], "FAILED");
    assert_eq!(std::fs::read(&state).unwrap(), before);
    server.close();
}

#[test]
fn the_end_of_the_server_is_the_end_of_what_it_runs() {
    for signal in [None, Some("TERM"), Some("INT")] {
        let scratch = Scratch::new();
        let (unit, mark) = slow_unit(&scratch);
        let mut server = Server::new(&[]);
        server.request(
            "tools/call",
            json!({"name": "record_original", "arguments": {"unit": unit}}),
        );
        let id = running(&mark);
        match signal {
            None => drop(server.input.take()),
            Some(name) => {
                // The shell has its own. Small systems have no other.
                let line = format!("kill -s {name} {}", server.child.id());
                let sent = Command::new("sh").args(["-c", &line]).status();
                assert!(sent.unwrap().success());
            }
        }
        assert_eq!(wait(&mut server.child), Some(0), "{signal:?}");
        gone(id);
    }
}

#[test]
fn calls_on_one_unit_take_turns() {
    let scratch = Scratch::new();
    let mut tc = toolchain(&scratch, Some(&counter("1")));
    let rattle = std::fs::read_to_string(tc.rattle.as_ref().unwrap()).unwrap();
    let alone = scratch.join("alone");
    // A compiler that fails when another one is at work.
    let turn = format!(
        "#!/bin/sh\nmkdir '{0}' || exit 1\nsleep 0.1\n{1}\nrmdir '{0}'\n",
        alone.display(),
        rattle.trim_start_matches("#!/bin/sh\n")
    );
    tc.rattle = Some(scratch.join("bin/turn"));
    executable(&scratch.join("bin/turn"), &turn);
    let mut server = Server::new(&environment(&tc));
    let unit = count_unit(&mut server, &scratch);
    let calls: Vec<u64> = (0..6)
        .map(|n| {
            let name = ["compile_unit", "replay_unit"][n % 2];
            server.request(
                "tools/call",
                json!({"name": name, "arguments": {"unit": unit}}),
            )
        })
        .collect();
    for id in calls {
        let reply = server.answer(id);
        assert_eq!(
            reply["result"]["structuredContent"]["status"], "SUCCESS",
            "{reply}"
        );
    }
    server.close();
}

#[test]
fn a_port_that_knows_the_recording_fails_on_unseen_inputs() {
    let scratch = Scratch::new();
    let cases = scratch.join("rattle-anything/count_rt/cases.jsonl");
    let memory = counter("1").replace(
        "&& echo $((n + 1))",
        &format!(
            "&& if grep -q \"\\[$n\\]\" '{}'; then echo $((n + 1)); else echo 0; fi",
            cases.display()
        ),
    );
    let mut server = Server::new(&environment(&toolchain(&scratch, Some(&memory))));
    let unit = count_unit(&mut server, &scratch);
    let replayed = server.call("replay_unit", json!({"unit": unit}));
    assert_eq!(
        replayed["result"]["recorded"],
        json!({"passed": 20, "failed": 0, "skipped": 0}),
        "{replayed}"
    );
    assert_eq!(
        (&replayed["status"], &replayed["evidence"]["tested"]),
        (&json!("FAILED"), &json!(false))
    );
    // Who asks for no unseen inputs is told what that leaves open.
    let replayed = server.call("replay_unit", json!({"unit": unit, "unseen_inputs": 0}));
    assert!(
        replayed["warnings"]
            .to_string()
            .contains("no unseen inputs"),
        "{replayed}"
    );
    server.close();
}

#[test]
fn requests_that_were_sent_before_the_input_ended_are_answered() {
    let mut server = Server::new(&[]);
    let id = server.request(
        "tools/call",
        json!({"name": "toolchain_status", "arguments": {}}),
    );
    drop(server.input.take());
    assert_eq!(
        server.answer(id)["result"]["structuredContent"]["status"],
        "BLOCKED"
    );
    assert_eq!(wait(&mut server.child), Some(0));
    // A client that leaves without a word is no error either.
    Server::start(&[]).close();
}

#[test]
fn the_client_of_the_official_sdk_can_use_it() {
    use rmcp::ServiceExt;
    use rmcp::model::CallToolRequestParams;
    use rmcp::transport::TokioChildProcess;

    let c = clamp("", REFUSED);
    let env = environment(&c.tc);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let transport =
            TokioChildProcess::new(tokio::process::Command::from(command(&env))).unwrap();
        let client = ().serve(transport).await.unwrap();
        let server = client.peer_info().unwrap();
        assert_eq!(server.server_info.as_ref().unwrap().name, "rattle-anything");
        let tools = client.list_all_tools().await.unwrap();
        assert_eq!(tools.iter().map(|t| &*t.name).collect::<Vec<_>>(), TOOLS);
        let mut call = CallToolRequestParams::new("run_gate");
        call.arguments = json!({"unit": c.unit, "unseen_inputs": 5})
            .as_object()
            .cloned();
        let result = client.call_tool(call).await.unwrap();
        let result = checked("run_gate", &serde_json::to_value(result).unwrap());
        assert_eq!(result["status"], "SUCCESS", "{result}");
        client.cancel().await.unwrap();
    });
}
