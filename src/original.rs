//! Runs the original program, in its own runtime.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::analyze::Language;
use crate::process;

const PYTHON: &str = include_str!("runtime/python.py");
const NODE: &str = include_str!("runtime/node.mjs");
/// For all cases of one run.
const LIMIT: Duration = Duration::from_secs(120);

pub struct Answers {
    /// One for each case, in order: `{ok}`, `{error, error_type}` or `{refused}`.
    pub answers: Vec<Value>,
    /// The project's own files that were loaded, by their full paths.
    pub loaded: Vec<String>,
}

pub fn run(language: Language, source: &Path, cases: &[&Value]) -> Result<Answers> {
    run_within(LIMIT, language, source, cases)
}

fn run_within(
    limit: Duration,
    language: Language,
    source: &Path,
    cases: &[&Value],
) -> Result<Answers> {
    let folder = Scratch::new()?;
    let out = folder.0.join("answers.jsonl");
    let mut command = match language {
        Language::Python => {
            let mut c = Command::new("python3");
            c.args(["-c", PYTHON]).env("PYTHONDONTWRITEBYTECODE", "1");
            c
        }
        Language::TypeScript => {
            let mut c = Command::new("node");
            c.args([
                "--disable-warning=ExperimentalWarning",
                "--input-type=module",
                "-e",
                NODE,
                "--",
            ]);
            c
        }
    };
    command
        .arg(source)
        .arg(&out)
        .current_dir(source.parent().unwrap_or(Path::new("/")));
    let input: String = cases.iter().map(|c| format!("{c}\n")).collect();
    let ran = process::output_with_input(&mut command, input.as_bytes(), limit);
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    let parsed_lines: Result<Vec<Value>, _> = text.lines().map(serde_json::from_str).collect();
    let reached = || match cases.get(text.lines().count()) {
        Some(case) if !text.is_empty() => format!(" (it was at {case})"),
        _ => String::new(),
    };
    let ran = ran.with_context(|| format!("running {}{}", source.display(), reached()))?;
    if !ran.success() {
        let error = ran.stderr_text();
        if error.contains("ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX") {
            bail!(
                "{} uses TypeScript that Node can't run by itself, such as an enum",
                source.display()
            );
        }
        bail!(
            "{} ended with {}{}\n{}",
            source.display(),
            ran.status,
            reached(),
            crate::status::tail(error.trim(), 2000)
        );
    }
    if !ran.stdout.is_empty() {
        bail!(
            "{} writes to standard output behind its runtime's back",
            source.display()
        );
    }
    let mut lines = parsed_lines
        .with_context(|| format!("parsing runtime answers for {}", source.display()))?;
    let loaded = lines.pop().unwrap_or_default();
    let loaded: Vec<String> = serde_json::from_value(loaded["loaded"].clone())
        .with_context(|| format!("{} ended before its last case", source.display()))?;
    if lines.len() != cases.len() {
        bail!("{} cases gave {} answers", cases.len(), lines.len());
    }
    Ok(Answers {
        answers: lines,
        loaded,
    })
}

/// The runtime's name and version.
pub fn runtime(language: Language) -> Result<String> {
    let (program, name) = match language {
        Language::Python => ("python3", "Python"),
        Language::TypeScript => ("node", "Node"),
    };
    let out = process::output(
        Command::new(program).arg("--version"),
        Duration::from_secs(20),
    )
    .with_context(|| format!("{name} is needed to run the original"))?;
    let text = out.stdout_text();
    let version = text
        .trim()
        .trim_start_matches("Python ")
        .trim_start_matches('v');
    if !out.success() || !version.starts_with(|c: char| c.is_ascii_digit()) {
        bail!("`{program} --version` gave no version");
    }
    Ok(format!("{name} {version}"))
}

/// A new folder that goes away with this value.
/// The type and its `Drop` are adapted from `src/harness.rs` of Rust Anything, Copyright (c) 2026 Erkam
/// Yaman, MIT License (in licenses/rust-anything/LICENSE-MIT).
pub(crate) struct Scratch(pub(crate) std::path::PathBuf);

