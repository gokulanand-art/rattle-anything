//! What a gate must refuse, and the little that it may accept.
#![cfg(unix)]

mod common;

use std::path::Path;

use common::{
    CLAMP, GOOD, REFUSED, Scratch, clamp, detail, executable, recorded_only, replay_unit, toolchain,
};
use rattle_anything::gate::{GateOptions, gate};
use rattle_anything::status::Status;
use rattle_anything::toolchain::{Toolchain, discover_from};
use rattle_anything::unit::Unit;
use rattle_anything::{proof, replay, scaffold};

#[test]
fn a_unit_without_contracts_never_passes_for_proved() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let tc = toolchain(&scratch, Some(GOOD));
    // Every tool succeeds, also the Bazel that would prove something.
    let state = gate(&tc, &unit, &recorded_only(), None).unwrap();
    assert_eq!(state.status, Status::Failed);
    assert_eq!(
        (
            state.compilation_passed,
            state.behavior_passed,
            state.proof_passed
        ),
        (Some(true), Some(true), Some(false))
    );
    assert!(!state.complete_verified && !state.same_executable);

    // A proved copy of other code beside the port is how an early prototype claimed too much.
    std::fs::create_dir_all(unit.join("proved/src")).unwrap();
    std::fs::write(
        unit.join("proved/src/lib.rt"),
        "pub fn count() { loop {} }\n",
    )
    .unwrap();
    let outcome = proof::verify(&tc, &unit).0;
    assert_eq!(outcome.status, Status::Failed);
    assert!(
        outcome.detail.contains("not the code that runs"),
        "{}",
        outcome.detail
    );
}

#[test]
fn without_required_proofs_a_pass_says_that_nothing_was_proved() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let tc = toolchain(&scratch, Some(GOOD));
    let options = GateOptions {
        require_proof: false,
        ..recorded_only()
    };
    let state = gate(&tc, &unit, &options, None).unwrap();
    assert_eq!(state.status, Status::Passed, "{:?}", state.checks);
    assert!(!state.complete_verified);
    assert_eq!(state.proof_passed, None);
    assert!(detail(&state, "proof").contains("--no-proof"));
    assert!(detail(&state, "held-out").contains("only the recorded inputs"));

    let nothing = GateOptions {
        run_compile: false,
        run_behavior: false,
        ..options
    };
    let state = gate(&tc, &unit, &nothing, None).unwrap();
    assert_eq!(state.status, Status::Blocked);
}

#[test]
fn a_failed_compilation_or_a_wrong_answer_fails() {
    let options = GateOptions {
        require_proof: false,
        ..recorded_only()
    };
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let state = gate(&toolchain(&scratch, None), &unit, &options, None).unwrap();
    assert_eq!(state.status, Status::Failed);
    assert_eq!(
        (state.compilation_passed, state.behavior_passed),
        (Some(false), None)
    );

    let wrong = GOOD.replace("echo 3", "echo 4");
    let state = gate(&toolchain(&scratch, Some(&wrong)), &unit, &options, None).unwrap();
    assert_eq!(state.status, Status::Failed);
    assert_eq!(
        (state.compilation_passed, state.behavior_passed),
        (Some(true), Some(false))
    );
    assert!(
        detail(&state, "behavior").contains("3/4"),
        "{:?}",
        state.checks
    );
    assert!(
        detail(&state, "behavior").contains("\"actual\":4"),
        "{:?}",
        state.checks
    );
}

#[test]
fn a_gate_without_a_program_to_run_is_blocked() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let options = GateOptions {
        require_proof: false,
        run_compile: false,
        ..recorded_only()
    };
    let state = gate(&toolchain(&scratch, Some(GOOD)), &unit, &options, None).unwrap();
    assert_eq!(
        (state.status, state.behavior_passed),
        (Status::Blocked, None)
    );
}

#[test]
fn a_driver_that_answers_by_itself_is_not_compiled() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let main = unit.join("src/main.rs");
    let text = std::fs::read_to_string(&main).unwrap();
    std::fs::write(&main, text.replace("port::count(a0)", "3")).unwrap();
    let options = GateOptions {
        require_proof: false,
        ..recorded_only()
    };
    let tc = toolchain(&scratch, Some(GOOD));
    let state = gate(&tc, &unit, &options, None).unwrap();
    assert_eq!(state.status, Status::Failed);
    assert!(detail(&state, "compilation").contains("src/main.rs"));
    scaffold::refresh(&unit).unwrap();
    assert_eq!(
        gate(&tc, &unit, &options, None).unwrap().status,
        Status::Passed
    );
}

