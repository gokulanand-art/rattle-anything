//! Writes a new unit: the manifest, the generated code and an empty port for someone to fill in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::analyze::{self, Plan};
use crate::outcome::{Verdict, stop};
use crate::proof;
use crate::unit::{self, Contract, Function, MANIFEST, Param, Refused, Unit};
use crate::util;

/// What a build and a gate leave in a unit: outputs, and results that hold this machine's paths.
const GITIGNORE: &str = "/bazel-*\n/build/\n/rattle-state.json\n/gate-history.jsonl\n/proof-evidence.json\n/MODULE.bazel.lock\n/.rattle-anything.lock\n";

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The unit's folder. Beside the source, in `rattle-anything/`, when not named.
    pub out: Option<PathBuf>,
    pub crate_name: Option<String>,
    /// Only these functions. All that can cross when empty; a name that can't is then an error.
    pub only: Vec<String>,
    /// Lay the unit out for proofs, or not. Decided by its functions when not said.
    pub prove: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Scaffolded {
    pub dir: PathBuf,
    pub crate_name: String,
    pub proofs: bool,
    pub functions: Vec<String>,
    pub refused: Vec<Refused>,
    /// The file to write the port in.
    pub port: PathBuf,
    /// As shell commands.
    #[serde(skip)]
    pub next: Vec<String>,
    /// Non-fatal warnings about the generated scaffold (e.g. `--prove` on replay-only functions).
    #[serde(skip)]
    pub warnings: Vec<String>,
}

/// A name for a crate: the text made into one plain name, with `_rt` after it.
pub fn crate_name(from: &str) -> String {
    let mut name: String = from
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name.insert(0, '_');
    }
    name + "_rt"
}

