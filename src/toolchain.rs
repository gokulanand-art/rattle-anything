//! What the machine has: Rattle, its checkout, Bazel and the native core. Nothing here stands in for
//! a tool that is missing. It is named, with the command that creates it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Serialize;

use crate::process;
use crate::status::{StepOutcome, tail};

/// The library crates an unproved `rattle build` links, in the order the
/// Rattle README's example passes them to `--library-crates`.
pub const STD_CRATES: [&str; 7] = ["core", "os", "access", "heap", "global", "alloc", "std"];

/// What the machine has: the Rattle binary, a Rattle checkout (for Bazel and
/// the standard library's `.rti` files), Bazel and AnTT, each with the paths
/// that were tried so a `BLOCKED` answer can say what was missing.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Toolchain {
    pub rattle: Option<PathBuf>,
    pub checkout: Option<PathBuf>,
    pub bazel: Option<PathBuf>,
    pub antt: Option<PathBuf>,
    /// The native Rattle core (`native/`), which decides every gate.
    pub core: Option<PathBuf>,
    /// Prove with a Rattle other than the one in `native/rattle-toolchain.env`
    /// (`RATTLE_ANYTHING_ALLOW_UNPINNED_RATTLE=1`). The evidence says so.
    pub allow_unpinned: bool,
    /// Where Bazel keeps finished steps for every unit. Without one, each unit proves Rattle's
    /// standard library again. `RATTLE_ANYTHING_BAZEL_CACHE` names another folder, or `off`.
    pub bazel_cache: Option<PathBuf>,
    /// Standard-library crates whose `.rti` was found under the checkout.
    pub std_rti_found: Vec<PathBuf>,
    /// Standard-library crates with no `.rti` under the checkout.
    pub std_rti_missing: Vec<&'static str>,
    pub rattle_candidates_tried: Vec<PathBuf>,
    pub notes: Vec<String>,
}

impl Toolchain {
    pub fn has_rattle(&self) -> bool {
        self.rattle.is_some()
    }