#[test]
fn a_bound_unit_is_complete_only_on_the_proved_executable() {
    let c = clamp("exit 0", REFUSED);
    let state = c.gate();
    assert_eq!(state.status, Status::Passed, "{:?}", state.checks);
    assert!(state.complete_verified && state.same_executable);
    assert!(detail(&state, "behavior").contains("200/200 recorded cases match the proved"));
    let evidence: proof::Evidence =
        serde_json::from_str(&std::fs::read_to_string(c.unit.join(proof::EVIDENCE_FILE)).unwrap())
            .unwrap();
    assert_eq!(evidence.target, "//driver:clamp_rt_driver");
    assert_eq!(Some(evidence.executable_sha256), state.executable_sha256);
    assert_eq!(evidence.probes.len(), 4);

    // The same cases on another file, with the same proof, are two claims about two programs.
    let other = c.unit.join("bazel-bin/driver/clamp_rt_dev");
    let state = gate(&c.tc, &c.unit, &recorded_only(), Some(other)).unwrap();
    assert_eq!(
        (state.behavior_passed, state.proof_passed),
        (Some(true), Some(true))
    );
    assert_eq!(state.status, Status::Blocked);
    assert!(!state.complete_verified && !state.same_executable);
}

#[test]
fn compilation_and_behavior_do_not_stand_in_for_a_proof() {
    let c = clamp(REFUSED, REFUSED);
    let state = c.gate();
    assert_eq!(
        (
            state.compilation_passed,
            state.behavior_passed,
            state.proof_passed
        ),
        (Some(true), Some(true), Some(false))
    );
    assert_eq!(state.status, Status::Failed);
    assert!(!state.complete_verified);
    assert!(detail(&state, "behavior").contains("no proof covers"));
    assert!(!c.unit.join(proof::EVIDENCE_FILE).exists());
}

#[test]
fn a_contract_that_a_trivial_body_meets_is_no_proof() {
    let c = clamp("exit 0", "exit 0");
    let state = c.gate();
    assert_eq!(state.status, Status::Failed);
    assert!(
        detail(&state, "proof").contains("too weak"),
        "{:?}",
        state.checks
    );

    // A body that is refused for a reason nobody can read says nothing about the contract.
    for probe in [
        "echo 'no such package' >&2; exit 1",
        "echo 'cannot read the goal file' >&2; exit 1",
        "exit 37",
    ] {
        let state = clamp("exit 0", probe).gate();
        assert_eq!(
            (state.status, state.proof_passed),
            (Status::Blocked, None),
            "{probe}"
        );
    }
}

/// Each way to have Bazel prove something other than what runs is an edit to a generated file, or a
/// file that should not be there. None of them may even reach Bazel.
#[test]
fn a_unit_that_was_tampered_with_is_refused_before_any_build() {
    type Edit = (&'static str, fn(&Path));
    fn append(path: &Path, text: &str) {
        let old = std::fs::read_to_string(path).unwrap_or_default();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, old + text).unwrap();
    }
    fn replace(path: &Path, from: &str, to: &str) {
        let old = std::fs::read_to_string(path).unwrap();
        assert!(old.contains(from), "{old}");
        std::fs::write(path, old.replacen(from, to, 1)).unwrap();
    }
    let edits: [Edit; 12] = [
        ("port/BUILD.bazel", |u| {
            let axiom = "    axioms = [\"Prim.Axiom.lem\"],\n    deps";
            replace(&u.join("port/BUILD.bazel"), "    deps", axiom);
        }),
        ("port/BUILD.bazel", |u| {
            replace(
                &u.join("port/BUILD.bazel"),
                "    deps",
                "    unproved = [\"lib\"],\n    deps",
            );
        }),
        ("driver/BUILD.bazel", |u| {
            let off = "_driver\",\n    proved = False,";
            replace(&u.join("driver/BUILD.bazel"), "_driver\",", off);
        }),
        ("driver/src/main.rs", |u| {
            replace(
                &u.join("driver/src/main.rs"),
                "clamp_rt_contract::clamp(a0, a1, a2)",
                "a0",
            );
        }),
        ("contract/src/lib.rt", |u| {
            let hidden = "    // ensures inside";
            replace(&u.join("contract/src/lib.rt"), "    ensures inside", hidden);
        }),
        ("driver/src/other.rt", |u| {
            append(&u.join("driver/src/other.rt"), "pub fn clamp() {}\n");
        }),
        ("proved/src/lib.rt", |u| {
            append(&u.join("proved/src/lib.rt"), "loop {}\n")
        }),
        (".bazelrc", |u| {
            append(&u.join(".bazelrc"), "build --keep_going\n")
        }),
        ("MODULE.bazel", |u| {
            append(&u.join("MODULE.bazel"), "include(\"//:x.MODULE.bazel\")\n");
        }),
        // A unit does not choose the Rattle that checks it.
        ("MODULE.bazel", |u| {
            let own = "local_path_override(module_name = \"rattle\", path = \"/tmp/mine\")\n";
            append(&u.join("MODULE.bazel"), own);
        }),
        // Bazel leaves a real folder of this name alone, so a script in it would pass for its own.
        ("bazel-bin", |u| {
            append(
                &u.join("bazel-bin/driver/clamp_rt_driver"),
                "#!/bin/sh\necho 42\n",
            );
        }),
        ("symbolic link", |u| {
            std::fs::remove_file(u.join("port/src/lib.rt")).unwrap();
            std::os::unix::fs::symlink("/dev/null", u.join("port/src/lib.rt")).unwrap();
        }),
    ];
    for (n, (named, edit)) in edits.iter().enumerate() {
        let c = clamp("exit 0", REFUSED);
        edit(&c.unit);
        let outcome = proof::verify(&c.tc, &c.unit).0;
        assert_eq!(outcome.status, Status::Failed, "{n}: {}", outcome.detail);
        assert!(outcome.detail.contains(named), "{n}: {}", outcome.detail);
        assert!(!c.scratch.join("bazel.log").exists(), "{n} reached Bazel");
    }
}

