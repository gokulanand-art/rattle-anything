//! The gate: three separate claims about one unit, and the native core's verdict on them.
//!
//! A check passes only on the observed output of the real program. What could not run is `BLOCKED`,
//! never passed, and what failed is said with the reason.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::proof::{self, Claims, Evidence};
use crate::status::{Status, StepOutcome};
use crate::toolchain::{Toolchain, compile_unproved};
use crate::unit::Unit;
use crate::{job, progress, replay, scaffold, util};

/// Inputs per function that a gate tries beyond the recorded ones.
pub const HELD_OUT_CASES: usize = 50;

/// Where a unit keeps what the last gate found.
pub const STATE_FILE: &str = "rattle-state.json";

/// Every result, one on each line, the newest last.
pub const HISTORY_FILE: &str = "gate-history.jsonl";

/// One gate of the past, without the text of its checks.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Past {
    pub at: String,
    pub status: Status,
    pub required_proof: bool,
    pub compiled: Option<bool>,
    pub tested: Option<bool>,
    pub proved: Option<bool>,
    pub complete_verified: bool,
    /// The checks that did not pass.
    pub open: Vec<String>,
    pub inputs_sha256: Option<String>,
    pub executable_sha256: Option<String>,
}

fn remember(dir: &Path, state: &State, required_proof: bool) -> Result<()> {
    use std::io::Write;
    let past = Past {
        at: state.at.clone().unwrap_or_default(),
        status: state.status,
        required_proof,
        compiled: state.compilation_passed,
        tested: state.behavior_passed,
        proved: state.proof_passed,
        complete_verified: state.complete_verified,
        open: state
            .checks
            .iter()
            .filter(|c| !c.passed)
            .map(|c| c.name.clone())
            .collect(),
        inputs_sha256: state.inputs_sha256.clone(),
        executable_sha256: state.executable_sha256.clone(),
    };
    let path = dir.join(HISTORY_FILE);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    file.write_all(format!("{}\n", serde_json::to_string(&past)?).as_bytes())?;
    Ok(())
}

