//! What an agent can read without calling a tool: short guides, and the state of this machine and of each
//! unit, by address. The contents are the answers of the services that the tools call.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::commands::{self, Answer};
use crate::outcome::{Verdict, stop};
use crate::{inspect, job, progress};

const SCHEME: &str = "rattle-anything://";
/// The most units that a list names, and the most folders that are searched for them.
const LISTED: usize = 50;
const SEARCHED: usize = 5_000;

pub const GUIDES: [(&str, &str, &str); 4] = [
    (
        "workflow",
        "The steps from a function to a verified port, and which tool does each",
        include_str!("../docs/guides/workflow.md"),
    ),
    (
        "contracts",
        "How to write a contract that can be proved and says something",
        include_str!("../docs/guides/contracts.md"),
    ),
    (
        "types",
        "Which functions and types can move to Rattle",
        include_str!("../docs/guides/types.md"),
    ),
    (
        "results",
        "What each status means, and why tested is not proved",
        include_str!("../docs/guides/results.md"),
    ),
];

type View = fn(&Path) -> Result<Answer>;

/// What there is about a unit.
const UNIT: [(&str, &str, View); 6] = [
    (
        "status",
        "How far the unit is, its blockers, and whether its last gate is about the current code",
        commands::status,
    ),
    (
        "files",
        "The unit's functions beside their originals, its files with their digests, and the port",
        |p| inspect::unit(p, &[]),
    ),
    (
        "contracts",
        "What each contract says, and what is wrong or missing on its face",
        |p| inspect::contracts(p, None),
    ),
    (
        "recording",
        "What the recorded cases cover, and what was never tried",
        |p| inspect::recorded(p, 3),
    ),
    (
        "evidence",
        "The saved proof and gate, held against the files as they are now",
        inspect::evidence,
    ),
    ("history", "The unit's gates of the past", |p| {
        inspect::history(p, 50)
    }),
];

/// What there is about a project folder.
const PROJECT: [(&str, &str, View); 2] = [
    (
        "status",
        "Every unit below the folder: stage, blockers, last gate",
        commands::status,
    ),
    (
        "report",
        "The state of every unit as Markdown, for a person who reviews a migration",
        |p| inspect::report(p, None),
    ),
];

pub struct Listed {
    pub uri: String,
    pub name: String,
    pub description: &'static str,
    pub mime_type: &'static str,
}

/// A path as one part of an address.
fn encoded(path: &Path) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    let text = path.to_string_lossy();
    text.bytes()
        .map(|b| {
            if plain(b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn decoded(text: &str) -> Option<PathBuf> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let two = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&two).ok()?, 16).ok()?
        } else {
            b
        });
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

fn address(kind: &str, path: &Path, view: &str) -> String {
    format!("{SCHEME}{kind}/{}/{view}", encoded(path))
}

pub fn list() -> Result<Vec<Listed>> {
    let mut out: Vec<Listed> = GUIDES
        .iter()
        .map(|(name, description, _)| Listed {
            uri: format!("{SCHEME}guide/{name}"),
            name: format!("guide: {name}"),
            description,
            mime_type: "text/markdown",
        })
        .collect();
    out.push(Listed {
        uri: format!("{SCHEME}toolchain"),
        name: "toolchain".to_string(),
        description: "What this machine has for compiling, recording and proving",
        mime_type: "application/json",
    });
    let mut folders = SEARCHED;
    let mut left = LISTED;
    for root in job::roots().iter().flat_map(|roots| roots.iter()) {
        // A folder that cannot be read is no reason to hide the others.
        let units = match progress::units_among(root, &mut folders) {
            Ok(units) => units,
            Err(e) => {
                job::check()?;
                let _ = e;
                continue;
            }
        };
        if units.is_empty() {
            continue;
        }
        out.extend(PROJECT.iter().map(|(view, description, _)| Listed {
            uri: address("project", root, view),
            name: format!("project {view}: {}", root.display()),
            description,
            mime_type: if *view == "report" {
                "text/markdown"
            } else {
                "application/json"
            },
        }));
        for unit in units.iter().take(left) {
            let shown = unit
                .strip_prefix(root)
                .ok()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(unit);
            out.extend(UNIT.iter().map(|(view, description, _)| Listed {
                uri: address("unit", unit, view),
                name: format!("{view}: {}", shown.display()),
                description,
                mime_type: "application/json",
            }));
        }
        left = left.saturating_sub(units.len());
    }
    Ok(out)
}