#[test]
fn every_build_uses_the_rattle_of_this_machine() {
    let c = clamp("exit 0", REFUSED);
    assert_eq!(c.gate().status, Status::Passed);
    let checkout = c.tc.checkout.as_ref().unwrap();
    let own = format!("--override_module=rattle={}/rattle", checkout.display());
    let log = std::fs::read_to_string(c.scratch.join("bazel.log")).unwrap();
    assert!(
        log.lines().count() > 5 && log.lines().all(|l| l.contains(&own)),
        "{log}"
    );
}

#[test]
fn a_rattle_that_is_not_the_pinned_one_proves_nothing_unless_told_to() {
    let mut c = clamp("exit 0", REFUSED);
    let (outcome, evidence) = proof::verify(&c.tc, &c.unit);
    assert_eq!(outcome.status, Status::Passed, "{}", outcome.detail);
    assert!(
        outcome.detail.contains("not the pinned"),
        "{}",
        outcome.detail
    );
    assert!(!evidence.unwrap().toolchain_pinned);

    c.tc.allow_unpinned = false;
    let outcome = proof::verify(&c.tc, &c.unit).0;
    assert_eq!(outcome.status, Status::Blocked, "{}", outcome.detail);
    assert!(!c.unit.join(proof::EVIDENCE_FILE).exists());
}

#[test]
fn a_source_saved_during_the_proof_voids_it() {
    let c = clamp("echo '// later' >> port/src/lib.rt", REFUSED);
    let outcome = proof::verify(&c.tc, &c.unit).0;
    assert_eq!(outcome.status, Status::Failed);
    assert!(
        outcome.detail.contains("changed while"),
        "{}",
        outcome.detail
    );
}

