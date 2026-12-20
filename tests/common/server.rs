//! The server as a program of its own, and its protocol line by line.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use super::{SOURCE, replay_unit};
use serde_json::{Value, json};

/// Long enough for a busy machine. Nothing waits for it unless a test fails.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// The server, with every folder open to it.
pub fn command(env: &[(&str, PathBuf)]) -> Command {
    bare(env, &["--root", "/"])
}

/// The server with these options, started in `/`.
pub fn bare(env: &[(&str, PathBuf)], options: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_rattle-anything"));
    c.arg("mcp").args(options).current_dir("/");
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

pub struct Server {
    pub child: Child,
    pub input: Option<ChildStdin>,
    lines: Receiver<String>,
    /// Answers and notifications that came while another was awaited.
    pub early: Vec<Value>,
    id: u64,
}

impl Server {
    /// Started, and not yet greeted.
    pub fn start(env: &[(&str, PathBuf)]) -> Server {
        Server::run(command(env))
    }

    /// Started with these options, and greeted.
    pub fn with(env: &[(&str, PathBuf)], options: &[&str]) -> Server {
        let mut server = Server::run(bare(env, options));
        server.greet("2025-06-18");
        server
    }

    pub fn run(mut command: Command) -> Server {
        let mut child = command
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

    pub fn new(env: &[(&str, PathBuf)]) -> Server {
        let mut server = Server::start(env);
        server.greet("2025-06-18");
        server
    }

    pub fn greet(&mut self, version: &str) -> Value {
        let hello = self.ask(
            "initialize",
            json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
        );
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string());
        hello["result"].clone()
    }

    pub fn send(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    pub fn request(&mut self, method: &str, params: Value) -> u64 {
        self.id += 1;
        let id = self.id;
        self.send(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
        id
    }

    /// The next message. Every line of standard output has to be one.
    pub fn message(&mut self) -> Value {
        let line = self
            .lines
            .recv_timeout(PATIENCE)
            .expect("the server said nothing");
        let message: Value =
            serde_json::from_str(&line).expect("standard output holds only messages");
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
        message
    }

    pub fn find(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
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

    pub fn answer(&mut self, id: u64) -> Value {
        self.find(|m| m["id"] == id)
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.request(method, params);
        self.answer(id)
    }

    /// Calls a tool, and gives its result after holding it to what every result promises.
    pub fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.ask("tools/call", json!({"name": name, "arguments": arguments}));
        checked(name, &reply["result"])
    }

    /// Closes the input, and waits for the server to end by itself.
    pub fn close(mut self) {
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

pub fn wait(child: &mut Child) -> Option<i32> {
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the server did not end");
}

pub fn checked(name: &str, result: &Value) -> Value {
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
pub fn count_unit(server: &mut Server, scratch: &Path) -> Value {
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
pub fn counter(step: &str) -> String {
    format!(
        "#!/bin/sh\ntab=$(printf '\\t')\nwhile IFS=$tab read -r fn n; do\n  [ \"$fn\" = count ] && echo $((n + {step})) || printf 'error\\tUnknownFunction\\n'\ndone\n"
    )
}

/// An original that is slow to answer, and says when it is at work.
pub fn slow_unit(scratch: &Path) -> (PathBuf, PathBuf) {
    let unit = replay_unit(scratch);
    let mark = scratch.join("running");
    let text = format!(
        "{SOURCE}\nimport os, time\nopen({mark:?}, 'w').write(str(os.getpid()))\ntime.sleep(120)\n"
    );
    std::fs::write(scratch.join("a.py"), text).unwrap();
    (unit, mark)
}

pub fn running(mark: &Path) -> u32 {
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        if let Ok(id) = std::fs::read_to_string(mark)
            .unwrap_or_default()
            .trim()
            .parse()
        {
            return id;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the original did not start");
}

pub fn gone(id: u32) {
    let end = Instant::now() + PATIENCE;
    while Path::new(&format!("/proc/{id}")).exists() {
        assert!(Instant::now() < end, "process {id} is still there");
        std::thread::sleep(Duration::from_millis(5));
    }
}
