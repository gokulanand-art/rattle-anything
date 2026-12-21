//! Asks a port's driver what the original was asked, and compares the answers.
//!
//! A mismatch is a mismatch however it arises: another value, an error where the original had a
//! value, an error of another type, a crash, or a driver that never answers.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use crate::driver::{escape, unescape};
use crate::types::Type;
use crate::unit::Unit;
use crate::{inputs, process, recording};

const CASE_TIMEOUT: Duration = Duration::from_secs(10);
/// How many differences an answer lists. The counts cover all of them.
const SHOWN: usize = 100;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Outcome {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    /// The first of them.
    pub mismatches: Vec<Value>,
}

impl Outcome {
    pub fn matches(&self) -> bool {
        self.failed == 0 && self.passed == self.total && self.total > 0
    }
}

fn int_of(v: &Value) -> Option<i64> {
    // A whole float is no integer in Python, and the recording says which one it was.
    v.as_i64()
}

pub(crate) fn float_of(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    match v.get("$num")?.as_str()? {
        "-0" => Some(-0.0),
        "NaN" => Some(f64::NAN),
        "Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        _ => None,
    }
}

pub(crate) fn float_json(n: f64) -> Value {
    if n.is_nan() {
        json!({"$num": "NaN"})
    } else if n.is_infinite() {
        json!({"$num": if n > 0.0 { "Infinity" } else { "-Infinity" }})
    } else if n == 0.0 && n.is_sign_negative() {
        json!({"$num": "-0"})
    } else {
        json!(n)
    }
}

/// Whether a port's `t` can hold the recorded value.
pub fn fits(v: &Value, t: &Type) -> bool {
    encode(v, t).is_ok()
}

fn encode(v: &Value, t: &Type) -> Result<String, String> {
    let wrong = || {
        let text: String = v.to_string().chars().take(40).collect();
        format!("{text} is no {}", t.protocol())
    };
    match t {
        Type::Bool => v.as_bool().map(|b| b.to_string()).ok_or_else(wrong),
        Type::Int => int_of(v).map(|n| n.to_string()).ok_or_else(wrong),
        Type::Float => float_of(v).map(|n| n.to_string()).ok_or_else(wrong),
        Type::Str => v.as_str().map(escape).ok_or_else(wrong),
        Type::Unit => v.is_null().then(|| "unit".to_string()).ok_or_else(wrong),
        Type::List(item) => {
            let items = v.as_array().ok_or_else(wrong)?;
            let parts: Result<Vec<_>, _> = items.iter().map(|i| encode(i, item)).collect();
            Ok(parts?.join(","))
        }
    }
}

/// The line that asks a driver for one case.
pub fn line(unit: &Unit, case: &Value) -> Result<String, String> {
    let name = case["fn"].as_str().unwrap_or_default();
    let Some(f) = unit.functions.iter().find(|f| f.name == name) else {
        return Err(format!("the unit has no function `{name}`"));
    };
    let args = case["args"].as_array().map_or(&[][..], Vec::as_slice);
    if args.len() != f.params.len() {
        return Err(format!(
            "`{name}` takes {} arguments, not {}",
            f.params.len(),
            args.len()
        ));
    }
    let mut out = name.to_string();
    for (arg, p) in args.iter().zip(&f.params) {
        out.push('\t');
        out.push_str(&encode(arg, &p.ty).map_err(|e| format!("argument `{}`: {e}", p.name))?);
    }
    Ok(out)
}

/// A driver's answer as the recording would write it.
fn decode(s: &str, t: &Type) -> Result<Value, String> {
    let wrong = || format!("the driver answered `{s}`, which is no {}", t.protocol());
    match t {
        Type::Bool => match s {
            "true" => Ok(json!(true)),
            "false" => Ok(json!(false)),
            _ => Err(wrong()),
        },
        Type::Int => s.parse::<i64>().map(Value::from).map_err(|_| wrong()),
        Type::Float => {
            let n: f64 = s.parse().map_err(|_| wrong())?;
            Ok(if n.is_finite() {
                json!(n)
            } else if n.is_nan() {
                json!({"$num": "NaN"})
            } else {
                json!({"$num": if n > 0.0 { "Infinity" } else { "-Infinity" }})
            })
        }
        Type::Str => unescape(s).map(Value::String).ok_or_else(wrong),
        Type::Unit => (s == "unit").then_some(Value::Null).ok_or_else(wrong),
        Type::List(_) if s.is_empty() => Ok(json!([])),
        Type::List(item) => s.split(',').map(|part| decode(part, item)).collect(),
    }
}

