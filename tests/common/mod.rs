#![allow(dead_code)]
//! Shared by the integration tests. They need `python3`; no test needs Rattle, whose place a few
//! shell scripts take. The real one is tested by `scripts/native-ci.sh`.

#[cfg(unix)]
pub mod server;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rattle_anything::gate::{self, GateOptions, State};
use rattle_anything::recording::{self, Options};
use rattle_anything::scaffold;
use rattle_anything::toolchain::{STD_CRATES, Toolchain};

/// Adapted from `tests/common/mod.rs` of Rust Anything, Copyright (c) 2026 Erkam Yaman, MIT License (in
/// licenses/rust-anything/LICENSE-MIT).
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Scratch {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("rattle-anything-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (name, kind) = (entry.file_name(), entry.file_type().unwrap());
        // What a build or a gate left in the checkout is no part of the unit.
        let text = name.to_string_lossy();
        if text.starts_with("bazel-")
            || [
                "build",
                "rattle-state.json",
                "gate-history.jsonl",
                "proof-evidence.json",
            ]
            .contains(&text.as_ref())
        {
            continue;
        }
        if kind.is_dir() {
            copy_dir(&entry.path(), &to.join(name));
        } else {
            std::fs::copy(entry.path(), to.join(name)).unwrap();
        }
    }
}

/// Writes a program. Other tests start processes all the time, and one that was forked while this
/// file was open keeps it busy, so a separate process puts it in its place.
pub fn executable(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let source = path.with_extension("text");
    std::fs::write(&source, text).unwrap();
    let _ = std::fs::remove_file(path);
    let script = "cp \"$1\" \"$2\" && chmod 755 \"$2\"";
    let copied = std::process::Command::new("sh")
        .args(["-c", script, "sh"])
        .args([&source, path])
        .status()
        .unwrap();
    assert!(copied.success());
}

pub const SOURCE: &str = r#"
def words(text: str) -> list[str]:
    return text.split()

def count(n: int) -> int:
    return n + 1

def explode(n: int) -> int:
    raise ValueError("no")

def empty(text: str) -> str:
    return ""
"#;

const INPUTS: &str = r#"
{"fn": "words", "args": ["a b"]}
{"fn": "count", "args": [2]}
{"fn": "explode", "args": [1]}
{"fn": "empty", "args": ["x"]}
"#;

/// A driver that answers the four cases as the original did.
pub const GOOD: &str = r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    words*) echo a,b ;;
    count*) echo 3 ;;
    explode*) printf 'error\tValueError\n' ;;
    empty*) printf '%s\n' '\e' ;;
    *) printf 'error\tUnknownFunction\n' ;;
  esac
done
"#;

/// A recorded unit of [`SOURCE`] with one case for each function, made as a person makes one.
pub fn replay_unit(scratch: &Path) -> PathBuf {
    let source = scratch.join("a.py");
    std::fs::write(&source, SOURCE).unwrap();
    std::fs::write(scratch.join("inputs.jsonl"), INPUTS).unwrap();
    let made = scaffold::scaffold(&source, &scaffold::Options::default()).unwrap();
    record(scratch, &made.dir);
    made.dir
}

pub fn record(scratch: &Path, unit: &Path) {
    let options = Options {
        cases: 0,
        inputs: Some(scratch.join("inputs.jsonl")),
        ..Default::default()
    };
    recording::record(unit, &options).unwrap();
}

/// A toolchain of scripts: `rattle` puts `driver` where it was asked to, or fails without one.
pub fn toolchain(scratch: &Path, driver: Option<&str>) -> Toolchain {
    let checkout = scratch.join("checkout");
    std::fs::create_dir_all(checkout.join("rattle/bazel")).unwrap();
    std::fs::write(checkout.join("rattle/bazel/rules.bzl"), "").unwrap();
    for krate in STD_CRATES {
        let dir = checkout.join("rattle/bazel-bin/library").join(krate);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{krate}.rti")), "").unwrap();
    }
    let rattle = scratch.join("bin/rattle");
    let body = match driver {
        None => "echo 'error: no' >&2; exit 1".to_string(),
        Some(driver) => {
            let template = scratch.join("driver-template");
            executable(&template, driver);
            format!(
                "while [ $# -gt 0 ]; do [ \"$1\" = --output ] && out=$2; shift; done\ncp '{}' \"$out\"",
                template.display()
            )
        }
    };
    executable(&rattle, &format!("#!/bin/sh\n{body}\n"));
    let bazel = scratch.join("bin/bazel");
    executable(&bazel, "#!/bin/sh\nexit 0\n");
    Toolchain {
        rattle: Some(rattle),
        checkout: Some(checkout),
        bazel: Some(bazel),
        core: Some(core(scratch)),
        // This checkout is no Rattle at all.
        allow_unpinned: true,
        ..Default::default()
    }
}

