//! What the original answered, and whether that can still be trusted.
//!
//! A replay says "this port does what the original did" only if the cases are the ones that `record`
//! wrote and the original is still the one they came from. A check that can't run is a problem, never
//! a pass.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::inputs::{self, Range};
use crate::original;
use crate::outcome::{Verdict, class, stop};
use crate::unit::Unit;
use crate::util::{self, sha256_hex};

pub const CASES: &str = "cases.jsonl";
pub const RECORDED_FROM: &str = "recorded-from.json";
const SCHEMA: &str = "rattle-anything/recording@1";

#[derive(Clone, Debug)]
pub struct Options {
    /// Generated inputs per function.
    pub cases: usize,
    pub seed: u64,
    /// Integers in generated inputs stay inside, also in the inputs that a gate adds.
    pub int_range: Option<Range>,
    /// More inputs, one `{"fn": ..., "args": [...]}` on each line.
    pub inputs: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            cases: 200,
            seed: 1,
            int_range: None,
            inputs: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recorded {
    pub schema: String,
    pub cases: usize,
    pub cases_sha256: String,
    /// The original and the project files it loaded, seen from the unit, with their digests.
    pub sources: BTreeMap<String, String>,
    pub runtime: String,
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub int_range: Option<Range>,
    /// Inputs whose arguments or answer the port's types can't hold, such as an integer of more than
    /// 64 bits. They are no cases, and the port makes no claim about them.
    pub outside_types: usize,
    pub at: String,
}

/// Runs the original on generated inputs and on the caller's, and keeps the answers. An earlier
/// recording stays as it is until this one is complete.
pub fn record(dir: &Path, options: &Options) -> Result<Recorded> {
    let unit = Unit::load(dir)?;
    let wanted = unit.wanted(dir)?;
    if let Some((low, high)) = options.int_range
        && low > high
    {
        bail!("the integer range {low}:{high} is empty");
    }
    let mut cases = inputs::generate(&wanted, options.cases, options.seed, options.int_range);
    if let Some(path) = &options.inputs {
        let mut seen: BTreeSet<String> = cases.iter().map(Value::to_string).collect();
        for case in read_inputs(path, &unit)? {
            if seen.insert(case.to_string()) {
                cases.push(case);
            }
        }
    }
    let (answered, loaded) = ask(&unit, dir, &cases)?;
    let outside_types = cases.len() - answered.len();
    let about = About {
        seed: options.seed,
        int_range: options.int_range,
        outside_types,
    };
    for f in &unit.functions {
        if !answered.iter().any(|c| c["fn"] == f.name.as_str()) {
            bail!("nothing was recorded for `{}`", f.name);
        }
    }
    save(dir, &unit, &answered, sources(dir, &loaded)?, &about)
}

struct About {
    seed: u64,
    int_range: Option<Range>,
    outside_types: usize,
}

/// The digest of each file, by its path from the unit.
fn sources(dir: &Path, loaded: &[String]) -> Result<BTreeMap<String, String>> {
    let home = dir.canonicalize()?;
    let mut sources = BTreeMap::new();
    for path in loaded {
        let path = Path::new(path);
        let name = util::relative(&home, path)
            .with_context(|| format!("{} has no path from the unit", path.display()))?;
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        sources.insert(name, sha256_hex(&bytes));
    }
    Ok(sources)
}

fn save(
    dir: &Path,
    unit: &Unit,
    cases: &[Value],
    sources: BTreeMap<String, String>,
    about: &About,
) -> Result<Recorded> {
    let text: String = cases.iter().map(|c| format!("{c}\n")).collect();
    if let Some(name) = secret_in(&text) {
        bail!(
            "the answers hold the value of the environment variable {name}; nothing was written. \
             Record again with `env -u {name}`"
        );
    }
    let recorded = Recorded {
        schema: SCHEMA.to_string(),
        cases: cases.len(),
        cases_sha256: sha256_hex(text.as_bytes()),
        sources,
        runtime: original::runtime(unit.language)?,
        seed: about.seed,
        int_range: about.int_range,
        outside_types: about.outside_types,
        at: util::now(),
    };
    util::write_atomic(&dir.join(CASES), text.as_bytes())?;
    let about = serde_json::to_string_pretty(&recorded)? + "\n";
    util::write_atomic(&dir.join(RECORDED_FROM), about.as_bytes())?;
    Ok(recorded)
}

#[derive(Debug, Serialize)]
pub struct Added {
    pub added: usize,
    /// These were recorded already.
    pub known: usize,
    /// The port's types cannot hold the original's answer.
    pub outside_types: usize,
    pub recording: Recorded,
}

/// Asks the original about more inputs, and adds its answers to a recording that can be trusted.
pub fn add(dir: &Path, inputs: &[Value]) -> Result<Added> {
    let unit = Unit::load(dir)?;
    let (recorded, mut cases) = trusted(dir, &unit)?;
    let key = |c: &Value| json!([c["fn"], c["args"]]).to_string();
    let mut seen: BTreeSet<String> = cases.iter().map(key).collect();
    let mut fresh = Vec::new();
    for (n, input) in inputs.iter().enumerate() {
        crate::replay::line(&unit, input).map_err(|e| {
            let message = format!("case {}: {e}", n + 1);
            stop(Verdict::Failed, "invalid_arguments", message)
        })?;
        if seen.insert(key(input)) {
            fresh.push(input.clone());
        }
    }
    let known = inputs.len() - fresh.len();
    if fresh.is_empty() {
        return Ok(Added {
            added: 0,
            known,
            outside_types: 0,
            recording: recorded,
        });
    }
    let (answered, loaded) = ask(&unit, dir, &fresh)?;
    let outside_types = fresh.len() - answered.len();
    let added = answered.len();
    if added == 0 {
        return Ok(Added {
            added,
            known,
            outside_types,
            recording: recorded,
        });
    }
    cases.extend(answered);
    let mut from = recorded.sources;
    from.extend(sources(dir, &loaded)?);
    let about = About {
        seed: recorded.seed,
        int_range: recorded.int_range,
        outside_types: recorded.outside_types + outside_types,
    };
    Ok(Added {
        added,
        known,
        outside_types,
        recording: save(dir, &unit, &cases, from, &about)?,
    })
}

/// The cases with the original's answers, without those that the port's types can't hold, and the
/// files that the original loaded.
pub fn ask(unit: &Unit, dir: &Path, cases: &[Value]) -> Result<(Vec<Value>, Vec<String>)> {
    let source = unit.source_path(dir)?;
    let cases: Vec<&Value> = cases
        .iter()
        .filter(|c| crate::replay::line(unit, c).is_ok())
        .collect();
    let ran = original::run(unit.language, &source, &cases)?;
    let mut out = Vec::new();
    for (case, answer) in cases.into_iter().zip(ran.answers) {
        if let Some(reason) = answer["refused"].as_str() {
            bail!("a port can't repeat what the original does for {case}: {reason}");
        }
        let function = unit
            .functions
            .iter()
            .find(|f| case["fn"] == f.name.as_str());
        if let (Some(value), Some(f)) = (answer.get("ok"), function)
            && !crate::replay::fits(value, &f.returns)
        {
            // An integer past 64 bits is a value the port can't hold. Anything else says that the
            // original's annotation is wrong, and then the port's types are wrong too.
            if has_big_int(value) {
                continue;
            }
            bail!(
                "the original returned {value} for {case}, which is no {}",
                f.returns.protocol()
            );
        }
        let mut case = case.clone();
        if let (Some(case), Value::Object(answer)) = (case.as_object_mut(), answer) {
            case.extend(answer);
        }
        out.push(case);
    }
    Ok((out, ran.loaded))
}

const MAX_INPUTS_BYTES: u64 = 16 * 1024 * 1024;

fn read_inputs(path: &Path, unit: &Unit) -> Result<Vec<Value>> {
    let meta = std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    if meta.len() > MAX_INPUTS_BYTES {
        bail!(
            "{} is {} bytes, above the {} byte limit",
            path.display(),
            meta.len(),
            MAX_INPUTS_BYTES
        );
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut out = Vec::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let at = || format!("{}:{}", path.display(), n + 1);
        let input: Value = serde_json::from_str(line).with_context(at)?;
        let (Some(name), Some(args)) = (input["fn"].as_str(), input["args"].as_array()) else {
            bail!(
                "{}: an input is {{\"fn\": \"name\", \"args\": [...]}}",
                at()
            );
        };
        let case = inputs::case(name, args.clone());
        // A typing mistake should not pass for an input that was tried.
        crate::replay::line(unit, &case).map_err(|e| anyhow::anyhow!("{}: {e}", at()))?;
        out.push(case);
    }
    Ok(out)
}

/// The name of an environment variable whose secret is in `text`. A recording is made to be
/// committed.
fn has_big_int(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.len() == 1 && map.get("$int").is_some_and(|v| v.is_string())
        }
        Value::Array(items) => items.iter().any(has_big_int),
        _ => false,
    }
}

