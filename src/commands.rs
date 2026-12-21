//! What the command line and the MCP server both offer. Each command gives its whole result once: as
//! JSON, as text, and as what a caller may conclude from it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

use crate::analyze::Language;
use crate::gate::{self, GateOptions};
use crate::outcome::{Artifact, Evidence, Next, Verdict, class, stop};
use crate::progress::{self, Open, Stage};
use crate::status::{Status, StepOutcome};
use crate::unit::{LOCK_FILE, MANIFEST, Unit};
use crate::{analyze, job, original, plan, proof, recording, replay, scaffold, toolchain, util};

pub struct Answer {
    pub verdict: Verdict,
    /// Stable, for programs. Only where the verdict is not good.
    pub code: Option<&'static str>,
    /// One line.
    pub summary: String,
    pub json: Value,
    pub text: String,
    pub evidence: Evidence,
    pub artifacts: Vec<Artifact>,
    pub warnings: Vec<String>,
    pub next: Vec<Next>,
    /// The same, as shell commands, where a person gets them.
    pub shell: Vec<String>,
}

impl Answer {
    pub(crate) fn new(
        verdict: Verdict,
        summary: impl Into<String>,
        json: Value,
        text: String,
    ) -> Answer {
        Answer {
            verdict,
            code: None,
            summary: summary.into(),
            json,
            text,
            evidence: Evidence::default(),
            artifacts: Vec::new(),
            warnings: Vec::new(),
            next: Vec::new(),
            shell: Vec::new(),
        }
    }
}

/// Which files of a project one answer is about.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    pub offset: usize,
    pub limit: usize,
}

impl Page {
    pub const ALL: Page = Page {
        offset: 0,
        limit: usize::MAX,
    };
}

/// The unit's folder by its full path, since compilers run in other folders than this process.
pub(crate) fn folder(dir: &Path) -> Result<PathBuf> {
    job::allowed(dir)?;
    dir.canonicalize().map_err(|e| {
        let message = format!("no unit in {}: {e}", dir.display());
        stop(Verdict::Failed, "no_unit", message)
    })
}

/// Held while a command works on a unit, so that two of them do not write or build it at once. It is a
/// lock on a dedicated file that is never renamed or replaced, so atomic manifest writes cannot split it.
pub(crate) struct Held(#[allow(dead_code)] Option<std::fs::File>);

#[cfg(unix)]
fn open_lock_file(dir: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = dir.join(LOCK_FILE);
    std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .with_context(|| format!("opening unit lock {}", path.display()))
}

fn hold(dir: &Path) -> Result<Held> {
    // Elsewhere a locked file cannot even be read.
    #[cfg(not(unix))]
    {
        let _ = dir;
        return Ok(Held(None));
    }
    #[cfg(unix)]
    {
        let file = open_lock_file(dir)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Held(Some(file))),
                Err(std::fs::TryLockError::WouldBlock) => {
                    job::stage("waiting for another command on this unit");
                    job::check()?;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                // A file system without locks.
                Err(std::fs::TryLockError::Error(_)) => return Ok(Held(None)),
            }
        }
    }
}

/// A unit that this command may write and run.
pub(crate) fn open(dir: &Path) -> Result<(PathBuf, Unit, Held)> {
    let dir = folder(dir)?;
    Unit::load(&dir)?;
    let held = hold(&dir)?;
    let unit = Unit::load(&dir)?;
    Ok((dir, unit, held))
}

pub(crate) fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

pub(crate) fn step(outcome: &StepOutcome, code: &'static str) -> Result<Answer> {
    let mut text = format!("{}: {}\n", outcome.status.as_str(), outcome.detail);
    for missing in &outcome.missing {
        text.push_str(&format!("missing: {missing}\n"));
    }
    let verdict = Verdict::from(outcome.status);
    let json = serde_json::to_value(outcome)?;
    let mut answer = Answer::new(verdict, first_line(&outcome.detail), json, text);
    answer.code = match verdict {
        Verdict::Failed => Some(code),
        Verdict::Blocked => Some("toolchain_missing"),
        _ => None,
    };
    Ok(answer)
}

