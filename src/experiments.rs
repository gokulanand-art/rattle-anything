//! Questions that take a run to answer: does the original still answer as it did, is there an input on which
//! the port differs, would anyone notice a fault in the port, and do the checks refuse what they should.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::commands::{Answer, open, step};
use crate::gate::{self, GateOptions};
use crate::outcome::{Artifact, Verdict, class, stop};
use crate::progress;
use crate::replay::{self, Outcome};
use crate::status::Status;
use crate::toolchain::{self, Toolchain};
use crate::types::Type;
use crate::unit::{Clause, Contract, MANIFEST, Unit};
use crate::{inputs, job, mutants, original, proof, recording, scaffold, util};

/// Adds inputs to a recording, with the original's answers to them.
pub fn add_cases(dir: &Path, cases: &[Value]) -> Result<Answer> {
    if cases.is_empty() {
        return Err(stop(
            Verdict::Failed,
            "invalid_arguments",
            "`cases` is empty",
        ));
    }
    let (dir, _, _held) = open(dir)?;
    job::stage("running the original");
    let added = recording::add(&dir, cases)?;
    let summary = format!(
        "added {} case(s), {} were there already; the recording holds {}",
        added.added, added.known, added.recording.cases
    );
    let verdict = if added.outside_types == 0 {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let mut answer = Answer::new(
        verdict,
        summary.clone(),
        serde_json::to_value(&added)?,
        summary + "\n",
    );
    if added.outside_types > 0 {
        answer.warnings.push(format!(
            "{} input(s) were not added: the port's types cannot hold the original's answer",
            added.outside_types
        ));
    }
    if added.added > 0 {
        answer.artifacts = vec![Artifact {
            path: dir.join(recording::CASES),
            role: "recording",
        }];
        answer.next = vec![progress::run("replay", &dir, "compare the port on them")];
    }
    Ok(answer)
}

/// Asks the original again what it was asked when it was recorded.
pub fn check_original(dir: &Path) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    // Its files may have changed since. The recording itself may not.
    let (recorded, cases) = recording::load(&dir).map_err(|e| match class(&e) {
        (Verdict::Failed, "failed") => {
            stop(Verdict::Failed, "untrusted_recording", format!("{e:#}"))
        }
        _ => e,
    })?;
    job::stage("running the original");
    let asked: Vec<Value> = cases
        .iter()
        .map(|c| json!({"fn": c["fn"], "args": c["args"]}))
        .collect();
    let (now, _) = recording::ask(&unit, &dir, &asked)?;
    let mut answers = now.iter().peekable();
    let (mut changed, mut messages) = (Vec::new(), 0);
    for was in &cases {
        let same = |c: &&Value| c["fn"] == was["fn"] && c["args"] == was["args"];
        let is = answers.next_if(same);
        let value = |c: &Value| json!([c.get("ok"), c.get("error_type")]);
        if is.map(value) != Some(value(was)) {
            let short = |c: &Value| match c.get("ok") {
                Some(ok) => json!({"ok": ok}),
                None => json!({"error_type": c["error_type"]}),
            };
            changed.push(json!({
                "fn": was["fn"], "args": was["args"], "was": short(was),
                "is": is.map_or_else(|| json!("no answer that the port's types can hold"), short),
            }));
        } else if is.map(|c| &c["error"]) != Some(&was["error"]) {
            messages += 1;
        }
    }
    let trusted = recording::trusted(&dir, &unit);
    let (total, differ) = (cases.len(), changed.len());
    let runtime = original::runtime(unit.language)?;
    let mut summary = format!(
        "{} of {total} recorded answers are the same today",
        total - differ
    );
    let verdict = if differ > 0 {
        Verdict::Failed
    } else if trusted.is_err() {
        summary.push_str(", but its files changed since they were recorded");
        Verdict::Partial
    } else {
        Verdict::Success
    };
    changed.truncate(100);
    let mut text = format!("{summary}\n");
    for c in changed.iter().take(10) {
        text.push_str(&format!(
            "  {}{}: was {}, is {}\n",
            c["fn"].as_str().unwrap_or_default(),
            c["args"],
            c["was"],
            c["is"]
        ));
    }
    let json = json!({
        "unit": dir, "cases": total, "changed": differ, "other_error_messages": messages, "changes": changed,
        "recorded_with": recorded.runtime, "runtime": runtime,
        "files_unchanged": trusted.is_ok(), "files": trusted.as_ref().err().map(|e| format!("{e:#}")),
    });
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.code = (differ > 0).then_some("original_changed");
    if recorded.runtime != runtime {
        answer.warnings.push(format!(
            "it was recorded with {}, and this is {runtime}",
            recorded.runtime
        ));
    }
    if verdict != Verdict::Success {
        answer.next = vec![progress::run(
            "record",
            &dir,
            "if the original is meant to be as it is now",
        )];
    }
    Ok(answer)
}

