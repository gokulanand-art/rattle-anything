//! What a migration of a file or folder would take: the units to make, what has to stay, and what is
//! not settled. It writes nothing and translates nothing.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;
use serde_json::json;

use crate::analyze::{self, Language, Plan, Report};
use crate::outcome::Next;
use crate::toolchain::Toolchain;
use crate::unit::{self, Unit};
use crate::{original, progress, proof, scaffold};

#[derive(Debug, Serialize)]
pub struct Moved {
    pub name: String,
    pub line: u32,
    /// The function to write, without its body.
    pub rattle: String,
}

#[derive(Debug, Serialize)]
pub struct Proposed {
    pub source: PathBuf,
    pub language: Language,
    pub name: String,
    pub out: PathBuf,
    /// A proof of these functions is possible in shape. Nobody has tried it.
    pub proofs: bool,
    pub functions: Vec<Moved>,
}

#[derive(Debug, Serialize)]
pub struct Existing {
    pub unit: PathBuf,
    pub source: PathBuf,
    pub functions: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Stays {
    pub file: String,
    pub function: String,
    pub line: u32,
    pub reason: String,
}

/// Something that has to be settled by someone before the plan can be carried out.
#[derive(Debug, Serialize)]
pub struct Requirement {
    /// `port`, `contract`, `runtime` or `toolchain`.
    pub kind: &'static str,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct Migration {
    pub schema: &'static str,
    pub root: PathBuf,
    pub automatic_translation: bool,
    pub units: Vec<Proposed>,
    pub existing: Vec<Existing>,
    pub unsupported: Vec<Stays>,
    pub unread: Vec<analyze::Unread>,
    pub requirements: Vec<Requirement>,
}

fn rattle(f: &analyze::Function) -> Option<String> {
    let s = f.signature.as_ref()?;
    let f = unit::Function {
        name: f.name.clone(),
        params: s
            .params
            .iter()
            .map(|p| unit::Param {
                name: p.name.clone(),
                ty: p.ty.clone(),
            })
            .collect(),
        returns: s.returns.clone(),
    };
    Some(format!(
        "pub fn {}({}) -> {}",
        f.name,
        proof::params(&f),
        f.returns.rattle()
    ))
}

/// Units that exist under the folder, with the functions that they hold.
fn existing(root: &Path) -> Result<Vec<Existing>> {
    let mut out = Vec::new();
    for dir in progress::units(root)? {
        if let Ok(unit) = Unit::load(&dir)
            && let Ok(source) = unit.source_path(&dir)
        {
            out.push(Existing {
                source,
                functions: unit.functions.into_iter().map(|f| f.name).collect(),
                unit: dir,
            });
        }
    }
    Ok(out)
}

pub fn migration(report: Report, tc: &Toolchain) -> Result<Migration> {
    let root = report.root.canonicalize()?;
    let existing = existing(&root)?;
    let mut taken: BTreeSet<PathBuf> = existing.iter().map(|e| e.unit.clone()).collect();
    let (mut units, mut unsupported) = (Vec::new(), Vec::new());
    for file in &report.files {
        let source = root.join(&file.file);
        let held = |name: &str| {
            let mut same = existing.iter().filter(|e| e.source == source);
            same.any(|e| e.functions.iter().any(|f| f == name))
        };
        for f in file.functions.iter().filter(|f| f.plan == Plan::Stay) {
            unsupported.push(Stays {
                file: file.file.clone(),
                function: f.name.clone(),
                line: f.line,
                reason: f.reason.clone().unwrap_or_default(),
            });
        }
        // Functions of one unit are proved together or not at all.
        for plan in [Plan::Prove, Plan::Replay] {
            let functions: Vec<_> = file
                .functions
                .iter()
                .filter(|f| f.plan == plan && !held(&f.name))
                .filter_map(|f| {
                    Some(Moved {
                        name: f.name.clone(),
                        line: f.line,
                        rattle: rattle(f)?,
                    })
                })
                .collect();
            let base = match &functions[..] {
                [] => continue,
                [one] => one.name.clone(),
                _ => {
                    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
                    let kind = if plan == Plan::Prove {
                        "proved"
                    } else {
                        "replayed"
                    };
                    format!("{stem}_{kind}")
                }
            };
            let folder = source.parent().unwrap_or(&root).join("rattle-anything");
            let (name, out) = (1..)
                .map(|n| match n {
                    1 => scaffold::crate_name(&base),
                    n => scaffold::crate_name(&format!("{base}_{n}")),
                })
                .map(|name| (name.clone(), folder.join(name)))
                .find(|(_, out)| !out.exists() && taken.insert(out.clone()))
                .unwrap_or_default();
            units.push(Proposed {
                source: source.clone(),
                language: file.language,
                name,
                out,
                proofs: plan == Plan::Prove,
                functions,
            });
        }
    }
    let requirements = requirements(&units, tc);
    Ok(Migration {
        schema: "rattle-anything/plan@1",
        root,
        automatic_translation: false,
        units,
        existing,
        unsupported,
        unread: report.unread,
        requirements,
    })
}

fn requirements(units: &[Proposed], tc: &Toolchain) -> Vec<Requirement> {
    let mut out = Vec::new();
    let mut need = |kind, detail: String| out.push(Requirement { kind, detail });
    let names = |proofs: bool| -> String {
        let functions = units
            .iter()
            .filter(|u| u.proofs || !proofs)
            .flat_map(|u| u.functions.iter().map(|f| f.name.as_str()));
        functions.collect::<Vec<_>>().join(", ")
    };
    if !units.is_empty() {
        need(
            "port",
            format!(
                "someone writes the Rattle code of: {}. There is no automatic translation",
                names(false)
            ),
        );
    }
    if units.iter().any(|u| u.proofs) {
        need(
            "contract",
            format!(
                "someone states, and a person reads, a contract for: {}",
                names(true)
            ),
        );
    }
    for language in [Language::Python, Language::TypeScript] {
        if units.iter().any(|u| u.language == language)
            && let Err(e) = original::runtime(language)
        {
            need("runtime", format!("{e:#}"));
        }
    }
    if !units.is_empty() {
        for fix in tc.missing_fixes() {
            need("toolchain", fix);
        }
        if tc.core.is_none() {
            need(
                "toolchain",
                "the native core, without which no gate can decide: build native/, then set \
                 RATTLE_ANYTHING_CORE_BIN"
                    .to_string(),
            );
        }
    }
    out
}

impl Migration {
    pub fn next(&self) -> Vec<Next> {
        let make = self.units.iter().map(|u| Next::Run {
            command: "new",
            arguments: json!({
                "source": u.source, "functions": u.functions.iter().map(|f| &f.name).collect::<Vec<_>>(),
                "out": u.out, "name": u.name, "prove": u.proofs,
            }),
            why: if u.proofs {
                "these could be proved".to_string()
            } else {
                "these can be compared with the original, and not proved".to_string()
            },
        });
        make.collect()
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for u in &self.units {
            let kind = if u.proofs {
                "to prove"
            } else {
                "to replay only"
            };
            out.push_str(&format!(
                "{} ({kind}), from {}\n",
                u.name,
                u.source.display()
            ));
            for f in &u.functions {
                out.push_str(&format!("  {}\n", f.rattle));
            }
        }
        for e in &self.existing {
            let functions = e.functions.join(", ");
            out.push_str(&format!("exists: {} with {functions}\n", e.unit.display()));
        }
        for s in &self.unsupported {
            out.push_str(&format!(
                "stays: {} ({}:{}): {}\n",
                s.function, s.file, s.line, s.reason
            ));
        }
        for file in &self.unread {
            out.push_str(&format!("not read: {}: {}\n", file.file, file.reason));
        }
        for r in &self.requirements {
            out.push_str(&format!("needs: {}\n", r.detail));
        }
        out
    }
}
