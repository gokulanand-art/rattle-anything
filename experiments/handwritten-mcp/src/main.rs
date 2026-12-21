//! A separate, hand-written MCP stdio prototype. It exists only to compare protocol behaviour,
//! dependencies, binary size, startup and memory with the rmcp-based product server.
//!
//! It is not wired into `rattle-anything mcp` and does not replace rmcp. It implements the small
//! protocol surface needed for the comparison: initialize, notifications/initialized, ping,
//! tools/list and tools/call (with closed argument schemas), plus JSON-RPC errors.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2024-11-05"];

fn tool(name: &str) -> Value {
    json!({
        "name": name,
        "title": "Echo",
        "description": "Experiment tool: returns the text it is given. It runs no project code.",
        "inputSchema": {
            "type": "object",
            "properties": {"text": {"type": "string", "description": "Text to return"}},
            "required": ["text"],
            "additionalProperties": false
        },
        "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}
    })
}

fn result(id: &Value, value: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": value})
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn handle(message: &Value) -> Option<Value> {
    let id = message.get("id");
    let method = message["method"].as_str().unwrap_or_default();
    // Notifications have no id and get no answer.
    let Some(id) = id else {
        return None;
    };
    match method {
        "initialize" => {
            let asked = message["params"]["protocolVersion"].as_str().unwrap_or_default();
            let agreed = if VERSIONS.contains(&asked) { asked } else { VERSIONS[0] };
            Some(result(id, json!({
                "protocolVersion": agreed,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "handwritten-mcp", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Separate experiment. Not the product MCP server."
            })))
        }
        "ping" => Some(result(id, json!({}))),
        "tools/list" => Some(result(id, json!({"tools": [tool("echo")]}))),
        "tools/call" => {
            let name = message["params"]["name"].as_str().unwrap_or_default();
            if name != "echo" {
                return Some(error(id, -32602, &format!("there is no tool `{name}`")));
            }
            let Some(arguments) = message["params"]["arguments"].as_object() else {
                return Some(error(id, -32602, "`arguments` has to be an object"));
            };
            if let Some(extra) = arguments.keys().find(|k| k.as_str() != "text") {
                return Some(error(id, -32602, &format!("unknown argument `{extra}`")));
            }
            let Some(text) = arguments.get("text").and_then(Value::as_str) else {
                return Some(error(id, -32602, "missing string argument `text`"));
            };
            let body = json!({"content": [{"type": "text", "text": text}], "isError": false});
            Some(result(id, body))
        }
        other => Some(error(id, -32601, &format!("unknown method `{other}`"))),
    }
}

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => handle(&message),
            Err(e) => Some(error(&Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(reply) = reply
            && writeln!(out, "{reply}").is_err()
        {
            break;
        }
    }
}