fn secret_in(text: &str) -> Option<String> {
    let vars = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    secret_in_vars(text, vars)
}

fn secret_in_vars(text: &str, mut vars: impl Iterator<Item = (String, String)>) -> Option<String> {
    const WORDS: [&str; 13] = [
        "TOKEN",
        "PASSWORD",
        "PASSPHRASE",
        "SECRET",
        "CREDENTIAL",
        "API_KEY",
        "ACCESS_KEY",
        "AUTH_KEY",
        "PRIVATE_KEY",
        "BEARER",
        "COOKIE",
        "SESSION_ID",
        "DSN",
    ];
    vars.find_map(|(name, value)| {
        let secret = WORDS.iter().any(|w| name.to_uppercase().contains(w)) && value.len() >= 8;
        let json = serde_json::to_string(&value).ok()?;
        (secret && text.contains(json.trim_matches('"'))).then_some(name)
    })
}

pub fn load(dir: &Path) -> Result<(Recorded, Vec<Value>)> {
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name)).map_err(|e| {
            let message = format!(
                "{name} is missing or unreadable ({e}); run `rattle-anything record {}`",
                util::shell(dir)
            );
            stop(Verdict::Blocked, "not_recorded", message)
        })
    };
    let recorded: Recorded = serde_json::from_str(&read(RECORDED_FROM)?)
        .with_context(|| format!("{RECORDED_FROM} does not say what was recorded"))?;
    let text = read(CASES)?;
    if sha256_hex(text.as_bytes()) != recorded.cases_sha256 {
        bail!("{CASES} is not what `record` wrote: cases were edited, added or removed");
    }
    let cases: Vec<Value> = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()
        .with_context(|| format!("reading {CASES}"))?;
    if cases.len() != recorded.cases || cases.is_empty() {
        bail!(
            "{CASES} holds {} cases, not {}",
            cases.len(),
            recorded.cases
        );
    }
    Ok((recorded, cases))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_big_int_only_matches_structured_int_markers() {
        assert!(has_big_int(&json!({"$int": "123456789012345678901"})));
        assert!(has_big_int(&json!([1, {"$int": "-99999999999999999999"}])));
        assert!(!has_big_int(&json!("{\"$int\": \"not an int\"}")));
        assert!(!has_big_int(&json!({"$int": 123})));
        assert!(!has_big_int(&json!({"$int": "123", "extra": true})));
        assert!(!has_big_int(&json!(42)));
    }

    #[test]
    fn secret_in_vars_catches_expanded_secret_names() {
        let vars = [
            ("MY_ACCESS_KEY".to_string(), "supersecretvalue".to_string()),
            ("SHORT_TOKEN".to_string(), "short".to_string()),
        ];
        assert_eq!(
            secret_in_vars("{\"ok\":\"supersecretvalue\"}", vars.clone().into_iter()),
            Some("MY_ACCESS_KEY".to_string())
        );
        assert_eq!(
            secret_in_vars("{\"ok\":\"short\"}", vars.into_iter()),
            None
        );
    }
}