pub fn doctor() -> Result<Answer> {
    let tc = toolchain::discover();
    let runtimes: Map<String, Value> =
        [("python", Language::Python), ("node", Language::TypeScript)]
            .into_iter()
            .map(|(name, language)| (name.to_string(), json!(original::runtime(language).ok())))
            .collect();
    let unpinned = match &tc.checkout {
        Some(checkout) if tc.has_rattle() => proof::identify(checkout).unpinned(),
        _ => None,
    };
    let mut text = toolchain::doctor_text(&tc);
    for (name, version) in &runtimes {
        let shown = version
            .as_str()
            .unwrap_or("missing: its functions cannot be recorded");
        text.push_str(&format!("{:13}{shown}\n", format!("{name}:")));
    }
    let complete = tc.missing_fixes().is_empty() && tc.core.is_some();
    let provable = complete && (unpinned.is_none() || tc.allow_unpinned);
    let json = json!({
        "schema": "rattle-anything/doctor@1", "complete": provable, "toolchain": tc,
        "pinned": complete.then_some(unpinned.is_none()), "unpinned_reason": unpinned,
        "runtimes": runtimes, "missing": tc.missing_fixes(),
    });
    let (verdict, summary) = if provable {
        (
            Verdict::Success,
            "units can be compiled, compared and proved here",
        )
    } else if complete {
        (
            Verdict::Blocked,
            "this Rattle is not the pinned one, so nothing can be proved with it",
        )
    } else {
        (
            Verdict::Blocked,
            "a part of the Rattle toolchain is missing: nothing can be compiled or proved",
        )
    };
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.code = (!provable).then_some("toolchain_missing");
    if let Some(reason) = unpinned {
        answer.text.push_str(&format!("not pinned: {reason}\n"));
        answer.warnings.push(reason);
    }
    Ok(answer)
}

/// The files of one page, with the totals of all.
fn paged(path: &Path, page: Page) -> Result<(analyze::Report, Value, Option<String>)> {
    job::allowed(path)?;
    job::stage("reading source files");
    let mut report = analyze::report(path)?;
    let total = report.files.len();
    let files = std::mem::take(&mut report.files);
    report.files = files
        .into_iter()
        .skip(page.offset)
        .take(page.limit)
        .collect();
    let end = page.offset.saturating_add(report.files.len());
    let next = (end < total && !report.files.is_empty()).then_some(end);
    let shown = json!({"offset": page.offset, "files": report.files.len(), "files_total": total, "next_offset": next});
    let warning = next.map(|next| {
        format!(
            "files {} to {end} of {total}; ask again with offset {next}",
            page.offset + 1
        )
    });
    Ok((report, shown, warning))
}

/// Why nothing is known about any function here, if files that could not be read are why.
fn unreadable(report: &analyze::Report) -> Option<(Verdict, &'static str, String)> {
    let t = &report.totals;
    if t.prove + t.replay + t.stay > 0 {
        return None;
    }
    let blocked = report.unread.iter().find(|u| u.blocked);
    let file = blocked.or(report.unread.first())?;
    let (verdict, code) = match blocked {
        Some(_) => (Verdict::Blocked, "missing_program"),
        None => (Verdict::Failed, "unreadable_source"),
    };
    let summary = format!("no function could be read: {}: {}", file.file, file.reason);
    Some((verdict, code, summary))
}

fn unread_warning(unread: &[analyze::Unread]) -> Option<String> {
    (!unread.is_empty()).then(|| {
        format!(
            "{} file(s) could not be read, and may hold functions that this answer does not name",
            unread.len()
        )
    })
}

