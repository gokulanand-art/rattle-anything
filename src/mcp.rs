//! An MCP server over standard input and output: JSON-RPC 2.0, one message on each line.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

use crate::commands::{self, Answer};
use crate::gate::GateOptions;
use crate::{recording, scaffold};

/// Newest first. A client that asks for another one is offered the first.
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Moves Python and TypeScript functions to Rattle. Order of work: analyze, \
new, record, write the port (and, for a unit with proofs, its contracts in rattle-anything.json, then \
refresh), gate. A gate's `status` is the verdict; only `complete_verified` means that a contract is \
proved about the program that answered the cases. Edit nothing but the port, its specs and proofs, and \
the contracts. A person has to read the contracts: no tool can say that they describe the original.";

pub fn serve(input: impl BufRead, mut output: impl Write) -> Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = answer(&line) {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn answer(line: &str) -> Option<Value> {
    let fail = |id: &Value, code: i64, message: &str| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}});
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return Some(fail(&Value::Null, -32700, "this is no JSON"));
    };
    let Some(method) = request["method"].as_str() else {
        return Some(fail(&request["id"], -32600, "a request names a method"));
    };
    // Without an id it is a notification, which gets no answer.
    let id = request.get("id")?;
    let params = &request["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = PROTOCOLS
                .iter()
                .find(|p| **p == asked)
                .unwrap_or(&PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "rattle-anything", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if !TOOLS.iter().any(|t| t.name == name) {
                return Some(fail(id, -32602, &format!("there is no tool `{name}`")));
            }
            let empty = Map::new();
            match call(name, params["arguments"].as_object().unwrap_or(&empty)) {
                Ok(answer) => json!({
                    "content": [{"type": "text", "text": answer.text}],
                    "structuredContent": answer.json,
                    "isError": !answer.good,
                }),
                Err(e) => json!({
                    "content": [{"type": "text", "text": format!("{e:#}")}],
                    "isError": true,
                }),
            }
        }
        _ => return Some(fail(id, -32601, &format!("there is no method `{method}`"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

struct Tool {
    name: &'static str,
    description: &'static str,
    /// Name, JSON type and meaning. The first ones are required.
    arguments: &'static [(&'static str, &'static str, &'static str)],
    required: usize,
    writes: bool,
}

const UNIT: (&str, &str, &str) = ("unit", "string", "The unit's folder");

const TOOLS: [Tool; 11] = [
    Tool {
        name: "doctor",
        description: "Which parts of the Rattle toolchain this machine has, and what is missing",
        arguments: &[],
        required: 0,
        writes: false,
    },
    Tool {
        name: "analyze",
        description: "The functions of a Python, TypeScript or JavaScript file or folder, and which can move to Rattle. Runs none of their code",
        arguments: &[("path", "string", "A source file or a folder")],
        required: 1,
        writes: false,
    },
    Tool {
        name: "new",
        description: "Make a unit for functions of one source file. Replaces nothing that exists",
        arguments: &[
            ("source", "string", "The source file"),
            ("functions", "array", "Only these functions"),
            ("out", "string", "The unit's folder"),
            ("name", "string", "The Rattle crate's name"),
            (
                "prove",
                "boolean",
                "Lay it out for proofs, or not; decided by its functions when absent",
            ),
        ],
        required: 1,
        writes: true,
    },
    Tool {
        name: "record",
        description: "Run the original on generated inputs and keep its answers. Replaces the unit's recording",
        arguments: &[
            UNIT,
            ("cases", "integer", "Generated inputs per function"),
            ("seed", "integer", "Seed of the generated inputs"),
            (
                "int_low",
                "integer",
                "Smallest generated integer; needs int_high",
            ),
            (
                "int_high",
                "integer",
                "Largest generated integer; needs int_low",
            ),
            (
                "inputs",
                "string",
                "A file with more inputs, one {\"fn\", \"args\"} on each line",
            ),
        ],
        required: 1,
        writes: true,
    },
    Tool {
        name: "refresh",
        description: "Write a unit's generated files again, after a change to its manifest",
        arguments: &[UNIT],
        required: 1,
        writes: true,
    },
    Tool {
        name: "compile",
        description: "Compile the port without proofs",
        arguments: &[UNIT],
        required: 1,
        writes: true,
    },
    Tool {
        name: "diff",
        description: "Ask the compiled port what the original was asked, and compare the answers",
        arguments: &[UNIT],
        required: 1,
        writes: false,
    },
    Tool {
        name: "verify",
        description: "Prove a unit's contracts with Rattle and AnTT",
        arguments: &[UNIT],
        required: 1,
        writes: true,
    },
    Tool {
        name: "gate",
        description: "Compile, prove and compare a unit. The native core gives the verdict",
        arguments: &[
            UNIT,
            ("proof", "boolean", "Require proofs (default true)"),
            (
                "held_out_cases",
                "integer",
                "Inputs per function beyond the recorded ones",
            ),
            (
                "held_out_seed",
                "integer",
                "Use the inputs of an earlier run",
            ),
        ],
        required: 1,
        writes: true,
    },
    Tool {
        name: "status",
        description: "What the last gate found. Runs nothing",
        arguments: &[UNIT],
        required: 1,
        writes: false,
    },
    Tool {
        name: "explain_error",
        description: "What the last gate refused, and what to do. Runs nothing",
        arguments: &[UNIT],
        required: 1,
        writes: false,
    },
];

fn tools() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|t| {
            let properties: Map<String, Value> = t
                .arguments
                .iter()
                .map(|(name, kind, meaning)| {
                    let mut schema = json!({"type": kind, "description": meaning});
                    if *kind == "array" {
                        schema["items"] = json!({"type": "string"});
                    }
                    ((*name).to_string(), schema)
                })
                .collect();
            let required: Vec<_> = t.arguments[..t.required].iter().map(|a| a.0).collect();
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": {
                    "type": "object", "properties": properties, "required": required,
                    "additionalProperties": false,
                },
                "annotations": {"readOnlyHint": !t.writes, "openWorldHint": false},
            })
        })
        .collect()
}