pub fn scaffold(source: &Path, options: &Options) -> Result<Scaffolded> {
    let source = source.canonicalize().map_err(|e| {
        let message = format!("no file {}: {e}", source.display());
        stop(Verdict::Failed, "not_found", message)
    })?;
    let (language, found) = analyze::file(&source)?;
    let mut functions = Vec::new();
    let mut refused = Vec::new();
    let mut plans = Vec::new();
    for name in &options.only {
        if !found.iter().any(|f| &f.name == name) {
            let message = format!("{} has no function `{name}`", source.display());
            return Err(stop(Verdict::Failed, "invalid_arguments", message));
        }
    }
    for f in found {
        if !options.only.is_empty() && !options.only.contains(&f.name) {
            continue;
        }
        match (f.signature, f.reason) {
            (Some(s), None) => {
                plans.push(f.plan);
                functions.push(Function {
                    name: f.name,
                    returns: s.returns,
                    params: s
                        .params
                        .into_iter()
                        .map(|p| Param {
                            name: p.name,
                            ty: p.ty,
                        })
                        .collect(),
                });
            }
            (_, reason) => refused.push(Refused {
                name: f.name,
                reason: reason.unwrap_or_default(),
            }),
        }
    }
    if functions.is_empty() || (!options.only.is_empty() && !refused.is_empty()) {
        let reasons: Vec<_> = refused
            .iter()
            .map(|r| format!("{}: {}", r.name, r.reason))
            .collect();
        let message = format!(
            "cannot move {} to Rattle: {}",
            source.display(),
            if reasons.is_empty() {
                "it has no functions that others can call".to_string()
            } else {
                reasons.join("; ")
            }
        );
        return Err(stop(Verdict::Unsupported, "unsupported_function", message));
    }
    let proofs = options
        .prove
        .unwrap_or_else(|| plans.iter().all(|p| *p == Plan::Prove));
    let warnings: Vec<String> = if options.prove == Some(true) {
        functions
            .iter()
            .zip(plans.iter())
            .filter(|(_, plan)| **plan != Plan::Prove)
            .map(|(f, _)| {
                format!(
                    "`{}` is classified as replay-only; requesting proofs (`--prove` / `prove: true`) only lays out the scaffold and proves nothing (a gate requiring proofs will still fail until a contract is proved)",
                    f.name
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let name = match (&options.crate_name, &options.only[..]) {
        (Some(name), _) => name.clone(),
        (None, [one]) => crate_name(one),
        (None, _) => crate_name(&source.file_stem().unwrap_or_default().to_string_lossy()),
    };
    if !analyze::is_name(&name) {
        let message = format!("`{name}` cannot name a Rattle crate");
        return Err(stop(Verdict::Failed, "invalid_arguments", message));
    }
    let parent = source.parent().unwrap_or(Path::new("/"));
    let out = match &options.out {
        Some(out) => std::path::absolute(out)?,
        None => parent.join("rattle-anything").join(&name),
    };
    // Also a folder that nobody named can be a link.
    crate::job::allowed(&out)?;
    let staging = Staging::new(&out)?;
    // Through links, the way back to the source would count the wrong folders.
    let dir = staging.home.join(out.file_name().unwrap_or_default());
    let unit = Unit {
        schema: unit::SCHEMA.to_string(),
        crate_name: name.clone(),
        source: util::relative(&dir, &source).context("the source and the unit share no folder")?,
        language,
        driver_protocol: unit::DRIVER_PROTOCOL.to_string(),
        contracts: proofs.then(|| {
            let empty = |f: &Function| (f.name.clone(), Contract::default());
            functions.iter().map(empty).collect::<BTreeMap<_, _>>()
        }),
        functions,
        refused: refused.clone(),
    };
    let mut files = generated(&unit);
    let port = port_file(&unit);
    files.insert(port.to_string(), port_text(&unit));
    files.insert(
        MANIFEST.to_string(),
        serde_json::to_string_pretty(&unit)? + "\n",
    );
    files.insert(".gitignore".to_string(), GITIGNORE.to_string());
    if proofs {
        files.insert(
            "port/proofs/Lib.antt".to_string(),
            proof::PROOFS.to_string(),
        );
        files.insert("MODULE.bazel".to_string(), proof::MODULE_BAZEL.to_string());
    }
    for (rel, text) in &files {
        write(&staging.dir, rel, text)?;
    }
    staging.commit()?;

    let shown = util::shell(&out);
    let mut next = vec![
        format!("rattle-anything record {shown}"),
        format!("write the port in {}", out.join(port).display()),
    ];
    if proofs {
        next.push(format!(
            "write each function's contract in {MANIFEST} there, then rattle-anything refresh {shown}"
        ));
        next.push(format!("rattle-anything gate {shown}"));
    } else {
        next.push(format!("rattle-anything gate --no-proof {shown}"));
    }
    Ok(Scaffolded {
        port: out.join(port),
        dir: out,
        crate_name: name,
        proofs,
        functions: unit.functions.into_iter().map(|f| f.name).collect(),
        refused,
        next,
        warnings,
    })
}

pub fn port_file(unit: &Unit) -> &'static str {
    if unit.is_bound() {
        "port/src/lib.rt"
    } else {
        "src/port.rt"
    }
}

/// Every file that follows from the manifest.
pub fn generated(unit: &Unit) -> BTreeMap<String, String> {
    if unit.is_bound() {
        return proof::generated_files(unit);
    }
    let main = crate::driver::main_rs(unit, "port", "mod port;\n\n");
    BTreeMap::from([("src/main.rs".to_string(), main)])
}

/// Writes the generated files again, and removes what an earlier contract generated.
pub fn refresh(dir: &Path) -> Result<Vec<String>> {
    let unit = Unit::load(dir)?;
    if unit.is_bound() {
        for part in ["contract", "driver", "probe"] {
            let old = dir.join(part);
            match std::fs::symlink_metadata(&old) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(stop(
                        Verdict::Failed,
                        "outside_roots",
                        format!(
                            "{} is a symbolic link; a unit holds only folders",
                            old.display()
                        ),
                    ));
                }
                Ok(meta) if meta.is_dir() => {
                    std::fs::remove_dir_all(&old)
                        .with_context(|| format!("removing {}", old.display()))?;
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("checking {}", old.display())),
            }
        }
    }
    let files = generated(&unit);
    for (rel, text) in &files {
        write(dir, rel, text)?;
    }
    Ok(files.into_keys().collect())
}

/// What stands in a port where nobody has written `function` yet.
pub fn unported(function: &str) -> String {
    format!("panic!(\"{function} is not ported\")")
}

/// An unported function panics, which can be neither replayed nor proved.
fn port_text(unit: &Unit) -> String {
    let (head, total) = if unit.is_bound() {
        (
            format!(
                "//! The implementation of `{}`: the only code here that a person or an agent writes.\n\
                 //!\n\
                 //! It is plain Rattle, so overflow and indexing are proof goals. Give each function\n\
                 //! `ensures` clauses that imply its contract in rattle-anything.json; `contract/` checks\n\
                 //! that they do. Definitions go in `specs/`, and proofs in `proofs/`.\n",
                unit.source
            ),
            "#[total]\n",
        )
    } else {
        (
            format!(
                "//! The implementation of `{}`: the only code here that a person or an agent writes.\n\
                 //!\n\
                 //! It is in Rattle's Rust dialect, where an overflow or a bad index panics. Nothing here is\n\
                 //! proved.\n",
                unit.source
            ),
            "",
        )
    };
    let mut out = head;
    for f in &unit.functions {
        out.push_str(&format!(
            "\n{total}pub fn {}({}) -> {} {{\n    {}\n}}\n",
            f.name,
            proof::params(f),
            f.returns.rattle(),
            unported(&f.name)
        ));
    }
    out
}

fn write(root: &Path, rel: &str, text: &str) -> Result<()> {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    util::write_atomic(&path, text.as_bytes())
}

/// A folder beside the unit's, which takes its name once everything is in it. Dropped before that,
/// it leaves nothing behind.
struct Staging {
    dir: PathBuf,
    home: PathBuf,
    out: PathBuf,
    committed: bool,
}

impl Staging {
    fn new(out: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let empty = |dir: &Path| std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none());
        if out.symlink_metadata().is_ok() && !empty(out) {
            let message = format!(
                "{} exists and is no empty folder; a new unit replaces nothing",
                out.display()
            );
            return Err(stop(Verdict::Failed, "already_exists", message));
        }
        let name = out
            .file_name()
            .context("the unit needs a folder of its own")?;
        let parent = out.parent().unwrap_or(Path::new("/"));
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
        let home = parent.canonicalize()?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = home.join(format!(
            ".{}.tmp-{}-{n}",
            name.to_string_lossy(),
            std::process::id()
        ));
        std::fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
        Ok(Staging {
            dir,
            home,
            out: out.to_path_buf(),
            committed: false,
        })
    }

    fn commit(mut self) -> Result<()> {
        if self.out.is_dir() {
            // Only an empty folder can be removed this way.
            std::fs::remove_dir(&self.out)
                .with_context(|| format!("replacing {}", self.out.display()))?;
        }
        std::fs::rename(&self.dir, &self.out)
            .with_context(|| format!("writing {}", self.out.display()))?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_names_are_plain_names() {
        for (from, expected) in [("util", "util_rt"), ("a-b.c", "a_b_c_rt"), ("0x", "_0x_rt")] {
            let name = crate_name(from);
            assert_eq!(name, expected);
            assert!(analyze::is_name(&name), "{name}");
        }
    }

    #[test]
    fn a_folder_that_was_not_finished_is_removed() {
        let root =
            std::env::temp_dir().join(format!("rattle-anything-staging-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let staging = Staging::new(&root.join("unit")).unwrap();
        std::fs::write(staging.dir.join("a"), "a").unwrap();
        drop(staging);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        std::fs::write(root.join("unit"), "a file").unwrap();
        assert!(Staging::new(&root.join("unit")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