/// Equal as `t`. Floats are equal bit for bit, except that every NaN is one value.
fn same(expected: &Value, actual: &Value, t: &Type) -> bool {
    match t {
        Type::Float => match (float_of(expected), float_of(actual)) {
            (Some(a), Some(b)) => a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
            _ => false,
        },
        Type::List(item) => match (expected.as_array(), actual.as_array()) {
            (Some(a), Some(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, item))
            }
            _ => false,
        },
        _ => expected == actual,
    }
}

enum DriverReply {
    Value(String),
    Error(String),
    Aborted(String),
}

/// Case lines for one process. All of them fit in a pipe, so writing them can't block.
const BATCH_BYTES: usize = 32 * 1024;

/// The answer to each line. The driver takes many lines at once, so a batch is one process. If it
/// does not give one answer for each line (a panic ends it), each line of the batch gets a process
/// of its own, which names the case.
enum BatchResult {
    Replies(Vec<DriverReply>),
    /// Driver exited early or desynced markers; re-run individually to locate the offending case.
    CrashOrMisaligned,
    /// Batch timed out, was cancelled, or driver could not start; do not amplify per line.
    Fatal(String),
}

fn replay(driver: &Path, lines: &[String]) -> Vec<Result<DriverReply, String>> {
    let mut replies = Vec::with_capacity(lines.len());
    let mut rest = lines;
    while !rest.is_empty() {
        let mut bytes = 0;
        let fits = rest
            .iter()
            .take_while(|line| {
                bytes += line.len() + 1;
                bytes <= BATCH_BYTES
            })
            .count();
        let (batch, later) = rest.split_at(fits.max(1));
        rest = later;
        match run_batch(driver, batch) {
            BatchResult::Replies(answers) => replies.extend(answers.into_iter().map(Ok)),
            BatchResult::CrashOrMisaligned => {
                replies.extend(batch.iter().map(|line| run_driver(driver, line)))
            }
            BatchResult::Fatal(message) => {
                replies.extend(batch.iter().map(|_| Err(message.clone())));
                replies.extend(later.iter().map(|_| Err(message.clone())));
                break;
            }
        }
    }
    replies
}

/// A line that every generated driver refuses in one way. One follows each case, so an answer too
/// many here and one too few there can't look like an answer for each.
const MARKER: &str = "#";
const MARKED: &str = "error\tUnknownFunction";

fn run_batch(driver: &Path, lines: &[String]) -> BatchResult {
    if lines.len() < 2 {
        return BatchResult::CrashOrMisaligned;
    }
    let input: String = lines
        .iter()
        .map(|line| format!("{line}\n{MARKER}\n"))
        .collect();
    let mut cmd = Command::new(driver);
    let out = match process::output_with_input(&mut cmd, input.as_bytes(), CASE_TIMEOUT) {
        Ok(out) => out,
        Err(e) => {
            let message = format!("running driver {}: {e:#}", driver.display());
            return BatchResult::Fatal(message);
        }
    };
    let text = out.stdout_text();
    let Some(stripped) = text.strip_suffix('\n') else {
        return BatchResult::CrashOrMisaligned;
    };
    let answers: Vec<&str> = stripped.split('\n').collect();
    let aligned = answers.len() == 2 * lines.len() && answers.chunks(2).all(|c| c[1] == MARKED);
    if out.success() && aligned {
        BatchResult::Replies(answers.chunks(2).map(|c| answer(c[0])).collect())
    } else {
        BatchResult::CrashOrMisaligned
    }
}

fn answer(line: &str) -> DriverReply {
    match line.strip_prefix("error\t") {
        Some(class) => DriverReply::Error(class.to_string()),
        None => DriverReply::Value(line.to_string()),
    }
}

fn run_driver(driver: &Path, line: &str) -> Result<DriverReply, String> {
    let input = format!("{line}\n");
    let mut cmd = Command::new(driver);
    let out = process::output_with_input(&mut cmd, input.as_bytes(), CASE_TIMEOUT)
        .map_err(|e| format!("running driver {}: {e:#}", driver.display()))?;
    let text = out.stdout_text();
    let first = text.lines().next().unwrap_or_default().to_string();
    if !out.success() {
        return Ok(DriverReply::Aborted(format!(
            "driver exited {} (panic/abort or crash)",
            out.status
        )));
    }
    if text.lines().count() > 1 {
        return Ok(DriverReply::Aborted(format!(
            "driver printed {} lines for one case",
            text.lines().count()
        )));
    }
    if text.is_empty() {
        // An empty line is a value (empty string, empty list); no bytes at
        // all is the driver saying nothing.
        return Ok(DriverReply::Aborted(
            "driver produced no output".to_string(),
        ));
    }
    Ok(answer(&first))
}