pub struct Search {
    pub seconds: u64,
    /// Inputs per function in each round.
    pub inputs: usize,
    pub seed: Option<u64>,
    /// Add what was found to the recording.
    pub keep: bool,
}

/// How much there is to read in a value. A smaller input says more about a fault.
fn size(v: &Value) -> u128 {
    match v {
        Value::Null => 0,
        Value::Bool(b) => u128::from(*b),
        Value::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(n), _) => u128::from(n.unsigned_abs()) * 2 + u128::from(n < 0),
            (_, Some(f)) => (f.abs().min(1e30) * 2.0) as u128 + 2 + u128::from(f < 0.0),
            _ => 1,
        },
        Value::String(s) => s
            .chars()
            .map(|c| 1_000 + u128::from(u32::from(c) != 97))
            .sum(),
        Value::Array(items) => items.iter().map(|i| 1_000_000 + size(i)).sum(),
        Value::Object(_) => match replay::float_of(v) {
            Some(f) if f.is_nan() => 5,
            Some(f) if f.is_infinite() => 4 + u128::from(f.is_sign_negative()),
            Some(f) if f == 0.0 && f.is_sign_negative() => 3,
            Some(f) => (f.abs().min(1e30) * 2.0) as u128 + 2 + u128::from(f.is_sign_negative()),
            None => 1 << 80,
        },
    }
}

