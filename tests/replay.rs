//! Recording an original, trusting the recording, and asking a port's driver.
#![cfg(unix)]

mod common;

use std::path::Path;

use common::{GOOD, Scratch, executable, record, replay_unit};
use rattle_anything::recording::{self, Options, RECORDED_FROM};
use rattle_anything::{replay, scaffold};
use serde_json::{Value, json};

#[test]
fn cases_share_a_process_until_one_of_them_ends_it() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let starts = scratch.join("starts");
    let ask = |script: &str| {
        let driver = scratch.join("driver");
        let counted = format!("#!/bin/sh\necho x >> '{}'\n", starts.display());
        executable(&driver, &script.replacen("#!/bin/sh\n", &counted, 1));
        let outcome = replay::diff(&unit, &driver).unwrap();
        let started = std::fs::read_to_string(&starts).unwrap().lines().count();
        std::fs::remove_file(&starts).unwrap();
        assert_eq!(outcome.total, 4);
        (outcome.passed, outcome.mismatches, started)
    };
    assert_eq!(ask(GOOD), (4, vec![], 1));

    let (passed, mismatches, started) = ask(&GOOD.replace("echo 3", "exit 134"));
    assert_eq!((passed, started), (3, 5));
    assert_eq!(mismatches[0]["fn"], "count");
    assert!(
        mismatches[0]["actual"]["error"]
            .as_str()
            .unwrap()
            .contains("exited")
    );

    // Two answers for one case and none for the next is not an answer for each.
    let shifted = GOOD
        .replace("echo 3", "echo 3; echo 3")
        .replace("printf '%s\\n' '\\e'", ":");
    let (passed, ..) = ask(&shifted);
    assert_eq!(passed, 2);
}

#[test]
fn each_kind_of_difference_is_one() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let driver = scratch.join("driver");
    for (from, to, actual) in [
        ("echo a,b", "echo a,c", json!(["a", "c"])),
        ("echo a,b", "printf '%s\\n' 'a\\cb'", json!(["a,b"])),
        (
            "echo 3",
            "echo 3.0",
            json!({"error": "the driver answered `3.0`, which is no int"}),
        ),
        ("ValueError", "KeyError", json!({"error_type": "KeyError"})),
        (
            "printf 'error\\tValueError\\n'",
            "echo 1",
            json!({"returned": "1"}),
        ),
        ("printf '%s\\n' '\\e'", "echo x", json!("x")),
        (
            "echo 3",
            "printf 'error\\tValueError\\n'",
            json!({"error_type": "ValueError"}),
        ),
    ] {
        assert!(GOOD.contains(from), "{from}");
        executable(&driver, &GOOD.replace(from, to));
        let outcome = replay::diff(&unit, &driver).unwrap();
        assert_eq!((outcome.passed, outcome.failed), (3, 1), "{to}");
        assert_eq!(outcome.mismatches[0]["actual"], actual, "{to}");
    }
}

#[test]
fn each_way_to_lose_track_of_the_original_is_refused() {
    type Edit = fn(&Path, &Path);
    fn cases(unit: &Path, edit: fn(String) -> String) {
        let path = unit.join("cases.jsonl");
        std::fs::write(&path, edit(std::fs::read_to_string(&path).unwrap())).unwrap();
    }
    let edits: [(&str, Edit); 8] = [
        ("edited, added or removed", |_, u| {
            cases(u, |t| t.replace("\"ok\":3", "\"ok\":4"))
        }),
        ("edited, added or removed", |_, u| {
            cases(u, |t| t.lines().next().unwrap().into())
        }),
        ("edited, added or removed", |_, u| {
            cases(u, |t| t + "{\"fn\":\"count\",\"args\":[9],\"ok\":0}\n");
        }),
        ("missing or unreadable", |_, u| {
            std::fs::remove_file(u.join(RECORDED_FROM)).unwrap()
        }),
        ("does not say", |_, u| {
            std::fs::write(u.join(RECORDED_FROM), "{}").unwrap()
        }),
        ("not about", |_, u| {
            let path = u.join(RECORDED_FROM);
            let text = std::fs::read_to_string(&path).unwrap();
            let mut about: Value = serde_json::from_str(&text).unwrap();
            about["sources"] = json!({});
            std::fs::write(&path, about.to_string()).unwrap();
        }),
        ("a.py changed", |root, _| {
            std::fs::write(root.join("a.py"), "edited\n").unwrap()
        }),
        ("is not there", |root, _| {
            std::fs::remove_file(root.join("a.py")).unwrap()
        }),
    ];
    for (n, (expected, edit)) in edits.iter().enumerate() {
        let scratch = Scratch::new();
        let unit = replay_unit(&scratch);
        let driver = scratch.join("driver");
        executable(&driver, GOOD);
        assert!(replay::diff(&unit, &driver).unwrap().matches());
        edit(&scratch, &unit);
        let Err(error) = replay::diff(&unit, &driver) else {
            panic!("{n}: {expected} was trusted");
        };
        assert!(format!("{error:#}").contains(expected), "{n}: {error:#}");
    }
}