/// Every recorded case, asked of `driver`.
pub fn diff(dir: &Path, driver: &Path) -> Result<Outcome> {
    let unit = Unit::load(dir)?;
    let (_, cases) = recording::trusted(dir, &unit)?;
    Ok(compare(&unit, driver, &cases))
}

pub struct HeldOut {
    pub seed: u64,
    pub outcome: Outcome,
    /// Inputs whose answer the port's types can't hold. The port makes no claim about them.
    pub outside: usize,
    pub int_range: Option<inputs::Range>,
}

/// Runs the original and `driver` on inputs that the recording doesn't hold.
pub fn held_out(dir: &Path, driver: &Path, count: usize, seed: Option<u64>) -> Result<HeldOut> {
    let unit = Unit::load(dir)?;
    let (recorded, cases) = recording::trusted(dir, &unit)?;
    let seed = seed.unwrap_or_else(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        now.map_or(0, |d| d.as_nanos() as u64 >> 10)
    });
    let drawn = inputs::held_out(&unit.wanted(dir)?, &cases, count, seed, recorded.int_range);
    if drawn.is_empty() {
        bail!("the recording holds every input that can be drawn");
    }
    let (asked, _) = recording::ask(&unit, dir, &drawn)?;
    if asked.is_empty() {
        bail!("no answer to the inputs drawn with seed {seed} fits the port's types");
    }
    Ok(HeldOut {
        seed,
        outside: drawn.len() - asked.len(),
        outcome: compare(&unit, driver, &asked),
        int_range: recorded.int_range,
    })
}

pub(crate) fn compare(unit: &Unit, driver: &Path, cases: &[Value]) -> Outcome {
    let lines: Vec<Result<String, String>> = cases.iter().map(|c| line(unit, c)).collect();
    let asked: Vec<String> = lines.iter().flatten().cloned().collect();
    let mut replies = replay(driver, &asked).into_iter();
    let mut outcome = Outcome {
        total: cases.len(),
        ..Default::default()
    };
    for (case, line) in cases.iter().zip(lines) {
        let reply = line.and_then(|_| replies.next().unwrap_or(Err("no answer".to_string())));
        match judge(unit, case, reply) {
            None => outcome.passed += 1,
            Some(actual) => {
                outcome.failed += 1;
                if outcome.mismatches.len() < SHOWN {
                    let expected = case.get("ok").cloned().unwrap_or_else(
                        || json!({"error_type": case["error_type"], "error": case["error"]}),
                    );
                    outcome.mismatches.push(json!({
                        "fn": case["fn"], "args": case["args"], "expected": expected, "actual": actual,
                    }));
                }
            }
        }
    }
    outcome
}

/// The first case that `driver` gets wrong. It stops there, and does not ask again which case it was that
/// ended the program or never came back: that a batch had no answers is enough.
pub(crate) fn first_difference(unit: &Unit, driver: &Path, cases: &[Value]) -> Option<Value> {
    for some in cases.chunks(25) {
        let mut lines = Vec::with_capacity(some.len());
        for case in some {
            match line(unit, case) {
                Ok(encoded) => lines.push(encoded),
                Err(_) => return Some(case.clone()),
            }
        }
        let replies = match run_batch(driver, &lines) {
            BatchResult::Replies(replies) => replies,
            // A batch is two lines or more.
            BatchResult::CrashOrMisaligned if lines.len() == 1 => {
                match run_driver(driver, &lines[0]) {
                    Ok(reply) => vec![reply],
                    Err(_) => return some.first().cloned(),
                }
            }
            BatchResult::CrashOrMisaligned | BatchResult::Fatal(_) => {
                return some.first().cloned();
            }
        };
        for (case, reply) in some.iter().zip(replies) {
            if judge(unit, case, Ok(reply)).is_some() {
                return Some(case.clone());
            }
        }
    }
    None
}