/// The recording, if it is whole, covers every function and is about the original as it is now.
pub fn trusted(dir: &Path, unit: &Unit) -> Result<(Recorded, Vec<Value>)> {
    checked(dir, unit).map_err(|e| match class(&e) {
        (Verdict::Failed, "failed") => {
            stop(Verdict::Failed, "untrusted_recording", format!("{e:#}"))
        }
        _ => e,
    })
}

fn checked(dir: &Path, unit: &Unit) -> Result<(Recorded, Vec<Value>)> {
    crate::job::allowed(&dir.join(&unit.source))?;
    let (recorded, cases) = load(dir).context("the recording cannot be trusted")?;
    let mut problems = Vec::new();
    for f in &unit.functions {
        if !cases.iter().any(|c| c["fn"] == f.name.as_str()) {
            problems.push(format!("no case was recorded for `{}`", f.name));
        }
    }
    if !recorded.sources.contains_key(&unit.source) {
        problems.push(format!("it is not about {}", unit.source));
    }
    for (file, sha) in &recorded.sources {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) if &sha256_hex(&bytes) == sha => {}
            Ok(_) => problems.push(format!("{file} changed since it was recorded")),
            Err(_) => problems.push(format!("{file}, which it was recorded from, is not there")),
        }
    }
    if !problems.is_empty() {
        bail!(
            "the recording cannot be trusted: {}; run `rattle-anything record {}`",
            problems.join("; "),
            util::shell(dir)
        );
    }
    Ok((recorded, cases))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_big_int_only_matches_structured_int_markers() {
        assert!(has_big_int(&json!({"$int": "123456789012345678901"})));
        assert!(has_big_int(&json!([1, {"$int": "-99999999999999999999"}])));
        assert!(!has_big_int(&json!("{\"$int\": \"not an int\"}")));
        assert!(!has_big_int(&json!({"$int": 123})));
        assert!(!has_big_int(&json!({"$int": "123", "extra": true})));
        assert!(!has_big_int(&json!(42)));
    }

    #[test]
    fn secret_in_vars_catches_expanded_secret_names() {
        let vars = [
            ("MY_ACCESS_KEY".to_string(), "supersecretvalue".to_string()),
            ("SHORT_TOKEN".to_string(), "short".to_string()),
        ];
        assert_eq!(
            secret_in_vars("{\"ok\":\"supersecretvalue\"}", vars.clone().into_iter()),
            Some("MY_ACCESS_KEY".to_string())
        );
        assert_eq!(
            secret_in_vars("{\"ok\":\"short\"}", vars.into_iter()),
            None
        );
    }
}