/// `tc` as the program finds it for itself, in its environment.
pub fn environment(tc: &Toolchain) -> Vec<(&'static str, PathBuf)> {
    // The program knows a checkout by where its compiler is.
    let rattle = tc.checkout.clone().unwrap().join("rattle/build/rattle");
    executable(
        &rattle,
        &std::fs::read_to_string(tc.rattle.clone().unwrap()).unwrap(),
    );
    vec![
        ("RATTLE_ANYTHING_RATTLE_BIN", rattle),
        ("RATTLE_ANYTHING_BAZEL_BIN", tc.bazel.clone().unwrap()),
        ("RATTLE_ANYTHING_CORE_BIN", tc.core.clone().unwrap()),
        ("RATTLE_ANYTHING_ALLOW_UNPINNED_RATTLE", "1".into()),
        ("RATTLE_ANYTHING_BAZEL_CACHE", "off".into()),
    ]
}

/// Stands in for `native/bazel-bin/cli/rattle_anything`. The real table is in
/// `native/core/src/gate.rt`; this copy exists only so that the host can be tested without Bazel.
fn core(scratch: &Path) -> PathBuf {
    let path = scratch.join("bin/rattle_anything");
    executable(
        &path,
        r#"#!/bin/sh
[ "$1" = gate-decide ] && [ $# -eq 8 ] || exit 2
need=$2 rc=$3 rb=$4 c=$5 b=$6 p=$7 same=$8
complete=incomplete
[ "$c$b$p$same" = PPP1 ] && complete=complete
ok=1
[ "$rc" = 1 ] && [ "$c" != P ] && ok=0
[ "$rb" = 1 ] && [ "$b" != P ] && ok=0
[ "$need" = 1 ] && [ "$p" != P ] && ok=0
[ "$need$rb" = 11 ] && [ "$same" != 1 ] && ok=0
[ "$need$rc$rb" = 000 ] && ok=0
if [ $ok = 1 ]; then echo "PASSED $complete"; exit; fi
[ "$rc$c" = 1F ] || [ "$rb$b" = 1F ] || [ "$need$p" = 1F ] && { echo "FAILED $complete"; exit; }
echo "BLOCKED $complete"
"#,
    );
    path
}

/// Without held-out inputs, which these small drivers could not answer.
pub fn recorded_only() -> GateOptions {
    GateOptions {
        held_out: 0,
        ..Default::default()
    }
}

pub fn detail<'a>(state: &'a State, name: &str) -> &'a str {
    &state.checks.iter().find(|c| c.name == name).unwrap().detail
}

/// `clamp` as a driver that answers every line it is given.
pub const CLAMP: &str = r#"#!/bin/sh
tab=$(printf '\t')
while IFS=$tab read -r fn n low high; do
    [ "$fn" = clamp ] || { printf 'error\tUnknownFunction\n'; continue; }
    if [ "$low" -gt "$high" ]; then echo "$n"
    elif [ "$n" -lt "$low" ]; then echo "$low"
    elif [ "$n" -gt "$high" ]; then echo "$high"
    else echo "$n"; fi
done
"#;

/// What Bazel says about a trivial body that leaves a clause open.
pub const REFUSED: &str = "echo 'use clamp-returns-clause-below-goal' >&2; exit 1";

pub struct Clamp {
    pub scratch: Scratch,
    pub unit: PathBuf,
    pub tc: Toolchain,
}

/// The committed clamp unit in a folder of its own, with a Bazel that answers as told: `proofs` runs
/// for the proved targets, and `probe` for a trivial body.
pub fn clamp(proofs: &str, probe: &str) -> Clamp {
    let scratch = Scratch::new();
    let home = repository().join("examples/python");
    std::fs::copy(home.join("units.py"), scratch.join("units.py")).unwrap();
    let unit = scratch.join("rattle-anything/clamp_rt");
    copy_dir(&home.join("rattle-anything/clamp_rt"), &unit);
    let tc = toolchain(&scratch, Some(CLAMP));
    executable(
        &scratch.join("bin/bazel"),
        &format!(
            r#"#!/bin/sh
echo "$@" >> '{log}'
out='{out}'
mkdir -p "$out/driver"
# Like Bazel, which replaces its own link and leaves anything else of that name alone.
if [ -L bazel-bin ] || [ ! -e bazel-bin ]; then ln -sfn "$out" bazel-bin; fi
case "$*" in
  info*) echo "$out" ;;
  *//probe/*) {probe} ;;
  *_dev*) cp '{driver}' "$out/driver/clamp_rt_dev"; echo '# unproved' >> "$out/driver/clamp_rt_dev" ;;
  *_driver*) cp '{driver}' "$out/driver/clamp_rt_driver"; {proofs} ;;
  *) exit 2 ;;
esac
"#,
            log = scratch.join("bazel.log").display(),
            out = scratch.join("bazel-output").display(),
            driver = scratch.join("driver-template").display(),
        ),
    );
    Clamp { unit, tc, scratch }
}

impl Clamp {
    pub fn gate(&self) -> State {
        gate::gate(&self.tc, &self.unit, &recorded_only(), None).unwrap()
    }
}