pub fn analyze(path: &Path, page: Page) -> Result<Answer> {
    let (report, shown, more) = paged(path, page)?;
    let text = analyze::text(&report);
    let t = &report.totals;
    let mut summary = format!(
        "{} functions could be proved, {} can be compared only, {} stay",
        t.prove, t.replay, t.stay
    );
    let mut verdict = Verdict::Success;
    let mut code = None;
    if let Some((why, name, text)) = unreadable(&report) {
        (verdict, code, summary) = (why, Some(name), text);
    } else if t.prove + t.replay + t.stay == 0 && report.unread.is_empty() {
        (verdict, code) = (Verdict::Unsupported, Some("nothing_to_migrate"));
        summary = "there is no Python, TypeScript or JavaScript function here".to_string();
    } else if more.is_some() || !report.unread.is_empty() {
        verdict = Verdict::Partial;
    }
    let warnings = unread_warning(&report.unread)
        .into_iter()
        .chain(more)
        .collect();
    let mut json = serde_json::to_value(report)?;
    json["page"] = shown;
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.code, answer.warnings) = (code, warnings);
    Ok(answer)
}

pub fn plan(path: &Path, page: Page) -> Result<Answer> {
    let (report, shown, more) = paged(path, page)?;
    let unreadable = unreadable(&report);
    let movable = report.totals.prove + report.totals.replay;
    let plan = plan::migration(report, &toolchain::discover())?;
    let (verdict, code) = if let Some((verdict, code, _)) = unreadable {
        (verdict, Some(code))
    } else if movable == 0 && plan.unread.is_empty() {
        (Verdict::Unsupported, Some("nothing_to_migrate"))
    } else if plan.unsupported.is_empty() && plan.unread.is_empty() && more.is_none() {
        (Verdict::Success, None)
    } else {
        (Verdict::Partial, None)
    };
    let summary = match unreadable {
        Some((_, _, summary)) => summary,
        None => format!(
            "{} unit(s) to make, {} there already, {} function(s) that have to stay; the ports have to be written",
            plan.units.len(),
            plan.existing.len(),
            plan.unsupported.len()
        ),
    };
    let warnings = unread_warning(&plan.unread)
        .into_iter()
        .chain(more)
        .collect();
    let next = plan.next();
    let text = plan.text() + &summary + "\n";
    let mut json = serde_json::to_value(plan)?;
    json["page"] = shown;
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.code, answer.warnings, answer.next) = (code, warnings, next);
    Ok(answer)
}

/// The code of a unit, each file with what it is for.
fn code(dir: &Path, unit: &Unit) -> Result<Vec<Value>> {
    let port = scaffold::port_file(unit);
    let mut files = vec![
        (port.to_string(), "port: written by hand"),
        (
            MANIFEST.to_string(),
            "manifest: its contracts are written by hand",
        ),
    ];
    files.extend(
        scaffold::generated(unit)
            .into_keys()
            .map(|rel| (rel, "generated")),
    );
    files
        .into_iter()
        .map(|(rel, role)| {
            let content = std::fs::read_to_string(dir.join(&rel))
                .with_context(|| format!("reading {rel}"))?;
            Ok(json!({"path": rel, "role": role, "content": content}))
        })
        .collect()
}

pub(crate) fn edits(open: &[Open]) -> Vec<Next> {
    open.iter()
        .map(|o| Next::Edit {
            path: o.file.clone(),
            why: o.what.clone(),
        })
        .collect()
}

pub fn new(source: &Path, options: &scaffold::Options) -> Result<Answer> {
    job::allowed(source)?;
    if let Some(out) = &options.out {
        job::allowed(out)?;
    }
    job::stage("generating the unit");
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
    let unit = Unit::load(&made.dir)?;
    let open = progress::open(&made.dir, &unit);
    let mut json = serde_json::to_value(&made)?;
    json["files"] = json!(code(&made.dir, &unit)?);
    json["incomplete"] = json!(open);
    // The port is empty, so the migration is not done, however well this went.
    let summary = format!(
        "made {}; {} to be written by hand",
        made.dir.display(),
        if made.proofs {
            "its port and contracts have"
        } else {
            "its port has"
        }
    );
    let mut answer = Answer::new(Verdict::Partial, summary, json, text);
    answer.next = vec![progress::run(
        "record",
        &made.dir,
        "keep what the original answers",
    )];
    answer.next.extend(edits(&open));
    if made.proofs {
        let why = "after a change to the contracts";
        answer.next.push(progress::run("refresh", &made.dir, why));
    }
    answer
        .next
        .push(progress::run("gate", &made.dir, "then ask for the verdict"));
    answer.warnings = made
        .refused
        .iter()
        .map(|r| format!("`{}` is not in the unit: {}", r.name, r.reason))
        .collect();
    answer.artifacts = vec![
        Artifact {
            path: made.dir,
            role: "unit",
        },
        Artifact {
            path: made.port,
            role: "port",
        },
    ];
    answer.shell = made.next;
    Ok(answer)
}

