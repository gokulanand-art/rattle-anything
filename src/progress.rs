//! How far each unit is: what is recorded, what is written, what the last gate said about the code as
//! it is now, and what comes next. Nothing here runs a unit's code or gives a verdict.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::json;

use crate::gate::{self, State};
use crate::outcome::{Next, Verdict, stop};
use crate::status::Status;
use crate::unit::{MANIFEST, Unit};
use crate::{proof, recording, scaffold, util};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// The last gate verified everything, and nothing changed since.
    Complete,
    /// The last gate passed without proofs, and nothing changed since.
    TestedOnly,
    /// The last gate failed, and nothing changed since.
    Failed,
    /// The last gate could not run everything, and nothing changed since.
    Blocked,
    InProgress,
    /// Its manifest cannot be read.
    Unreadable,
}

#[derive(Debug, Serialize)]
pub struct UnitState {
    pub unit: PathBuf,
    pub stage: Stage,
    pub source: Option<String>,
    pub functions: Vec<String>,
    /// It is laid out for proofs.
    pub proofs: bool,
    pub recorded_cases: Option<usize>,
    pub blockers: Vec<String>,
    /// The last gate's result is about the unit as it is now.
    pub last_gate_is_current: bool,
    pub last_gate: Option<State>,
    #[serde(skip)]
    pub next: Vec<Next>,
}

/// Something a unit still lacks before a gate can pass.
#[derive(Debug, Serialize)]
pub struct Open {
    pub what: String,
    #[serde(skip)]
    pub file: PathBuf,
}

/// Functions that nobody has ported, and contracts that nobody has written.
pub fn open(dir: &Path, unit: &Unit) -> Vec<Open> {
    let port = dir.join(scaffold::port_file(unit));
    let mut open = Vec::new();
    match std::fs::read_to_string(&port) {
        Err(e) => open.push(Open {
            what: format!("{} cannot be read: {e}", port.display()),
            file: port,
        }),
        Ok(text) => {
            for f in &unit.functions {
                if text.contains(&scaffold::unported(&f.name)) {
                    open.push(Open {
                        what: format!("`{}` is not ported", f.name),
                        file: port.clone(),
                    });
                }
            }
        }
    }
    if unit.is_bound() {
        for problem in proof::contract_problems(unit) {
            open.push(Open {
                what: format!("contract of {problem}"),
                file: dir.join(MANIFEST),
            });
        }
    }
    open
}

/// The digest of everything in a unit that a person or a tool writes before a gate, and of the original.
/// `None` when a part of it cannot be read.
pub fn inputs_sha256(dir: &Path, unit: &Unit) -> Option<String> {
    const RESULTS: [&str; 6] = [
        gate::STATE_FILE,
        gate::HISTORY_FILE,
        proof::EVIDENCE_FILE,
        crate::unit::LOCK_FILE,
        "MODULE.bazel.lock",
        "README.md",
    ];
    let mut text = String::new();
    for rel in proof::source_files(dir).ok()? {
        if RESULTS.contains(&rel.as_str()) || rel.starts_with("build/") {
            continue;
        }
        let bytes = std::fs::read(dir.join(&rel)).ok()?;
        text.push_str(&format!("{}  {rel}\n", util::sha256_hex(&bytes)));
    }
    let original = std::fs::read(unit.source_path(dir).ok()?).ok()?;
    text.push_str(&util::sha256_hex(&original));
    Some(util::sha256_hex(text.as_bytes()))
}

pub fn run(command: &'static str, dir: &Path, why: &str) -> Next {
    Next::Run {
        command,
        arguments: json!({"unit": dir}),
        why: why.to_string(),
    }
}

