//! A unit: the functions of one source file that move together, as `rattle-anything.json` in the
//! unit's folder describes them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::analyze::{Constants, Language};
use crate::inputs::Wanted;
use crate::outcome::{Verdict, stop};
use crate::types::Type;

pub const MANIFEST: &str = "rattle-anything.json";
/// Dedicated lockfile kept beside the manifest so atomic replacements of the manifest never split locks.
pub const LOCK_FILE: &str = ".rattle-anything.lock";
pub const SCHEMA: &str = "rattle-anything/unit@1";
/// How the driver talks: one line for each call, `<fn>\t<arg>...`, and one line back.
pub const DRIVER_PROTOCOL: &str = "rattle-anything/driver@1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub returns: Type,
}

/// One named `ensures` clause, an AnTT proposition over the parameters and `result`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Clause {
    pub name: String,
    pub clause: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Contract {
    #[serde(default)]
    pub ensures: Vec<Clause>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Refused {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub schema: String,
    pub crate_name: String,
    /// The original, seen from the unit's folder.
    pub source: String,
    pub language: Language,
    pub driver_protocol: String,
    pub functions: Vec<Function>,
    /// Functions that were asked for and can't cross.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refused>,
    /// A unit with contracts is laid out so that its proofs are about the program that runs. One
    /// without them is compiled and replayed, and never passes for proved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contracts: Option<BTreeMap<String, Contract>>,
}

impl Unit {
    pub fn load(dir: &Path) -> Result<Unit> {
        crate::job::unlinked(dir)?;
        let path = dir.join(MANIFEST);
        let text = std::fs::read_to_string(&path).map_err(|e| {
            let message = format!(
                "no unit in {}: cannot read {MANIFEST} (`rattle-anything new` makes one): {e}",
                dir.display()
            );
            stop(Verdict::Failed, "no_unit", message)
        })?;
        let unit: Unit =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        if unit.schema != SCHEMA || unit.driver_protocol != DRIVER_PROTOCOL {
            bail!(
                "{} has schema {} and protocol {}; this version reads {SCHEMA} and {DRIVER_PROTOCOL}",
                path.display(),
                unit.schema,
                unit.driver_protocol
            );
        }
        // These become paths, Bazel targets and code.
        let names = unit.functions.iter().map(|f| &f.name);
        let params = unit
            .functions
            .iter()
            .flat_map(|f| f.params.iter().map(|p| &p.name));
        for name in [&unit.crate_name].into_iter().chain(names).chain(params) {
            if !crate::analyze::is_name(name) {
                bail!("{}: `{name}` is not a plain name", path.display());
            }
        }
        Ok(unit)
    }

    /// Its proofs can be about the program that runs.
    pub fn is_bound(&self) -> bool {
        self.contracts.is_some()
    }

    pub fn contract(&self, function: &str) -> Option<&Contract> {
        self.contracts.as_ref()?.get(function)
    }

    pub fn source_path(&self, dir: &Path) -> Result<PathBuf> {
        let path = dir.join(&self.source);
        // The manifest comes from the project, and may name anything.
        crate::job::allowed(&path)?;
        path.canonicalize()
            .with_context(|| format!("the original, {}, is not there", path.display()))
    }

    /// What the input generator needs: the port's types, and the constants of the original.
    pub fn wanted(&self, dir: &Path) -> Result<Vec<Wanted<'_>>> {
        let (_, found) = crate::analyze::file(&self.source_path(dir)?)?;
        self.functions
            .iter()
            .map(|f| {
                let now = found.iter().find(|n| n.name == f.name);
                let same = now.and_then(|n| n.signature.as_ref()).is_some_and(|s| {
                    s.returns == f.returns
                        && s.params.iter().map(|p| &p.ty).eq(f.params.iter().map(|p| &p.ty))
                });
                if !same {
                    bail!(
                        "`{}` has another signature in {} than in this unit, or is gone; make the unit again",
                        f.name,
                        self.source
                    );
                }
                Ok(Wanted {
                    name: &f.name,
                    params: f.params.iter().map(|p| p.ty.clone()).collect(),
                    constants: now.map_or_else(Constants::default, |n| n.constants.clone()),
                })
            })
            .collect()
    }
}