/// Simpler values in place of `v`.
fn smaller(v: &Value, t: &Type) -> Vec<Value> {
    match (v, t) {
        (Value::Bool(true), _) => vec![json!(false)],
        (Value::Number(_), Type::Int) => {
            let n = v.as_i64().unwrap_or_default();
            [0, 1, n.saturating_neg(), n / 2, n - n.signum()]
                .map(Value::from)
                .to_vec()
        }
        (Value::Number(_) | Value::Object(_), Type::Float) => {
            let Some(n) = replay::float_of(v) else {
                return Vec::new();
            };
            if n.is_nan() || n.is_infinite() {
                return vec![replay::float_json(0.0), replay::float_json(1.0)];
            }
            [0.0, 1.0, n.trunc(), (n / 2.0).trunc(), n.abs()]
                .into_iter()
                .map(replay::float_json)
                .collect()
        }
        (Value::String(s), _) => {
            let chars: Vec<char> = s.chars().collect();
            let text = |c: &[char]| json!(c.iter().collect::<String>());
            let half = chars.len() / 2;
            let mut out = vec![json!(""), text(&chars[..half]), text(&chars[half..])];
            for n in 0..chars.len().min(40) {
                let without = [&chars[..n], &chars[n + 1..]].concat();
                let plain = [&chars[..n], &['a'], &chars[n + 1..]].concat();
                out.extend([text(&without), text(&plain)]);
            }
            out
        }
        (Value::Array(items), Type::List(of)) => {
            let half = items.len() / 2;
            let mut out = vec![json!([]), json!(items[..half]), json!(items[half..])];
            for n in 0..items.len().min(20) {
                let mut without = items.clone();
                without.remove(n);
                out.push(json!(without));
                for item in smaller(&items[n], of).into_iter().take(5) {
                    let mut with = items.clone();
                    with[n] = item;
                    out.push(json!(with));
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The smallest input that can be reached from `found` and on which the port still differs.
fn shrink(
    dir: &Path,
    unit: &Unit,
    driver: &Path,
    found: Value,
    range: Option<inputs::Range>,
    end: Instant,
) -> Value {
    let Some(f) = unit
        .functions
        .iter()
        .find(|f| found["fn"] == f.name.as_str())
    else {
        return found;
    };
    let cost = |c: &Value| {
        c["args"]
            .as_array()
            .into_iter()
            .flatten()
            .map(size)
            .sum::<u128>()
    };
    let inside = |c: &Value| {
        let Some((low, high)) = range else {
            return true;
        };
        let mut left: Vec<&Value> = c["args"].as_array().into_iter().flatten().collect();
        while let Some(v) = left.pop() {
            match v {
                Value::Array(items) => left.extend(items),
                _ if v.as_i64().is_some_and(|n| !(low..=high).contains(&n)) => return false,
                _ => {}
            }
        }
        true
    };
    let mut best = found;
    for _ in 0..60 {
        let mut tries = Vec::new();
        for (n, p) in f.params.iter().enumerate() {
            for value in smaller(&best["args"][n], &p.ty) {
                let mut args = best["args"].as_array().cloned().unwrap_or_default();
                args[n] = value;
                tries.push(inputs::case(&f.name, args));
            }
        }
        tries.retain(|c| cost(c) < cost(&best) && inside(c));
        tries.sort_by_key(cost);
        tries.dedup();
        tries.truncate(60);
        if tries.is_empty() || Instant::now() >= end || job::check().is_err() {
            break;
        }
        // An input that the original refuses ends the search for a smaller one, and not the answer.
        let Ok((asked, _)) = recording::ask(unit, dir, &tries) else {
            break;
        };
        let outcome = replay::compare(unit, driver, &asked);
        match outcome.mismatches.into_iter().min_by_key(cost) {
            Some(less) => best = less,
            None => break,
        }
    }
    best
}

/// Compiles the port, and gives its program, or the answer that says why there is none.
fn compiled(tc: &Toolchain, dir: &Path, unit: &Unit) -> Result<Result<PathBuf, Box<Answer>>> {
    job::stage("compiling");
    let (outcome, built) = gate::compile(tc, dir, unit);
    job::check()?;
    Ok(match built {
        Some(program) => Ok(program),
        None => {
            let mut answer = step(&outcome, "compile_failed")?;
            answer.evidence.compiled = outcome.passed_evidence();
            Err(Box::new(answer))
        }
    })
}

/// Tries new inputs, round after round, until the port differs from the original or the time is up.
pub fn search(dir: &Path, options: &Search) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    let (recorded, _) = recording::trusted(&dir, &unit)?;
    let program = match compiled(&toolchain::discover(), &dir, &unit)? {
        Ok(program) => program,
        Err(answer) => return Ok(*answer),
    };
    let begun = Instant::now();
    let end = begun + Duration::from_secs(options.seconds);
    let (mut rounds, mut tried, mut skipped) = (0_u64, 0, 0);
    let mut first = None;
    let mut found: Option<(u64, Outcome)> = None;
    let mut stopped = None;
    while rounds == 0 || Instant::now() < end {
        job::stage(&format!("trying new inputs, round {}", rounds + 1));
        let seed = first.map(|s: u64| s.wrapping_add(rounds)).or(options.seed);
        match replay::held_out(&dir, &program, options.inputs, seed) {
            Ok(round) => {
                job::check()?;
                first = first.or(Some(round.seed));
                rounds += 1;
                tried += round.outcome.total;
                skipped += round.outside;
                if !round.outcome.matches() {
                    found = Some((round.seed, round.outcome));
                    break;
                }
            }
            Err(e) => {
                job::check()?;
                stopped = Some(format!("{e:#}"));
                break;
            }
        }
    }
    if rounds == 0 {
        let why = stopped.unwrap_or_default();
        let message = format!("no new input could be compared: {why}");
        return Err(stop(Verdict::Blocked, "unseen_inputs_not_run", message));
    }
    let mut json = json!({
        "unit": dir, "rounds": rounds, "inputs_tried": tried, "skipped": skipped, "first_seed": first,
        "seconds": begun.elapsed().as_secs_f64(), "int_range": recorded.int_range, "stopped_by": stopped,
        "found": null, "smallest": null, "mismatches": [], "kept": null,
    });
    let mut warnings = vec!["trying inputs is no proof, however many there are".to_string()];
    if let Some(why) = &stopped {
        warnings.push(format!("it ended early: {why}"));
    }
    let Some((seed, outcome)) = found else {
        let summary = format!(
            "the port answered {tried} new inputs as the original did, in {rounds} round(s)"
        );
        let mut answer = Answer::new(Verdict::Success, summary.clone(), json, summary + "\n");
        (answer.evidence.compiled, answer.evidence.tested) = (Some(true), Some(true));
        answer.warnings = warnings;
        return Ok(answer);
    };
    job::stage("looking for a smaller input");
    // It gets time of its own: the first difference often comes at once.
    let until = Instant::now() + Duration::from_secs(20);
    let smallest = shrink(
        &dir,
        &unit,
        &program,
        outcome.mismatches[0].clone(),
        recorded.int_range,
        until,
    );
    job::check()?;
    let summary = format!(
        "the port differs on {} of {} inputs of round {rounds}; smallest: {}{}: original {}, port {}",
        outcome.failed,
        outcome.total,
        smallest["fn"].as_str().unwrap_or_default(),
        smallest["args"],
        smallest["expected"],
        smallest["actual"]
    );
    if options.keep {
        let mut keep: Vec<Value> = vec![inputs::case(
            smallest["fn"].as_str().unwrap_or_default(),
            smallest["args"].as_array().cloned().unwrap_or_default(),
        )];
        keep.extend(
            outcome
                .mismatches
                .iter()
                .take(20)
                .map(|m| json!({"fn": m["fn"], "args": m["args"]})),
        );
        let added = recording::add(&dir, &keep)?;
        json["kept"] = json!(added.added);
    }
    json["found"] = json!({"seed": seed, "failed": outcome.failed, "passed": outcome.passed});
    json["smallest"] = smallest;
    json["mismatches"] = json!(outcome.mismatches.iter().take(10).collect::<Vec<_>>());
    let mut answer = Answer::new(Verdict::Failed, summary.clone(), json, summary + "\n");
    answer.code = Some("behavior_differs");
    (answer.evidence.compiled, answer.evidence.tested) = (Some(true), Some(false));
    answer.warnings = warnings;
    answer.next = vec![crate::outcome::Next::Edit {
        path: dir.join(scaffold::port_file(&unit)),
        why: "make the port answer this input as the original does".to_string(),
    }];
    if options.keep {
        answer.artifacts = vec![Artifact {
            path: dir.join(recording::CASES),
            role: "recording",
        }];
    }
    Ok(answer)
}

/// A copy of a unit to break. What Bazel keeps for it goes away with it.
struct Copy<'a> {
    folder: original::Scratch,
    tc: &'a Toolchain,
}

impl<'a> Copy<'a> {
    fn of(dir: &Path, tc: &'a Toolchain) -> Result<Self> {
        let copy = Copy {
            folder: original::Scratch::new()?,
            tc,
        };
        for rel in proof::source_files(dir)? {
            if rel.starts_with("build/") {
                continue;
            }
            let to = copy.dir().join(&rel);
            std::fs::create_dir_all(to.parent().context("a file has a folder")?)?;
            std::fs::copy(dir.join(&rel), &to).with_context(|| format!("copying {rel}"))?;
        }
        Ok(copy)
    }

    fn dir(&self) -> &Path {
        &self.folder.0
    }
}

impl Drop for Copy<'_> {
    fn drop(&mut self) {
        // Also after the call was cancelled.
        job::apart(|| proof::discard(self.tc, self.dir()));
    }
}

/// Puts small faults in copies of a port, and says which of them the recorded cases notice and, with
/// `prove`, which the contracts do. The unit itself is not touched.
pub fn mutate(dir: &Path, limit: usize, prove: bool) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    if prove && !unit.is_bound() {
        return Err(stop(
            Verdict::Unsupported,
            "no_contracts",
            proof::unbound_reason(&dir),
        ));
    }
    let (_, cases) = recording::trusted(&dir, &unit)?;
    let rel = scaffold::port_file(&unit);
    let port = std::fs::read_to_string(dir.join(rel)).with_context(|| format!("reading {rel}"))?;
    let all = mutants::all(&port);
    let total = all.len();
    if total == 0 {
        let message =
            format!("{rel} holds no operator or constant that this tool knows how to change");
        return Err(stop(Verdict::Unsupported, "nothing_to_mutate", message));
    }
    let tc = toolchain::discover();
    let program = match compiled(&tc, &dir, &unit)? {
        Ok(program) => program,
        Err(answer) => return Ok(*answer),
    };
    if let Some(case) = replay::first_difference(&unit, &program, &cases) {
        let message = format!(
            "the port itself differs from the original, so a fault in it would say nothing; for example on {case}"
        );
        return Err(stop(Verdict::Failed, "behavior_differs", message));
    }
    let copy = Copy::of(&dir, &tc)?;
    let (mut rows, mut text) = (Vec::new(), String::new());
    let (mut caught, mut survived, mut invalid, mut allowed) = (0, 0, 0, 0);
    for (n, mutant) in mutants::some(all, limit).into_iter().enumerate() {
        job::stage(&format!("fault {} of {}", n + 1, limit.min(total)));
        job::check()?;
        std::fs::write(copy.dir().join(rel), mutant.apply(&port))?;
        let (outcome, built) = gate::compile(&tc, copy.dir(), &unit);
        job::check()?;
        let mut row = serde_json::to_value(&mutant)?;
        let cases_say = match (&built, outcome.status) {
            (Some(program), _) => {
                let difference = replay::first_difference(&unit, program, &cases);
                job::check()?;
                row["noticed_on"] = json!(
                    difference
                        .as_ref()
                        .map(|c| json!({"fn": c["fn"], "args": c["args"]}))
                );
                if difference.is_some() {
                    caught += 1;
                    "noticed"
                } else {
                    survived += 1;
                    "not noticed"
                }
            }
            (None, Status::Failed) => {
                invalid += 1;
                "does not compile"
            }
            (None, _) => return Err(stop(Verdict::Blocked, "toolchain_missing", outcome.detail)),
        };
        row["cases"] = json!(cases_say);
        if prove && built.is_some() {
            let (outcome, _) = proof::verify(&tc, copy.dir());
            job::check()?;
            row["contracts"] = json!(match outcome.status {
                Status::Passed => {
                    allowed += 1;
                    "allowed"
                }
                Status::Failed => "refused",
                _ => return Err(stop(Verdict::Blocked, "gate_blocked", outcome.detail)),
            });
        }
        text.push_str(&format!(
            "{rel}:{} `{}` -> `{}`: cases: {cases_say}{}\n",
            mutant.line,
            mutant.before,
            mutant.after,
            row["contracts"]
                .as_str()
                .map_or(String::new(), |c| format!("; contracts: {c}"))
        ));
        rows.push(row);
    }
    let summary = format!(
        "{caught} of {} faults were noticed by the recorded cases, {survived} were not{}; {invalid} did not compile",
        caught + survived,
        if prove {
            format!(", and the contracts allow {allowed}")
        } else {
            String::new()
        }
    );
    text.push_str(&format!("{summary}\n"));
    let json = json!({
        "unit": dir, "port": rel, "known_faults": total, "tried": rows.len(), "noticed": caught,
        "not_noticed": survived, "not_compiled": invalid,
        "contracts_allow": prove.then_some(allowed), "faults": rows,
    });
    let whole = survived == 0 && allowed == 0 && caught > 0;
    let mut answer = Answer::new(
        if whole {
            Verdict::Success
        } else {
            Verdict::Partial
        },
        summary,
        json,
        text,
    );
    // About the port as it is, which was compiled and compared first.
    (answer.evidence.compiled, answer.evidence.tested) = (Some(true), Some(true));
    if survived > 0 {
        answer.warnings.push("a fault that nobody noticed either changes nothing, as `<` for `<=` can where both branches agree, or shows an input that the recording lacks".to_string());
        answer.next = vec![progress::run(
            "cases",
            &dir,
            "see what the recording never tried",
        )];
    }
    if allowed > 0 {
        answer.warnings.push("a fault that the contracts allow either changes nothing, or shows that they say too little".to_string());
        answer.next.push(progress::run(
            "contracts",
            &dir,
            "read what the contracts say",
        ));
    }
    Ok(answer)
}

const SOURCE: &str = include_str!("../examples/python/units.py");
const PORT: &str = include_str!("../examples/python/rattle-anything/clamp_rt/port/src/lib.rt");
const CLAMP: &str =
    include_str!("../examples/python/rattle-anything/clamp_rt/rattle-anything.json");

/// Makes a small unit, right and then wrong in known ways, and checks that each wrong one is refused for
/// the right reason. With `prove`, also by the proofs and by the gate.
pub fn selftest(prove: bool) -> Result<Answer> {
    let home = original::Scratch::new()?;
    job::also_within(&home.0, || selftest_in(&home.0, prove))
}

fn selftest_in(home: &Path, prove: bool) -> Result<Answer> {
    let tc = toolchain::discover();
    let source = home.join("units.py");
    std::fs::write(&source, SOURCE)?;
    let made = scaffold::scaffold(
        &source,
        &scaffold::Options {
            only: vec!["clamp".to_string()],
            prove: Some(true),
            ..Default::default()
        },
    )?;
    let bound = Bound {
        dir: made.dir.clone(),
        tc: &tc,
    };
    let dir = &bound.dir;
    let wanted: Unit = serde_json::from_str(CLAMP)?;
    let contract = wanted.contract("clamp").cloned().unwrap_or_default();
    set_contract(dir, contract)?;
    // The contract changed the manifest and the generated files; reload what is on disk.
    let unit = Unit::load(dir)?;
    let port = dir.join(scaffold::port_file(&unit));
    std::fs::write(&port, PORT)?;
    recording::record(
        dir,
        &recording::Options {
            cases: 60,
            ..Default::default()
        },
    )?;

    let mut rows: Vec<Value> = Vec::new();
    let mut blocked = None;
    let mut row = |id: &str, right: bool, detail: String| {
        rows.push(json!({"check": id, "held": right, "detail": detail.lines().next().unwrap_or_default()}));
    };
    job::stage("tampering with a recording");
    let trust = || recording::trusted(dir, &unit).map_err(|e| format!("{e:#}"));
    row(
        "an untouched recording is trusted",
        trust().is_ok(),
        trust().err().unwrap_or_default(),
    );
    let cases = dir.join(recording::CASES);
    let saved = std::fs::read_to_string(&cases)?;
    let first = saved.lines().next().unwrap_or_default();
    for (id, text) in [
        (
            "a recording that lost a case is refused",
            saved.replacen(&format!("{first}\n"), "", 1),
        ),
        (
            "a recording with another answer is refused",
            saved.replacen("\"ok\":", "\"ok\":1", 1),
        ),
    ] {
        std::fs::write(&cases, &text)?;
        let said = trust().err().unwrap_or_default();
        row(id, text != saved && said.contains("edited"), said);
    }
    std::fs::write(&cases, &saved)?;
    std::fs::write(&source, format!("{SOURCE}\n# changed\n"))?;
    let said = trust().err().unwrap_or_default();
    row(
        "a recording of another original is refused",
        said.contains("changed since"),
        said,
    );
    std::fs::write(&source, SOURCE)?;

    // The port under one body after another. Each wrong one compiles, so only a comparison can tell.
    let body = |text: &str| match PORT.split_once("\n{\n") {
        Some((head, _)) => format!("{head}\n{{\n    {text}\n}}\n"),
        None => PORT.to_string(),
    };
    for (id, text, good) in [
        ("the right port matches", PORT.to_string(), true),
        (
            "a port that answers a constant is refused",
            body("0"),
            false,
        ),
        (
            "a port that hands back an argument is refused",
            body("n"),
            false,
        ),
        (
            "a port with its bounds swapped is refused",
            body(
                "if low > high { return n; }\n    if n < low { return high; }\n    if n > high { return low; }\n    n",
            ),
            false,
        ),
    ] {
        job::stage(id);
        job::check()?;
        std::fs::write(&port, text)?;
        let (outcome, built) = gate::compile(&tc, dir, &unit);
        job::check()?;
        match built {
            Some(program) => {
                let compared = replay::diff(dir, &program)?;
                let detail = format!("{} of {} cases match", compared.passed, compared.total);
                let right = if good {
                    compared.matches()
                } else {
                    compared.failed > 0
                };
                row(id, right, detail);
            }
            None if outcome.status == Status::Blocked => {
                blocked = Some(outcome.detail);
                break;
            }
            None => row(id, false, format!("it did not compile: {}", outcome.detail)),
        }
    }
    std::fs::write(&port, PORT)?;
    let mut warnings = Vec::new();
    if prove && blocked.is_none() {
        let mut proves = |id: &str, says: Option<&str>| -> Result<bool> {
            job::stage(id);
            let (outcome, _) = proof::verify(&tc, dir);
            job::check()?;
            if outcome.status == Status::Blocked {
                blocked = Some(outcome.detail);
                return Ok(false);
            }
            let right = match says {
                None => outcome.status == Status::Passed,
                Some(says) => outcome.status == Status::Failed && outcome.detail.contains(says),
            };
            // The reason stands in the first lines or in the last one that names the goal.
            let detail = match says.and_then(|s| outcome.detail.lines().find(|l| l.contains(s))) {
                Some(line) => line.trim().to_string(),
                None => {
                    let line = outcome
                        .detail
                        .lines()
                        .find(|l| l.contains("goal") && !l.starts_with("the proved build exited"))
                        .or_else(|| outcome.detail.lines().next())
                        .unwrap_or_default();
                    line.trim().to_string()
                }
            };
            row(id, right, detail);
            Ok(true)
        };
        let goal = "clamp-returns-clause-";
        let mut more = proves("the right port is proved", None)?;
        if more {
            std::fs::write(
                &port,
                body("if n < low { high } else if n > high { low } else { n }"),
            )?;
            more = proves("a wrong port is not proved", Some(goal))?;
            std::fs::write(&port, PORT)?;
        }
        if more {
            let driver = dir.join("driver/src/main.rs");
            let text = std::fs::read_to_string(&driver)?;
            std::fs::write(&driver, format!("{text}\n// edited\n"))?;
            more = proves("an edited driver is refused", Some("was edited"))?;
            std::fs::write(&driver, text)?;
        }
        if more {
            // Handing back `n` meets this, so the contract says too little.
            let weak = Clause {
                name: "inverted".to_string(),
                clause: "high <ℤ low → result ≡ n".to_string(),
            };
            set_contract(
                dir,
                Contract {
                    ensures: vec![weak],
                },
            )?;
            more = proves(
                "a contract that a trivial body meets is refused",
                Some("too weak"),
            )?;
            set_contract(dir, wanted.contract("clamp").cloned().unwrap_or_default())?;
        }
        if more {
            job::stage("gating");
            let state = gate::gate(&tc, dir, &GateOptions::default(), None)?;
            if state.status == Status::Blocked {
                blocked = Some("the gate was blocked".to_string());
            } else {
                row(
                    "the gate verifies the right port completely",
                    state.complete_verified,
                    gate::state_text(&state),
                );
            }
        }
    }
    if !prove {
        warnings.push("the proofs and the gate were not tested; ask with `prove`".to_string());
    }
    let failed: Vec<_> = rows.iter().filter(|r| r["held"] == false).collect();
    let (verdict, code) = match (&blocked, failed.is_empty()) {
        (_, false) => (Verdict::Failed, Some("selftest_failed")),
        (Some(_), true) => (Verdict::Blocked, Some("toolchain_missing")),
        (None, true) if prove => (Verdict::Success, None),
        (None, true) => (Verdict::Partial, None),
    };
    let mut text = String::new();
    for r in &rows {
        text.push_str(&format!(
            "{} {}: {}\n",
            if r["held"] == true { "yes" } else { "NO " },
            r["check"].as_str().unwrap_or_default(),
            r["detail"].as_str().unwrap_or_default()
        ));
    }
    let mut summary = format!(
        "{} of {} checks did what they should",
        rows.len() - failed.len(),
        rows.len()
    );
    if let Some(why) = &blocked {
        summary.push_str(&format!(
            "; the rest could not run: {}",
            why.lines().next().unwrap_or_default()
        ));
    }
    text.push_str(&format!("{summary}\n"));
    let json = json!({"rows": rows, "held": rows.len() - failed.len(), "failed": failed.len(), "blocked_by": blocked, "proofs": prove});
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.code, answer.warnings) = (code, warnings);
    Ok(answer)
}

struct Bound<'a> {
    dir: PathBuf,
    tc: &'a Toolchain,
}

impl Drop for Bound<'_> {
    fn drop(&mut self) {
        job::apart(|| proof::discard(self.tc, &self.dir));
    }
}

fn set_contract(dir: &Path, contract: Contract) -> Result<()> {
    let mut unit = Unit::load(dir)?;
    unit.contracts = Some([("clamp".to_string(), contract)].into());
    util::write_atomic(
        &dir.join(MANIFEST),
        (serde_json::to_string_pretty(&unit)? + "\n").as_bytes(),
    )?;
    scaffold::refresh(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_handles_special_floats_without_nulls() {
        for special in [
            json!({"$num": "-0"}),
            json!({"$num": "NaN"}),
            json!({"$num": "Infinity"}),
            json!({"$num": "-Infinity"}),
        ] {
            assert!(size(&special) < (1 << 20), "{special}");
            let candidates = smaller(&special, &Type::Float);
            assert!(!candidates.is_empty(), "{special}");
            assert!(candidates.iter().all(|c| !c.is_null()), "{candidates:?}");
        }
    }
}
