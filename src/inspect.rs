//! What can be read off a unit and a project without running any of their code: files, contracts, the
//! recording, the evidence of earlier proofs, earlier gates, and a report on all of it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::commands::{Answer, edits, folder, open};
use crate::outcome::{Artifact, Next, Verdict, stop};
use crate::progress::{self, Stage};
use crate::status::Status;
use crate::types::Type;
use crate::unit::{Clause, Contract, Function, MANIFEST, Unit};
use crate::{analyze, gate, job, proof, recording, scaffold, toolchain, util};

/// The most of one file that an answer holds.
const SHOWN: usize = 256 * 1024;

fn invalid(message: String) -> anyhow::Error {
    stop(Verdict::Failed, "invalid_arguments", message)
}

fn signature(f: &Function) -> String {
    format!(
        "pub fn {}({}) -> {}",
        f.name,
        proof::params(f),
        f.returns.rattle()
    )
}

fn role(unit: &Unit, generated: &BTreeMap<String, String>, rel: &str) -> &'static str {
    if generated.contains_key(rel) {
        return "generated";
    }
    match rel {
        MANIFEST => "manifest",
        crate::unit::LOCK_FILE => "lock",
        recording::CASES | recording::RECORDED_FROM => "recording",
        gate::STATE_FILE | gate::HISTORY_FILE | proof::EVIDENCE_FILE => "result",
        _ if rel == scaffold::port_file(unit) => "port",
        _ if writable(unit, rel) => "part of the port",
        _ if rel.starts_with("build/") => "build output",
        _ => "other",
    }
}

/// The files of a unit that a person or an agent writes, apart from the manifest.
fn writable(unit: &Unit, rel: &str) -> bool {
    rel == scaffold::port_file(unit)
        || (unit.is_bound() && rel.starts_with("port/") && proof::may_hold(rel))
}

/// The text of a file, or as much as an answer holds, and whether that is all.
fn shown(path: &Path) -> Result<(String, bool)> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let whole = bytes.len() <= SHOWN;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(SHOWN)]).into_owned();
    Ok((text, whole))
}

/// The original's own lines for each function, as they are now.
fn original(dir: &Path, unit: &Unit) -> Result<BTreeMap<String, Value>> {
    let source = unit.source_path(dir)?;
    let (_, found) = analyze::file(&source)?;
    let text = std::fs::read_to_string(&source)?;
    let lines: Vec<&str> = text.lines().collect();
    Ok(unit
        .functions
        .iter()
        .filter_map(|f| {
            let now = found.iter().find(|n| n.name == f.name)?;
            let from = (now.line as usize).saturating_sub(1).min(lines.len());
            let to = (from + now.lines as usize).min(lines.len());
            let code = lines[from..to].join("\n");
            Some((f.name.clone(), json!({"line": now.line, "code": code})))
        })
        .collect())
}