fn unit_state(dir: &Path) -> UnitState {
    let unit = match Unit::load(dir) {
        Ok(unit) => unit,
        Err(e) => {
            return UnitState {
                unit: dir.to_path_buf(),
                stage: Stage::Unreadable,
                source: None,
                functions: Vec::new(),
                proofs: false,
                recorded_cases: None,
                blockers: vec![format!("{e:#}")],
                last_gate_is_current: false,
                last_gate: None,
                next: Vec::new(),
            };
        }
    };
    let mut blockers = Vec::new();
    let mut next = Vec::new();
    let recorded = recording::trusted(dir, &unit);
    if let Err(e) = &recorded {
        blockers.push(format!("{e:#}"));
        next.push(run("record", dir, "keep what the original answers"));
    }
    let open = open(dir, &unit);
    for o in &open {
        blockers.push(o.what.clone());
        next.push(Next::Edit {
            path: o.file.clone(),
            why: o.what.clone(),
        });
    }
    if unit.is_bound() {
        match proof::layout_problems(dir, &unit) {
            Ok(problems) if problems.is_empty() => {}
            Ok(problems) => {
                blockers.extend(problems);
                next.push(run(
                    "refresh",
                    dir,
                    "make the generated files match the manifest",
                ));
            }
            Err(e) => blockers.push(format!("{e:#}")),
        }
    }
    let last = gate::load_state(dir);
    let ran = last.status != Status::NotStarted;
    let current = ran
        && recorded.is_ok()
        && last.inputs_sha256.is_some()
        && last.inputs_sha256 == inputs_sha256(dir, &unit);
    let stage = match last.status {
        _ if !current || !open.is_empty() => Stage::InProgress,
        Status::Passed if last.complete_verified => Stage::Complete,
        Status::Passed => Stage::TestedOnly,
        Status::Failed => Stage::Failed,
        Status::Blocked => Stage::Blocked,
        Status::NotStarted => Stage::InProgress,
    };
    match stage {
        Stage::Failed | Stage::Blocked => {
            for check in last.checks.iter().filter(|c| c.status != Status::Passed) {
                let mut text = format!("{}: {}", check.name, check.detail);
                if let Some(fix) = &check.fix {
                    text.push_str(&format!(" (next: {fix})"));
                }
                blockers.push(text);
            }
            next.push(run("gate", dir, "once that is mended, ask again"));
        }
        Stage::InProgress if next.is_empty() => {
            let why = if ran {
                blockers.push("it changed since its last gate".to_string());
                "the last result is about other code"
            } else {
                blockers.push("no gate has run".to_string());
                "everything that a gate needs is there"
            };
            next.push(run("gate", dir, why));
        }
        _ => {}
    }
    UnitState {
        unit: dir.to_path_buf(),
        stage,
        source: Some(unit.source.clone()),
        functions: unit.functions.iter().map(|f| f.name.clone()).collect(),
        proofs: unit.is_bound(),
        recorded_cases: recorded.ok().map(|(r, _)| r.cases),
        blockers,
        last_gate_is_current: current,
        last_gate: ran.then_some(last),
        next,
    }
}

/// The folders under `path` that hold a unit, or `path` itself.
pub fn units(path: &Path) -> Result<Vec<PathBuf>> {
    units_among(path, &mut usize::MAX.clone())
}

/// The same, after looking into at most `folders` of them. It is 0 afterwards if there were more.
pub fn units_among(path: &Path, folders: &mut usize) -> Result<Vec<PathBuf>> {
    fn walk(dir: &Path, folders: &mut usize, out: &mut Vec<PathBuf>) -> Result<()> {
        crate::job::check()?;
        let Some(left) = folders.checked_sub(1) else {
            return Ok(());
        };
        *folders = left;
        if dir.join(MANIFEST).is_file() {
            out.push(dir.to_path_buf());
            return Ok(());
        }
        for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let other = ["node_modules", "target", "venv", "site-packages"];
            if entry.file_type()?.is_dir()
                && !name.starts_with('.')
                && !name.starts_with("bazel-")
                && !other.contains(&name.as_ref())
            {
                walk(&entry.path(), folders, out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(path, folders, &mut out)?;
    out.sort();
    Ok(out)
}

pub fn project(path: &Path) -> Result<Vec<UnitState>> {
    let units = units(path)?;
    if units.is_empty() {
        let message = format!(
            "no unit in {} or below it (`rattle-anything new` makes one)",
            path.display()
        );
        return Err(stop(Verdict::Failed, "no_unit", message));
    }
    Ok(units.iter().map(|dir| unit_state(dir)).collect())
}
