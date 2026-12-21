//! Runs a workload under a language profiler, measures the analyzed functions, and can capture
//! the arguments that the workload passes to a unit's original functions.
//!
//! Measurements are of the original run only. They are not a measurement of a port and promise
//! no speedup: no execution bridge exists yet, so a port cannot be called by a Python or Node
//! program.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};

use crate::analyze::Language;
use crate::original::Scratch;
use crate::outcome::{Verdict, stop};
use crate::process;
use crate::status::tail;

const PROFILER_PY: &str = include_str!("runtime/profile_python.py");
/// A run shorter than this cannot say much about where time goes.
pub const MIN_RUN_MS: f64 = 300.0;
/// A measured function should take at least this share of the run to be called worthwhile.
pub const MIN_SHARE: f64 = 0.05;
/// Upper bounds for shared by the command line and MCP entry points.
pub const MAX_SECONDS: u64 = 600;
pub const MAX_CAPTURE_LIMIT: usize = 5000;
/// Maximum profiler report file size read into memory (64 MiB).
const MAX_PROFILE_BYTES: u64 = 64 * 1024 * 1024;

/// A function of the analyzed project, as the profiler reports it.
#[derive(Clone, Debug)]
pub struct Target {
    /// Full path without links, which the profiler also resolves to.
    pub path: PathBuf,
    pub name: String,
    pub line: u32,
    pub lines: u32,
    pub capture: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Measurement {
    /// Call count when the profiler reports it; CPU sampling does not.
    pub calls: Option<u64>,
    pub self_ms: f64,
    pub inclusive_ms: f64,
    /// Share of the measured run spent in this function including the calls it makes.
    pub share_of_run: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CapturedCall {
    pub function: String,
    pub args: Vec<Value>,
}

#[derive(Debug)]
pub struct Run {
    pub language: Language,
    pub profiler: &'static str,
    pub run_ms: f64,
    pub functions: BTreeMap<(String, String), Measurement>,
    /// Calls to capture targets that the profiler saw, including calls past the capture cap.
    pub capture_seen: usize,
    pub captured: Vec<CapturedCall>,
    pub notes: Vec<String>,
}

/// Which runtime a workload command names, from its program's file name.
pub fn runtime(command: &[String]) -> Option<Language> {
    let first = command.first()?;
    let name = Path::new(first).file_name()?.to_str()?;
    let name = name.trim_end_matches(".exe");
    if name == "python" || name == "py" || name.starts_with("python3") {
        Some(Language::Python)
    } else if name == "node" || name == "nodejs" {
        Some(Language::TypeScript)
    } else {
        None
    }
}

fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn invalid(message: impl Into<String>) -> anyhow::Error {
    stop(Verdict::Failed, "invalid_arguments", message)
}

/// Runs `command` in `cwd` and measures the targets. When `capture_limit` is above zero, target
/// calls carry their arguments into the result. The answers are never taken from here.
pub fn measure(
    language: Language,
    targets: &[Target],
    command: &[String],
    cwd: &Path,
    seconds: u64,
    capture_limit: usize,
) -> Result<Run> {
    if command.is_empty() {
        return Err(invalid("`workload` has to name a program to run"));
    }
    let scratch = Scratch::new()?;
    let out = scratch.0.join("profile");
    std::fs::create_dir_all(&out)?;
    let began = Instant::now();
    let output = match language {
        Language::Python => run_python(
            &scratch.0,
            &out,
            targets,
            command,
            cwd,
            seconds,
            capture_limit,
        )?,
        Language::TypeScript => {
            if capture_limit > 0 {
                return Err(stop(
                    Verdict::Unsupported,
                    "unsupported_language",
                    "workload capture of real calls is implemented for Python only; Node workloads can be profiled",
                ));
            }
            run_node(&out, targets, command, cwd, seconds)?
        }
    };
    let run_ms = began.elapsed().as_secs_f64() * 1000.0;
    if !output.success() {
        let stderr = output.stderr_text();
        let code = output
            .status
            .code()
            .map_or_else(|| "a signal".to_string(), |c| c.to_string());
        let detail = tail(stderr.trim(), 1500);
        let message = format!(
            "the workload exited with {code}{}",
            if detail.is_empty() {
                String::new()
            } else {
                format!(":\n{detail}")
            }
        );
        return Err(stop(Verdict::Failed, "workload_failed", message));
    }
    if language == Language::Python {
        merge_python(&out, run_ms)
    } else {
        merge_node(&out, run_ms)
    }
}

fn run_python(
    scratch: &Path,
    out: &Path,
    targets: &[Target],
    command: &[String],
    cwd: &Path,
    seconds: u64,
    capture_limit: usize,
) -> Result<process::Output> {
    std::fs::write(scratch.join("sitecustomize.py"), PROFILER_PY)?;
    let list: Vec<Value> = targets
        .iter()
        .map(|t| {
            json!({
                "file": t.path, "path": t.path, "name": t.name, "line": t.line,
                "capture": t.capture,
            })
        })
        .collect();
    let mut paths = vec![scratch.to_path_buf()];
    if let Some(existing) = std::env::var_os("PYTHONPATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    let pythonpath = std::env::join_paths(paths)?;
    let mut c = Command::new(&command[0]);
    c.args(&command[1..]);
    c.current_dir(cwd);
    c.env("PYTHONDONTWRITEBYTECODE", "1");
    c.env("PYTHONPATH", pythonpath);
    c.env("RATTLE_ANYTHING_PROFILE_DIR", out);
    c.env("RATTLE_ANYTHING_TARGETS", serde_json::to_string(&list)?);
    c.env("RATTLE_ANYTHING_CAPTURE_LIMIT", capture_limit.to_string());
    process::output(&mut c, Duration::from_secs(seconds))
}

fn run_node(
    out: &Path,
    _targets: &[Target],
    command: &[String],
    cwd: &Path,
    seconds: u64,
) -> Result<process::Output> {
    let mut c = Command::new(&command[0]);
    c.arg("--cpu-prof").arg("--cpu-prof-dir").arg(out);
    c.args(&command[1..]);
    c.current_dir(cwd);
    process::output(&mut c, Duration::from_secs(seconds))
}

fn merge_python(out: &Path, run_ms: f64) -> Result<Run> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(out)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(stop(
            Verdict::Failed,
            "workload_failed",
            "the Python profiler wrote no report; use a Python that loads sitecustomize (not `-I` or `-S`) and check that the command is a Python program",
        ));
    }
    let processes = files.len();
    let (mut stats, mut captured, mut capture_seen) = (BTreeMap::new(), Vec::new(), 0usize);
    for file in files {
        let len = std::fs::metadata(&file)?.len();
        if len > MAX_PROFILE_BYTES {
            return Err(stop(
                Verdict::Failed,
                "workload_failed",
                format!(
                    "profiler report {} is {len} bytes, above the {MAX_PROFILE_BYTES} byte limit",
                    file.display()
                ),
            ));
        }
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
        capture_seen += value["capture_seen"].as_u64().unwrap_or(0) as usize;
        for f in value["functions"].as_array().into_iter().flatten() {
            let key = (
                f["file"].as_str().unwrap_or_default().to_string(),
                f["name"].as_str().unwrap_or_default().to_string(),
            );
            let entry = stats.entry(key).or_insert((0_u64, 0.0_f64, 0.0_f64));
            entry.0 += f["calls"].as_u64().unwrap_or(0);
            entry.1 += f["self_s"].as_f64().unwrap_or(0.0);
            entry.2 += f["inclusive_s"].as_f64().unwrap_or(0.0);
        }
        for c in value["captured"].as_array().into_iter().flatten() {
            if let (Some(function), Some(args)) = (c["fn"].as_str(), c["args"].as_array()) {
                captured.push(CapturedCall {
                    function: function.to_string(),
                    args: args.clone(),
                });
            }
        }
    }
    let run_s = (run_ms / 1000.0).max(f64::MIN_POSITIVE);
    let functions = stats
        .into_iter()
        .map(|(key, (calls, self_s, inclusive_s))| {
            (
                key,
                Measurement {
                    calls: Some(calls),
                    self_ms: round(self_s * 1000.0),
                    inclusive_ms: round(inclusive_s * 1000.0),
                    share_of_run: round(inclusive_s / run_s),
                },
            )
        })
        .collect();
    let mut notes = Vec::new();
    if processes > 1 {
        notes.push(format!(
            "{processes} Python processes reported; their times may overlap"
        ));
    }
    Ok(Run {
        language: Language::Python,
        profiler: "python sys.setprofile",
        run_ms: round(run_ms),
        functions,
        capture_seen,
        captured,
        notes,
    })
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&text[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn file_of(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path = percent_decode(rest.split(['?', '#']).next().unwrap_or(rest));
    let path = PathBuf::from(path);
    path.canonicalize().ok().or(Some(path))
}

fn merge_node(out: &Path, run_ms: f64) -> Result<Run> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(out)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "cpuprofile"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(stop(
            Verdict::Failed,
            "workload_failed",
            "the Node workload wrote no CPU profile; check that the command is a Node program",
        ));
    }
    let (mut stats, mut total_ms) = (BTreeMap::new(), 0.0_f64);
    let mut total_hits = 0.0_f64;
    for file in files {
        let len = std::fs::metadata(&file)?.len();
        if len > MAX_PROFILE_BYTES {
            return Err(stop(
                Verdict::Failed,
                "workload_failed",
                format!(
                    "Node CPU profile {} is {len} bytes, above the {MAX_PROFILE_BYTES} byte limit",
                    file.display()
                ),
            ));
        }
        let profile: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
        let elapsed_ms = (profile["endTime"].as_f64().unwrap_or_default()
            - profile["startTime"].as_f64().unwrap_or_default())
            / 1000.0;
        total_ms += elapsed_ms.max(0.0);
        let Some(nodes) = profile["nodes"].as_array() else {
            continue;
        };
        let mut by_id: BTreeMap<i64, &Value> = BTreeMap::new();
        for node in nodes {
            if let Some(id) = node["id"].as_i64() {
                by_id.insert(id, node);
            }
        }
        let self_hits = |node: &Value| node["hitCount"].as_f64().unwrap_or(0.0);
        let hits: f64 = nodes.iter().map(self_hits).sum();
        if hits <= 0.0 {
            continue;
        }
        total_hits += hits;
        // Inclusive hits: a node's own hits plus those of all of its children (cycle-safe).
        let mut memo: BTreeMap<i64, f64> = BTreeMap::new();
        let mut visiting: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
        fn inclusive(
            id: i64,
            by_id: &BTreeMap<i64, &Value>,
            memo: &mut BTreeMap<i64, f64>,
            visiting: &mut std::collections::BTreeSet<i64>,
            self_hits: &dyn Fn(&Value) -> f64,
        ) -> f64 {
            if let Some(value) = memo.get(&id) {
                return *value;
            }
            if !visiting.insert(id) {
                return 0.0;
            }
            let Some(node) = by_id.get(&id) else {
                visiting.remove(&id);
                return 0.0;
            };
            let mut sum = self_hits(node);
            if let Some(children) = node["children"].as_array() {
                for child in children {
                    if let Some(child) = child.as_i64() {
                        sum += inclusive(child, by_id, memo, visiting, self_hits);
                    }
                }
            }
            visiting.remove(&id);
            memo.insert(id, sum);
            sum
        }
        for node in nodes {
            let own = self_hits(node);
            if own <= 0.0 {
                continue;
            }
            let frame = &node["callFrame"];
            let Some(url) = frame["url"].as_str() else {
                continue;
            };
            let Some(path) = file_of(url) else {
                continue;
            };
            let name = frame["functionName"].as_str().unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let id = node["id"].as_i64().unwrap_or_default();
            let all = inclusive(id, &by_id, &mut memo, &mut visiting, &self_hits);
            let key = (path.to_string_lossy().into_owned(), name.to_string());
            let entry = stats.entry(key).or_insert((0.0_f64, 0.0_f64));
            entry.0 += own;
            entry.1 += all;
        }
    }
    if total_hits <= 0.0 {
        return Err(stop(
            Verdict::Failed,
            "workload_failed",
            "the Node CPU profile holds no samples; the workload was too short to measure",
        ));
    }
    let duration = if total_ms > 0.0 { total_ms } else { run_ms };
    let functions = stats
        .into_iter()
        .map(|(key, (own, all))| {
            (
                key,
                Measurement {
                    calls: None,
                    self_ms: round(own / total_hits * duration),
                    inclusive_ms: round(all / total_hits * duration),
                    share_of_run: round(all / total_hits),
                },
            )
        })
        .collect();
    Ok(Run {
        language: Language::TypeScript,
        profiler: "node --cpu-prof",
        run_ms: round(run_ms),
        functions,
        capture_seen: 0,
        captured: Vec::new(),
        notes: vec!["CPU sampling does not report call counts; calls is null".to_string()],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workload_runtime_is_recognized_by_name() {
        for (command, wanted) in [
            (
                vec!["python3".to_string(), "x.py".to_string()],
                Some(Language::Python),
            ),
            (vec!["/usr/bin/python".to_string()], Some(Language::Python)),
            (
                vec!["node".to_string(), "x.mjs".to_string()],
                Some(Language::TypeScript),
            ),
            (vec!["nodejs".to_string()], Some(Language::TypeScript)),
            (vec!["sh".to_string()], None),
            (vec![], None),
        ] {
            assert_eq!(runtime(&command), wanted, "{command:?}");
        }
    }
}
