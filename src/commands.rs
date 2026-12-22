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
use crate::{
    analyze, inputs, inspect, job, original, plan, proof, recording, replay, scaffold, toolchain,
    util, workload,
};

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

fn parse_major_minor(text: &str) -> Option<(u32, u32)> {
    let version = text.split_whitespace().last()?;
    let mut parts = version.trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

pub fn doctor() -> Result<Answer> {
    let tc = toolchain::discover();
    let py = original::runtime(Language::Python).ok();
    let node = original::runtime(Language::TypeScript).ok();
    let py_ok = py
        .as_deref()
        .and_then(parse_major_minor)
        .is_some_and(|v| v >= (3, 9));
    let node_ok = node
        .as_deref()
        .and_then(parse_major_minor)
        .is_some_and(|v| v >= (22, 18));
    let runtimes: Map<String, Value> = [
        ("python".to_string(), json!(py)),
        ("node".to_string(), json!(node)),
    ]
    .into_iter()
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
    let has_invalid_override = !tc.notes.is_empty();
    let provable = complete && !has_invalid_override && (unpinned.is_none() || tc.allow_unpinned);
    let mut warnings = Vec::new();
    if let Some(ver) = &py
        && !py_ok
    {
        warnings.push(format!(
            "{ver} is older than Python 3.9; upgrade Python for full compatibility"
        ));
    }
    if let Some(ver) = &node
        && !node_ok
    {
        warnings.push(format!(
            "{ver} is older than Node 22.18; TypeScript recording/profiling needs Node 22.18 or newer"
        ));
    }
    let capabilities = json!({
        "analyze_and_plan": true,
        "record_python": py_ok,
        "record_typescript": node_ok,
        "profile_python": py_ok,
        "profile_node": node_ok,
        "capture_python": py_ok,
        "compile_unproved": tc.rattle.is_some() && tc.checkout.is_some() && tc.std_rti_missing.is_empty(),
        "prove_and_gate": provable,
    });
    let json = json!({
        "schema": "rattle-anything/doctor@1", "complete": provable, "toolchain": tc,
        "pinned": complete.then_some(unpinned.is_none()), "unpinned_reason": unpinned,
        "runtimes": runtimes, "capabilities": capabilities, "missing": tc.missing_fixes(),
    });
    let (verdict, summary) = if provable {
        (
            Verdict::Success,
            "units can be compiled, compared and proved here",
        )
    } else if has_invalid_override && complete {
        (
            Verdict::Blocked,
            "an explicit toolchain override is invalid; fix or unset it",
        )
    } else if has_invalid_override {
        (
            Verdict::Blocked,
            "a part of the Rattle toolchain is missing and an explicit override is invalid",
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
    if has_invalid_override {
        text.push_str(
            "fix:         correct or unset the invalid override variable(s) listed above\n",
        );
    }
    if !complete {
        text.push_str("install:     see docs/INSTALL.md (Arch Linux and Ubuntu instructions)\n");
    }
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.code = (!provable).then_some("toolchain_missing");
    for warning in &warnings {
        answer.text.push_str(&format!("warning:     {warning}\n"));
    }
    if let Some(reason) = unpinned {
        answer.text.push_str(&format!("not pinned:  {reason}\n"));
        warnings.push(reason);
    }
    answer.warnings = warnings;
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
    for w in &made.warnings {
        text.push_str(&format!("warning: {w}\n"));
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
    if !made.warnings.is_empty() {
        json["warnings"] = json!(made.warnings);
    }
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
        .chain(made.warnings)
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
        let sha = util::sha256_file(&path)?;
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
        "program_sha256": util::sha256_file(&program)?,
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
    let verdict = if !units.is_empty() && complete == units.len() {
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

/// Runs a real workload under its language profiler and ranks the analyzed functions: what can
/// migrate, what is safe to migrate, what is worth migrating first for this workload, and what has
/// to stay. Times are of the original run only; no port is called and no speedup is promised.
pub fn profile_workload(
    path: &Path,
    command: &[String],
    seconds: u64,
    min_share: f64,
) -> Result<Answer> {
    job::allowed(path)?;
    if !(1..=workload::MAX_SECONDS).contains(&seconds) {
        return Err(stop(
            Verdict::Failed,
            "invalid_arguments",
            format!("`seconds` has to be from 1 to {}", workload::MAX_SECONDS),
        ));
    }
    if !min_share.is_finite() || !(0.0..=1.0).contains(&min_share) {
        return Err(stop(
            Verdict::Failed,
            "invalid_arguments",
            "`min_share` has to be a number from 0 to 1",
        ));
    }
    let Some(language) = workload::runtime(command) else {
        return Err(stop(
            Verdict::Unsupported,
            "unsupported_language",
            "`workload` has to start with a Python or Node program, such as python3 or node",
        ));
    };
    let meta = std::fs::metadata(path).map_err(|e| {
        let message = format!("no file or folder {}: {e}", path.display());
        stop(Verdict::Failed, "not_found", message)
    })?;
    let cwd = if meta.is_dir() {
        path.canonicalize()?
    } else {
        path.canonicalize()?
            .parent()
            .map_or_else(|| path.canonicalize(), |p| Ok(p.to_path_buf()))?
    };
    job::stage("reading source files");
    let report = analyze::report(path)?;
    if report.totals.prove + report.totals.replay + report.totals.stay == 0
        && report.unread.is_empty()
    {
        let message = "there is no Python, TypeScript or JavaScript function here".to_string();
        return Err(stop(Verdict::Unsupported, "nothing_to_migrate", message));
    }
    let root = report.root.canonicalize()?;
    let mut targets = Vec::new();
    let mut keyed: Vec<Vec<PathBuf>> = Vec::new();
    for file in &report.files {
        let full = root.join(&file.file).canonicalize().ok();
        let mut keys = Vec::new();
        for f in &file.functions {
            keys.push(full.clone().unwrap_or_default());
            if file.language == language
                && let Some(full) = &full
            {
                targets.push(workload::Target {
                    path: full.clone(),
                    name: f.name.clone(),
                    line: f.line,
                    lines: f.lines,
                    capture: false,
                });
            }
        }
        keyed.push(keys);
    }
    job::stage("running the workload under the profiler");
    let run = workload::measure(language, &targets, command, &cwd, seconds, 0)?;
    job::check()?;
    let mut rows = Vec::new();
    let mut matched = std::collections::BTreeSet::new();
    for (file, keys) in report.files.iter().zip(keyed.iter()) {
        for (f, full) in file.functions.iter().zip(keys.iter()) {
            let measured = run
                .functions
                .get(&(full.to_string_lossy().into_owned(), f.name.clone()));
            if measured.is_some() {
                matched.insert((full.to_string_lossy().into_owned(), f.name.clone()));
            }
            let can_migrate = f.plan != analyze::Plan::Stay;
            let safe_to_migrate = f.plan == analyze::Plan::Prove;
            let worth = can_migrate
                && measured.is_some_and(|m| {
                    run.run_ms >= workload::MIN_RUN_MS
                        && m.share_of_run >= min_share
                        && m.share_of_run > 0.0
                });
            let recommendation = if !can_migrate {
                "stay"
            } else if worth {
                "migrate-first"
            } else {
                "migrate"
            };
            let why = if !can_migrate {
                f.reason
                    .clone()
                    .unwrap_or_else(|| "not supported".to_string())
            } else if worth {
                "measured in this workload above the threshold".to_string()
            } else if measured.is_some() {
                "measured, but below the time threshold or the run was short".to_string()
            } else {
                "not called by this workload".to_string()
            };
            rows.push(json!({
                "file": file.file, "function": f.name, "line": f.line,
                "language": file.language, "plan": f.plan,
                "can_migrate": can_migrate, "safe_to_migrate": safe_to_migrate,
                "worth_migrating": worth, "recommendation": recommendation,
                "reason": why, "measured": measured,
            }));
        }
    }
    rows.sort_by(|a, b| {
        let rank = |r: &Value| match r["recommendation"].as_str() {
            Some("migrate-first") => 0,
            Some("migrate") => 1,
            _ => 2,
        };
        let share = |r: &Value| r["measured"]["share_of_run"].as_f64().unwrap_or(-1.0);
        let inclusive = |r: &Value| r["measured"]["inclusive_ms"].as_f64().unwrap_or(-1.0);
        rank(a)
            .cmp(&rank(b))
            .then(
                share(b)
                    .partial_cmp(&share(a))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(
                inclusive(b)
                    .partial_cmp(&inclusive(a))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a["file"].as_str().cmp(&b["file"].as_str()))
            .then(a["line"].as_u64().cmp(&b["line"].as_u64()))
    });
    let count = |what: &str| rows.iter().filter(|r| r[what] == true).count();
    let migrate_first = count("worth_migrating");
    let can_migrate = count("can_migrate");
    let safe = count("safe_to_migrate");
    let stay = rows
        .iter()
        .filter(|r| r["recommendation"] == "stay")
        .count();
    let measured_count = rows.iter().filter(|r| !r["measured"].is_null()).count();
    let mut other: Vec<Value> = run
        .functions
        .iter()
        .filter(|(k, m)| !matched.contains(*k) && m.share_of_run > 0.0)
        .map(|((file, name), m)| json!({"file": file, "function": name, "measured": m}))
        .collect();
    other.sort_by(|a, b| {
        b["measured"]["share_of_run"]
            .as_f64()
            .partial_cmp(&a["measured"]["share_of_run"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    other.truncate(10);
    let mut warnings = vec![
        "times measure the original workload only; no port was called and no speedup is promised"
            .to_string(),
        format!(
            "timings are sampled by {} and are approximate",
            run.profiler
        ),
    ];
    if run.run_ms < workload::MIN_RUN_MS {
        warnings.push(format!(
            "the workload ran for {:.0} ms, under {:.0} ms; a short run cannot show where time goes",
            run.run_ms,
            workload::MIN_RUN_MS
        ));
    }
    if measured_count == 0 {
        warnings.push("no analyzed function was called by this workload".to_string());
    }
    warnings.extend(run.notes.clone());
    let mut next = Vec::new();
    if let Some(top) = rows.iter().find(|r| r["worth_migrating"] == true) {
        let file = report.root.join(top["file"].as_str().unwrap_or_default());
        next.push(Next::Run {
            command: "new",
            arguments: json!({
                "source": file,
                "functions": [top["function"]],
                "prove": top["safe_to_migrate"] == true,
            }),
            why: "the hottest function that can migrate in this workload".to_string(),
        });
    }
    let summary = format!(
        "{migrate_first} function(s) worth migrating first, {can_migrate} can migrate ({safe} safe for proofs), {stay} stay; workload {:.0} ms",
        run.run_ms
    );
    let verdict = if measured_count == 0 {
        Verdict::Partial
    } else {
        Verdict::Success
    };
    let json = json!({
        "schema": "rattle-anything/profile@1",
        "path": root,
        "language": language,
        "command": command,
        "profiler": run.profiler,
        "run_ms": run.run_ms,
        "thresholds": {"min_run_ms": workload::MIN_RUN_MS, "min_share": min_share},
        "totals": {
            "analyzed": rows.len(), "can_migrate": can_migrate, "safe_to_migrate": safe,
            "worth_migrating": migrate_first, "stay": stay, "measured": measured_count,
        },
        "functions": rows,
        "measured_other": other,
        "notes": run.notes,
    });
    let mut text = format!("{summary}\n");
    for r in rows.iter().take(20) {
        let measured = match r["measured"].as_object() {
            Some(m) => format!(
                "  calls {} self {} ms inclusive {} ms ({:.0}% of run)",
                m.get("calls")
                    .map_or_else(|| "?".to_string(), Value::to_string),
                m.get("self_ms")
                    .map_or_else(|| "?".to_string(), Value::to_string),
                m.get("inclusive_ms")
                    .map_or_else(|| "?".to_string(), Value::to_string),
                m.get("share_of_run").and_then(Value::as_f64).unwrap_or(0.0) * 100.0
            ),
            None => "  not measured".to_string(),
        };
        text.push_str(&format!(
            "{:14} {}:{} {}{measured}\n",
            r["recommendation"].as_str().unwrap_or_default(),
            r["file"].as_str().unwrap_or_default(),
            r["line"],
            r["function"].as_str().unwrap_or_default()
        ));
    }
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.warnings, answer.next) = (warnings, next);
    Ok(answer)
}

/// Runs a workload or test suite and captures the inputs that it passes to a unit's original
/// functions. Only inputs are taken from the workload; the original is asked again through
/// `recording::add`, so determinism, source fingerprints and stale-recording checks stay intact.
pub fn capture_cases(dir: &Path, command: &[String], limit: usize, seconds: u64) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    if !(1..=workload::MAX_CAPTURE_LIMIT).contains(&limit) {
        return Err(stop(
            Verdict::Failed,
            "invalid_arguments",
            format!(
                "`limit` has to be from 1 to {}",
                workload::MAX_CAPTURE_LIMIT
            ),
        ));
    }
    if !(1..=workload::MAX_SECONDS).contains(&seconds) {
        return Err(stop(
            Verdict::Failed,
            "invalid_arguments",
            format!("`seconds` has to be from 1 to {}", workload::MAX_SECONDS),
        ));
    }
    let Some(language) = workload::runtime(command) else {
        return Err(stop(
            Verdict::Unsupported,
            "unsupported_language",
            "`workload` has to start with a Python program, such as python3",
        ));
    };
    if language != Language::Python {
        return Err(stop(
            Verdict::Unsupported,
            "unsupported_language",
            "workload capture of real calls is implemented for Python only",
        ));
    }
    let source = unit.source_path(&dir)?;
    let (_, found) = analyze::file(&source)?;
    let mut targets = Vec::new();
    for f in &unit.functions {
        let Some(now) = found.iter().find(|n| n.name == f.name) else {
            return Err(stop(
                Verdict::Failed,
                "untrusted_recording",
                format!("`{}` is no longer in {}", f.name, unit.source),
            ));
        };
        targets.push(workload::Target {
            path: source.clone(),
            name: f.name.clone(),
            line: now.line,
            lines: now.lines,
            capture: true,
        });
    }
    let capture_limit = limit.saturating_mul(4).min(20_000).max(limit);
    job::stage("running the workload to capture calls");
    let run = workload::measure(
        language,
        &targets,
        command,
        source.parent().unwrap_or(&dir),
        seconds,
        capture_limit,
    )?;
    job::check()?;
    let mut seen = std::collections::BTreeSet::new();
    let mut valid = Vec::new();
    let mut skipped_invalid = 0usize;
    for call in &run.captured {
        if !unit.functions.iter().any(|f| f.name == call.function) {
            continue;
        }
        let case = inputs::case(&call.function, call.args.clone());
        if replay::line(&unit, &case).is_err() {
            skipped_invalid += 1;
            continue;
        }
        let key = json!([case["fn"], case["args"]]).to_string();
        if seen.insert(key) {
            valid.push(case);
        }
    }
    let unique = valid.len();
    valid.sort_by(|a, b| {
        (a["fn"].as_str(), a["args"].to_string()).cmp(&(b["fn"].as_str(), b["args"].to_string()))
    });
    valid.truncate(limit);
    if valid.is_empty() {
        let summary = format!(
            "no input was captured: {} call(s) seen, {skipped_invalid} did not fit the unit's types",
            run.capture_seen
        );
        let json = json!({
            "schema": "rattle-anything/capture@1", "unit": dir, "command": command,
            "profiler": run.profiler, "run_ms": run.run_ms, "calls_seen": run.capture_seen,
            "inputs_unique": 0, "considered": 0, "added": 0, "known": 0,
            "skipped_invalid": skipped_invalid, "outside_types": 0,
        });
        let mut answer = Answer::new(Verdict::Failed, summary.clone(), json, summary + "\n");
        answer.code = Some("nothing_captured");
        answer.warnings = run.notes;
        return Ok(answer);
    }
    job::stage("asking the original about the captured inputs");
    let added = recording::add(&dir, &valid)?;
    let mut warnings = vec![
        "the workload supplied inputs only; the original's answers were recorded again, so the recording stays deterministic and fingerprinted".to_string(),
        "captured inputs were deduplicated and sorted before they were added".to_string(),
    ];
    warnings.extend(run.notes.clone());
    if skipped_invalid > 0 {
        warnings.push(format!(
            "{skipped_invalid} captured call(s) did not fit the unit's types and were left out"
        ));
    }
    if unique > limit {
        warnings.push(format!(
            "{unique} distinct inputs were captured; the first {limit} were kept"
        ));
    }
    if run.capture_seen > run.captured.len() {
        warnings.push(format!(
            "{} call(s) were seen, but the profiler kept only the first {} to bound memory; calls past that cap were not captured",
            run.capture_seen,
            run.captured.len()
        ));
    }
    let verdict = if added.outside_types > 0 {
        Verdict::Partial
    } else {
        Verdict::Success
    };
    let summary = format!(
        "captured {} call(s), {unique} distinct input(s), added {} case(s), {} already there; the recording holds {}",
        run.capture_seen, added.added, added.known, added.recording.cases
    );
    let json = json!({
        "schema": "rattle-anything/capture@1",
        "unit": dir,
        "command": command,
        "profiler": run.profiler,
        "run_ms": run.run_ms,
        "calls_seen": run.capture_seen,
        "calls_kept": run.captured.len(),
        "inputs_unique": unique,
        "considered": valid.len(),
        "added": added.added,
        "known": added.known,
        "skipped_invalid": skipped_invalid,
        "outside_types": added.outside_types,
        "recording": added.recording,
    });
    let mut answer = Answer::new(verdict, summary.clone(), json, summary + "\n");
    answer.warnings = warnings;
    answer.artifacts = vec![Artifact {
        path: dir.join(recording::CASES),
        role: "recording",
    }];
    answer.next = vec![progress::run(
        "replay",
        &dir,
        "compare the port on the new cases",
    )];
    Ok(answer)
}

pub struct GoOptions {
    pub require_proof: bool,
    pub mutate: bool,
}

impl Default for GoOptions {
    fn default() -> Self {
        GoOptions {
            require_proof: true,
            mutate: false,
        }
    }
}

/// The end-to-end workflow: analyze, plan, generate units, record originals, and, for units whose
/// port and contracts are written, compile, compare, test mutations, prove, gate and report. It
/// starts no agent and writes no port: a unit that waits for hand-written code stops there and says
/// what to edit. Every step calls the same application function that the command line uses.
pub fn go(path: &Path, options: &GoOptions) -> Result<Answer> {
    job::allowed(path)?;
    let root = folder(path)?;
    if !root.is_dir() {
        return Err(stop(
            Verdict::Failed,
            "invalid_arguments",
            "`path` has to be a folder: a project folder or a unit folder",
        ));
    }
    let single = root.join(MANIFEST).is_file();
    let mut steps: Vec<Value> = Vec::new();
    let mut next: Vec<Next> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut failure: Option<(Verdict, &'static str)> = None;
    let mut any_failed = false;
    let mut any_blocked = false;
    let mut generation_failed = false;
    let mut newly_generated = 0usize;
    fn set_failure(
        failure: &mut Option<(Verdict, &'static str)>,
        verdict: Verdict,
        code: &'static str,
        any_failed: &mut bool,
        any_blocked: &mut bool,
    ) {
        match verdict {
            Verdict::Blocked => *any_blocked = true,
            Verdict::Failed => *any_failed = true,
            _ => {}
        }
        match failure {
            None => *failure = Some((verdict, code)),
            Some((old, _)) if *old == Verdict::Blocked && verdict != Verdict::Blocked => {
                *failure = Some((verdict, code));
            }
            _ => {}
        }
    }
    fn note(steps: &mut Vec<Value>, step: &str, answer: &Answer, warnings: &mut Vec<String>) {
        steps.push(json!({
            "step": step, "status": answer.verdict, "code": answer.code,
            "summary": answer.summary,
        }));
        warnings.extend(answer.warnings.iter().take(3).cloned());
    }
    fn failed(answer: &Answer) -> bool {
        matches!(answer.verdict, Verdict::Failed | Verdict::Blocked)
    }
    if !single {
        let analysis = analyze(&root, Page::ALL)?;
        note(&mut steps, "analyze", &analysis, &mut warnings);
        let planned = plan(&root, Page::ALL)?;
        note(&mut steps, "plan", &planned, &mut warnings);
        let proposed = planned.json["units"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for unit in proposed {
            let Some(source) = unit["source"].as_str().map(PathBuf::from) else {
                continue;
            };
            let name = unit["name"].as_str().unwrap_or_default().to_string();
            let out = unit["out"].as_str().map(PathBuf::from);
            let only: Vec<String> = unit["functions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| f["name"].as_str().map(str::to_string))
                .collect();
            let prove = unit["proofs"].as_bool();
            let made = new(
                &source,
                &scaffold::Options {
                    out,
                    crate_name: (!name.is_empty()).then_some(name.clone()),
                    only,
                    prove,
                },
            )?;
            note(
                &mut steps,
                &format!("generate:{name}"),
                &made,
                &mut warnings,
            );
            if failed(&made) {
                set_failure(
                    &mut failure,
                    made.verdict,
                    made.code.unwrap_or("generate_failed"),
                    &mut any_failed,
                    &mut any_blocked,
                );
                generation_failed = true;
            } else {
                newly_generated += 1;
            }
        }
    }
    let unit_dirs = progress::units(&root)?;
    if unit_dirs.is_empty() {
        let json = json!({
            "schema": "rattle-anything/go@1", "path": root, "units": [], "steps": steps,
            "evidence": {"generated": 0, "recorded": 0, "compiled": 0, "tested": 0,
                "mutated": 0, "proved": 0, "complete_verified": 0},
        });
        let summary = "there is no unit to migrate here".to_string();
        let mut answer = Answer::new(Verdict::Unsupported, summary.clone(), json, summary + "\n");
        answer.code = Some("nothing_to_migrate");
        answer.warnings = warnings;
        return Ok(answer);
    }
    let mut units_out = Vec::new();
    let (mut generated, mut recorded, mut compiled, mut tested, mut mutated, mut proved) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut mutated_survived_units, mut mutated_survived_total) = (0usize, 0usize);
    let mut all_complete = !generation_failed;
    let mut any_pending = false;
    for unit_dir in &unit_dirs {
        job::check()?;
        let mut unit = match Unit::load(unit_dir) {
            Ok(unit) => unit,
            Err(e) => {
                let message = format!("{e:#}");
                steps.push(json!({"step": format!("unit:{}", unit_dir.display()), "status": "FAILED", "code": "no_unit", "summary": message}));
                set_failure(
                    &mut failure,
                    Verdict::Failed,
                    "no_unit",
                    &mut any_failed,
                    &mut any_blocked,
                );
                all_complete = false;
                continue;
            }
        };
        let crate_name = unit.crate_name.clone();
        generated += 1;
        let mut unit_evidence = json!({
            "recorded": false, "compiled": null, "tested": null, "mutated": null,
            "proved": null, "complete_verified": false,
        });
        let mut unit_next: Vec<Next> = Vec::new();
        // Generated files that were changed by hand, or left behind by a manifest change,
        // are written again before anything reads them. The port is never changed here.
        if unit.is_bound() {
            match proof::layout_problems(unit_dir, &unit) {
                Ok(problems) if !problems.is_empty() => {
                    warnings.push(format!(
                        "generated files in {crate_name} differed from manifest and were refreshed ({}); any manual edits to generated files were replaced",
                        problems.join("; ")
                    ));
                    job::stage(&format!("refreshing {crate_name}"));
                    match refresh(unit_dir) {
                        Ok(answer) => {
                            note(
                                &mut steps,
                                &format!("refresh:{crate_name}"),
                                &answer,
                                &mut warnings,
                            );
                            if failed(&answer) {
                                set_failure(
                                    &mut failure,
                                    answer.verdict,
                                    answer.code.unwrap_or("refresh_failed"),
                                    &mut any_failed,
                                    &mut any_blocked,
                                );
                                all_complete = false;
                                units_out.push(json!({
                                    "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                                    "evidence": unit_evidence, "status": "refresh-failed",
                                }));
                                continue;
                            }
                            unit = Unit::load(unit_dir)?;
                        }
                        Err(e) => {
                            let (verdict, code) = class(&e);
                            let message = format!("{e:#}");
                            steps.push(json!({
                                "step": format!("refresh:{crate_name}"), "status": verdict,
                                "code": code, "summary": message,
                            }));
                            set_failure(
                                &mut failure,
                                verdict,
                                code,
                                &mut any_failed,
                                &mut any_blocked,
                            );
                            all_complete = false;
                            units_out.push(json!({
                                "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                                "evidence": unit_evidence, "status": "refresh-failed",
                            }));
                            continue;
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    let (verdict, code) = class(&e);
                    let message = format!("{e:#}");
                    steps.push(json!({
                        "step": format!("refresh:{crate_name}"), "status": verdict,
                        "code": code, "summary": message,
                    }));
                    set_failure(
                        &mut failure,
                        verdict,
                        code,
                        &mut any_failed,
                        &mut any_blocked,
                    );
                    all_complete = false;
                    units_out.push(json!({
                        "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                        "evidence": unit_evidence, "status": "refresh-failed",
                    }));
                    continue;
                }
            }
        }
        let mut trusted = recording::trusted(unit_dir, &unit);
        if let Err(err) = &trusted {
            if class(err).1 == "untrusted_recording" {
                warnings.push(format!(
                    "previous recording in {crate_name} was untrusted and is being re-recorded: {err:#}"
                ));
            }
            job::stage(&format!("recording {crate_name}"));
            let recorded_at = record(unit_dir, &recording::Options::default())?;
            note(
                &mut steps,
                &format!("record:{crate_name}"),
                &recorded_at,
                &mut warnings,
            );
            if failed(&recorded_at) {
                set_failure(
                    &mut failure,
                    recorded_at.verdict,
                    recorded_at.code.unwrap_or("failed"),
                    &mut any_failed,
                    &mut any_blocked,
                );
                all_complete = false;
                unit_next.extend(recorded_at.next.clone());
                units_out.push(json!({
                    "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                    "evidence": unit_evidence, "status": "failed to record",
                }));
                next.extend(unit_next);
                continue;
            }
            trusted = recording::trusted(unit_dir, &unit);
        }
        if trusted.is_ok() {
            recorded += 1;
            unit_evidence["recorded"] = json!(true);
        }
        let open = progress::open(unit_dir, &unit);
        if !open.is_empty() || trusted.is_err() {
            any_pending = true;
            all_complete = false;
            let blockers: Vec<String> = open.iter().map(|o| o.what.clone()).collect();
            steps.push(json!({
                "step": format!("awaiting-author:{crate_name}"), "status": "PARTIAL",
                "code": Value::Null, "summary": format!("{} thing(s) still have to be written: {}", open.len(), blockers.join("; ")),
            }));
            unit_next.extend(edits(&open));
            next.extend(unit_next);
            units_out.push(json!({
                "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                "evidence": unit_evidence, "status": "awaiting-author", "blockers": blockers,
            }));
            continue;
        }
        job::stage(&format!("compiling {crate_name}"));
        let built = compile(unit_dir)?;
        note(
            &mut steps,
            &format!("compile:{crate_name}"),
            &built,
            &mut warnings,
        );
        unit_evidence["compiled"] = json!(built.evidence.compiled);
        if built.evidence.compiled == Some(true) {
            compiled += 1;
        }
        if failed(&built) {
            set_failure(
                &mut failure,
                built.verdict,
                built.code.unwrap_or("compile_failed"),
                &mut any_failed,
                &mut any_blocked,
            );
            all_complete = false;
            unit_next.extend(built.next.clone());
            next.extend(unit_next);
            units_out.push(json!({
                "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                "evidence": unit_evidence,
                "status": if built.verdict == Verdict::Blocked { "compile-blocked" } else { "compile-failed" },
            }));
            continue;
        }
        job::stage(&format!("comparing {crate_name}"));
        let compared = replay(unit_dir, gate::HELD_OUT_CASES, None)?;
        note(
            &mut steps,
            &format!("replay:{crate_name}"),
            &compared,
            &mut warnings,
        );
        unit_evidence["tested"] = json!(compared.evidence.tested);
        if compared.evidence.tested == Some(true) {
            tested += 1;
        }
        if failed(&compared) {
            set_failure(
                &mut failure,
                compared.verdict,
                compared.code.unwrap_or("behavior_differs"),
                &mut any_failed,
                &mut any_blocked,
            );
            all_complete = false;
            unit_next.extend(compared.next.clone());
        }
        if options.mutate {
            job::stage(&format!("mutating {crate_name}"));
            match crate::experiments::mutate(unit_dir, 20, false) {
                Ok(mutations) => {
                    note(
                        &mut steps,
                        &format!("mutate:{crate_name}"),
                        &mutations,
                        &mut warnings,
                    );
                    let not_noticed = mutations.json["not_noticed"].as_u64().unwrap_or(0) as usize;
                    let noticed = mutations.json["noticed"].as_u64().unwrap_or(0) as usize;
                    let not_compiled =
                        mutations.json["not_compiled"].as_u64().unwrap_or(0) as usize;
                    let known_faults =
                        mutations.json["known_faults"].as_u64().unwrap_or(0) as usize;
                    let tried = mutations.json["tried"].as_u64().unwrap_or(0) as usize;
                    let survivors: Vec<Value> = mutations.json["faults"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|f| f["cases"] == "not noticed")
                        .take(5)
                        .cloned()
                        .collect();
                    if not_noticed > 0 {
                        mutated_survived_units += 1;
                        mutated_survived_total += not_noticed;
                        warnings.push(format!(
                            "{not_noticed} mutation(s) survived in {crate_name}; review recorded cases/contracts (some may be equivalent mutants)"
                        ));
                    }
                    unit_evidence["mutated"] = json!(mutations.verdict);
                    unit_evidence["mutation"] = json!({
                        "status": mutations.verdict,
                        "noticed": noticed,
                        "not_noticed": not_noticed,
                        "not_compiled": not_compiled,
                        "known_faults": known_faults,
                        "tried": tried,
                        "survivors": survivors,
                    });
                    mutated += 1;
                }
                Err(e) => {
                    // Mutation is optional evidence and is not a gate blocker.
                    let (verdict, code) = class(&e);
                    let message = format!("{e:#}");
                    steps.push(json!({
                        "step": format!("mutate:{crate_name}"), "status": verdict,
                        "code": code, "summary": message,
                    }));
                    warnings.push(format!("mutation was not run for {crate_name}: {message}"));
                }
            }
        }
        let mut proof_counted = false;
        if options.require_proof && compared.evidence.tested == Some(true) {
            job::stage(&format!("proving {crate_name}"));
            let proofs = verify(unit_dir)?;
            note(
                &mut steps,
                &format!("verify:{crate_name}"),
                &proofs,
                &mut warnings,
            );
            unit_evidence["proved"] = json!(proofs.evidence.proved);
            if proofs.evidence.proved == Some(true) {
                proved += 1;
                proof_counted = true;
            }
            if proofs.verdict == Verdict::Blocked {
                set_failure(
                    &mut failure,
                    proofs.verdict,
                    proofs.code.unwrap_or("gate_blocked"),
                    &mut any_failed,
                    &mut any_blocked,
                );
                all_complete = false;
            }
        }
        job::stage(&format!("gating {crate_name}"));
        let gated = gate(
            unit_dir,
            &GateOptions {
                require_proof: options.require_proof,
                ..GateOptions::default()
            },
            None,
        )?;
        note(
            &mut steps,
            &format!("gate:{crate_name}"),
            &gated,
            &mut warnings,
        );
        unit_evidence["compiled"] = json!(gated.evidence.compiled);
        unit_evidence["tested"] = json!(gated.evidence.tested);
        unit_evidence["proved"] = json!(gated.evidence.proved);
        unit_evidence["complete_verified"] = json!(gated.evidence.complete_verified);
        if gated.evidence.complete_verified {
            if gated.evidence.proved == Some(true) && !proof_counted {
                proved += 1;
            }
        } else {
            all_complete = false;
        }
        if failed(&gated) {
            set_failure(
                &mut failure,
                gated.verdict,
                gated.code.unwrap_or("gate_failed"),
                &mut any_failed,
                &mut any_blocked,
            );
        }
        unit_next.extend(gated.next.clone());
        next.extend(unit_next);
        units_out.push(json!({
            "unit": unit_dir, "crate_name": crate_name, "functions": unit.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
            "evidence": unit_evidence, "status": if gated.evidence.complete_verified { "verified" } else if failed(&gated) { "gate-failed" } else { "incomplete" },
        }));
    }
    let report = inspect::report(&root, None);
    let markdown = match report {
        Ok(answer) => {
            steps.push(json!({"step": "report", "status": answer.verdict, "code": Value::Null, "summary": answer.summary}));
            answer.json["markdown"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        }
        Err(e) => {
            steps.push(json!({"step": "report", "status": "FAILED", "code": "failed", "summary": format!("{e:#}")}));
            String::new()
        }
    };
    let total = unit_dirs.len();
    let complete = units_out
        .iter()
        .filter(|u| u["evidence"]["complete_verified"] == true)
        .count();
    let verdict = if failure.is_none() && all_complete && complete == total {
        Verdict::Success
    } else if any_failed {
        Verdict::Failed
    } else if failure.is_some() {
        // A unit that waits for hand-written code makes the whole answer PARTIAL;
        // otherwise a missing toolchain blocks the workflow.
        if any_pending {
            Verdict::Partial
        } else if any_blocked {
            Verdict::Blocked
        } else {
            Verdict::Failed
        }
    } else {
        Verdict::Partial
    };
    let code = match verdict {
        Verdict::Failed => Some(failure.map_or("failed", |(_, code)| code)),
        Verdict::Blocked => Some(failure.map_or("gate_blocked", |(_, code)| code)),
        _ => None,
    };
    let summary = format!(
        "{complete} of {total} unit(s) completely verified; {} awaiting hand-written code, {} could not run or failed",
        units_out
            .iter()
            .filter(|u| u["status"] == "awaiting-author")
            .count(),
        units_out
            .iter()
            .filter(|u| !matches!(u["status"].as_str(), Some("verified" | "awaiting-author")))
            .count(),
    );
    warnings.insert(
        0,
        "no execution bridge exists: a verified port is a standalone program that Python or Node cannot call yet"
            .to_string(),
    );
    warnings.insert(
        0,
        "only complete_verified from run_gate means a verified migration; compiled, tested, mutated and proved are separate claims"
            .to_string(),
    );
    warnings.truncate(20);
    let json = json!({
        "schema": "rattle-anything/go@1",
        "path": root,
        "steps": steps,
        "units": units_out,
        "evidence": {
            "generated": generated, "recorded": recorded, "compiled": compiled,
            "tested": tested, "mutated": mutated, "proved": proved,
            "complete_verified": complete,
        },
        "newly_generated": newly_generated,
        "mutation_summary": options.mutate.then(|| json!({
            "units_mutated": mutated,
            "units_with_survivors": mutated_survived_units,
            "surviving_faults": mutated_survived_total,
        })),
        "report": markdown,
    });
    let mut answer = Answer::new(verdict, summary.clone(), json, summary + "\n");
    answer.code = code;
    answer.warnings = warnings;
    answer.artifacts = unit_dirs
        .iter()
        .map(|d| Artifact {
            path: d.clone(),
            role: "unit",
        })
        .collect();
    answer.next = next;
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

    #[test]
    fn parse_major_minor_reads_python_and_node_versions() {
        assert_eq!(parse_major_minor("Python 3.14.4"), Some((3, 14)));
        assert_eq!(parse_major_minor("Node 22.18.0"), Some((22, 18)));
        assert_eq!(parse_major_minor("v22.18.0"), Some((22, 18)));
        assert_eq!(parse_major_minor("missing"), None);
    }
}