/// What the driver did instead, or nothing if it did the same.
fn judge(unit: &Unit, case: &Value, reply: Result<DriverReply, String>) -> Option<Value> {
    let returns = &unit
        .functions
        .iter()
        .find(|f| case["fn"] == f.name.as_str())?
        .returns;
    let reply = match reply {
        Ok(reply) => reply,
        Err(e) => return Some(json!({"error": e})),
    };
    match (case.get("ok"), reply) {
        (_, DriverReply::Aborted(note)) => Some(json!({"error": note})),
        (Some(expected), DriverReply::Value(raw)) => match decode(&raw, returns) {
            Ok(actual) if same(expected, &actual, returns) => None,
            Ok(actual) => Some(actual),
            Err(e) => Some(json!({"error": e})),
        },
        (None, DriverReply::Value(raw)) => Some(json!({"returned": raw})),
        (Some(_), DriverReply::Error(class)) => Some(json!({"error_type": class})),
        (None, DriverReply::Error(class)) => {
            (case["error_type"] != class.as_str()).then(|| json!({"error_type": class}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ty(name: &str) -> Type {
        Type::try_from(name.to_string()).unwrap()
    }

    #[test]
    fn values_come_back_as_they_went() {
        for (value, name) in [
            (json!(i64::MIN), "int"),
            (json!(9_007_199_254_740_993_i64), "int"),
            (json!(-0.0), "float"),
            (json!(5e-324), "float"),
            (json!(1e300), "float"),
            (json!({"$num": "NaN"}), "float"),
            (json!({"$num": "-Infinity"}), "float"),
            (json!("a,b\t\\"), "string"),
            (json!(""), "string"),
            (json!([""]), "list<string>"),
            (json!([]), "list<string>"),
            (json!(["a,b", "", "c"]), "list<string>"),
            (json!([true, false]), "list<bool>"),
            (Value::Null, "unit"),
        ] {
            let sent = encode(&value, &ty(name)).unwrap();
            let back = decode(&sent, &ty(name)).unwrap();
            assert!(same(&value, &back, &ty(name)), "{value} {sent} {back}");
        }
    }

    #[test]
    fn what_a_type_cannot_hold_is_refused() {
        for (value, name) in [
            (json!(1.5), "int"),
            (json!(1.0), "int"),
            (json!(u64::MAX), "int"),
            (json!({"$int": "9223372036854775808"}), "int"),
            (json!(1), "bool"),
            (json!(null), "string"),
            (json!([1, "a"]), "list<int>"),
        ] {
            assert!(!fits(&value, &ty(name)), "{value}");
        }
        for (text, name) in [
            ("3.0", "int"),
            ("True", "bool"),
            ("", "unit"),
            ("\\x", "string"),
        ] {
            assert!(decode(text, &ty(name)).is_err(), "{text}");
        }
    }

    #[test]
    fn close_is_not_equal() {
        let int = [
            json!(9_007_199_254_740_992_i64),
            json!(9_007_199_254_740_993_i64),
        ];
        assert!(!same(&int[0], &int[1], &ty("int")));
        assert!(!same(&json!({"$num": "-0"}), &json!(0.0), &ty("float")));
        assert!(same(&json!({"$num": "-0"}), &json!(-0.0), &ty("float")));
        assert!(same(&json!(2), &json!(2.0), &ty("float")));
        assert!(!same(&json!([1.0]), &json!([1.0, 1.0]), &ty("list<float>")));
    }

    #[test]
    fn float_json_preserves_special_values() {
        for (n, expected) in [
            (-0.0, json!({"$num": "-0"})),
            (0.0, json!(0.0)),
            (f64::NAN, json!({"$num": "NaN"})),
            (f64::INFINITY, json!({"$num": "Infinity"})),
            (f64::NEG_INFINITY, json!({"$num": "-Infinity"})),
        ] {
            let encoded = float_json(n);
            assert_eq!(encoded, expected);
            let back = float_of(&encoded).unwrap();
            assert!(back.to_bits() == n.to_bits() || (back.is_nan() && n.is_nan()));
        }
    }

    #[test]
    fn missing_driver_stops_without_per_line_amplification() {
        let lines: Vec<String> = (0..10).map(|i| format!("f\t{i}")).collect();
        let replies = replay(Path::new("/nonexistent/rattle-driver"), &lines);
        assert_eq!(replies.len(), 10);
        assert!(replies.iter().all(|r| r.is_err()));
    }
}
