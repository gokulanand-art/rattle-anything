//! Reads source files and says which functions can move to Rattle, which only as far as a replay,
//! and which have to stay, each with the reason. Nothing here runs the code that it reads.

mod python;
mod typescript;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::outcome::{Verdict, class, stop};
use crate::types::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Python,
    TypeScript,
}

impl Language {
    /// By the file's name. A declaration file holds no code.
    pub fn of(path: &Path) -> Option<Language> {
        let name = path.file_name()?.to_str()?;
        if [".d.ts", ".d.mts", ".d.cts"]
            .iter()
            .any(|e| name.ends_with(e))
        {
            return None;
        }
        match path.extension()?.to_str()? {
            "py" => Some(Language::Python),
            "ts" | "mts" | "js" | "mjs" => Some(Language::TypeScript),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
}

#[derive(Clone, Debug, Serialize)]
pub struct Signature {
    pub params: Vec<Param>,
    pub returns: Type,
}

/// Where a function can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Plan {
    /// Integers and booleans without a loop: the kind of function that has been proved so far.
    Prove,
    /// Its types can cross, so a port can be compared with the original. No port of this kind has
    /// been proved yet.
    Replay,
    Stay,
}

#[derive(Clone, Debug, Serialize)]
pub struct Function {
    pub name: String,
    pub line: u32,
    pub lines: u32,
    pub plan: Plan,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub signature: Option<Signature>,
    /// Why it stays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub loops: bool,
    /// Constants in the body, which make good inputs.
    #[serde(skip)]
    pub constants: Constants,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Constants {
    #[serde(default)]
    pub ints: Vec<i64>,
    #[serde(default)]
    pub strings: Vec<String>,
}

/// What a language's reader found, before the plan is made.
struct Found {
    name: String,
    line: u32,
    lines: u32,
    signature: Result<Signature, String>,
    /// Things that a port can't reproduce, such as reading the clock.
    effects: Vec<String>,
    loops: bool,
    constants: Constants,
}

impl From<Found> for Function {
    fn from(f: Found) -> Function {
        let (signature, mut reason) = match f.signature {
            Ok(signature) => (Some(signature), None),
            Err(reason) => (None, Some(reason)),
        };
        if reason.is_none() && !f.effects.is_empty() {
            reason = Some(format!("it {}", f.effects.join(", ")));
        }
        if reason.is_none() && !is_name(&f.name) {
            reason = Some(format!("`{}` is no name that Rattle code can use", f.name));
        }
        let bad = signature
            .iter()
            .flat_map(|s| &s.params)
            .find(|p| !is_name(&p.name));
        if let (None, Some(p)) = (&reason, bad) {
            reason = Some(format!(
                "parameter `{}` has no name that Rattle code can use",
                p.name
            ));
        }
        let provable = |t: &Type| matches!(t, Type::Int | Type::Bool);
        let plan = match (&reason, &signature) {
            (None, Some(s))
                if !f.loops
                    && !s.params.is_empty()
                    && provable(&s.returns)
                    && s.params.iter().all(|p| provable(&p.ty)) =>
            {
                Plan::Prove
            }
            (None, Some(_)) => Plan::Replay,
            _ => Plan::Stay,
        };
        Function {
            name: f.name,
            line: f.line,
            lines: f.lines,
            plan,
            signature,
            reason,
            loops: f.loops,
            constants: f.constants,
        }
    }
}

/// A plain identifier that is no keyword of Rattle's Rust dialect.
pub fn is_name(name: &str) -> bool {
    const KEYWORDS: [&str; 63] = [
        "abstract",
        "as",
        "async",
        "await",
        "become",
        "bool",
        "box",
        "break",
        "const",
        "continue",
        "crate",
        "decreases",
        "do",
        "dyn",
        "else",
        "ensures",
        "enum",
        "extern",
        "f64",
        "false",
        "final",
        "fn",
        "for",
        "gen",
        "i64",
        "if",
        "impl",
        "in",
        "invariant",
        "let",
        "loop",
        "macro",
        "match",
        "mod",
        "move",
        "mut",
        "Option",
        "override",
        "priv",
        "pub",
        "ref",
        "requires",
        "result",
        "Result",
        "return",
        "self",
        "Self",
        "static",
        "str",
        "String",
        "struct",
        "super",
        "trait",
        "true",
        "try",
        "type",
        "typeof",
        "unsafe",
        "unsized",
        "use",
        "Vec",
        "virtual",
        "where",
    ];
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name != "_"
        && !KEYWORDS.contains(&name)
        && !["while", "yield"].contains(&name)
}

#[derive(Clone, Debug, Serialize)]
pub struct Source {
    pub file: String,
    pub language: Language,
    pub functions: Vec<Function>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub root: PathBuf,
    pub files: Vec<Source>,
    /// Files that could not be read. They may hold functions that this report doesn't name.
    pub unread: Vec<Unread>,
    pub totals: Totals,
}

#[derive(Debug, Serialize)]
pub struct Unread {
    pub file: String,
    pub reason: String,
    /// The machine lacks what reads it.
    pub blocked: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Totals {
    pub prove: usize,
    pub replay: usize,
    pub stay: usize,
}

/// The functions of one file.
pub fn file(path: &Path) -> Result<(Language, Vec<Function>)> {
    let Some(language) = Language::of(path) else {
        let message = format!(
            "{} is neither Python nor TypeScript or JavaScript",
            path.display()
        );
        return Err(stop(Verdict::Unsupported, "unsupported_language", message));
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let found = match language {
        Language::Python => python::read(&text),
        Language::TypeScript => typescript::read(path, &text),
    }
    .with_context(|| format!("reading {}", path.display()))?;
    Ok((language, found.into_iter().map(Function::from).collect()))
}

/// Every source file under `path`, or that one file.
pub fn report(path: &Path) -> Result<Report> {
    let meta = std::fs::metadata(path).map_err(|e| {
        let message = format!("no file or folder {}: {e}", path.display());
        stop(Verdict::Failed, "not_found", message)
    })?;
    // A folder may hold other files. A file that someone names should be one to read.
    if !meta.is_dir() && Language::of(path).is_none() {
        file(path)?;
    }
    let (root, paths) = if meta.is_dir() {
        let mut paths = Vec::new();
        walk(path, &mut paths)?;
        paths.sort();
        (path.to_path_buf(), paths)
    } else {
        // The parent of a bare name is there, and empty. No folder can be opened by that.
        let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
        let root = folder.unwrap_or(Path::new(".")).to_path_buf();
        (root, vec![path.to_path_buf()])
    };
    let mut report = Report {
        schema: "rattle-anything/analysis@1",
        root,
        files: Vec::new(),
        unread: Vec::new(),
        totals: Totals::default(),
    };
    for path in paths {
        crate::job::check()?;
        let name = path.strip_prefix(&report.root).unwrap_or(&path);
        let name = name.to_string_lossy().into_owned();
        match file(&path) {
            Ok((language, functions)) => {
                for f in &functions {
                    *match f.plan {
                        Plan::Prove => &mut report.totals.prove,
                        Plan::Replay => &mut report.totals.replay,
                        Plan::Stay => &mut report.totals.stay,
                    } += 1;
                }
                if !functions.is_empty() {
                    report.files.push(Source {
                        file: name,
                        language,
                        functions,
                    });
                }
            }
            Err(e) => report.unread.push(Unread {
                file: name,
                reason: format!("{:#}", e.root_cause()),
                blocked: class(&e).0 == Verdict::Blocked,
            }),
        }
    }
    Ok(report)
}

/// Folders that hold other people's code or build output.
const SKIPPED: [&str; 6] = [
    "node_modules",
    "target",
    "venv",
    "__pycache__",
    "site-packages",
    "rattle-anything",
];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Not through links: they can lead out of the folder, or around in a circle.
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if !name.starts_with('.')
                && !name.starts_with("bazel-")
                && !SKIPPED.contains(&name.as_ref())
            {
                walk(&entry.path(), out)?;
            }
        } else if kind.is_file() && Language::of(&entry.path()).is_some() {
            out.push(entry.path());
        }
    }
    Ok(())
}

pub fn text(report: &Report) -> String {
    let mut out = String::new();
    for source in &report.files {
        out.push_str(&format!("{}\n", source.file));
        for f in &source.functions {
            let what = match (&f.signature, &f.reason) {
                (_, Some(reason)) => reason.clone(),
                (Some(s), None) => {
                    let params: Vec<_> = s.params.iter().map(|p| p.ty.protocol()).collect();
                    format!("({}) -> {}", params.join(", "), s.returns.protocol())
                }
                (None, None) => String::new(),
            };
            let plan = match f.plan {
                Plan::Prove => "prove",
                Plan::Replay => "replay",
                Plan::Stay => "stay",
            };
            out.push_str(&format!("  {plan:7} {}:{}  {what}\n", f.name, f.line));
        }
    }
    for file in &report.unread {
        out.push_str(&format!("{}\n  not read: {}\n", file.file, file.reason));
    }
    let t = &report.totals;
    out.push_str(&format!(
        "\n{} could be proved (integers and booleans, no loop), {} can be replayed only, {} stay\n",
        t.prove, t.replay, t.stay
    ));
    if !report.unread.is_empty() {
        out.push_str(&format!("{} file(s) were not read\n", report.unread.len()));
    }
    out
}
