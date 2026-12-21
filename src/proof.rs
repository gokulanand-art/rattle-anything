//! Proof evidence that is about the program that runs.
//!
//! A unit with contracts has one implementation, `port/src/lib.rt`. Three packages around it
//! are generated from the manifest, and the gate refuses a unit in which any of them was edited:
//!
//! - `contract/` wraps each ported function and states the manifest's contract on the wrapper. A
//!   Rattle caller sees a callee's contract and never its body, so this builds only if the port's
//!   own contract implies the manifest's, and the port's contract builds only if its body meets it.
//! - `driver/` is the program. It calls the wrappers, and `<crate>_driver` is the proved target:
//!   Rattle compiles that executable from the MIR its verdict checked. `rattle-anything diff` runs that file.
//! - `probe/` puts trivial bodies (a constant, or an argument handed back) under the same contract.
//!   Each has to be refused, or the contract says too little to mean anything.
//!
//! What this does not establish: that the contract says what the original program does. The recorded
//! cases test that, and a person has to read the contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::process;
use crate::status::{Status, StepOutcome};
use crate::toolchain::Toolchain;
use crate::types::Type;
use crate::unit::{Clause, Contract, Function, MANIFEST, Unit};

/// What a successful check leaves beside the unit.
pub const EVIDENCE_FILE: &str = "proof-evidence.json";
const EVIDENCE_SCHEMA: &str = "rattle-anything/proof-evidence@1";
/// What Bazel trims the shared cache to. One version of Rattle's library takes 7 GB of it.
const CACHE_LIMIT: &str = "20G";
const BUILD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// The Bazel that the pinned Rattle revision was checked with (`native/.bazelversion`).
const BAZEL_VERSION: &str = "9.3.1\n";

fn target(unit: &Unit, part: &str) -> String {
    match part {
        "dev" => format!("//driver:{}_dev", unit.crate_name),
        _ => format!("//{part}:{}_{part}", unit.crate_name),
    }
}