#[test]
fn a_module_that_the_original_imports_is_part_of_it() {
    let scratch = Scratch::new();
    std::fs::create_dir(scratch.join("pkg")).unwrap();
    std::fs::write(scratch.join("pkg/__init__.py"), "").unwrap();
    std::fs::write(scratch.join("pkg/step.py"), "STEP = 1\n").unwrap();
    let source = scratch.join("pkg/a.py");
    let text = "from .step import STEP\nfrom pkg import step\n\ndef up(n: int) -> int:\n    return n + step.STEP\n";
    std::fs::write(&source, text).unwrap();
    let made = scaffold::scaffold(&source, &scaffold::Options::default()).unwrap();
    let recorded = recording::record(&made.dir, &Options::default()).unwrap();
    let sources: Vec<&String> = recorded.sources.keys().collect();
    assert_eq!(
        sources,
        ["../../__init__.py", "../../a.py", "../../step.py"]
    );
    // One input is the largest integer, and 2^63 is an answer that no port can give.
    assert_eq!(recorded.outside_types, 1);

    let unit = rattle_anything::unit::Unit::load(&made.dir).unwrap();
    recording::trusted(&made.dir, &unit).unwrap();
    std::fs::write(scratch.join("pkg/step.py"), "STEP = 2\n").unwrap();
    let error = recording::trusted(&made.dir, &unit).unwrap_err();
    assert!(error.to_string().contains("step.py changed"), "{error}");
}

#[test]
fn a_recording_that_fails_leaves_the_old_one() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let before = std::fs::read(unit.join("cases.jsonl")).unwrap();
    for (body, says) in [
        ("    print(n)\n    return n", "prints"),
        ("    return str(n)", "no int"),
        ("    import os; os._exit(0)", "ended before"),
    ] {
        let source = common::SOURCE.replace("    return n + 1", body);
        std::fs::write(scratch.join("a.py"), source).unwrap();
        let error = recording::record(&unit, &Options::default()).unwrap_err();
        let text = format!("{error:#}");
        // What analysis already sees, it refuses before anything runs.
        assert!(
            text.contains(says) || text.contains("another signature"),
            "{says}: {text}"
        );
        assert_eq!(std::fs::read(unit.join("cases.jsonl")).unwrap(), before);
    }
    std::fs::write(
        scratch.join("a.py"),
        common::SOURCE.replace("n: int", "n: str"),
    )
    .unwrap();
    let error = recording::record(&unit, &Options::default()).unwrap_err();
    assert!(error.to_string().contains("another signature"), "{error:#}");
    std::fs::write(scratch.join("a.py"), common::SOURCE).unwrap();
    record(&scratch, &unit);
    assert_eq!(std::fs::read(unit.join("cases.jsonl")).unwrap(), before);
}

#[test]
fn an_input_that_the_port_cannot_take_is_named() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    for (line, says) in [
        (r#"{"fn": "count", "args": ["2"]}"#, "argument `n`"),
        (r#"{"fn": "count", "args": []}"#, "takes 1 arguments"),
        (r#"{"fn": "other", "args": []}"#, "no function"),
        (r#"{"function": "count"}"#, "an input is"),
    ] {
        std::fs::write(scratch.join("inputs.jsonl"), line).unwrap();
        let options = Options {
            inputs: Some(scratch.join("inputs.jsonl")),
            ..Default::default()
        };
        let error = format!("{:#}", recording::record(&unit, &options).unwrap_err());
        assert!(
            error.contains(says) && error.contains("inputs.jsonl:1"),
            "{error}"
        );
    }
}

#[test]
fn a_new_unit_replaces_nothing_and_says_what_it_leaves_out() {
    let scratch = Scratch::new();
    let source = scratch.join("a.py");
    std::fs::write(
        &source,
        "def up(n: int) -> int:\n    return n\n\ndef any(x): return x\n",
    )
    .unwrap();
    let options = scaffold::Options::default();
    let made = scaffold::scaffold(&source, &options).unwrap();
    assert!(made.proofs);
    assert_eq!(
        (made.functions.len(), made.refused[0].name.as_str()),
        (1, "any")
    );
    let port = std::fs::read_to_string(&made.port).unwrap();
    assert!(
        port.contains("#[total]\npub fn up(n: i64) -> i64 {\n    panic!("),
        "{port}"
    );
    let unit = rattle_anything::unit::Unit::load(&made.dir).unwrap();
    assert!(
        rattle_anything::proof::layout_problems(&made.dir, &unit)
            .unwrap()
            .is_empty()
    );

    let error = scaffold::scaffold(&source, &options).unwrap_err();
    assert!(error.to_string().contains("replaces nothing"), "{error}");
    let only = |name: &str| scaffold::Options {
        only: vec![name.to_string()],
        out: Some(scratch.join("other")),
        ..Default::default()
    };
    let error = scaffold::scaffold(&source, &only("any")).unwrap_err();
    assert!(error.to_string().contains("no type annotation"), "{error}");
    assert!(scaffold::scaffold(&source, &only("gone")).is_err());
    assert!(!scratch.join("other").exists());
}