impl Scratch {
    pub(crate) fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("rattle-anything-{}-{n}", std::process::id()));
            // Only a folder that is new: one that exists may belong to someone else.
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Scratch(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => {}
                Err(e) => return Err(e).with_context(|| format!("creating {}", dir.display())),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::case;
    use serde_json::json;

    fn ask(name: &str, text: &str, cases: &[Value]) -> Result<Answers> {
        let cases: Vec<&Value> = cases.iter().collect();
        let dir = Scratch::new()?;
        let source = dir.0.join(name);
        std::fs::write(&source, text)?;
        std::fs::write(dir.0.join("helper.py"), "def two(): return 2\n")?;
        std::fs::write(
            dir.0.join("helper.ts"),
            "export const two = (): number => 2\n",
        )?;
        let language = Language::of(&source).context("language")?;
        let mut got = run_within(Duration::from_secs(3), language, &source, &cases)?;
        for file in &mut got.loaded {
            *file = file.rsplit('/').next().unwrap_or_default().to_string();
        }
        Ok(got)
    }

    #[test]
    fn python_answers_errors_and_what_cannot_be_recorded() {
        let text = "import helper\nprint('loading')\ndef f(n):\n    if n == 1: raise KeyError('x')\n    if n == 2: print('hi')\n    if n == 3: return {1}\n    if n == 4: return 2**70\n    if n == 5: return float('nan')\n    return [n, helper.two(), 1.0]\ndef g(xs): xs.append(1)\n";
        let mut cases: Vec<Value> = (0..6).map(|n| case("f", vec![json!(n)])).collect();
        cases.push(case("g", vec![json!([])]));
        let got = ask("string.py", text, &cases).unwrap();
        assert_eq!(got.loaded, ["helper.py", "string.py"]);
        assert_eq!(got.answers[0], json!({"ok": [0, 2, 1.0]}));
        assert_eq!(
            got.answers[1],
            json!({"error": "'x'", "error_type": "KeyError"})
        );
        assert_eq!(got.answers[2], json!({"refused": "it prints"}));
        assert!(got.answers[3]["refused"].as_str().unwrap().contains("set"));
        assert_eq!(
            got.answers[4],
            json!({"ok": {"$int": "1180591620717411303424"}})
        );
        assert_eq!(got.answers[5], json!({"ok": {"$num": "NaN"}}));
        assert_eq!(
            got.answers[6],
            json!({"refused": "it changes its arguments"})
        );
    }

    #[test]
    fn typescript_answers_errors_and_what_cannot_be_recorded() {
        let text = "import { two } from './helper'\nexport function f(n: number): unknown {\n  if (n === 1) throw new RangeError('x')\n  if (n === 2) console.log('hi')\n  if (n === 3) return new Map()\n  if (n === 4) return -0\n  if (n === 5) return '\\ud83d'\n  return [n, two()]\n}\nexport const g = (xs: number[]): number => xs.push(1)\n";
        let mut cases: Vec<Value> = (0..6).map(|n| case("f", vec![json!(n)])).collect();
        cases.push(case("g", vec![json!([])]));
        let got = ask("main.ts", text, &cases).unwrap();
        assert_eq!(got.loaded, ["helper.ts", "main.ts"]);
        assert_eq!(got.answers[0], json!({"ok": [0, 2]}));
        assert_eq!(
            got.answers[1],
            json!({"error": "x", "error_type": "RangeError"})
        );
        assert_eq!(got.answers[2], json!({"refused": "it prints"}));
        assert!(
            got.answers[3]["refused"]
                .as_str()
                .unwrap()
                .contains("object")
        );
        assert_eq!(got.answers[4], json!({"ok": {"$num": "-0"}}));
        assert!(
            got.answers[5]["refused"]
                .as_str()
                .unwrap()
                .contains("surrogate")
        );
        assert_eq!(
            got.answers[6],
            json!({"refused": "it changes its arguments"})
        );
    }

    #[test]
    fn a_case_that_never_ends_is_named() {
        let cases = [case("f", vec![json!(0)]), case("f", vec![json!(1)])];
        let text = "def f(n):\n    while n: pass\n    return n\n";
        let error = format!("{:#}", ask("a.py", text, &cases).err().unwrap());
        assert!(
            error.contains("\"args\":[1]") && error.contains("still running"),
            "{error}"
        );
    }

    #[test]
    fn an_original_that_exits_is_an_error() {
        let cases = [case("f", vec![])];
        for (name, text) in [
            ("a.py", "import os\ndef f(): os._exit(0)\n"),
            ("a.ts", "export function f(): void { process.exit(0) }\n"),
        ] {
            let error = format!("{:#}", ask(name, text, &cases).err().unwrap());
            assert!(error.contains("ended before its last case"), "{error}");
        }
    }
}