pub(crate) fn params(f: &Function) -> String {
    f.params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty.parameter()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn arguments(f: &Function) -> String {
    f.params
        .iter()
        .map(|p| p.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn is_ident(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why a clause cannot go into a generated contract. A clause is spliced between braces, so it may
/// not end them, start a comment or span lines. `?` is AnTT's hole.
fn clause_problem(clause: &Clause) -> Option<String> {
    let text = clause.clause.trim();
    let name = &clause.name;
    if !is_ident(name) {
        return Some(format!("clause name `{name}` is not a plain identifier"));
    }
    if text.is_empty() || text == "⊤" || text == "true" {
        return Some(format!("clause `{name}` says nothing"));
    }
    if text.contains(['{', '}', '\n', '\r', '?', ';'])
        || text.chars().any(char::is_control)
        || ["--", "//", "/*", "*/", "{-", "-}"]
            .iter()
            .any(|bad| text.contains(bad))
    {
        return Some(format!(
            "clause `{name}` holds a brace, a line break, a comment, a control character or a hole"
        ));
    }
    if !text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|w| w == "result")
    {
        return Some(format!("clause `{name}` does not mention `result`"));
    }
    None
}

/// What keeps a unit from being proved at all, before any tool runs.
pub fn contract_problems(unit: &Unit) -> Vec<String> {
    let mut problems = Vec::new();
    if unit.functions.is_empty() {
        problems.push("the unit has no functions".to_string());
    }
    for f in &unit.functions {
        match unit.contract(&f.name) {
            Some(c) if !c.ensures.is_empty() => {
                problems.extend(
                    c.ensures
                        .iter()
                        .filter_map(clause_problem)
                        .map(|p| format!("{}: {p}", f.name)),
                );
            }
            _ => problems.push(format!(
                "{}: no contract; without an `ensures` a proof only says the code is memory safe",
                f.name
            )),
        }
    }
    for name in unit.contracts.iter().flat_map(|c| c.keys()) {
        if !unit.functions.iter().any(|f| &f.name == name) {
            problems.push(format!(
                "a contract names `{name}`, which is not a function"
            ));
        }
    }
    problems
}

/// `#[total]` and the contract, over `body`. `#[total]` is what refuses `loop {}` and `panic!`.
fn contracted(f: &Function, contract: &Contract, body: &str) -> String {
    let mut out = format!(
        "#[total]\npub fn {}({}) -> {}\n",
        f.name,
        params(f),
        f.returns.rattle()
    );
    for c in &contract.ensures {
        out.push_str(&format!(
            "    ensures {} {{ {} }}\n",
            c.name,
            c.clause.trim()
        ));
    }
    out.push_str(&format!("{{\n    {body}\n}}\n"));
    out
}

pub const PROOFS: &str = "from RattleGenerated.Prelude use ThisTarget\n\
     mod proofs ⦃this_target : ThisTarget⦄ where\n\n\
     pub from Rattle.core.specs.Lemmas.Auto use auto as default_tactic\n";

fn library_build(name: &str, deps: &[String]) -> String {
    let mut out = format!(
        "load(\"@rattle//bazel:rules.bzl\", \"rattle_library\")\n\n\
         rattle_library(\n    name = \"{name}\",\n    deps = [\n"
    );
    for dep in deps {
        out.push_str(&format!("        \"{dep}\",\n"));
    }
    out.push_str("        \"@rattle//library/std\",\n    ],\n)\n");
    out
}

/// Bodies that ignore the job: a constant, and each argument of the result's type.
pub(crate) fn trivial_bodies(f: &Function) -> Vec<String> {
    let mut bodies = vec![
        match f.returns {
            Type::Int => "0",
            Type::Float => "0.0",
            Type::Bool => "false",
            Type::Str => "String::new()",
            Type::Unit => return Vec::new(),
            Type::List(_) => "Vec::new()",
        }
        .to_string(),
    ];
    if f.returns == Type::Bool {
        bodies.push("true".to_string());
    }
    for p in f.params.iter().filter(|p| p.ty == f.returns) {
        match f.returns {
            Type::Str => bodies.push(format!("{}.to_string()", p.name)),
            Type::Unit => {}
            // A parameter is the port's own value, so a list can be handed back too.
            _ => bodies.push(p.name.clone()),
        }
    }
    bodies
}

#[derive(Clone, Debug)]
pub struct Probe {
    pub function: String,
    pub body: String,
    pub package: String,
    pub target: String,
}

pub fn probes(unit: &Unit) -> Vec<Probe> {
    let mut out = Vec::new();
    for f in &unit.functions {
        for (n, body) in trivial_bodies(f).into_iter().enumerate() {
            let package = format!("probe/{}_{n}", f.name);
            let target = format!("//{package}:{}_probe_{}_{n}", unit.crate_name, f.name);
            out.push(Probe {
                function: f.name.clone(),
                body,
                package,
                target,
            });
        }
    }
    out
}

/// Every file that the gate owns, by its path in the unit. `MODULE.bazel` names a checkout, so it
/// is not here; [`stray_files`] says what else a unit may hold.
pub fn generated_files(unit: &Unit) -> BTreeMap<String, String> {
    let name = &unit.crate_name;
    let mut files = BTreeMap::new();
    files.insert(".bazelversion".to_string(), BAZEL_VERSION.to_string());
    files.insert(
        "port/BUILD.bazel".to_string(),
        library_build(&format!("{name}_port"), &[]),
    );

    let empty = Contract::default();
    let contract_of = |f: &Function| unit.contract(&f.name).unwrap_or(&empty);
    let mut wrappers = String::from(
        "//! Generated from rattle-anything.json; do not edit. Each wrapper states the manifest's\n\
         //! contract, and a caller sees only a callee's contract. So this is proved only if the\n\
         //! port's own contract implies it.\n",
    );
    for f in &unit.functions {
        let call = format!("{name}_port::{}({})", f.name, arguments(f));
        wrappers.push('\n');
        wrappers.push_str(&contracted(f, contract_of(f), &call));
    }
    files.insert(
        "contract/BUILD.bazel".to_string(),
        library_build(&format!("{name}_contract"), &[target(unit, "port")]),
    );
    files.insert("contract/src/lib.rt".to_string(), wrappers);
    files.insert("contract/proofs/Lib.antt".to_string(), PROOFS.to_string());

    let contract = target(unit, "contract");
    files.insert(
        "driver/BUILD.bazel".to_string(),
        format!(
            "load(\"@rattle//bazel:rules.bzl\", \"rattle_binary\")\n\n\
             # The proved program: Rattle compiles it from the MIR that its verdict checked.\n\
             rattle_binary(\n    name = \"{name}_driver\",\n    deps = [\n        \"{contract}\",\n        \"@rattle//library/std\",\n    ],\n)\n\n\
             # For quick edits only. Nothing is proved about it, and no gate calls it verified.\n\
             rattle_binary(\n    name = \"{name}_dev\",\n    proved = False,\n    deps = [\n        \"{contract}\",\n        \"@rattle//library/std\",\n    ],\n)\n"
        ),
    );
    files.insert(
        "driver/src/main.rs".to_string(),
        crate::driver::main_rs(unit, &format!("{name}_contract"), ""),
    );

    for (f, probe) in probes(unit).into_iter().filter_map(|p| {
        let f = unit.functions.iter().find(|f| f.name == p.function)?;
        Some((f, p))
    }) {
        let crate_name = probe.target.rsplit(':').next().unwrap_or_default();
        files.insert(
            format!("{}/BUILD.bazel", probe.package),
            library_build(crate_name, &[]),
        );
        files.insert(
            format!("{}/src/lib.rt", probe.package),
            format!(
                "//! Generated; do not edit. This trivial body must not meet the contract.\n\n{}",
                contracted(f, contract_of(f), &probe.body)
            ),
        );
        files.insert(
            format!("{}/proofs/Lib.antt", probe.package),
            PROOFS.to_string(),
        );
    }
    files
}

/// The files a build reads, as sorted relative paths. Links are refused: what they lead to can
/// change without the unit changing.
pub(crate) fn source_files(dir: &Path) -> Result<Vec<String>> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<String>) -> Result<()> {
        for entry in std::fs::read_dir(at).with_context(|| format!("reading {}", at.display()))? {
            let entry = entry?;
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let kind = entry.file_type()?;
            // Bazel's own links. It leaves a real folder of that name alone and carries on, so a
            // program planted in one would pass for the one that Bazel built.
            if at == root && rel.starts_with("bazel-") {
                if !crate::job::bazel_link_name(root, std::ffi::OsStr::new(&rel)) {
                    bail!("{rel} is not a Bazel output link; remove it");
                }
                if !kind.is_symlink() {
                    bail!("{rel} is not Bazel's link; remove it");
                }
                continue;
            }
            if kind.is_symlink() {
                bail!("{rel} is a symbolic link; a proved unit may hold only files");
            }
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else {
                out.push(rel);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// Files at the unit's root that no build reads.
const UNBUILT: [&str; 11] = [
    MANIFEST,
    crate::unit::LOCK_FILE,
    "cases.jsonl",
    "recorded-from.json",
    "rattle-state.json",
    "gate-history.jsonl",
    "proof-evidence.json",
    "README.md",
    ".gitignore",
    "MODULE.bazel",
    "MODULE.bazel.lock",
];

pub(crate) fn may_hold(rel: &str) -> bool {
    UNBUILT.contains(&rel)
        || (rel.starts_with("port/src/") && rel.ends_with(".rt"))
        || (["port/specs/", "port/proofs/", "port/lemmas/"]
            .iter()
            .any(|d| rel.starts_with(d))
            && rel.ends_with(".antt"))
}

/// Why the unit on disk is not the unit that the manifest describes. Build files are generated, so
/// `proved = False`, `unproved`, `axioms`, a foreign dependency or a second implementation has
/// nowhere to go.
pub fn layout_problems(dir: &Path, unit: &Unit) -> Result<Vec<String>> {
    let generated = generated_files(unit);
    let mut problems = Vec::new();
    for (rel, text) in &generated {
        match std::fs::read_to_string(dir.join(rel)) {
            Ok(found) if &found == text => {}
            Ok(_) => problems.push(format!(
                "{rel} was edited, or the manifest changed after it"
            )),
            Err(_) => problems.push(format!("{rel} is missing")),
        }
    }
    for rel in source_files(dir)? {
        if !generated.contains_key(&rel) && !may_hold(&rel) {
            problems.push(format!("{rel} is not part of a proved unit"));
        }
    }
    if !dir.join("port/src/lib.rt").is_file() {
        problems.push("port/src/lib.rt, the implementation, is missing".to_string());
    }
    match std::fs::read_to_string(dir.join("MODULE.bazel")) {
        Ok(module) => {
            if let Some(line) = module.lines().find(|l| !module_line_is_known(l)) {
                problems.push(format!(
                    "MODULE.bazel has an unexpected line: {}",
                    line.trim()
                ));
            }
        }
        Err(_) => problems.push("MODULE.bazel is missing".to_string()),
    }
    Ok(problems)
}

fn module_line_is_known(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with('#') || line == "bazel_dep(name = \"rattle\")"
}

pub const MODULE_BAZEL: &str = "bazel_dep(name = \"rattle\")\n# The gate passes --override_module with the Rattle checkout it found.\n";

pub(crate) fn sha256_file(path: &Path) -> Result<String> {
    crate::util::sha256_file(path)
}

/// The digest of each file a build reads, and of the manifest that the generated ones come from.
pub(crate) fn source_digests(dir: &Path) -> Result<BTreeMap<String, String>> {
    source_files(dir)?
        .into_iter()
        .filter(|rel| !UNBUILT.contains(&rel.as_str()) || rel == MANIFEST || rel == "MODULE.bazel")
        .map(|rel| Ok((rel.clone(), sha256_file(&dir.join(&rel))?)))
        .collect()
}

fn digest_of(files: &BTreeMap<String, String>) -> String {
    let text: String = files
        .iter()
        .map(|(rel, sha)| format!("{sha}  {rel}\n"))
        .collect();
    crate::util::sha256_hex(text.as_bytes())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProbeResult {
    pub function: String,
    pub body: String,
    /// The build refused the body and named an open goal.
    pub refused: bool,
    /// The clause that the body left open.
    pub open_goal: String,
    pub detail: String,
}

/// What was proved, about which bytes. `executable_sha256` is the file `rattle-anything diff` has to run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evidence {
    pub schema: String,
    pub crate_name: String,
    pub target: String,
    pub contracts: BTreeMap<String, Contract>,
    pub implementation: String,
    pub implementation_sha256: String,
    pub sources: BTreeMap<String, String>,
    pub sources_sha256: String,
    pub executable: PathBuf,
    pub executable_sha256: String,
    pub probes: Vec<ProbeResult>,
    /// The Rattle that Bazel was told to use, whatever the unit names.
    pub toolchain: ToolchainIdentity,
    /// It is the revision and compiler of `native/rattle-toolchain.env`, unmodified.
    pub toolchain_pinned: bool,
    pub bazel_arguments: Vec<String>,
    pub not_established: Vec<String>,
    pub at: String,
}

fn bazel(
    tc: &Toolchain,
    dir: &Path,
    checkout: Option<&Path>,
    command: &str,
    targets: &[String],
) -> Result<(process::Output, Vec<String>)> {
    let bin = tc.bazel.as_ref().context("no Bazel")?;
    let mut args = vec![command.to_string()];
    args.extend(targets.iter().cloned());
    // Always, and it wins over a path in MODULE.bazel: the unit doesn't choose what checks it.
    if let Some(root) = checkout {
        args.push(format!(
            "--override_module=rattle={}",
            root.join("rattle").display()
        ));
    }
    if command == "build"
        && let Some(cache) = &tc.bazel_cache
    {
        let cache = std::path::absolute(cache)?;
        args.push(format!("--disk_cache={}", cache.display()));
        args.push(format!(
            "--experimental_disk_cache_gc_max_size={CACHE_LIMIT}"
        ));
    }
    let mut cmd = Command::new(bin);
    cmd.args(&args).current_dir(dir);
    let out = process::output(&mut cmd, BUILD_TIMEOUT)?;
    Ok((out, args))
}

/// Where Bazel wrote `rel`. Asking Bazel is the point: a path in the unit can be planted.
fn built(tc: &Toolchain, dir: &Path, checkout: Option<&Path>, rel: &str) -> Result<PathBuf> {
    let (out, args) = bazel(tc, dir, checkout, "info", &["bazel-bin".to_string()])?;
    let root = PathBuf::from(out.stdout_text().trim());
    if !out.success() || !root.is_absolute() {
        bail!("`bazel {}` did not say where it builds", args.join(" "));
    }
    Ok(root.join(rel))
}

/// Ends the server that Bazel keeps for `dir`, and removes what it built. For a folder that goes away.
pub(crate) fn discard(tc: &Toolchain, dir: &Path) {
    let args = ["clean".to_string(), "--expunge".to_string()];
    if let (Some(bin), true) = (&tc.bazel, dir.join("MODULE.bazel").is_file()) {
        let mut cmd = Command::new(bin);
        cmd.args(args).current_dir(dir);
        if let Some(root) = &tc.checkout {
            let rattle = root.join("rattle");
            cmd.arg(format!("--override_module=rattle={}", rattle.display()));
        }
        let _ = process::output(&mut cmd, Duration::from_secs(60));
    }
}

fn text_of(out: &process::Output) -> String {
    let text = format!("{}{}", out.stdout_text(), out.stderr_text());
    crate::status::tail(&text, 4000)
}

/// What is missing before a proved build can start.
pub fn missing_tools(tc: &Toolchain, checkout: Option<&Path>) -> Vec<String> {
    let mut missing = Vec::new();
    if tc.bazel.is_none() {
        missing.push("bazel (install Bazelisk as `bazel`)".to_string());
    }
    match checkout {
        None => missing.push(
            "a Rattle checkout (set RATTLE_ANYTHING_RATTLE_HOME to the folder that holds `rattle/` and `antt/`)"
                .to_string(),
        ),
        Some(dir) if !dir.join("rattle/bazel/rules.bzl").is_file() => missing.push(format!(
            "{} is not a Rattle checkout root (no rattle/bazel/rules.bzl)",
            dir.display()
        )),
        _ => {}
    }
    missing
}

/// Builds the unproved driver. Success means that it compiles, and nothing more.
pub fn compile_dev(tc: &Toolchain, dir: &Path, unit: &Unit) -> (StepOutcome, Option<PathBuf>) {
    match layout_problems(dir, unit) {
        Ok(problems) if !problems.is_empty() => {
            return (
                StepOutcome::failed(format!(
                    "the unit is not what its manifest describes: {}",
                    problems.join("; ")
                )),
                None,
            );
        }
        Err(e) => return (StepOutcome::failed(format!("{e:#}")), None),
        Ok(_) => {}
    }
    // The machine's own Rattle. A unit is what is being checked, so it can't name what checks it.
    let checkout = tc.checkout.as_deref();
    let missing = missing_tools(tc, checkout);
    if !missing.is_empty() {
        return (
            StepOutcome::blocked(format!("cannot compile: {}", missing.join("; ")), missing),
            None,
        );
    }
    let target = target(unit, "dev");
    let rel = format!("driver/{}_dev", unit.crate_name);
    match bazel(tc, dir, checkout, "build", std::slice::from_ref(&target)) {
        Ok((out, _)) if out.success() => match built(tc, dir, checkout, &rel) {
            Ok(path) if path.is_file() => (
                StepOutcome::passed(format!(
                    "`bazel build {target}` compiled the unproved driver; this says nothing about proofs"
                )),
                Some(path),
            ),
            Ok(path) => (
                StepOutcome::failed(format!("the build left no program at {}", path.display())),
                None,
            ),
            Err(e) => (StepOutcome::failed(format!("{e:#}")), None),
        },
        Ok((out, _)) => (
            StepOutcome::failed(format!(
                "`bazel build {target}` exited {}\n{}",
                out.status,
                text_of(&out)
            )),
            None,
        ),
        Err(e) => (
            StepOutcome::failed(format!("cannot run Bazel: {e:#}")),
            None,
        ),
    }
}

/// Proves the unit and says which executable the proof is about. Evidence comes back only when
/// every condition held; `Blocked` means that one could not be checked, and is never a pass.
pub fn verify(tc: &Toolchain, dir: &Path) -> (StepOutcome, Option<Evidence>) {
    let _ = std::fs::remove_file(dir.join(EVIDENCE_FILE));
    match verify_inner(tc, dir, tc.checkout.as_deref()) {
        Ok(Ok(evidence)) => {
            let detail = format!(
                "{} is proved to meet its contract, and executable {} was compiled from it; {} trivial bodies were refused{}",
                evidence.implementation,
                &evidence.executable_sha256[..12],
                evidence.probes.len(),
                if evidence.toolchain_pinned {
                    ""
                } else {
                    ". Proved by a Rattle that is not the pinned one"
                }
            );
            let saved = serde_json::to_string_pretty(&evidence)
                .map_err(anyhow::Error::from)
                .and_then(|text| {
                    crate::util::write_atomic(
                        &dir.join(EVIDENCE_FILE),
                        format!("{text}\n").as_bytes(),
                    )
                });
            match saved {
                Ok(()) => (StepOutcome::passed(detail), Some(evidence)),
                Err(e) => (
                    StepOutcome::failed(format!("cannot save the proof evidence: {e:#}")),
                    None,
                ),
            }
        }
        Ok(Err(outcome)) => (outcome, None),
        Err(e) => (StepOutcome::failed(format!("{e:#}")), None),
    }
}

fn verify_inner(
    tc: &Toolchain,
    dir: &Path,
    checkout: Option<&Path>,
) -> Result<Result<Evidence, StepOutcome>> {
    let unit = Unit::load(dir)?;
    if !unit.is_bound() {
        return Ok(Err(StepOutcome::failed(unbound_reason(dir))));
    }
    let problems = contract_problems(&unit);
    if !problems.is_empty() {
        return Ok(Err(StepOutcome::failed(format!(
            "no meaningful contract: {}",
            problems.join("; ")
        ))));
    }
    let problems = layout_problems(dir, &unit)?;
    if !problems.is_empty() {
        return Ok(Err(StepOutcome::failed(format!(
            "the unit is not what its manifest describes: {}",
            problems.join("; ")
        ))));
    }
    let missing = missing_tools(tc, checkout);
    if !missing.is_empty() {
        return Ok(Err(StepOutcome::blocked(
            format!("the proved build cannot run: {}", missing.join("; ")),
            missing,
        )));
    }

    let toolchain = match checkout {
        Some(root) => identify(root),
        None => ToolchainIdentity::default(),
    };
    if let Some(reason) = toolchain.unpinned()
        && !tc.allow_unpinned
    {
        return Ok(Err(StepOutcome::blocked(
            format!("the proof would rest on a Rattle that this release does not name: {reason}"),
            vec![
                "use the revision in native/rattle-toolchain.env, unmodified, or set \
                 RATTLE_ANYTHING_ALLOW_UNPINNED_RATTLE=1 to prove with this one; the evidence \
                 will say so"
                    .to_string(),
            ],
        )));
    }

    let before = source_digests(dir)?;
    let targets = ["port", "contract", "driver"].map(|part| target(&unit, part));
    let (out, bazel_arguments) = bazel(tc, dir, checkout, "build", &targets)?;
    if !out.success() {
        return Ok(Err(StepOutcome::failed(format!(
            "the proved build exited {}; an open goal means the claim is not proved\n{}",
            out.status,
            text_of(&out)
        ))));
    }
    let executable = built(
        tc,
        dir,
        checkout,
        &format!("driver/{}_driver", unit.crate_name),
    )?;
    if !executable.is_file() {
        return Ok(Err(StepOutcome::failed(format!(
            "the proved build left no executable at {}",
            executable.display()
        ))));
    }
    let executable_sha256 = sha256_file(&executable)?;

    let mut results = Vec::new();
    crate::job::stage("checking that trivial bodies are refused");
    for probe in probes(&unit) {
        let (out, _) = bazel(
            tc,
            dir,
            checkout,
            "build",
            std::slice::from_ref(&probe.target),
        )?;
        let text = text_of(&out);
        if out.success() {
            return Ok(Err(StepOutcome::failed(format!(
                "the contract of `{}` is too weak: the body `{}` meets it too",
                probe.function, probe.body
            ))));
        }
        // Exit code 1 is a failed build. Any other is Bazel's own trouble, and says nothing.
        let open_goal = unit.contract(&probe.function).and_then(|c| {
            let all = format!("{}{}", out.stdout_text(), out.stderr_text());
            open_goal(&all, &probe.function, c)
        });
        let refused = out.status.code() == Some(1) && open_goal.is_some();
        if !refused {
            return Ok(Err(StepOutcome::blocked(
                format!(
                    "could not tell why `{}` failed for the body `{}`, so the contract is unchecked\n{text}",
                    probe.target, probe.body
                ),
                Vec::new(),
            )));
        }
        results.push(ProbeResult {
            function: probe.function,
            body: probe.body,
            refused,
            open_goal: open_goal.unwrap_or_default(),
            detail: crate::status::tail(&text, 600),
        });
    }

    // Rattle warns that a file saved during a build leaves a verdict about its earlier text.
    if source_digests(dir)? != before
        || sha256_file(&executable)? != executable_sha256
        || checkout.map(identify).unwrap_or_default() != toolchain
    {
        return Ok(Err(StepOutcome::failed(
            "a source, the toolchain or the executable changed while it was being proved; run the gate again"
                .to_string(),
        )));
    }
    let implementation = "port/src/lib.rt".to_string();
    Ok(Ok(Evidence {
        schema: EVIDENCE_SCHEMA.to_string(),
        crate_name: unit.crate_name.clone(),
        target: target(&unit, "driver"),
        contracts: unit.contracts.clone().unwrap_or_default(),
        implementation_sha256: before.get(&implementation).cloned().unwrap_or_default(),
        implementation,
        sources_sha256: digest_of(&before),
        sources: before,
        executable,
        executable_sha256,
        probes: results,
        toolchain_pinned: toolchain.unpinned().is_none(),
        toolchain,
        bazel_arguments,
        not_established: [
            "that the contract describes the original program: the recorded cases test that, and a person has to read it",
            "that the original agrees outside the values the port's types can hold",
            "that a refused trivial body breaks the contract: the default tactic could not prove that it meets it",
            "anything outside Rattle's trusted base: its front end, AnTT, the x86 and Linux models, Bazel and its caches",
            "that the program does not run out of stack or memory",
        ]
        .map(str::to_string)
        .to_vec(),
        at: crate::util::now(),
    }))
}

/// The clause that a build's output names as unproved. Rattle preserves underscores in both the
/// function name and clause name, e.g. `shipping_fee-returns-clause-std_light-goal`.
fn open_goal(text: &str, function: &str, contract: &Contract) -> Option<String> {
    contract
        .ensures
        .iter()
        .find(|c| text.contains(&format!("{function}-returns-clause-{}-goal", c.name)))
        .map(|c| c.name.clone())
}

/// Which Rattle proved something.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolchainIdentity {
    pub compiler: PathBuf,
    pub compiler_sha256: Option<String>,
    pub revision: Option<String>,
    /// What differs from that revision, as `git status` lists it; `None` if Git could not say.
    pub modified: Option<Vec<String>>,
}

const PINNED: &str = include_str!("../native/rattle-toolchain.env");

fn pinned(key: &str) -> &'static str {
    PINNED
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .unwrap_or_default()
        .trim()
}

impl ToolchainIdentity {
    /// Why this is not the toolchain that the repository pins. What can't be read differs.
    pub(crate) fn unpinned(&self) -> Option<String> {
        let shown = |v: &Option<String>| v.clone().unwrap_or_else(|| "unknown".to_string());
        if self.revision.as_deref() != Some(pinned("RATTLE_REVISION")) {
            return Some(format!(
                "the checkout is at revision {}, not {}",
                shown(&self.revision),
                pinned("RATTLE_REVISION")
            ));
        }
        if self.compiler_sha256.as_deref() != Some(pinned("RATTLE_COMPILER_SHA256")) {
            return Some(format!(
                "{} has SHA-256 {}, not {}",
                self.compiler.display(),
                shown(&self.compiler_sha256),
                pinned("RATTLE_COMPILER_SHA256")
            ));
        }
        match &self.modified {
            None => Some("Git could not say whether the checkout was modified".to_string()),
            Some(files) if !files.is_empty() => {
                Some(format!("the checkout was modified: {}", files.join(", ")))
            }
            Some(_) => None,
        }
    }
}

pub(crate) fn identify(checkout: &Path) -> ToolchainIdentity {
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(checkout).args(args);
        let out = process::output(&mut cmd, Duration::from_secs(60)).ok()?;
        out.success().then(|| out.stdout_text().to_string())
    };
    let compiler = checkout.join("rattle/build/rattle");
    ToolchainIdentity {
        compiler_sha256: sha256_file(&compiler).ok(),
        compiler,
        revision: git(&["rev-parse", "HEAD"]).map(|text| text.trim().to_string()),
        modified: git(&["status", "--porcelain"])
            .map(|text| text.lines().take(20).map(str::to_string).collect()),
    }
}

/// Why a unit without contracts has no proof, whatever else its folder holds.
pub fn unbound_reason(dir: &Path) -> String {
    let stray = if dir.join("proved").exists() {
        " Its `proved` folder is not the code that runs."
    } else {
        ""
    };
    format!(
        "this unit has no contracts, so nothing ties a proof to the program that runs.{stray} \
         Make it with `rattle-anything new --prove` and give each function a contract"
    )
}

/// The claims that the native core decides on.
#[derive(Clone, Copy, Debug)]
pub struct Claims {
    pub require_proof: bool,
    pub run_compilation: bool,
    pub run_behavior: bool,
    pub compilation: Option<bool>,
    pub behavior: Option<bool>,
    pub proof: Option<bool>,
    /// The cases ran on the very file the proof is about.
    pub same_executable: bool,
}

impl Claims {
    fn arguments(&self) -> Vec<String> {
        let flag = |b: bool| if b { "1" } else { "0" }.to_string();
        let claim = |c: Option<bool>| match c {
            Some(true) => "P",
            Some(false) => "F",
            None => "U",
        };
        vec![
            "gate-decide".to_string(),
            flag(self.require_proof),
            flag(self.run_compilation),
            flag(self.run_behavior),
            claim(self.compilation).to_string(),
            claim(self.behavior).to_string(),
            claim(self.proof).to_string(),
            flag(self.same_executable),
        ]
    }

    fn all_hold(&self) -> bool {
        [self.compilation, self.behavior, self.proof]
            .iter()
            .all(|c| *c == Some(true))
            && self.same_executable
    }
}

/// Asks the native Rattle core for the verdict. The host has no verdict of its own: without the
/// core, or with an answer it cannot read, there is none. It only refuses an answer of `complete`
/// that its own evidence contradicts, which can turn a pass into an error but never the reverse.
pub fn native_decision(core: Option<&Path>, claims: &Claims) -> Result<(Status, bool)> {
    let core = core.context(
        "no native Rattle core: build `native/` with `bazel build //cli:rattle_anything`, then set \
         RATTLE_ANYTHING_CORE_BIN to native/bazel-bin/cli/rattle_anything",
    )?;
    let mut cmd = Command::new(core);
    cmd.args(claims.arguments());
    let out = process::output(&mut cmd, Duration::from_secs(30))
        .with_context(|| format!("running {}", core.display()))?;
    let text = out.stdout_text();
    let mut words = text.split_whitespace();
    let status = match words.next() {
        Some("PASSED") => Status::Passed,
        Some("FAILED") => Status::Failed,
        Some("BLOCKED") => Status::Blocked,
        _ => bail!("{} gave no verdict: {}", core.display(), text.trim()),
    };
    let complete = match words.next() {
        Some("complete") => true,
        Some("incomplete") => false,
        _ => bail!("{} gave no verdict: {}", core.display(), text.trim()),
    };
    if !out.success() || words.next().is_some() {
        bail!("{} gave no verdict: {}", core.display(), text.trim());
    }
    if complete && !(claims.all_hold() && status == Status::Passed) {
        bail!("the native core answered `complete`, which the evidence contradicts");
    }
    Ok((status, complete))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clamp() -> Unit {
        serde_json::from_value(serde_json::json!({
            "schema": crate::unit::SCHEMA,
            "crate_name": "clamp_rt",
            "source": "../a.py",
            "language": "python",
            "driver_protocol": crate::unit::DRIVER_PROTOCOL,
            "functions": [{
                "name": "clamp",
                "params": [
                    {"name": "n", "type": "int"},
                    {"name": "low", "type": "int"}
                ],
                "returns": "int"
            }],
            "contracts": {"clamp": {"ensures": [{"name": "floor", "clause": "low ≤ℤ result"}]}}
        }))
        .unwrap()
    }

    #[test]
    fn the_driver_reaches_the_port_only_through_the_contract() {
        let files = generated_files(&clamp());
        let driver = &files["driver/src/main.rs"];
        assert!(
            driver.contains("clamp_rt_contract::clamp(a0, a1)"),
            "{driver}"
        );
        assert!(!driver.contains("_port::"), "{driver}");
        assert!(!driver.contains("unwrap_or(0)"), "{driver}");
        let wrapper = &files["contract/src/lib.rt"];
        assert!(wrapper.contains("#[total]\npub fn clamp"), "{wrapper}");
        assert!(
            wrapper.contains("ensures floor { low ≤ℤ result }"),
            "{wrapper}"
        );
        assert!(
            wrapper.contains("clamp_rt_port::clamp(n, low)"),
            "{wrapper}"
        );
        let build = &files["driver/BUILD.bazel"];
        assert_eq!(build.matches("proved = False").count(), 1, "{build}");
    }

    #[test]
    fn probes_are_a_constant_and_each_argument_of_the_results_type() {
        let bodies: Vec<String> = probes(&clamp()).into_iter().map(|p| p.body).collect();
        assert_eq!(bodies, ["0", "n", "low"]);
    }

    #[test]
    fn contracts_that_say_nothing_are_refused() {
        for bad in [
            "",
            "⊤",
            "true",
            "n ≤ℤ low",
            "my_result ≡ 0",
            "result ≡ ?",
            "result ≡ 0 } loop {",
            "result ≡ 0 -- x",
            "result ≡ 0 // x",
            "result ≡ 0 /* x */",
            "result ≡ 0 {- x -}",
            "result ≡ 0; x",
            "result ≡ 0\0x",
        ] {
            let mut unit = clamp();
            unit.contracts
                .as_mut()
                .unwrap()
                .get_mut("clamp")
                .unwrap()
                .ensures[0]
                .clause = bad.to_string();
            assert!(!contract_problems(&unit).is_empty(), "{bad:?} was accepted");
        }
        let mut unit = clamp();
        assert!(contract_problems(&unit).is_empty());
        unit.contracts = Some(BTreeMap::new());
        assert!(contract_problems(&unit)[0].contains("no contract"));
    }

    #[test]
    fn open_goal_preserves_underscores_in_function_and_clause_names() {
        let contract = Contract {
            ensures: vec![Clause {
                name: "std_light".into(),
                clause: "pos 0 <ℤ weight_grams → result ≡ pos 500".into(),
            }],
        };
        let emitted = "from Rattle.shipping_fee_rt_probe_shipping_fee_0.crate.needs use shipping_fee-returns-clause-std_light-goal";
        assert_eq!(
            open_goal(emitted, "shipping_fee", &contract).as_deref(),
            Some("std_light")
        );
        let wrongly_dashed = "shipping-fee-returns-clause-std-light-goal";
        assert_eq!(open_goal(wrongly_dashed, "shipping_fee", &contract), None);

        let clamp_contract = Contract {
            ensures: vec![Clause {
                name: "below".into(),
                clause: "n <ℤ low → result ≡ low".into(),
            }],
        };
        assert_eq!(
            open_goal(
                "goal clamp-returns-clause-below-goal",
                "clamp",
                &clamp_contract
            )
            .as_deref(),
            Some("below")
        );
    }

    #[test]
    fn without_the_native_core_there_is_no_verdict() {
        let claims = Claims {
            require_proof: true,
            run_compilation: true,
            run_behavior: true,
            compilation: Some(true),
            behavior: Some(true),
            proof: Some(true),
            same_executable: true,
        };
        let error = native_decision(None, &claims).unwrap_err();
        assert!(
            error.to_string().contains("RATTLE_ANYTHING_CORE_BIN"),
            "{error}"
        );
    }
}