#[test]
fn a_function_without_a_contract_is_not_proved() {
    let c = clamp("exit 0", REFUSED);
    let path = c.unit.join("rattle-anything.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    manifest["contracts"]["clamp"]["ensures"] = serde_json::json!([]);
    std::fs::write(&path, manifest.to_string()).unwrap();
    scaffold::refresh(&c.unit).unwrap();
    let outcome = proof::verify(&c.tc, &c.unit).0;
    assert_eq!(outcome.status, Status::Failed);
    assert!(outcome.detail.contains("no contract"), "{}", outcome.detail);
}

#[test]
fn only_the_native_core_decides() {
    let mut c = clamp("exit 0", REFUSED);
    let core = c.tc.core.take().unwrap();
    let state = c.gate();
    assert_eq!(state.status, Status::Blocked);
    assert!(!state.complete_verified);
    assert_eq!(state.proof_passed, Some(true));
    assert!(detail(&state, "decision").contains("does not decide in its place"));

    // Its answer stands, also where the host might have said something else.
    c.tc.core = Some(core.clone());
    executable(&core, "#!/bin/sh\necho 'FAILED incomplete'\n");
    assert_eq!(c.gate().status, Status::Failed);

    // One that claims more than the evidence holds, or that can't be read, gives no verdict.
    let c = clamp(REFUSED, REFUSED);
    for answer in [
        "echo 'PASSED complete'",
        "echo PASSED",
        "echo maybe",
        "exit 1",
    ] {
        executable(
            c.tc.core.as_ref().unwrap(),
            &format!("#!/bin/sh\n{answer}\n"),
        );
        let state = c.gate();
        assert_eq!(state.status, Status::Blocked, "{answer}");
        assert!(!state.complete_verified, "{answer}");
    }
}

/// A port that returns the recorded answers matches every recorded case. Only inputs that were not
/// recorded can tell.
#[test]
fn a_port_that_memorised_the_recording_fails_on_held_out_inputs() {
    let c = clamp("exit 0", REFUSED);
    let before = std::fs::read(c.unit.join("cases.jsonl")).unwrap();
    let real = c.scratch.join("real");
    executable(&real, CLAMP);
    let found = replay::held_out(&c.unit, &real, 20, Some(7)).unwrap();
    assert!(
        found.outcome.total >= 20 && found.outcome.matches(),
        "{:?}",
        found.outcome
    );

    let mut table = String::new();
    for line in String::from_utf8(before.clone()).unwrap().lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let args: Vec<String> = case["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        table.push_str(&format!(
            "    '{}') echo {} ;;\n",
            args.join(" "),
            case["ok"]
        ));
    }
    let script = CLAMP.replace(
        "    if [ \"$low\" -gt",
        &format!(
            "    case \"$n $low $high\" in\n{table}    *) echo 0 ;;\n    esac; continue\n    if [ \"$low\" -gt"
        ),
    );
    let memorised = c.scratch.join("memorised");
    executable(&memorised, &script);
    assert!(replay::diff(&c.unit, &memorised).unwrap().matches());
    let found = replay::held_out(&c.unit, &memorised, 20, Some(7)).unwrap();
    assert!(found.outcome.failed > 0);
    let options = GateOptions {
        held_out: 20,
        held_out_seed: Some(7),
        ..Default::default()
    };
    executable(&c.scratch.join("driver-template"), &script);
    let state = gate(&c.tc, &c.unit, &options, None).unwrap();
    assert_eq!(
        (state.status, state.behavior_passed),
        (Status::Failed, Some(false))
    );
    assert!(detail(&state, "held-out").contains("seed 7"));
    assert_eq!(std::fs::read(c.unit.join("cases.jsonl")).unwrap(), before);
}

#[test]
fn without_the_original_there_is_no_pass() {
    let c = clamp("exit 0", REFUSED);
    std::fs::remove_file(c.scratch.join("units.py")).unwrap();
    let state = gate(&c.tc, &c.unit, &GateOptions::default(), None).unwrap();
    assert_eq!(state.status, Status::Failed);
    assert!(
        detail(&state, "behavior").contains("is not there"),
        "{:?}",
        state.checks
    );
}

#[test]
fn the_committed_units_are_what_their_manifests_generate() {
    for rel in [
        "python/rattle-anything/clamp_rt",
        "python/rattle-anything/middle_rt",
        "python/rattle-anything/quote_csv_field_rt",
        "typescript/rattle-anything/text_rt",
        "escape-string-regexp/rattle-anything/escape_rt",
    ] {
        let dir = common::repository().join("examples").join(rel);
        let unit = Unit::load(&dir).unwrap();
        for (file, text) in scaffold::generated(&unit) {
            assert_eq!(
                std::fs::read_to_string(dir.join(&file)).unwrap(),
                text,
                "{rel}/{file}"
            );
        }
        let (recorded, _) = rattle_anything::recording::trusted(&dir, &unit).unwrap();
        assert_eq!(recorded.outside_types, 0, "{rel}");
        // The port states the same clauses, so that the wrapper has something to follow from.
        let port = std::fs::read_to_string(dir.join(scaffold::port_file(&unit))).unwrap();
        for clause in unit
            .contracts
            .iter()
            .flatten()
            .flat_map(|(_, c)| &c.ensures)
        {
            assert!(port.contains(&clause.clause), "{rel}: {}", clause.name);
        }
    }
}