/// Addresses with a place for a folder's path, percent-encoded.
pub fn templates() -> Vec<Listed> {
    let of = |kind: &str, (view, description, _): &(&str, &'static str, View)| Listed {
        uri: format!("{SCHEME}{kind}/{{path}}/{view}"),
        name: format!("{kind} {view}"),
        description,
        mime_type: if *view == "report" {
            "text/markdown"
        } else {
            "application/json"
        },
    };
    let mut out: Vec<Listed> = UNIT.iter().map(|v| of("unit", v)).collect();
    out.extend(PROJECT.iter().map(|v| of("project", v)));
    out
}

pub enum Content {
    Markdown(String),
    /// The answer of a service, or why it gave none.
    Answer(Box<Result<Answer>>),
}

/// What is at `uri`; `None` when nothing can be.
pub fn read(uri: &str) -> Option<Content> {
    let rest = uri.strip_prefix(SCHEME)?;
    if rest == "toolchain" {
        return Some(Content::Answer(Box::new(commands::doctor())));
    }
    if let Some(name) = rest.strip_prefix("guide/") {
        let (_, _, text) = GUIDES.iter().find(|(n, _, _)| *n == name)?;
        return Some(Content::Markdown((*text).to_string()));
    }
    let mut parts = rest.split('/');
    let (kind, path, view) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let views: &[(&str, &str, View)] = match kind {
        "unit" => &UNIT,
        "project" => &PROJECT,
        _ => return None,
    };
    let (_, _, answer) = views.iter().find(|(name, _, _)| *name == view)?;
    let path = decoded(path)?;
    if !path.is_absolute() {
        let error = stop(
            Verdict::Failed,
            "not_found",
            format!("{} is no full path", path.display()),
        );
        return Some(Content::Answer(Box::new(Err(error))));
    }
    if let Err(e) = job::allowed(&path) {
        return Some(Content::Answer(Box::new(Err(e))));
    }
    if kind == "unit"
        && let Err(e) = crate::unit::Unit::load(&path).map(|_| ())
    {
        return Some(Content::Answer(Box::new(Err(e))));
    }
    Some(match (answer(&path), view) {
        (Ok(answer), "report") => Content::Markdown(answer.text),
        (answer, _) => Content::Answer(Box::new(answer)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_survives_its_address() {
        for path in ["/a/b_rt", "/a b/ü%2F/100%", "/"] {
            assert_eq!(
                decoded(&encoded(Path::new(path))),
                Some(PathBuf::from(path))
            );
            assert!(!encoded(Path::new(path)).contains('/'));
        }
        for bad in ["%", "%2", "%zz", "%ff"] {
            assert_eq!(decoded(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_known_addresses_hold_something() {
        for (name, _, text) in GUIDES {
            assert!(
                matches!(read(&format!("{SCHEME}guide/{name}")), Some(Content::Markdown(t)) if t == text)
            );
        }
        for bad in [
            "guide/../x",
            "guide/nope",
            "unit/%2Fa/nope",
            "unit/%2Fa",
            "unit/%2Fa/status/x",
            "other/%2Fa/status",
            "",
        ] {
            assert!(read(&format!("{SCHEME}{bad}")).is_none(), "{bad}");
        }
        assert!(read("file:///etc/passwd").is_none());
    }

    /// The guides tell agents to call tools, which have to be there.
    #[test]
    fn the_guides_name_tools_that_exist() {
        let names = crate::mcp::tool_names();
        for (guide, _, text) in GUIDES {
            for word in text.split('`').skip(1).step_by(2) {
                let like_a_tool =
                    word.contains('_') && word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
                assert!(
                    !like_a_tool || word == "complete_verified" || names.contains(&word),
                    "{guide}: {word}"
                );
            }
        }
    }
}