fn call(name: &str, args: &Map<String, Value>) -> Result<Answer> {
    let tool = TOOLS
        .iter()
        .find(|t| t.name == name)
        .context("no such tool")?;
    for (key, value) in args {
        let Some((_, kind, _)) = tool.arguments.iter().find(|a| a.0 == key) else {
            bail!("`{name}` has no argument `{key}`");
        };
        let right = match *kind {
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "integer" => value.is_i64() || value.is_u64(),
            _ => value
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_string)),
        };
        if !right {
            bail!("`{key}` has to be of type {kind}");
        }
    }
    for (key, _, _) in &tool.arguments[..tool.required] {
        if !args.contains_key(*key) {
            bail!("`{name}` needs `{key}`");
        }
    }
    let path = |key: &str| args.get(key).and_then(Value::as_str).map(PathBuf::from);
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_string);
    let count = |key: &str, default: u64| match args.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .with_context(|| format!("`{key}` cannot be negative")),
    };
    let unit = path("unit").unwrap_or_default();
    match name {
        "doctor" => commands::doctor(),
        "analyze" => commands::analyze(&path("path").unwrap_or_default()),
        "new" => {
            let only = args.get("functions").and_then(Value::as_array);
            let options = scaffold::Options {
                out: path("out"),
                crate_name: text("name"),
                only: only
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
                prove: args.get("prove").and_then(Value::as_bool),
            };
            commands::new(&path("source").unwrap_or_default(), &options)
        }
        "record" => {
            let int = |key: &str| args.get(key).and_then(Value::as_i64);
            let int_range = match (int("int_low"), int("int_high")) {
                (None, None) => None,
                (Some(low), Some(high)) => Some((low, high)),
                _ => bail!("`int_low` and `int_high` go together"),
            };
            let options = recording::Options {
                cases: count("cases", 200)? as usize,
                seed: count("seed", 1)?,
                int_range,
                inputs: path("inputs"),
            };
            commands::record(&unit, &options)
        }
        "refresh" => commands::refresh(&unit),
        "compile" => commands::compile(&unit),
        "diff" => commands::diff(&unit, None),
        "verify" => commands::verify(&unit),
        "gate" => {
            let default = GateOptions::default();
            let options = GateOptions {
                require_proof: args.get("proof").and_then(Value::as_bool).unwrap_or(true),
                held_out: count("held_out_cases", default.held_out as u64)? as usize,
                held_out_seed: match args.get("held_out_seed") {
                    None => None,
                    Some(_) => Some(count("held_out_seed", 0)?),
                },
                ..default
            };
            commands::gate(&unit, &options, None)
        }
        "status" => commands::status(&unit),
        "explain_error" => commands::explain(&unit),
        _ => bail!("there is no tool `{name}`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(method: &str, params: Value) -> Value {
        answer(&json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string())
            .unwrap()
    }

    #[test]
    fn the_handshake_keeps_a_known_version_and_offers_one_otherwise() {
        let version = |asked: &str| {
            ask("initialize", json!({"protocolVersion": asked}))["result"]["protocolVersion"]
                .clone()
        };
        assert_eq!(version("2024-11-05"), "2024-11-05");
        assert_eq!(version("1999-01-01"), PROTOCOLS[0]);
        assert!(answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    }

    #[test]
    fn what_is_not_there_is_an_error() {
        assert_eq!(answer("{").unwrap()["error"]["code"], -32700);
        assert_eq!(ask("nope", json!({}))["error"]["code"], -32601);
        assert_eq!(
            ask("tools/call", json!({"name": "nope"}))["error"]["code"],
            -32602
        );
        for (name, args, says) in [
            ("gate", json!({}), "needs `unit`"),
            ("gate", json!({"unit": 3}), "type string"),
            (
                "gate",
                json!({"unit": "a", "no_proof": true}),
                "no argument `no_proof`",
            ),
            ("gate", json!({"unit": "/nonexistent"}), "no unit in"),
            ("record", json!({"unit": "a", "int_low": 1}), "go together"),
        ] {
            let reply = ask("tools/call", json!({"name": name, "arguments": args}));
            assert_eq!(reply["result"]["isError"], true);
            let text = reply["result"]["content"][0]["text"].as_str().unwrap();
            assert!(text.contains(says), "{says}: {text}");
        }
    }

    #[test]
    fn every_listed_tool_can_be_called() {
        for tool in tools() {
            let name = tool["name"].as_str().unwrap();
            let Err(e) = call(name, &Map::from_iter([("x".to_string(), json!(1))])) else {
                panic!("{name} took an unknown argument");
            };
            assert!(e.to_string().contains("no argument"), "{name}: {e}");
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
    }
}