#[test]
fn a_named_rattle_that_is_not_there_is_blocked_and_named() {
    let scratch = Scratch::new();
    let tc: Toolchain = discover_from(
        &|name| (name == "RATTLE_ANYTHING_RATTLE_BIN").then(|| "/nonexistent/rattle".into()),
        None,
        Some(std::ffi::OsStr::new("")),
    );
    assert!(tc.rattle.is_none());
    assert!(
        tc.notes
            .iter()
            .any(|n| n.contains("not an executable file")),
        "{:?}",
        tc.notes
    );
    let outcome = rattle_anything::toolchain::compile_unproved(&tc, &scratch, "a_rt");
    assert_eq!(outcome.status, Status::Blocked);
    assert!(
        outcome.missing.iter().any(|m| m.contains("bootstrap.sh")),
        "{:?}",
        outcome.missing
    );
}

/// The script that stands in for the native core in these tests answers as the real one has to.
#[test]
fn the_stand_in_for_the_core_follows_its_table() {
    let scratch = Scratch::new();
    let core = toolchain(&scratch, None).core.unwrap();
    let table = include_str!("../native/decision-vectors.tsv");
    let rows: Vec<Vec<&str>> = table
        .lines()
        .filter(|l| l.starts_with("gate"))
        .map(|l| l.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 432);
    let claim = |word: &str| match word {
        "P" => Some(true),
        "F" => Some(false),
        _ => None,
    };
    for row in rows {
        let claims = proof::Claims {
            require_proof: row[1] == "1",
            run_compilation: row[2] == "1",
            run_behavior: row[3] == "1",
            compilation: claim(row[4]),
            behavior: claim(row[5]),
            proof: claim(row[6]),
            same_executable: row[7] == "1",
        };
        let answer = proof::native_decision(Some(&core), &claims);
        // Every claim held and nothing was required: the host takes no such answer.
        if row[9] == "1" && row[8] != "PASSED" {
            assert!(answer.unwrap_err().to_string().contains("contradicts"));
            continue;
        }
        let (status, complete) = answer.unwrap();
        assert_eq!(
            (status.as_str(), complete),
            (row[8], row[9] == "1"),
            "{row:?}"
        );
    }
}

#[test]
fn compiled_replay_only_unit_with_prove_layout_fails_on_proof_requirement() {
    let scratch = Scratch::new();
    let src = scratch.join("p.py");
    std::fs::write(&src, "def fmt(x: int) -> str:\n    return str(x)\n").unwrap();
    let made = scaffold::scaffold(
        &src,
        &scaffold::Options {
            out: None,
            crate_name: Some("fmt_rt".into()),
            only: vec!["fmt".into()],
            prove: Some(true),
        },
    )
    .unwrap();
    assert_eq!(made.warnings.len(), 1, "{:?}", made.warnings);
    assert!(
        made.warnings[0].contains("replay-only"),
        "{:?}",
        made.warnings
    );

    // Record a valid case so compilation and behavior both succeed cleanly.
    rattle_anything::recording::record(
        &made.dir,
        &rattle_anything::recording::Options {
            cases: 5,
            seed: 1,
            int_range: None,
            inputs: None,
        },
    )
    .unwrap();
    let tc = toolchain(&scratch, Some(GOOD));
    let fmt_driver = scratch.join("fmt-driver");
    executable(&fmt_driver, "#!/bin/sh\nexec awk '{print $2}'\n");
    let bazel_out = scratch.join("bazel-output");
    executable(
        &scratch.join("bin/bazel"),
        &format!(
            r#"#!/bin/sh
out='{out}'
mkdir -p "$out/driver"
if [ -L bazel-bin ] || [ ! -e bazel-bin ]; then ln -sfn "$out" bazel-bin; fi
case "$*" in
  info*) echo "$out" ;;
  *_dev*) cp '{driver}' "$out/driver/fmt_rt_dev" ;;
  *) exit 2 ;;
esac
"#,
            out = bazel_out.display(),
            driver = fmt_driver.display(),
        ),
    );
    let state = gate(&tc, &made.dir, &recorded_only(), None).unwrap();
    assert_eq!(state.status, Status::Failed, "{:?}", state.checks);
    assert_eq!(state.compilation_passed, Some(true), "{:?}", state.checks);
    assert_eq!(state.behavior_passed, Some(true), "{:?}", state.checks);
    assert_eq!(state.proof_passed, Some(false), "{:?}", state.checks);
    assert!(!state.complete_verified, "{:?}", state.checks);
    assert!(
        detail(&state, "proof").contains("no meaningful contract"),
        "{}",
        detail(&state, "proof")
    );
}