/// A unit's functions beside their originals, its files with their digests, and the text of the port or of
/// the files in `wanted`.
pub fn unit(dir: &Path, wanted: &[String]) -> Result<Answer> {
    let dir = folder(dir)?;
    let unit = Unit::load(&dir)?;
    let generated = scaffold::generated(&unit);
    let mut warnings = Vec::new();
    let mut partial = false;
    let mut files = Vec::new();
    for rel in proof::source_files(&dir)? {
        let path = dir.join(&rel);
        let expected = generated.get(&rel);
        files.push(json!({
            "path": rel, "role": role(&unit, &generated, &rel),
            "bytes": std::fs::metadata(&path)?.len(), "sha256": proof::sha256_file(&path)?,
            "as_generated": expected.map(|text| std::fs::read_to_string(&path).ok().as_ref() == Some(text)),
        }));
    }
    let known = |rel: &str| files.iter().any(|f| f["path"] == rel);
    for rel in generated.keys().filter(|rel| !known(rel)) {
        warnings.push(format!("{rel}, a generated file, is missing"));
    }
    for f in files.iter().filter(|f| f["as_generated"] == false) {
        warnings.push(format!(
            "{} is not what the manifest generates; no gate passes like this",
            f["path"].as_str().unwrap_or_default()
        ));
    }
    let port = [scaffold::port_file(&unit).to_string()];
    let mut contents = BTreeMap::new();
    for rel in if wanted.is_empty() { &port[..] } else { wanted } {
        if !known(rel) {
            if wanted.is_empty() {
                warnings.push(format!("{rel}, the port, is missing"));
                continue;
            }
            return Err(invalid(format!(
                "the unit has no file `{rel}`; see `files`"
            )));
        }
        let (text, whole) = shown(&dir.join(rel))?;
        if !whole {
            partial = true;
            warnings.push(format!(
                "{rel} is longer than {SHOWN} bytes, and is cut there"
            ));
        }
        contents.insert(rel.clone(), text);
    }
    let originals = original(&dir, &unit).unwrap_or_else(|e| {
        partial = true;
        warnings.push(format!("the original could not be read: {e:#}"));
        BTreeMap::new()
    });
    let functions: Vec<_> = unit
        .functions
        .iter()
        .map(|f| {
            json!({
                "name": f.name, "params": f.params, "returns": f.returns, "rattle": signature(f),
                "original": originals.get(&f.name), "contract": unit.contract(&f.name),
            })
        })
        .collect();
    for f in unit
        .functions
        .iter()
        .filter(|f| !originals.is_empty() && !originals.contains_key(&f.name))
    {
        warnings.push(format!("`{}` is no longer in the original", f.name));
    }
    let open = progress::open(&dir, &unit);
    let mut text = format!("{} from {}\n", unit.crate_name, unit.source);
    for f in &unit.functions {
        text.push_str(&format!("  {}\n", signature(f)));
    }
    for f in &files {
        text.push_str(&format!(
            "{:18}{}\n",
            f["role"].as_str().unwrap_or_default(),
            f["path"].as_str().unwrap_or_default()
        ));
    }
    for (rel, content) in &contents {
        text.push_str(&format!("\n== {rel}\n{content}"));
    }
    let summary = format!(
        "{} with {} function(s) from {}, {}; {} thing(s) to write",
        unit.crate_name,
        unit.functions.len(),
        unit.source,
        if unit.is_bound() {
            "laid out for proofs"
        } else {
            "to be compared only"
        },
        open.len()
    );
    let json = json!({
        "unit": dir, "crate_name": unit.crate_name, "source": unit.source, "language": unit.language,
        "proofs": unit.is_bound(), "functions": functions, "left_out": unit.refused,
        "files": files, "contents": contents, "incomplete": open,
    });
    let verdict = if partial {
        Verdict::Partial
    } else {
        Verdict::Success
    };
    let mut answer = Answer::new(verdict, summary, json, text);
    answer.warnings = warnings;
    answer.next = edits(&open);
    Ok(answer)
}

