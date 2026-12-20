//! Python, read by Python's own `ast` module in a separate process.

use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::{Constants, Found, Param, Signature};
use crate::types::Type;

const READER: &str = include_str!("python.py");

#[derive(Deserialize)]
struct Read {
    name: String,
    line: u32,
    lines: u32,
    refused: Option<String>,
    signature: Option<ReadSignature>,
    effects: Vec<String>,
    loops: bool,
    #[serde(flatten)]
    constants: Constants,
}

#[derive(Deserialize)]
struct ReadSignature {
    params: Vec<ReadParam>,
    returns: Type,
}

#[derive(Deserialize)]
struct ReadParam {
    name: String,
    #[serde(rename = "type")]
    ty: Type,
}

pub(super) fn read(text: &str) -> Result<Vec<Found>> {
    let mut python = Command::new("python3");
    // Isolated: no module of the folder it starts in can replace one that the reader imports.
    python.args(["-I", "-c", READER]);
    let out =
        crate::process::output_with_input(&mut python, text.as_bytes(), Duration::from_secs(60))
            .context("Python files are read with `python3`")?;
    if !out.success() {
        let error = out.stderr_text();
        bail!(
            "{}",
            error.trim().lines().last().unwrap_or("python3 failed")
        );
    }
    let read: Vec<Read> = serde_json::from_slice(&out.stdout)?;
    Ok(read
        .into_iter()
        .map(|f| Found {
            name: f.name,
            line: f.line,
            lines: f.lines,
            signature: match (f.refused, f.signature) {
                (None, Some(s)) => Ok(Signature {
                    returns: s.returns,
                    params: s
                        .params
                        .into_iter()
                        .map(|p| Param {
                            name: p.name,
                            ty: p.ty,
                        })
                        .collect(),
                }),
                (reason, _) => Err(reason.unwrap_or_else(|| "its signature is unclear".into())),
            },
            effects: f.effects,
            loops: f.loops,
            constants: f.constants,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::super::{Function, Plan};
    use super::*;

    fn plans(text: &str) -> Vec<(String, Plan, String)> {
        read(text)
            .unwrap()
            .into_iter()
            .map(Function::from)
            .map(|f| (f.name, f.plan, f.reason.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn each_function_gets_a_plan_or_a_reason() {
        let found = plans(
            r#"
import time as clock
from random import random

def clamp(n: int, low: int, high: int) -> int:
    return max(low, min(n, high))

def total(xs: list[int]) -> int:
    return sum(x for x in xs)

def quote(text: "str") -> str:
    return text

def untyped(n): return n
def stamp(n: int) -> int: return int(clock.time()) + n
def draw(n: int) -> float: return random()
def shout(text: str) -> None: print(text)
def nested(xs: list[list[int]]) -> int: return 0
def rest(*xs: int) -> int: return 0
def extra(n: int = 3) -> int: return n
def many(n: int):
    yield n
async def later(n: int) -> int: return n
def _private(n: int) -> int: return n
def down(n: int) -> int: return down(n - 1) if n > 0 else 0
def match(n: int) -> int: return n
"#,
        );
        let expect = [
            ("clamp", Plan::Prove, ""),
            ("total", Plan::Replay, ""),
            ("quote", Plan::Replay, ""),
            ("untyped", Plan::Stay, "no type annotation"),
            ("stamp", Plan::Stay, "reads the clock"),
            ("draw", Plan::Stay, "random numbers"),
            ("shout", Plan::Stay, "prints"),
            ("nested", Plan::Stay, "flat lists"),
            ("rest", Plan::Stay, "any number"),
            ("extra", Plan::Stay, "default values"),
            ("many", Plan::Stay, "generator"),
            ("later", Plan::Stay, "async"),
            ("down", Plan::Replay, ""),
            ("match", Plan::Stay, "no name"),
        ];
        assert_eq!(found.len(), expect.len(), "{found:?}");
        for ((name, plan, reason), (n, p, r)) in found.iter().zip(expect) {
            assert_eq!((name.as_str(), *plan), (n, p), "{reason}");
            assert!(
                reason.contains(r) && reason.is_empty() == r.is_empty(),
                "{n}: {reason}"
            );
        }
    }

    #[test]
    fn reading_a_file_does_not_run_it() {
        assert_eq!(
            plans("raise SystemExit(3)\ndef f(n: int) -> int: return n\n").len(),
            1
        );
    }

    #[test]
    fn constants_are_kept_for_inputs() {
        let f =
            &read("def f(n: int) -> bool:\n    \"doc\"\n    return n > 42 or str(n) == \"7x\"\n")
                .unwrap()[0];
        assert_eq!(
            (&f.constants.ints[..], &f.constants.strings[..]),
            (&[42][..], &["7x".to_string()][..])
        );
    }
}