pub fn record(dir: &Path, options: &recording::Options) -> Result<Answer> {
    let (dir, _, _held) = open(dir)?;
    if let Some(inputs) = &options.inputs {
        job::allowed(inputs)?;
    }
    job::stage("running the original");
    let recorded = recording::record(&dir, options)?;
    let mut text = format!("{} cases from {}\n", recorded.cases, recorded.runtime);
    let mut warnings = Vec::new();
    if recorded.outside_types > 0 {
        let skipped = format!(
            "{} inputs are no cases: their answer does not fit the port's types",
            recorded.outside_types
        );
        text.push_str(&format!("{skipped}\n"));
        warnings.push(skipped);
    }
    let mut answer = Answer::new(
        Verdict::Success,
        first_line(&text).to_string(),
        serde_json::to_value(recorded)?,
        text,
    );
    answer.warnings = warnings;
    answer.artifacts = vec![Artifact {
        path: dir.join(recording::CASES),
        role: "recording",
    }];
    Ok(answer)
}

pub fn refresh(dir: &Path) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    let files = scaffold::refresh(&dir)?;
    let open = progress::open(&dir, &unit);
    let text = format!("wrote {} generated files\n", files.len());
    let json = json!({"written": files, "files": code(&dir, &unit)?, "incomplete": open});
    let verdict = if open.is_empty() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let mut summary = first_line(&text).to_string();
    if !open.is_empty() {
        summary.push_str(&format!(
            "; {} thing(s) still have to be written",
            open.len()
        ));
    }
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.next = edits(&open);
    answer.artifacts = vec![Artifact {
        path: dir,
        role: "unit",
    }];
    Ok(answer)
}

pub fn compile(dir: &Path) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    job::stage("compiling");
    let (outcome, built) = gate::compile(&toolchain::discover(), &dir, &unit);
    job::check()?;
    let mut answer = step(&outcome, "compile_failed")?;
    answer.evidence.compiled = outcome.passed_evidence();
    if let Some(path) = built {
        let sha = util::sha256_hex(&std::fs::read(&path)?);
        answer.json["program"] = json!(path);
        answer.json["program_sha256"] = json!(sha);
        answer.artifacts = vec![Artifact {
            path,
            role: "unproved program",
        }];
    }
    let unported = progress::open(&dir, &unit);
    answer.warnings = unported.into_iter().map(|o| o.what).collect();
    answer
        .warnings
        .push("compiled without proofs: this says nothing about behavior or contracts".to_string());
    Ok(answer)
}

pub fn verify(dir: &Path) -> Result<Answer> {
    let (dir, _, _held) = open(dir)?;
    job::stage("proving");
    let (outcome, found) = proof::verify(&toolchain::discover(), &dir);
    job::check()?;
    let mut answer = step(&outcome, "not_proved")?;
    answer.evidence.proved = outcome.passed_evidence();
    if let Some(found) = found {
        answer.artifacts = vec![
            Artifact {
                path: dir.join(proof::EVIDENCE_FILE),
                role: "proof evidence",
            },
            Artifact {
                path: found.executable.clone(),
                role: "proved program",
            },
        ];
        answer.warnings = found.not_established.clone();
        answer.json["proof"] = serde_json::to_value(found)?;
    }
    Ok(answer)
}