/// Writes one file of the port. No other file of a unit can be written this way, and none outside of it.
pub fn write(
    dir: &Path,
    rel: Option<&str>,
    content: &str,
    expected: Option<&str>,
) -> Result<Answer> {
    let (dir, unit, _held) = open(dir)?;
    let rel = rel.unwrap_or(scaffold::port_file(&unit));
    let plain = Path::new(rel)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    if !plain || !writable(&unit, rel) || rel.contains('\\') {
        let may = if unit.is_bound() {
            "port/src/*.rt, and *.antt in port/specs, port/proofs and port/lemmas"
        } else {
            "src/port.rt"
        };
        return Err(invalid(format!(
            "`{rel}` is no file of the port; it may be {may}"
        )));
    }
    if content.trim().is_empty() || content.contains('\0') || content.len() > SHOWN * 4 {
        return Err(invalid(
            "`content` has to be the whole text of the file".to_string(),
        ));
    }
    // A folder of the unit can be a link, and lead out of it.
    let path = dir.join(rel);
    let mut at = dir.clone();
    for part in Path::new(rel).components() {
        at.push(part);
        if at.is_symlink() {
            return Err(invalid(format!(
                "{} is a link; a unit holds only files",
                at.display()
            )));
        }
    }
    let before = match std::fs::read(&path) {
        Ok(bytes) => Some(util::sha256_hex(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    if let Some(expected) = expected
        && before.as_deref() != Some(expected)
    {
        let now = before.as_deref().unwrap_or("nothing");
        let message = format!(
            "{rel} is not the file that was read: it has SHA-256 {now}. Nothing was written"
        );
        return Err(stop(Verdict::Failed, "changed_meanwhile", message));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    util::write_atomic(&path, content.as_bytes())?;
    let after = util::sha256_hex(content.as_bytes());
    let open = progress::open(&dir, &unit);
    let verdict = if open.is_empty() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let mut summary = format!("wrote {rel}; it was not compiled");
    if !open.is_empty() {
        summary.push_str(&format!(
            ", and {} thing(s) still have to be written",
            open.len()
        ));
    }
    let json = json!({"path": rel, "sha256": after, "previous_sha256": before, "incomplete": open});
    let mut answer = Answer::new(verdict, summary.clone(), json, summary + "\n");
    answer.next = edits(&open);
    answer
        .next
        .push(progress::run("compile", &dir, "see whether it compiles"));
    answer.artifacts = vec![Artifact { path, role: "port" }];
    Ok(answer)
}

fn unbound(dir: &Path) -> anyhow::Error {
    stop(
        Verdict::Unsupported,
        "no_contracts",
        proof::unbound_reason(dir),
    )
}

fn words(clause: &str) -> BTreeSet<&str> {
    clause
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .collect()
}

/// What each contract says, what is wrong with it on its face, and what it does not mention.
pub fn contracts(dir: &Path, function: Option<&str>) -> Result<Answer> {
    let dir = folder(dir)?;
    let unit = Unit::load(&dir)?;
    if !unit.is_bound() {
        return Err(unbound(&dir));
    }
    if let Some(name) = function
        && !unit.functions.iter().any(|f| f.name == name)
    {
        return Err(invalid(format!("the unit has no function `{name}`")));
    }
    let problems = proof::contract_problems(&unit);
    let saved = evidence_file(&dir).ok().flatten();
    let (mut functions, mut warnings, mut open) = (Vec::new(), Vec::new(), Vec::new());
    let mut text = String::new();
    for f in &unit.functions {
        if function.is_some_and(|name| name != f.name) {
            continue;
        }
        let contract = unit.contract(&f.name).cloned().unwrap_or_default();
        let own = format!("{}: ", f.name);
        let mine: Vec<_> = problems
            .iter()
            .filter_map(|p| p.strip_prefix(&own))
            .collect();
        let mentioned: BTreeSet<&str> = contract
            .ensures
            .iter()
            .flat_map(|c| words(&c.clause))
            .collect();
        let unused: Vec<_> = f
            .params
            .iter()
            .map(|p| p.name.as_str())
            .filter(|p| !mentioned.contains(p))
            .collect();
        let proved = saved.as_ref().is_some_and(|e| {
            e.contracts.get(&f.name) == Some(&contract) && !contract.ensures.is_empty()
        });
        text.push_str(&format!("{}\n", signature(f)));
        for c in &contract.ensures {
            text.push_str(&format!("    ensures {} {{ {} }}\n", c.name, c.clause));
        }
        for problem in &mine {
            text.push_str(&format!("  open: {problem}\n"));
            open.push(Next::Edit {
                path: dir.join(MANIFEST),
                why: format!("{own}{problem}"),
            });
        }
        if !unused.is_empty() && !contract.ensures.is_empty() {
            let line = format!("no clause of `{}` mentions {}", f.name, unused.join(", "));
            text.push_str(&format!("  {line}\n"));
            warnings.push(line);
        }
        functions.push(json!({
            "name": f.name, "rattle": signature(f), "ensures": contract.ensures, "problems": mine,
            "parameters_not_mentioned": unused, "trivial_bodies": proof::trivial_bodies(f),
            "in_the_last_proof": proved,
        }));
    }
    let generated = scaffold::generated(&unit);
    let wrapper = "contract/src/lib.rt";
    let as_generated =
        std::fs::read_to_string(dir.join(wrapper)).ok().as_ref() == generated.get(wrapper);
    if !as_generated {
        warnings.push(format!("{wrapper} does not state these contracts yet"));
        open.push(progress::run(
            "refresh",
            &dir,
            "the manifest changed after the generated files",
        ));
    }
    warnings.push("this reads the contracts and proves nothing; whether they describe the original is for a person to say".to_string());
    let summary = format!("{} contract(s), {} problem(s)", functions.len(), open.len());
    let verdict = if open.is_empty() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let json = json!({
        "unit": dir, "functions": functions, "generated_contracts_are_current": as_generated,
        "wrapper": generated.get(wrapper),
    });
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.warnings, answer.next) = (warnings, open);
    Ok(answer)
}

/// Replaces the contract of one function, and writes the generated files that follow from it.
pub fn set_contract(dir: &Path, function: &str, ensures: Vec<Clause>) -> Result<Answer> {
    let (dir, mut unit, _held) = open(dir)?;
    if !unit.is_bound() {
        return Err(unbound(&dir));
    }
    if !unit.functions.iter().any(|f| f.name == function) {
        return Err(invalid(format!("the unit has no function `{function}`")));
    }
    let names: BTreeSet<_> = ensures.iter().map(|c| &c.name).collect();
    if names.len() != ensures.len() {
        return Err(invalid("two clauses have one name".to_string()));
    }
    let contract = Contract { ensures };
    let all = unit.contracts.get_or_insert_default();
    let before = all
        .insert(function.to_string(), contract.clone())
        .unwrap_or_default();
    let own = format!("{function}: ");
    let problems: Vec<_> = proof::contract_problems(&unit)
        .into_iter()
        .filter(|p| p.starts_with(&own))
        .collect();
    if !problems.is_empty() {
        let message = format!("nothing was written: {}", problems.join("; "));
        return Err(stop(Verdict::Failed, "invalid_contract", message));
    }
    // The manifest as it is, with this one part replaced.
    let path = dir.join(MANIFEST);
    let mut manifest: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    manifest["contracts"][function] = serde_json::to_value(&contract)?;
    util::write_atomic(
        &path,
        (serde_json::to_string_pretty(&manifest)? + "\n").as_bytes(),
    )?;
    let written = scaffold::refresh(&dir)?;
    let gone: Vec<_> = before
        .ensures
        .iter()
        .filter(|c| !contract.ensures.contains(c))
        .collect();
    let mut warnings: Vec<_> = gone
        .iter()
        .map(|c| format!("the contract no longer says `{}`: {}", c.name, c.clause))
        .collect();
    warnings.push(
        "nothing is proved yet, and a person has to read whether this describes the original"
            .to_string(),
    );
    let open = progress::open(&dir, &unit);
    let verdict = if open.is_empty() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let summary = format!(
        "`{function}` now has {} clause(s), {} of the earlier ones are gone",
        contract.ensures.len(),
        gone.len()
    );
    let json = json!({
        "function": function, "ensures": contract.ensures, "previous": before.ensures, "removed": gone,
        "written": written, "incomplete": open,
    });
    let mut answer = Answer::new(verdict, summary.clone(), json, summary + "\n");
    answer.next = edits(&open);
    answer.next.push(Next::Edit {
        path: dir.join(scaffold::port_file(&unit)),
        why: format!("give `{function}` there `ensures` clauses that imply these"),
    });
    answer
        .next
        .push(progress::run("verify", &dir, "then prove it"));
    answer.warnings = warnings;
    answer.artifacts = vec![Artifact {
        path,
        role: "manifest",
    }];
    Ok(answer)
}

/// What the recorded values of one parameter are like.
fn parameter(name: &str, ty: &Type, values: &[&Value]) -> (Value, Vec<String>) {
    let distinct = values
        .iter()
        .map(|v| v.to_string())
        .collect::<BTreeSet<_>>()
        .len();
    let mut about = json!({"name": name, "type": ty, "distinct": distinct});
    let mut gaps = Vec::new();
    let mut gap = |missing: bool, what: &str| {
        if missing {
            gaps.push(format!("`{name}` is never {what}"));
        }
    };
    match ty {
        Type::Int => {
            let ints: Vec<i64> = values.iter().filter_map(|v| v.as_i64()).collect();
            about["smallest"] = json!(ints.iter().min());
            about["largest"] = json!(ints.iter().max());
            gap(!ints.contains(&0), "0");
            gap(!ints.iter().any(|n| *n < 0), "negative");
            gap(!ints.iter().any(|n| *n > 0), "positive");
        }
        Type::Bool => {
            gap(!values.iter().any(|v| **v == true), "true");
            gap(!values.iter().any(|v| **v == false), "false");
        }
        Type::Str => {
            let texts: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            about["longest"] = json!(texts.iter().map(|t| t.chars().count()).max());
            gap(!texts.contains(&""), "empty");
            gap(texts.iter().all(|t| t.is_ascii()), "outside of ASCII");
        }
        Type::List(_) => {
            let sizes: Vec<usize> = values
                .iter()
                .filter_map(|v| v.as_array())
                .map(Vec::len)
                .collect();
            about["longest"] = json!(sizes.iter().max());
            gap(!sizes.contains(&0), "empty");
            gap(!sizes.iter().any(|n| *n > 1), "longer than one item");
        }
        Type::Float => {
            let special = |v: &&&Value| v.get("$num").is_some();
            about["not_finite_or_negative_zero"] = json!(values.iter().filter(special).count());
            gap(
                !values
                    .iter()
                    .any(|v| v.as_f64().is_some_and(|n| n.fract() != 0.0)),
                "a fraction",
            );
        }
        Type::Unit => {}
    }
    (about, gaps)
}

/// What a recording holds for each function, and what it never tried.
pub fn recorded(dir: &Path, examples: usize) -> Result<Answer> {
    let dir = folder(dir)?;
    let unit = Unit::load(&dir)?;
    let (recorded, cases) = recording::trusted(&dir, &unit)?;
    let (mut functions, mut warnings) = (Vec::new(), Vec::new());
    let mut text = String::new();
    for f in &unit.functions {
        let own: Vec<&Value> = cases
            .iter()
            .filter(|c| c["fn"] == f.name.as_str())
            .collect();
        let mut errors: BTreeMap<&str, usize> = BTreeMap::new();
        for class in own.iter().filter_map(|c| c["error_type"].as_str()) {
            *errors.entry(class).or_default() += 1;
        }
        let threw: usize = errors.values().sum();
        let answers: BTreeSet<String> = own
            .iter()
            .map(|c| format!("{:?} {:?}", c.get("ok"), c.get("error_type")))
            .collect();
        let mut gaps = Vec::new();
        if answers.len() == 1 && own.len() > 1 {
            gaps.push("every case has one answer, which a constant gives too".to_string());
        }
        if threw * 2 > own.len() {
            gaps.push(format!("{threw} of {} cases are errors", own.len()));
        }
        let mut params = Vec::new();
        for (n, p) in f.params.iter().enumerate() {
            let values: Vec<&Value> = own.iter().map(|c| &c["args"][n]).collect();
            let (about, mut more) = parameter(&p.name, &p.ty, &values);
            params.push(about);
            gaps.append(&mut more);
        }
        text.push_str(&format!(
            "{}: {} cases, {} different answers, {threw} errors\n",
            f.name,
            own.len(),
            answers.len()
        ));
        for gap in &gaps {
            text.push_str(&format!("  {gap}\n"));
            warnings.push(format!("{}: {gap}", f.name));
        }
        functions.push(json!({
            "name": f.name, "cases": own.len(), "distinct_answers": answers.len(), "errors": errors,
            "parameters": params, "gaps": gaps, "examples": own.iter().take(examples).collect::<Vec<_>>(),
        }));
    }
    let summary = format!(
        "{} cases from {}, recorded {}",
        recorded.cases, recorded.runtime, recorded.at
    );
    text.push_str(&format!("{summary}\n"));
    let json = json!({"unit": dir, "recording": recorded, "functions": functions});
    let mut answer = Answer::new(Verdict::Success, summary, json, text);
    answer.warnings = warnings;
    Ok(answer)
}

/// The evidence that the last proof left; `None` when there is none.
fn evidence_file(dir: &Path) -> Result<Option<proof::Evidence>> {
    match std::fs::read_to_string(dir.join(proof::EVIDENCE_FILE)) {
        Ok(text) => {
            Ok(Some(serde_json::from_str(&text).with_context(|| {
                format!("{} cannot be read", proof::EVIDENCE_FILE)
            })?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Holds the evidence of the last proof and the last gate against the files as they are now.
pub fn evidence(dir: &Path) -> Result<Answer> {
    let dir = folder(dir)?;
    let unit = Unit::load(&dir)?;
    let saved = evidence_file(&dir)?;
    let state = gate::load_state(&dir);
    if saved.is_none() && state.status == Status::NotStarted {
        let message = format!(
            "{} has no evidence yet: nothing was proved or gated there",
            dir.display()
        );
        return Err(stop(Verdict::Blocked, "no_evidence", message));
    }
    let mut checks = Vec::new();
    let mut check = |what: &str, holds: bool, detail: String| {
        checks.push(json!({"check": what, "holds": holds, "detail": detail}));
    };
    let trusted = recording::trusted(&dir, &unit);
    check(
        "the recording is whole, and about the original as it is now",
        trusted.is_ok(),
        trusted
            .as_ref()
            .map_or_else(|e| format!("{e:#}"), |(r, _)| format!("{} cases", r.cases)),
    );
    let current = state.inputs_sha256.is_some()
        && state.inputs_sha256 == progress::inputs_sha256(&dir, &unit);
    check(
        "the last gate was about the unit as it is now",
        current,
        state
            .at
            .clone()
            .unwrap_or_else(|| "no gate has run".to_string()),
    );
    check(
        "the last gate verified everything",
        state.complete_verified,
        state.status.as_str().to_string(),
    );
    match &saved {
        None => check(
            "there is a proof",
            false,
            if unit.is_bound() {
                "none, or the last one failed".to_string()
            } else {
                proof::unbound_reason(&dir)
            },
        ),
        Some(e) => {
            let now = proof::source_digests(&dir).unwrap_or_default();
            let changed: Vec<_> = e
                .sources
                .keys()
                .chain(now.keys())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter(|rel| e.sources.get(*rel) != now.get(*rel))
                .cloned()
                .collect();
            check(
                "the proof is about the files as they are now",
                changed.is_empty(),
                changed.join(", "),
            );
            check(
                "the proof is about the manifest's contracts",
                unit.contracts.as_ref() == Some(&e.contracts),
                String::new(),
            );
            let program = e
                .executable
                .is_file()
                .then(|| proof::sha256_file(&e.executable).ok())
                .flatten();
            check(
                "the proved program is still there, byte for byte",
                program.as_ref() == Some(&e.executable_sha256),
                e.executable_sha256.clone(),
            );
            check(
                "the last gate compared the proved program with the original",
                state.same_executable
                    && state.executable_sha256.as_ref() == Some(&e.executable_sha256),
                state.executable_sha256.clone().unwrap_or_default(),
            );
            check(
                "the pinned Rattle proved it",
                e.toolchain_pinned,
                e.toolchain.revision.clone().unwrap_or_default(),
            );
            let here = toolchain::discover()
                .checkout
                .map(|root| proof::identify(&root));
            check(
                "that Rattle is the one on this machine",
                here.as_ref() == Some(&e.toolchain),
                here.and_then(|t| t.revision)
                    .unwrap_or_else(|| "there is none here".to_string()),
            );
            check(
                "every trivial body was refused",
                e.probes.len() == proof::probes(&unit).len() && e.probes.iter().all(|p| p.refused),
                format!("{} bodies", e.probes.len()),
            );
        }
    }
    let failing: Vec<_> = checks.iter().filter(|c| c["holds"] != true).collect();
    let mut text = String::new();
    for c in &checks {
        let (what, detail) = (
            c["check"].as_str().unwrap_or_default(),
            c["detail"].as_str().unwrap_or_default(),
        );
        text.push_str(&format!(
            "{} {what}{}{detail}\n",
            if c["holds"] == true { "yes" } else { "NO " },
            if detail.is_empty() { "" } else { ": " }
        ));
    }
    let summary = if failing.is_empty() {
        "the saved evidence is complete, and is about the files as they are now".to_string()
    } else {
        format!(
            "{} of {} checks of the saved evidence do not hold",
            failing.len(),
            checks.len()
        )
    };
    let verdict = if failing.is_empty() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let mut warnings = vec![
        "this reads files that anyone can edit, and runs nothing; only a gate gives a verdict"
            .to_string(),
    ];
    warnings.extend(
        saved
            .iter()
            .flat_map(|e| &e.not_established)
            .map(|what| format!("not established: {what}")),
    );
    let next = if failing.is_empty() {
        Vec::new()
    } else {
        vec![progress::run(
            "gate",
            &dir,
            "for evidence about the unit as it is now",
        )]
    };
    let json = json!({
        "unit": dir, "checks": checks, "holds_now": failing.is_empty(), "proof": saved,
        "last_gate": (state.status != Status::NotStarted).then_some(state),
    });
    let mut answer = Answer::new(verdict, summary, json, text);
    (answer.warnings, answer.next) = (warnings, next);
    Ok(answer)
}

/// The unit's gates of the past, the newest first.
pub fn history(dir: &Path, limit: usize) -> Result<Answer> {
    let dir = folder(dir)?;
    Unit::load(&dir)?;
    let (past, unreadable) = gate::history(&dir)?;
    let count = |status: Status| past.iter().filter(|p| p.status == status).count();
    let complete = past.iter().filter(|p| p.complete_verified).count();
    let summary = format!(
        "{} gate(s): {complete} verified everything, {} passed, {} failed, {} blocked",
        past.len(),
        count(Status::Passed),
        count(Status::Failed),
        count(Status::Blocked)
    );
    let shown: Vec<_> = past.iter().rev().take(limit).collect();
    let mut text = String::new();
    for p in &shown {
        let what = if p.complete_verified {
            ", verified"
        } else {
            ""
        };
        text.push_str(&format!(
            "{} {}{what}{}\n",
            p.at,
            p.status.as_str(),
            if p.open.is_empty() {
                String::new()
            } else {
                format!(" (open: {})", p.open.join(", "))
            }
        ));
    }
    text.push_str(&format!("{summary}\n"));
    let last = past
        .iter()
        .rev()
        .find(|p| p.complete_verified)
        .map(|p| &p.at);
    let json = json!({
        "unit": dir, "total": past.len(), "last_complete": last, "gates": shown, "unreadable_lines": unreadable,
    });
    let mut answer = Answer::new(Verdict::Success, summary, json, text);
    if shown.len() < past.len() {
        answer.warnings.push(format!(
            "the newest {} of {} are shown",
            shown.len(),
            past.len()
        ));
    }
    if unreadable > 0 {
        answer.warnings.push(format!(
            "{unreadable} line(s) of {} cannot be read",
            gate::HISTORY_FILE
        ));
    }
    Ok(answer)
}

/// The first line of a report, by which a later one knows that it may replace the file.
const REPORT: &str = "<!-- Written by `rattle-anything report`. -->";

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

/// The state of every unit at or under `path` as Markdown, for a person who reviews a migration.
pub fn report(path: &Path, out: Option<&Path>) -> Result<Answer> {
    let root = folder(path)?;
    let units = progress::project(&root)?;
    let count = |stage: Stage| units.iter().filter(|u| u.stage == stage).count();
    let complete = count(Stage::Complete);
    let mut md = format!(
        "{REPORT}\n# Migration to Rattle\n\n{} by rattle-anything {}. {complete} of {} unit(s) verified completely, {} tested without proofs.\n\n\
         **Tested** is about the inputs that were tried. **Proved** is about the contracts below. Neither is the other.\n\n\
         | Unit | Functions | Recorded cases | Compiled | Tested | Proved | Verified |\n| --- | --- | --- | --- | --- | --- | --- |\n",
        util::now(),
        env!("CARGO_PKG_VERSION"),
        units.len(),
        count(Stage::TestedOnly)
    );
    let name = |dir: &Path| match util::relative(&root, dir) {
        Some(rel) if rel != "." => rel,
        _ => dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    };
    for u in &units {
        // A result about other code says nothing here.
        let last = u.last_gate.as_ref().filter(|_| u.last_gate_is_current);
        let claim = |c: Option<bool>| match c {
            Some(true) => "yes",
            Some(false) => "**no**",
            None => "not known",
        };
        md.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} |\n",
            cell(&name(&u.unit)),
            cell(&u.functions.join(", ")),
            u.recorded_cases
                .map_or("none".to_string(), |n| n.to_string()),
            claim(last.and_then(|l| l.compilation_passed)),
            claim(last.and_then(|l| l.behavior_passed)),
            claim(last.and_then(|l| l.proof_passed)),
            if u.stage == Stage::Complete {
                "yes"
            } else {
                "no"
            },
        ));
    }
    for u in &units {
        md.push_str(&format!("\n## `{}`\n\n", name(&u.unit)));
        if let Some(source) = &u.source {
            md.push_str(&format!("From `{source}`. "));
        }
        match (&u.last_gate, u.last_gate_is_current) {
            (None, _) => md.push_str("No gate has run.\n"),
            (Some(_), false) => md.push_str("It changed since its last gate.\n"),
            (Some(l), true) => md.push_str(&format!(
                "Last gate: {}, {}.\n",
                l.status.as_str(),
                l.at.as_deref().unwrap_or("at an unknown time")
            )),
        }
        if let Ok(unit) = Unit::load(&u.unit) {
            for (f, contract) in unit.contracts.iter().flatten() {
                for c in &contract.ensures {
                    md.push_str(&format!("\n- `{f}` ensures `{}`: `{}`", c.name, c.clause));
                }
            }
            if unit.contracts.is_some() {
                md.push('\n');
            }
        }
        if let (Stage::Complete, Ok(Some(e))) = (u.stage, evidence_file(&u.unit)) {
            md.push_str(&format!(
                "\nProved program `{}`, by Rattle `{}`. Not established:\n\n{}",
                e.executable_sha256,
                e.toolchain.revision.as_deref().unwrap_or("unknown"),
                e.not_established
                    .iter()
                    .map(|n| format!("- {n}\n"))
                    .collect::<String>()
            ));
        }
        if !u.blockers.is_empty() {
            md.push_str("\nOpen:\n\n");
            for b in &u.blockers {
                let first: String = b
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(300)
                    .collect();
                // No report names this machine's folders.
                md.push_str(&format!(
                    "- {}\n",
                    first.replace(&*root.to_string_lossy(), ".")
                ));
            }
        }
    }
    let mut artifacts = Vec::new();
    if let Some(out) = out {
        job::allowed(out)?;
        let out: PathBuf = std::path::absolute(out)?;
        if out.extension().is_none_or(|e| e != "md") {
            return Err(invalid(format!(
                "{} is no Markdown file (.md)",
                out.display()
            )));
        }
        match std::fs::read_to_string(&out) {
            Ok(text) if text.starts_with(REPORT) && !out.is_symlink() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !out.is_symlink() => {}
            _ => {
                let message = format!(
                    "{} exists and is no report of this tool; nothing was written",
                    out.display()
                );
                return Err(stop(Verdict::Failed, "already_exists", message));
            }
        }
        util::write_atomic(&out, md.as_bytes())?;
        artifacts.push(Artifact {
            path: out,
            role: "report",
        });
    }
    let summary = format!("{complete} of {} unit(s) verified completely", units.len());
    let verdict = if !units.is_empty() && complete == units.len() {
        Verdict::Success
    } else {
        Verdict::Partial
    };
    let json = json!({"units": units.len(), "complete": complete, "markdown": md});
    let mut answer = Answer::new(verdict, summary, json, md);
    answer.artifacts = artifacts;
    answer.warnings = vec![
        "read from each unit's files, which anyone can edit; only a gate gives a verdict"
            .to_string(),
    ];
    Ok(answer)
}
