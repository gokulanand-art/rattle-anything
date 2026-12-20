//! What the original answered, and whether that can still be trusted.
//!
//! A replay says "this port does what the original did" only if the cases are the ones that `record`
//! wrote and the original is still the one they came from. A check that can't run is a problem, never
//! a pass.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    for f in &unit.functions {
        if !answered.iter().any(|c| c["fn"] == f.name.as_str()) {
            bail!("nothing was recorded for `{}`", f.name);
        }
    }
    let text: String = answered.iter().map(|c| format!("{c}\n")).collect();
    if let Some(name) = secret_in(&text) {
        bail!(
            "the answers hold the value of the environment variable {name}; nothing was written. \
             Record again with `env -u {name}`"
        );
    }
    let home = dir.canonicalize()?;
    let mut sources = BTreeMap::new();
    for path in &loaded {
        let path = Path::new(path);
        let name = util::relative(&home, path)
            .with_context(|| format!("{} has no path from the unit", path.display()))?;
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        sources.insert(name, sha256_hex(&bytes));
    }
    let recorded = Recorded {
        schema: SCHEMA.to_string(),
        cases: answered.len(),
        cases_sha256: sha256_hex(text.as_bytes()),
        sources,
        runtime: original::runtime(unit.language)?,
        seed: options.seed,
        int_range: options.int_range,
        outside_types,
        at: util::now(),
    };
    util::write_atomic(&dir.join(CASES), text.as_bytes())?;
    let about = serde_json::to_string_pretty(&recorded)? + "\n";
    util::write_atomic(&dir.join(RECORDED_FROM), about.as_bytes())?;
    Ok(recorded)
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
            if value.to_string().contains("\"$int\"") {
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

fn read_inputs(path: &Path, unit: &Unit) -> Result<Vec<Value>> {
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
fn secret_in(text: &str) -> Option<String> {
    const WORDS: [&str; 6] = [
        "TOKEN",
        "PASSWORD",
        "SECRET",
        "CREDENTIAL",
        "API_KEY",
        "PRIVATE_KEY",
    ];
    std::env::vars_os().find_map(|(name, value)| {
        let (name, value) = (name.into_string().ok()?, value.into_string().ok()?);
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