    /// The upstream commands that create what is missing, one per gap.
    pub fn missing_fixes(&self) -> Vec<String> {
        let mut fixes = Vec::new();
        if self.rattle.is_none() {
            fixes.push(
                "build the compiler from source in a Rattle checkout \
                 (`./bootstrap.sh` in its `rattle/` folder; x86-64 Linux, \
                 32 GiB RAM, 4–6 hours), or set RATTLE_ANYTHING_RATTLE_BIN \
                 or RATTLE_ANYTHING_RATTLE_HOME"
                    .to_string(),
            );
        }
        if self.checkout.is_some() && !self.std_rti_missing.is_empty() {
            fixes.push(format!(
                "build the standard library interfaces in the checkout: \
                 `bazel build --output_groups=code //library/{{core,os,access,heap,global,alloc,std}}` \
                 (missing: {})",
                self.std_rti_missing.join(", ")
            ));
        }
        if self.bazel.is_none() {
            fixes.push(
                "install Bazelisk as `bazel` (https://bazel.build/install/bazelisk); \
                 proved builds and the standard library need it"
                    .to_string(),
            );
        }
        fixes
    }
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn on_path(name: &str, path_var: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let path_var = path_var?;
    for dir in std::env::split_paths(path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// The checkout root (the folder holding `rattle/` and `antt/`) a candidate
/// binary path implies: `<root>/rattle/build/rattle` or `<root>/build/rattle`
/// when `<root>` is the `rattle/` folder itself.
fn checkout_of(candidate: &Path) -> Option<PathBuf> {
    let build = candidate.parent()?;
    if build.file_name().is_some_and(|n| n == "build") {
        let inner = build.parent()?;
        return Some(match inner.file_name() {
            Some(n) if n == "rattle" => inner.parent()?.to_path_buf(),
            _ => inner.to_path_buf(),
        });
    }
    None
}

fn std_rti_under(checkout: &Path) -> (Vec<PathBuf>, Vec<&'static str>) {
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for krate in STD_CRATES {
        let rti = checkout
            .join("rattle/bazel-bin/library")
            .join(krate)
            .join(format!("{krate}.rti"));
        if rti.is_file() {
            found.push(rti);
        } else {
            missing.push(krate);
        }
    }
    (found, missing)
}

/// Discover the toolchain from explicit lookups (never from the process
/// environment directly), so tests can drive it with a fake one. An explicit
/// `RATTLE_ANYTHING_RATTLE_BIN` wins even when it points nowhere: a wrong
/// override must fail loud, not fall through to some other `rattle`.
pub fn discover_from(
    get_env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    home: Option<&Path>,
    path_var: Option<&std::ffi::OsStr>,
) -> Toolchain {
    let mut tc = Toolchain::default();
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut explicit: Option<PathBuf> = None;
    if let Some(v) = get_env("RATTLE_ANYTHING_RATTLE_BIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        explicit = Some(v);
    } else if let Some(v) = get_env("RATTLE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        explicit = Some(v);
    }
    if let Some(bin) = &explicit {
        candidates.push(bin.clone());
        if is_executable(bin) {
            tc.rattle = Some(bin.clone());
        } else {
            tc.notes.push(format!(
                "{} is set but {} is not an executable file; not falling through to PATH",
                if get_env("RATTLE_ANYTHING_RATTLE_BIN").is_some() {
                    "RATTLE_ANYTHING_RATTLE_BIN"
                } else {
                    "RATTLE"
                },
                bin.display()
            ));
        }
    }
    if tc.rattle.is_none() && explicit.is_none() {
        for var in ["RATTLE_ANYTHING_RATTLE_HOME", "RATTLE_HOME"] {
            if let Some(home_dir) = get_env(var).filter(|v| !v.is_empty()).map(PathBuf::from) {
                for cand in [
                    home_dir.join("rattle/build/rattle"),
                    home_dir.join("build/rattle"),
                ] {
                    candidates.push(cand);
                }
            }
        }
        if let Some(home) = home {
            for cand in [
                home.join("rattle/rattle/build/rattle"),
                home.join("rattle/build/rattle"),
                home.join("Developer/rattle/rattle/build/rattle"),
                home.join("Developer/rattle/build/rattle"),
            ] {
                candidates.push(cand);
            }
        }
        if let Some(found) = on_path("rattle", path_var) {
            candidates.push(found);
        }
        for cand in &candidates {
            if is_executable(cand) {
                tc.rattle = Some(cand.clone());
                break;
            }
        }
    }
    tc.rattle_candidates_tried = candidates;
    if let Some(bin) = &tc.rattle {
        tc.checkout = checkout_of(bin);
    }
    if let Some(checkout) = &tc.checkout {
        let (found, missing) = std_rti_under(checkout);
        tc.std_rti_found = found;
        tc.std_rti_missing = missing;
    } else {
        tc.std_rti_missing = STD_CRATES.to_vec();
    }
    tc.bazel_cache = match get_env("RATTLE_ANYTHING_BAZEL_CACHE").filter(|v| !v.is_empty()) {
        Some(v) if v == "off" => None,
        Some(v) => Some(PathBuf::from(v)),
        None => Some(crate::util::user_cache().join("rattle-anything/bazel")),
    };
    tc.allow_unpinned =
        get_env("RATTLE_ANYTHING_ALLOW_UNPINNED_RATTLE").is_some_and(|value| value == "1");
    tc.bazel = match get_env("RATTLE_ANYTHING_BAZEL_BIN").filter(|v| !v.is_empty()) {
        Some(v) => {
            let bin = PathBuf::from(v);
            let found = is_executable(&bin);
            if !found {
                tc.notes.push(format!(
                    "RATTLE_ANYTHING_BAZEL_BIN is set but {} is not an executable file; not falling through to PATH",
                    bin.display()
                ));
            }
            found.then_some(bin)
        }
        None => on_path("bazel", path_var).or_else(|| on_path("bazelisk", path_var)),
    };
    tc.antt = match get_env("ANTT").filter(|v| !v.is_empty()) {
        Some(v) => {
            let bin = PathBuf::from(v);
            let found = is_executable(&bin);
            if !found {
                tc.notes.push(format!(
                    "ANTT is set but {} is not an executable file; not falling through to PATH",
                    bin.display()
                ));
            }
            found.then_some(bin)
        }
        None => on_path("antt", path_var),
    };
    tc.core = match get_env("RATTLE_ANYTHING_CORE_BIN").filter(|v| !v.is_empty()) {
        Some(v) => {
            let bin = PathBuf::from(v);
            let found = is_executable(&bin);
            if !found {
                tc.notes.push(format!(
                    "RATTLE_ANYTHING_CORE_BIN is set but {} is not an executable file",
                    bin.display()
                ));
            }
            found.then_some(bin)
        }
        None => on_path("rattle_anything", path_var),
    };
    tc
}

pub fn discover() -> Toolchain {
    discover_from(
        &|name| std::env::var_os(name),
        std::env::home_dir().as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

/// The exact argv for an unproved build, as in the Rattle README's example:
/// `rattle build --unproved --crate-name N --output F --library-crates …`.
/// Pure, so the shape is testable without a compiler on the machine.
pub fn unproved_argv(
    rattle: &Path,
    checkout: &Path,
    crate_name: &str,
    output: &Path,
) -> Vec<String> {
    let mut argv = vec![
        rattle.to_string_lossy().into_owned(),
        "build".to_string(),
        "--unproved".to_string(),
        "--crate-name".to_string(),
        crate_name.to_string(),
        "--output".to_string(),
        output.to_string_lossy().into_owned(),
        "--library-crates".to_string(),
        STD_CRATES.join(","),
    ];
    for krate in STD_CRATES {
        let rti = checkout
            .join("rattle/bazel-bin/library")
            .join(krate)
            .join(format!("{krate}.rti"));
        argv.push(format!("{krate}={}", rti.display()));
    }
    // The crate root and the crates it directly depends on, as README's
    // `bank=…/main.rt,core,std` example writes it.
    argv.push(format!("{crate_name}=src/main.rs,core,std"));
    argv
}

/// Compiles a unit without proofs, with the real compiler. `BLOCKED` names every missing piece, and
/// `FAILED` carries the compiler's own output. The program lands at `<dir>/build/<crate_name>`.
pub fn compile_unproved(tc: &Toolchain, crate_dir: &Path, crate_name: &str) -> StepOutcome {
    let Some(rattle) = &tc.rattle else {
        return StepOutcome::blocked(
            "no `rattle` executable found".to_string(),
            tc.missing_fixes(),
        );
    };
    let Some(checkout) = &tc.checkout else {
        return StepOutcome::blocked(
            "found a `rattle` binary but cannot tell which checkout built it, \
             so the standard library `.rti` files cannot be located"
                .to_string(),
            tc.missing_fixes(),
        );
    };
    if !tc.std_rti_missing.is_empty() {
        let fixes = tc.missing_fixes();
        return StepOutcome::blocked(
            format!(
                "standard library interfaces missing for: {}",
                tc.std_rti_missing.join(", ")
            ),
            fixes,
        );
    }
    let output = crate_dir.join("build").join(crate_name);
    let argv = unproved_argv(rattle, checkout, crate_name, &output);
    if let Some(parent) = output.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        return StepOutcome::failed(format!("cannot create {}: {e}", parent.display()));
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).current_dir(crate_dir);
    match process::output(&mut cmd, Duration::from_secs(30 * 60)) {
        Ok(out) if out.success() && output.is_file() => StepOutcome::passed(format!(
            "rattle build --unproved built {}",
            output.display()
        )),
        Ok(out) => StepOutcome::failed(format!(
            "`rattle build --unproved` of {crate_name} exited {}\n{}",
            out.status,
            tail(&format!("{}{}", out.stdout_text(), out.stderr_text()), 4000)
        )),
        Err(e) => StepOutcome::failed(format!("cannot run `{}`: {e:#}", argv[0])),
    }
}

pub fn doctor_text(tc: &Toolchain) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "rattle:      {}",
        tc.rattle
            .as_ref()
            .map_or("missing".to_string(), |p| p.display().to_string())
    ));
    lines.push(format!(
        "checkout:    {}",
        tc.checkout
            .as_ref()
            .map_or("missing".to_string(), |p| p.display().to_string())
    ));
    lines.push(format!(
        "bazel:       {}",
        tc.bazel
            .as_ref()
            .map_or("missing".to_string(), |p| p.display().to_string())
    ));
    lines.push(format!(
        "antt:        {}",
        tc.antt
            .as_ref()
            .map_or("missing".to_string(), |p| p.display().to_string())
    ));
    lines.push(format!(
        "core:        {}",
        tc.core.as_ref().map_or(
            "missing: no gate can decide (build native/, then set RATTLE_ANYTHING_CORE_BIN)"
                .to_string(),
            |p| p.display().to_string()
        )
    ));
    lines.push(format!(
        "std .rti:    {} found, missing: {}",
        tc.std_rti_found.len(),
        if tc.std_rti_missing.is_empty() {
            "none".to_string()
        } else {
            tc.std_rti_missing.join(", ")
        }
    ));
    for note in &tc.notes {
        lines.push(format!("note: {note}"));
    }
    for fix in tc.missing_fixes() {
        lines.push(format!("missing: {fix}"));
    }
    lines.join("\n") + "\n"
}

pub fn doctor_json(tc: &Toolchain) -> serde_json::Value {
    serde_json::json!({
        "schema": "rattle-anything/doctor@1",
        "rattle": tc.rattle,
        "checkout": tc.checkout,
        "bazel": tc.bazel,
        "antt": tc.antt,
        "core": tc.core,
        "std_rti_found": tc.std_rti_found,
        "std_rti_missing": tc.std_rti_missing,
        "rattle_candidates_tried": tc.rattle_candidates_tried,
        "notes": tc.notes,
        "missing_fixes": tc.missing_fixes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::Status;

    #[test]
    fn unproved_argv_matches_the_readme_shape() {
        let argv = unproved_argv(
            Path::new("/co/rattle/build/rattle"),
            Path::new("/co"),
            "bank",
            Path::new("/out/bank"),
        );
        assert_eq!(argv[0], "/co/rattle/build/rattle");
        assert_eq!(&argv[1..4], &["build", "--unproved", "--crate-name"]);
        assert_eq!(argv[4], "bank");
        assert!(argv.contains(&"--library-crates".to_string()));
        assert!(argv.contains(&"core,os,access,heap,global,alloc,std".to_string()));
        assert!(argv.contains(&"core=/co/rattle/bazel-bin/library/core/core.rti".to_string()));
        assert_eq!(argv.last().unwrap(), "bank=src/main.rs,core,std");
    }

    #[test]
    fn explicit_missing_rattle_bin_is_blocked_not_fallthrough() {
        use std::collections::BTreeMap;
        let vars: BTreeMap<String, String> = BTreeMap::from([(
            "RATTLE_ANYTHING_RATTLE_BIN".to_string(),
            "/nonexistent/rattle".to_string(),
        )]);
        let tc = discover_from(
            &|k| vars.get(k).map(std::ffi::OsString::from),
            None,
            Some(std::ffi::OsStr::new("")),
        );
        assert!(tc.rattle.is_none());
        let outcome = compile_unproved(&tc, Path::new("/tmp"), "x");
        assert_eq!(outcome.status, Status::Blocked);
        assert_eq!(outcome.passed_evidence(), None);
        assert!(!outcome.missing.is_empty());
    }

    #[test]
    fn doctor_text_ends_with_a_newline() {
        let text = doctor_text(&Toolchain::default());
        assert!(text.ends_with('\n'), "{text:?}");
        for label in [
            "rattle:",
            "checkout:",
            "bazel:",
            "antt:",
            "core:",
            "std .rti:",
        ] {
            let line = text
                .lines()
                .find(|l| l.starts_with(label))
                .unwrap_or_else(|| panic!("missing {label} in:\n{text}"));
            let value_col = line
                .find("0 found")
                .or_else(|| line.find("missing"))
                .unwrap();
            assert_eq!(value_col, 13, "misaligned line: {line:?}");
        }
    }

    #[test]
    fn checkout_of_both_layouts() {
        assert_eq!(
            checkout_of(Path::new("/co/rattle/build/rattle")).unwrap(),
            Path::new("/co")
        );
        assert_eq!(
            checkout_of(Path::new("/co/build/rattle")).unwrap(),
            Path::new("/co")
        );
    }

    #[test]
    fn explicit_invalid_bazel_and_antt_do_not_fall_through() {
        let tc = discover_from(
            &|name| match name {
                "RATTLE_ANYTHING_BAZEL_BIN" => Some("/nonexistent/bazel".into()),
                "ANTT" => Some("/nonexistent/antt".into()),
                _ => None,
            },
            None,
            Some(std::ffi::OsStr::new("/usr/bin:/bin")),
        );
        assert!(tc.bazel.is_none());
        assert!(tc.antt.is_none());
        assert!(
            tc.notes
                .iter()
                .any(|n| n.contains("RATTLE_ANYTHING_BAZEL_BIN"))
        );
        assert!(tc.notes.iter().any(|n| n.contains("ANTT")));
    }
}