pub(crate) fn mismatches(outcome: &replay::Outcome) -> String {
    let mut text = String::new();
    for m in outcome.mismatches.iter().take(10) {
        text.push_str(&format!(
            "  {}{}\n    original {}\n    port     {}\n",
            m["fn"].as_str().unwrap_or_default(),
            m["args"],
            m["expected"],
            m["actual"]
        ));
    }
    text
}

pub fn diff(dir: &Path, driver: Option<PathBuf>) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    let driver = driver.map(std::path::absolute).transpose()?;
    let driver = driver.unwrap_or_else(|| gate::default_driver(&dir, &unit));
    if !driver.is_file() {
        let message = format!(
            "no program at {}; run `rattle-anything compile {}` first",
            driver.display(),
            util::shell(&dir)
        );
        return Err(stop(Verdict::Blocked, "not_compiled", message));
    }
    let outcome = replay::diff(&dir, &driver)?;
    job::check()?;
    let matches = outcome.matches();
    let summary = format!("{}/{} recorded cases match", outcome.passed, outcome.total);
    let text = format!("{summary}\n{}", mismatches(&outcome));
    let verdict = if matches {
        Verdict::Success
    } else {
        Verdict::Failed
    };
    let mut answer = Answer::new(verdict, summary, serde_json::to_value(outcome)?, text);
    answer.code = (!matches).then_some("behavior_differs");
    answer.evidence.tested = Some(matches);
    Ok(answer)
}

/// Compiles the port as it is now, and compares it with the original on recorded inputs and on `unseen`
/// new ones for each function.
pub fn replay(dir: &Path, unseen: usize, seed: Option<u64>) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    let (recorded, _) = recording::trusted(&dir, &unit)?;
    job::stage("compiling");
    let (outcome, built) = gate::compile(&toolchain::discover(), &dir, &unit);
    job::check()?;
    let Some(program) = built else {
        let mut answer = step(&outcome, "compile_failed")?;
        answer.evidence.compiled = outcome.passed_evidence();
        answer.json =
            json!({"compilation": answer.json, "recorded": null, "unseen": null, "mismatches": []});
        return Ok(answer);
    };
    job::stage("comparing the port with the original");
    let known = replay::diff(&dir, &program)?;
    let fresh = (unseen > 0).then(|| replay::held_out(&dir, &program, unseen, seed));
    job::check()?;

    let mut shown = known.mismatches.clone();
    let mut warnings = Vec::new();
    let mut text = format!(
        "recorded: {} passed, {} failed, {} skipped\n{}",
        known.passed,
        known.failed,
        recorded.outside_types,
        mismatches(&known)
    );
    if recorded.outside_types > 0 {
        warnings.push(format!(
            "{} recorded inputs were skipped: their answer does not fit the port's types",
            recorded.outside_types
        ));
    }
    let mut verdict = if known.matches() {
        Verdict::Success
    } else {
        Verdict::Failed
    };
    let mut code = (!known.matches()).then_some("behavior_differs");
    let fresh = match fresh {
        None => {
            warnings.push(
                "no unseen inputs were tried: a port that knows the recording would pass"
                    .to_string(),
            );
            text.push_str("unseen: not asked for\n");
            Value::Null
        }
        Some(Err(e)) => {
            if verdict == Verdict::Success {
                (verdict, code) = (Verdict::Blocked, Some("unseen_inputs_not_run"));
            }
            text.push_str(&format!("unseen: not run: {e:#}\n"));
            json!({"error": {"code": class(&e).1, "message": format!("{e:#}")}})
        }
        Some(Ok(h)) => {
            if !h.outcome.matches() {
                (verdict, code) = (Verdict::Failed, Some("behavior_differs"));
            }
            if h.outside > 0 {
                warnings.push(format!(
                    "{} unseen inputs were skipped: their answer does not fit the port's types",
                    h.outside
                ));
            }
            text.push_str(&format!(
                "unseen: {} passed, {} failed, {} skipped (seed {})\n{}",
                h.outcome.passed,
                h.outcome.failed,
                h.outside,
                h.seed,
                mismatches(&h.outcome)
            ));
            shown.extend(h.outcome.mismatches);
            json!({
                "passed": h.outcome.passed, "failed": h.outcome.failed, "skipped": h.outside,
                "seed": h.seed, "int_range": h.int_range,
            })
        }
    };
    warnings.push(
        "a comparison is no proof: only the inputs that were tried are known to agree".to_string(),
    );
    shown.truncate(100);
    let summary = text
        .lines()
        .filter(|l| !l.starts_with(' '))
        .collect::<Vec<_>>()
        .join("; ");
    let json = json!({
        "program": program,
        "program_sha256": util::sha256_hex(&std::fs::read(&program)?),
        "compilation": outcome,
        "recorded": {"passed": known.passed, "failed": known.failed, "skipped": recorded.outside_types},
        "unseen": fresh,
        "mismatches": shown,
    });
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.code, answer.warnings) = (code, warnings);
    answer.evidence.compiled = Some(true);
    answer.evidence.tested = match verdict {
        Verdict::Success => Some(true),
        Verdict::Failed => Some(false),
        _ => None,
    };
    Ok(answer)
}