/// The gates of the past, the oldest first, and how many lines could not be read.
pub fn history(dir: &Path) -> Result<(Vec<Past>, usize)> {
    let text = match std::fs::read_to_string(dir.join(HISTORY_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let lines: Vec<_> = text.lines().map(serde_json::from_str).collect();
    let all = lines.len();
    let past: Vec<Past> = lines.into_iter().flatten().collect();
    let unreadable = all - past.len();
    Ok((past, unreadable))
}

/// Compiles a unit without proofs, and says where the program is.
pub fn compile(tc: &Toolchain, dir: &Path, unit: &Unit) -> (StepOutcome, Option<PathBuf>) {
    if unit.is_bound() {
        return proof::compile_dev(tc, dir, unit);
    }
    // A bound unit is checked against its manifest as part of its proof. Here nothing else would
    // notice a driver that answers by itself.
    for (rel, text) in scaffold::generated(unit) {
        if std::fs::read_to_string(dir.join(&rel)).ok().as_ref() != Some(&text) {
            let problem = format!(
                "{rel} is not what rattle-anything.json generates; run `rattle-anything refresh {}`",
                crate::util::shell(dir)
            );
            return (StepOutcome::failed(problem), None);
        }
    }
    let outcome = compile_unproved(tc, dir, &unit.crate_name);
    let built = dir.join("build").join(&unit.crate_name);
    let built = (outcome.status == Status::Passed).then_some(built);
    (outcome, built)
}

/// The driver that `rattle-anything diff` runs when none is named: the proved one if there is one.
pub fn default_driver(dir: &Path, unit: &Unit) -> PathBuf {
    let name = &unit.crate_name;
    if !unit.is_bound() {
        return dir.join("build").join(name);
    }
    let proved = dir.join(format!("bazel-bin/driver/{name}_driver"));
    if proved.is_file() {
        return proved;
    }
    dir.join(format!("bazel-bin/driver/{name}_dev"))
}

/// One line of the gate: a named check, its verdict and what to do next.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub status: Status,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Check {
    fn of(name: &str, outcome: StepOutcome) -> Check {
        Check {
            name: name.to_string(),
            passed: outcome.status == Status::Passed,
            status: outcome.status,
            detail: outcome.detail,
            fix: (!outcome.missing.is_empty()).then(|| outcome.missing.join("; ")),
        }
    }
}

/// What a gate found. The three claims stay apart, so that nobody has to guess which of them a green
/// light meant.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compilation_passed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behavior_passed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_passed: Option<bool>,
    /// Compilation, behavior and proof all passed, and the cases ran on the very executable that
    /// the proof is about. Never true for a run that did not require proofs.
    #[serde(default)]
    pub complete_verified: bool,
    /// The behavior check ran the file whose digest the proof evidence names.
    #[serde(default)]
    pub same_executable: bool,
    /// SHA-256 of the program that the recorded cases ran on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crate_name: Option<String>,
    /// Digest of the unit and its original as they were during the run. A later change makes this
    /// result one about other code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

pub fn load_state(crate_dir: &Path) -> State {
    std::fs::read_to_string(crate_dir.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct GateOptions {
    /// Proofs are part of the verdict unless the caller lowers the bar out
    /// loud (`--no-proof`), which the output and state file then say.
    pub require_proof: bool,
    pub run_compile: bool,
    pub run_behavior: bool,
    /// Inputs per function that the recording does not hold, run on the original and the port as
    /// part of the behavior claim. 0 turns that off, and the output says so.
    pub held_out: usize,
    /// Random when `None`; the output names it.
    pub held_out_seed: Option<u64>,
}

impl Default for GateOptions {
    fn default() -> Self {
        GateOptions {
            require_proof: true,
            run_compile: true,
            run_behavior: true,
            held_out: HELD_OUT_CASES,
            held_out_seed: None,
        }
    }
}

/// Gathers the three claims about a unit, and asks the native core what they add up to. `driver`
/// replaces the program that the cases run on; a proof is then about another file.
pub fn gate(
    tc: &Toolchain,
    dir: &Path,
    options: &GateOptions,
    driver: Option<PathBuf>,
) -> Result<State> {
    let unit = Unit::load(dir)?;
    let inputs = progress::inputs_sha256(dir, &unit);
    let mut checks = Vec::new();
    let mut compilation = None;
    let mut program = driver.clone();

    if options.run_compile {
        job::stage("compiling");
        let (outcome, built) = compile(tc, dir, &unit);
        compilation = outcome.passed_evidence();
        program = driver.clone().or(built);
        checks.push(Check::of("compilation", outcome));
    }

    // Proofs go first, since the cases have to run on the executable that they are about.
    let mut evidence = None;
    let mut proved = None;
    if options.require_proof {
        job::stage("proving");
        let (outcome, found) = proof::verify(tc, dir);
        if let (Some(found), None) = (&found, &driver) {
            program = Some(found.executable.clone());
        }
        evidence = found;
        proved = Some(outcome);
    }

    let mut behavior = Behavior::default();
    if options.run_behavior {
        job::stage("comparing the port with the original");
        behavior = run_behavior(dir, &unit, program.as_deref(), evidence.as_ref(), options);
        checks.append(&mut behavior.checks);
    }

    let proof_passed = proved.as_ref().and_then(StepOutcome::passed_evidence);
    checks.push(match proved {
        Some(outcome) => Check::of("proof", outcome),
        None => Check {
            name: "proof".to_string(),
            passed: false,
            status: Status::Blocked,
            detail: "not required by this run (--no-proof): no claim of proof is made".to_string(),
            fix: Some("run without --no-proof to require proofs".to_string()),
        },
    });

    // What a cancelled run saw says nothing about the unit, so the last result stays.
    job::check()?;
    let claims = Claims {
        require_proof: options.require_proof,
        run_compilation: options.run_compile,
        run_behavior: options.run_behavior,
        compilation,
        behavior: behavior.passed,
        proof: proof_passed,
        same_executable: behavior.same_executable,
    };
    let (status, complete_verified) = match proof::native_decision(tc.core.as_deref(), &claims) {
        Ok(decided) => decided,
        Err(e) => {
            let detail = format!("{e:#}; the host does not decide in its place");
            checks.push(Check::of(
                "decision",
                StepOutcome::blocked(detail, Vec::new()),
            ));
            (Status::Blocked, false)
        }
    };
    let state = State {
        status,
        compilation_passed: compilation,
        behavior_passed: behavior.passed,
        proof_passed,
        complete_verified,
        same_executable: behavior.same_executable,
        executable_sha256: behavior.executable_sha256,
        inputs_sha256: inputs
            .filter(|sha| progress::inputs_sha256(dir, &unit).as_ref() == Some(sha)),
        crate_name: Some(unit.crate_name),
        checks,
        at: Some(util::now()),
    };
    let text = serde_json::to_string_pretty(&state)? + "\n";
    util::write_atomic(&dir.join(STATE_FILE), text.as_bytes())?;
    remember(dir, &state, options.require_proof)?;
    Ok(state)
}

#[derive(Default)]
struct Behavior {
    passed: Option<bool>,
    same_executable: bool,
    executable_sha256: Option<String>,
    checks: Vec<Check>,
}

fn run_behavior(
    dir: &Path,
    unit: &Unit,
    program: Option<&Path>,
    evidence: Option<&Evidence>,
    options: &GateOptions,
) -> Behavior {
    let Some(program) = program.filter(|p| p.is_file()) else {
        let outcome = StepOutcome::blocked(
            "there is no program to run the cases on".to_string(),
            vec!["compile the unit; `rattle-anything doctor` names what is missing".to_string()],
        );
        return Behavior {
            checks: vec![Check::of("behavior", outcome)],
            ..Default::default()
        };
    };
    let digest = || {
        std::fs::read(program)
            .ok()
            .map(|bytes| util::sha256_hex(&bytes))
    };
    let before = digest();
    let replayed = replay::diff(dir, program);
    let held_out = (options.held_out > 0 && replayed.is_ok())
        .then(|| replay::held_out(dir, program, options.held_out, options.held_out_seed));
    // A file that changed under the cases was not one program.
    let executable_sha256 = before.filter(|sha| digest().as_ref() == Some(sha));
    let same_executable = match (evidence, &executable_sha256) {
        (Some(evidence), Some(sha)) => &evidence.executable_sha256 == sha,
        _ => false,
    };
    let (passed, checks) = match replayed {
        Err(e) => (
            Some(false),
            vec![Check::of("behavior", StepOutcome::failed(format!("{e:#}")))],
        ),
        Ok(outcome) => {
            let matches = outcome.matches();
            let detail = format!(
                "{}/{} recorded cases match {}{}",
                outcome.passed,
                outcome.total,
                if same_executable {
                    "the proved executable"
                } else {
                    "a program that no proof covers"
                },
                example(&outcome)
            );
            let mut check = Check::of(
                "behavior",
                if matches {
                    StepOutcome::passed(detail)
                } else {
                    StepOutcome::failed(detail)
                },
            );
            check.fix = (!matches).then(|| format!("fix {}", scaffold::port_file(unit)));
            let more = held_out_check(held_out);
            let passed = match more.status {
                _ if !matches => Some(false),
                Status::Failed => Some(false),
                // Asked for and not run: nothing is claimed.
                Status::Blocked if options.held_out > 0 => None,
                _ => Some(true),
            };
            (passed, vec![check, more])
        }
    };
    Behavior {
        passed,
        same_executable,
        executable_sha256,
        checks,
    }
}

fn example(outcome: &replay::Outcome) -> String {
    outcome
        .mismatches
        .first()
        .map_or(String::new(), |m| format!("; for example {m}"))
}

fn held_out_check(ran: Option<Result<replay::HeldOut>>) -> Check {
    let check = |status: Status, detail: String, fix: Option<String>| Check {
        name: "held-out".to_string(),
        passed: status == Status::Passed,
        status,
        detail,
        fix,
    };
    match ran {
        None => check(
            Status::Blocked,
            "off (--held-out-cases 0): only the recorded inputs were compared".to_string(),
            None,
        ),
        Some(Err(e)) => check(
            Status::Blocked,
            format!("could not compare inputs that were not recorded: {e:#}"),
            Some(
                "fix that, or pass --held-out-cases 0 to rely on the recorded cases alone"
                    .to_string(),
            ),
        ),
        Some(Ok(h)) => {
            let outside = match h.outside {
                0 => String::new(),
                n => format!("; {n} more have an answer that the port's types can't hold"),
            };
            let range = match h.int_range {
                None => String::new(),
                Some((low, high)) => format!("; integers from {low} to {high} only"),
            };
            let detail = format!(
                "{}/{} inputs that were not recorded match the original (seed {}{outside}{range})",
                h.outcome.passed, h.outcome.total, h.seed
            );
            if h.outcome.matches() {
                return check(Status::Passed, detail, None);
            }
            check(
                Status::Failed,
                detail + &example(&h.outcome),
                Some(format!(
                    "fix the port, then run with --held-out-seed {} to try these inputs again",
                    h.seed
                )),
            )
        }
    }
}

/// What the last gate run said, in plain lines: each failed or blocked check
/// with its fix. Reads only `rattle-state.json`; never runs anything.
pub fn explain_error(crate_dir: &Path) -> Vec<String> {
    let state = load_state(crate_dir);
    if state.checks.is_empty() {
        return vec![format!(
            "no gate run recorded in {} (status {}); run `rattle-anything gate` first",
            crate_dir.join(STATE_FILE).display(),
            state.status.as_str()
        )];
    }
    let mut lines = vec![format!(
        "status {} (compilation: {}, behavior: {}, proof: {}, complete: {})",
        state.status.as_str(),
        evidence(state.compilation_passed),
        evidence(state.behavior_passed),
        evidence(state.proof_passed),
        state.complete_verified
    )];
    for check in &state.checks {
        if check.passed {
            continue;
        }
        let mut line = format!(
            "{} [{}]: {}",
            check.name,
            check.status.as_str(),
            check.detail
        );
        if let Some(fix) = &check.fix {
            line.push_str(&format!("\n  next: {fix}"));
        }
        lines.push(line);
    }
    if state.complete_verified {
        lines.push(
            "complete migration verified: compilation, behavior and proof all passed, on one executable"
                .to_string(),
        );
    }
    lines
}

fn evidence(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "passed",
        Some(false) => "failed",
        None => "not run",
    }
}

pub fn state_text(state: &State) -> String {
    let mut lines = vec![format!(
        "status: {} (compilation: {}, behavior: {}, proof: {}, complete verified: {})",
        state.status.as_str(),
        evidence(state.compilation_passed),
        evidence(state.behavior_passed),
        evidence(state.proof_passed),
        state.complete_verified
    )];
    for check in &state.checks {
        lines.push(format!(
            "{:12} [{}] {}",
            check.name,
            check.status.as_str(),
            check.detail
        ));
    }
    if state.checks.is_empty() {
        lines.push("no gate run recorded; run `rattle-anything gate <unit>`".to_string());
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_text_of_a_unit_that_never_ran_says_how_to_start() {
        let text = state_text(&State::default());
        assert!(text.contains("NOT_STARTED"), "{text}");
        assert!(text.contains("rattle-anything gate"), "{text}");
        assert!(text.ends_with('\n'), "{text:?}");
    }
}
