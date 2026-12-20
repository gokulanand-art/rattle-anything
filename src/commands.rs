//! What the command line and the MCP server both offer. Each command gives its whole result as JSON,
//! the same for people, and whether it succeeded.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::gate::{self, GateOptions};
use crate::status::{Status, StepOutcome};
use crate::toolchain;
use crate::unit::Unit;
use crate::{analyze, proof, recording, replay, scaffold};

pub struct Answer {
    pub json: Value,
    pub text: String,
    /// The command ran, and what it looked at is as it should be.
    pub good: bool,
}

impl Answer {
    fn new(json: Value, text: String, good: bool) -> Answer {
        Answer { json, text, good }
    }
}

/// The unit's folder by its full path, since compilers run in other folders than this process.
fn folder(dir: &Path) -> Result<PathBuf> {
    dir.canonicalize()
        .with_context(|| format!("no unit in {}", dir.display()))
}

fn step(outcome: StepOutcome) -> Result<Answer> {
    let mut text = format!("{}: {}\n", outcome.status.as_str(), outcome.detail);
    for missing in &outcome.missing {
        text.push_str(&format!("missing: {missing}\n"));
    }
    let good = outcome.status == Status::Passed;
    Ok(Answer::new(serde_json::to_value(outcome)?, text, good))
}

pub fn doctor() -> Result<Answer> {
    let tc = toolchain::discover();
    let good = tc.missing_fixes().is_empty() && tc.core.is_some();
    let json = json!({"schema": "rattle-anything/doctor@1", "complete": good, "toolchain": tc});
    Ok(Answer::new(json, toolchain::doctor_text(&tc), good))
}

pub fn analyze(path: &Path) -> Result<Answer> {
    let report = analyze::report(path)?;
    let text = analyze::text(&report);
    // What could not be read is no failure of the analysis, and the report names it.
    Ok(Answer::new(serde_json::to_value(report)?, text, true))
}

pub fn new(source: &Path, options: &scaffold::Options) -> Result<Answer> {
    let made = scaffold::scaffold(source, options)?;
    let mut text = format!(
        "{} with {}, {}\n",
        made.dir.display(),
        made.functions.join(", "),
        if made.proofs {
            "laid out for proofs"
        } else {
            "to be replayed, without proofs"
        }
    );
    for r in &made.refused {
        text.push_str(&format!("left out {}: {}\n", r.name, r.reason));
    }
    text.push_str("\nnext:\n");
    for next in &made.next {
        text.push_str(&format!("  {next}\n"));
    }
    Ok(Answer::new(serde_json::to_value(made)?, text, true))
}

pub fn record(dir: &Path, options: &recording::Options) -> Result<Answer> {
    let dir = &folder(dir)?;
    let recorded = recording::record(dir, options)?;
    let mut text = format!("{} cases from {}\n", recorded.cases, recorded.runtime);
    if recorded.outside_types > 0 {
        text.push_str(&format!(
            "{} inputs are no cases: their answer does not fit the port's types\n",
            recorded.outside_types
        ));
    }
    Ok(Answer::new(serde_json::to_value(recorded)?, text, true))
}

pub fn refresh(dir: &Path) -> Result<Answer> {
    let dir = &folder(dir)?;
    let files = scaffold::refresh(dir)?;
    let text = format!("wrote {} generated files\n", files.len());
    Ok(Answer::new(json!({"written": files}), text, true))
}

pub fn compile(dir: &Path) -> Result<Answer> {
    let dir = &folder(dir)?;
    let unit = Unit::load(dir)?;
    step(gate::compile(&toolchain::discover(), dir, &unit).0)
}

pub fn verify(dir: &Path) -> Result<Answer> {
    let dir = &folder(dir)?;
    Unit::load(dir)?;
    step(proof::verify(&toolchain::discover(), dir).0)
}

pub fn diff(dir: &Path, driver: Option<PathBuf>) -> Result<Answer> {
    let dir = &folder(dir)?;
    let unit = Unit::load(dir)?;
    let driver = driver.map(std::path::absolute).transpose()?;
    let driver = driver.unwrap_or_else(|| gate::default_driver(dir, &unit));
    if !driver.is_file() {
        bail!(
            "no program at {}; run `rattle-anything compile {}` first",
            driver.display(),
            crate::util::shell(dir)
        );
    }
    let outcome = replay::diff(dir, &driver)?;
    let mut text = format!(
        "{}/{} recorded cases match\n",
        outcome.passed, outcome.total
    );
    for m in outcome.mismatches.iter().take(10) {
        text.push_str(&format!(
            "  {}{}\n    original {}\n    port     {}\n",
            m["fn"].as_str().unwrap_or_default(),
            m["args"],
            m["expected"],
            m["actual"]
        ));
    }
    let good = outcome.matches();
    Ok(Answer::new(serde_json::to_value(outcome)?, text, good))
}

pub fn gate(dir: &Path, options: &GateOptions, driver: Option<PathBuf>) -> Result<Answer> {
    let dir = &folder(dir)?;
    let driver = driver.map(std::path::absolute).transpose()?;
    let state = gate::gate(&toolchain::discover(), dir, options, driver)?;
    let good = state.status == Status::Passed;
    let text = gate::state_text(&state);
    Ok(Answer::new(serde_json::to_value(state)?, text, good))
}

/// The last gate's result, which says nothing about changes since.
pub fn status(dir: &Path) -> Result<Answer> {
    let dir = &folder(dir)?;
    Unit::load(dir)?;
    let state = gate::load_state(dir);
    let text = gate::state_text(&state);
    Ok(Answer::new(serde_json::to_value(state)?, text, true))
}

pub fn explain(dir: &Path) -> Result<Answer> {
    let dir = &folder(dir)?;
    Unit::load(dir)?;
    let lines = gate::explain_error(dir);
    let text = lines.join("\n") + "\n";
    Ok(Answer::new(json!({"lines": lines}), text, true))
}