pub fn gate(dir: &Path, options: &GateOptions, driver: Option<PathBuf>) -> Result<Answer> {
    let (dir, _, _held) = open(dir)?;
    let driver = driver.map(std::path::absolute).transpose()?;
    let state = gate::gate(&toolchain::discover(), &dir, options, driver)?;
    let text = gate::state_text(&state);
    let mut verdict = Verdict::from(state.status);
    let mut warnings = Vec::new();
    if verdict == Verdict::Success && !state.complete_verified {
        verdict = Verdict::Partial;
        warnings.push("it passed what was asked for, and that did not include everything: this is no verified migration".to_string());
    }
    if !options.require_proof {
        warnings.push("proofs were not asked for, and nothing is proved".to_string());
    }
    let mut answer = Answer::new(verdict, first_line(&text), Value::Null, text.clone());
    answer.code = match verdict {
        Verdict::Failed => Some("gate_failed"),
        Verdict::Blocked => Some("gate_blocked"),
        _ => None,
    };
    answer.evidence = Evidence {
        compiled: state.compilation_passed,
        tested: state.behavior_passed,
        proved: state.proof_passed,
        complete_verified: state.complete_verified,
    };
    answer.artifacts = vec![Artifact {
        path: dir.join(gate::STATE_FILE),
        role: "gate result",
    }];
    if state.proof_passed == Some(true) {
        answer.artifacts.push(Artifact {
            path: dir.join(proof::EVIDENCE_FILE),
            role: "proof evidence",
        });
    }
    if !verdict.good() {
        answer.next = vec![progress::run(
            "gate",
            &dir,
            "once each check that did not pass is mended, ask again",
        )];
    }
    answer.warnings = warnings;
    answer.json = serde_json::to_value(state)?;
    Ok(answer)
}

/// How far the units at or under `path` are. It reads what earlier commands left, and runs nothing.
pub fn status(path: &Path) -> Result<Answer> {
    let units = progress::project(&folder(path)?)?;
    let count = |stage: Stage| units.iter().filter(|u| u.stage == stage).count();
    let complete = count(Stage::Complete);
    let summary = format!(
        "{complete} of {} unit(s) verified, {} tested without proofs, {} failed, {} blocked",
        units.len(),
        count(Stage::TestedOnly),
        count(Stage::Failed),
        count(Stage::Blocked)
    );
    let mut text = String::new();
    for u in &units {
        text.push_str(&format!("{}\n", u.unit.display()));
        let mut last = u.last_gate.clone().unwrap_or_default();
        if u.last_gate.is_some() && !u.last_gate_is_current {
            text.push_str("  the last gate was about other code, or another recording\n");
            last.checks.clear();
        }
        if !last.checks.is_empty() || u.last_gate.is_none() {
            for line in gate::state_text(&last).lines() {
                text.push_str(&format!("  {line}\n"));
            }
        }
        for blocker in u.blockers.iter().filter(|_| last.checks.is_empty()) {
            text.push_str(&format!("  open: {blocker}\n"));
        }
    }
    text.push_str(&format!("{summary}\n"));
    let verdict = if complete == units.len() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let next: Vec<Next> = units.iter().flat_map(|u| u.next.clone()).collect();
    let json = json!({
        "schema": "rattle-anything/status@1",
        "totals": {
            "units": units.len(), "complete": complete, "tested_only": count(Stage::TestedOnly),
            "failed": count(Stage::Failed), "blocked": count(Stage::Blocked),
            "in_progress": count(Stage::InProgress), "unreadable": count(Stage::Unreadable),
        },
        "units": units,
    });
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.next = next;
    answer.warnings = vec![format!(
        "read from each unit's {}, which is a plain file; only a gate gives a verdict",
        gate::STATE_FILE
    )];
    Ok(answer)
}

/// Why the last gate did not pass, check by check, and what to do about each.
pub fn explain(dir: &Path) -> Result<Answer> {
    let dir = &folder(dir)?;
    let unit = Unit::load(dir)?;
    let lines = gate::explain_error(dir);
    let text = lines.join("\n") + "\n";
    let state = gate::load_state(dir);
    let current =
        state.inputs_sha256.is_some() && state.inputs_sha256 == progress::inputs_sha256(dir, &unit);
    let open: Vec<_> = state.checks.iter().filter(|c| !c.passed).collect();
    let mut next = Vec::new();
    let mut say = |command, why| next.push(progress::run(command, dir, why));
    for check in &open {
        match (check.name.as_str(), check.status) {
            (_, Status::Blocked) if check.fix.is_some() && check.name != "proof" => {}
            ("behavior", _) if recording::trusted(dir, &unit).is_err() => {
                say(
                    "record",
                    "the recording is missing, or is about another original",
                );
            }
            ("behavior" | "held-out", _) => say("search", "find the smallest input that differs"),
            ("proof", Status::Failed) => say("contracts", "read what has to be proved"),
            ("compilation", Status::Failed) => say("compile", "after mending the port"),
            _ => {}
        }
    }
    if !state.complete_verified {
        say("gate", "once each check is mended");
    }
    let (verdict, summary) = match state.status {
        Status::NotStarted => (Verdict::Partial, first_line(&text).to_string()),
        _ if open.is_empty() => (
            Verdict::Success,
            "the last gate passed every check".to_string(),
        ),
        _ => {
            let names: Vec<_> = open.iter().map(|c| c.name.as_str()).collect();
            let summary = format!("the last gate did not pass: {}", names.join(", "));
            (Verdict::Success, summary)
        }
    };
    let json = json!({
        "lines": lines, "status": state.status, "complete_verified": state.complete_verified,
        "at": state.at, "is_current": current, "open": open,
    });
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.next = next;
    if state.status != Status::NotStarted && !current {
        answer.warnings = vec!["the unit changed since that gate".to_string()];
    }
    Ok(answer)
}

#[cfg(all(test, unix))]
mod lock_tests {
    use super::*;

    #[test]
    fn unit_lock_survives_manifest_replacement_and_refuses_symlinks() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let dir = base.join(format!("rattle-anything-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join(MANIFEST);
        std::fs::write(&manifest, "{}\n").unwrap();

        let _held = hold(&dir).unwrap();
        // Atomically replacing the manifest must not break the held lock.
        util::write_atomic(&manifest, b"{\"replaced\":true}\n").unwrap();
        let second = open_lock_file(&dir).unwrap();
        assert!(matches!(
            second.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        drop(second);
        drop(_held);

        // A symlinked lockfile must be refused.
        let lock = dir.join(LOCK_FILE);
        std::fs::remove_file(&lock).unwrap();
        let target = dir.join("other");
        std::fs::write(&target, "").unwrap();
        std::os::unix::fs::symlink(&target, &lock).unwrap();
        assert!(open_lock_file(&dir).is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
