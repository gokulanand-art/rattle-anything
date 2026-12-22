//! The tools that inspect, edit and probe a unit, and the prompts and resources, as a client meets them. As in
//! the other tests, scripts take the place of Rattle.
#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::server::*;
use common::{
    CLAMP, Clamp, REFUSED, SOURCE, Scratch, clamp, environment, executable, replay_unit, toolchain,
};
use serde_json::{Value, json};

fn of(result: &Value) -> (&str, &str) {
    let code = result["error"]["code"].as_str().unwrap_or("");
    (result["status"].as_str().unwrap(), code)
}

fn message(result: &Value) -> &str {
    result["error"]["message"].as_str().unwrap()
}

fn text(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// A folder for the server's temporary files, so that a test sees what it leaves there.
fn with_temp(
    mut env: Vec<(&'static str, PathBuf)>,
    scratch: &Path,
) -> (Vec<(&'static str, PathBuf)>, PathBuf) {
    let temp = scratch.join("temp");
    std::fs::create_dir_all(&temp).unwrap();
    env.push(("TMPDIR", temp.clone()));
    (env, temp)
}

fn empty(dir: &Path) {
    let left: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A Bazel that builds what the port says, as far as that is needed: a port without the line `needs` answers 0.
fn sees_the_port(c: &Clamp, needs: &str, probe: &str) {
    let zero = c.scratch.join("zero");
    executable(&zero, "#!/bin/sh\nwhile read -r line; do echo 0; done\n");
    executable(
        &c.scratch.join("bin/bazel"),
        &format!(
            r#"#!/bin/sh
echo "$PWD $*" >> '{log}'
out="$PWD/../out-$(basename "$PWD")"
mkdir -p "$out/driver"
if [ -L bazel-bin ] || [ ! -e bazel-bin ]; then ln -sfn "$out" bazel-bin; fi
good() {{ grep -qF '{needs}' port/src/lib.rt; }}
put() {{ if good; then cp '{driver}' "$1"; else cp '{zero}' "$1"; fi; }}
case "$*" in
  info*) echo "$out" ;;
  clean*) rm -rf "$out" ;;
  *//probe/*) {probe} ;;
  *_dev*) put "$out/driver/clamp_rt_dev"; echo '# unproved' >> "$out/driver/clamp_rt_dev" ;;
  *_driver*) put "$out/driver/clamp_rt_driver"; good || {{ echo 'use clamp-returns-clause-above-goal' >&2; exit 1; }} ;;
  *) exit 2 ;;
esac
"#,
            log = c.scratch.join("bazel.log").display(),
            driver = c.scratch.join("driver-template").display(),
            zero = zero.display(),
        ),
    );
}

#[test]
fn a_unit_is_shown_beside_its_original() {
    let c = clamp("", REFUSED);
    let mut server = Server::new(&[]);
    let shown = server.call("inspect_unit", json!({"unit": c.unit}));
    assert_eq!(of(&shown), ("SUCCESS", ""), "{shown}");
    let f = &shown["result"]["functions"][0];
    assert_eq!(
        f["rattle"],
        "pub fn clamp(n: i64, low: i64, high: i64) -> i64"
    );
    assert!(
        f["original"]["code"]
            .as_str()
            .unwrap()
            .starts_with("def clamp("),
        "{f}"
    );
    assert_eq!(f["contract"]["ensures"].as_array().unwrap().len(), 4);
    let port = text(c.unit.join("port/src/lib.rt"));
    assert_eq!(
        shown["result"]["contents"],
        json!({"port/src/lib.rt": port})
    );
    let files = shown["result"]["files"].as_array().unwrap();
    let file = |path: &str| files.iter().find(|f| f["path"] == path).unwrap().clone();
    assert_eq!(file("port/src/lib.rt")["role"], "port");
    assert_eq!(
        file("port/src/lib.rt")["sha256"],
        rattle_anything::util::sha256_hex(port.as_bytes())
    );
    assert_eq!(file("cases.jsonl")["role"], "recording");
    assert_eq!(file("driver/src/main.rs")["as_generated"], true);
    assert_eq!(shown["evidence"]["compiled"], Value::Null);

    // A generated file that somebody edited is called out, and any file of the unit can be read.
    let driver = c.unit.join("driver/src/main.rs");
    std::fs::write(&driver, "fn main() {}\n").unwrap();
    let shown = server.call(
        "inspect_unit",
        json!({"unit": c.unit, "files": ["driver/src/main.rs"]}),
    );
    assert_eq!(
        shown["result"]["contents"],
        json!({"driver/src/main.rs": "fn main() {}\n"})
    );
    assert!(
        shown["warnings"]
            .to_string()
            .contains("driver/src/main.rs is not what"),
        "{shown}"
    );

    // Nothing but a file of the unit can.
    for path in ["../../units.py", "/etc/passwd", "nope.rt", "port"] {
        let refused = server.call("inspect_unit", json!({"unit": c.unit, "files": [path]}));
        assert_eq!(of(&refused), ("FAILED", "invalid_arguments"), "{refused}");
    }
    // Without its original it is shown as far as it goes.
    std::fs::remove_file(c.scratch.join("units.py")).unwrap();
    let shown = server.call("inspect_unit", json!({"unit": c.unit}));
    assert_eq!(of(&shown), ("PARTIAL", ""), "{shown}");
    assert!(
        shown["warnings"]
            .to_string()
            .contains("original could not be read")
    );
    server.close();
}

#[test]
fn only_the_port_can_be_written_and_no_edit_is_lost() {
    let c = clamp("", REFUSED);
    let mut server = Server::new(&[]);
    let port = c.unit.join("port/src/lib.rt");
    let (old, new) = (text(&port), text(&port) + "// new\n");
    let sha = |t: &str| rattle_anything::util::sha256_hex(t.as_bytes());
    let written = server.call(
        "write_port",
        json!({"unit": c.unit, "content": new, "expected_sha256": sha(&old)}),
    );
    assert_eq!(of(&written), ("SUCCESS", ""), "{written}");
    assert_eq!(text(&port), new);
    assert_eq!(written["result"]["previous_sha256"], sha(&old));
    assert_eq!(written["result"]["sha256"], sha(&new));
    assert_eq!(written["evidence"]["compiled"], Value::Null);
    assert_eq!(written["next"][0]["tool"], "compile_unit");

    // Who read the older text does not write over the newer one.
    let stale = server.call(
        "write_port",
        json!({"unit": c.unit, "content": "x", "expected_sha256": sha(&old)}),
    );
    assert_eq!(of(&stale), ("FAILED", "changed_meanwhile"), "{stale}");
    assert_eq!(text(&port), new);

    for path in [
        "rattle-anything.json",
        "cases.jsonl",
        "recorded-from.json",
        "rattle-state.json",
        "proof-evidence.json",
        "contract/src/lib.rt",
        "driver/src/main.rs",
        "port/BUILD.bazel",
        "port/src/x.rs",
        "port/src/../../cases.jsonl",
        "../x.rt",
        "/tmp/x.rt",
        "",
        "port/src/",
        "./port/src/lib.rt",
        "src/port.rt",
    ] {
        let before = std::fs::read(c.unit.join("cases.jsonl")).unwrap();
        let refused = server.call(
            "write_port",
            json!({"unit": c.unit, "path": path, "content": "x"}),
        );
        assert_eq!(
            of(&refused),
            ("FAILED", "invalid_arguments"),
            "{path}: {refused}"
        );
        assert_eq!(std::fs::read(c.unit.join("cases.jsonl")).unwrap(), before);
    }
    for content in ["", " \n", "a\0b"] {
        let refused = server.call("write_port", json!({"unit": c.unit, "content": content}));
        assert_eq!(of(&refused), ("FAILED", "invalid_arguments"), "{refused}");
    }
    // A lemma has a place, also in a folder that is not there yet.
    let lemma =
        json!({"unit": c.unit, "path": "port/lemmas/Order.antt", "content": "-- nothing\n"});
    assert_eq!(of(&server.call("write_port", lemma)), ("SUCCESS", ""));
    assert_eq!(text(c.unit.join("port/lemmas/Order.antt")), "-- nothing\n");

    // A folder that leads out of the unit is not followed.
    let out = c.scratch.join("elsewhere");
    std::fs::create_dir(&out).unwrap();
    std::fs::remove_dir_all(c.unit.join("port/specs")).ok();
    std::os::unix::fs::symlink(&out, c.unit.join("port/specs")).unwrap();
    let refused = server.call(
        "write_port",
        json!({"unit": c.unit, "path": "port/specs/A.antt", "content": "x"}),
    );
    assert_eq!(of(&refused), ("FAILED", "invalid_arguments"), "{refused}");
    empty(&out);
    server.close();
}

#[test]
fn a_unit_without_proofs_has_a_port_and_no_contracts() {
    let scratch = Scratch::new();
    let unit = replay_unit(&scratch);
    let mut server = Server::new(&[]);
    let written = server.call(
        "write_port",
        json!({"unit": unit, "content": "pub fn x() {}\n"}),
    );
    assert_eq!(written["result"]["path"], "src/port.rt", "{written}");
    let refused = server.call(
        "write_port",
        json!({"unit": unit, "path": "port/src/lib.rt", "content": "x"}),
    );
    assert_eq!(of(&refused), ("FAILED", "invalid_arguments"));
    let ensures = json!([{"name": "a", "clause": "result ≡ n"}]);
    for (tool, arguments) in [
        ("inspect_contracts", json!({"unit": unit})),
        (
            "set_contract",
            json!({"unit": unit, "function": "count", "ensures": ensures}),
        ),
        ("mutate_port", json!({"unit": unit, "prove": true})),
    ] {
        let refused = server.call(tool, arguments);
        assert_eq!(of(&refused), ("UNSUPPORTED", "no_contracts"), "{refused}");
    }
    server.close();
}

#[test]
fn a_contract_is_checked_before_it_is_written() {
    let c = clamp("", REFUSED);
    let mut server = Server::new(&environment(&c.tc));
    server.call("verify_proofs", json!({"unit": c.unit}));
    let shown = server.call("inspect_contracts", json!({"unit": c.unit}));
    assert_eq!(of(&shown), ("SUCCESS", ""), "{shown}");
    let f = &shown["result"]["functions"][0];
    assert_eq!(
        (&f["in_the_last_proof"], &f["problems"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(f["parameters_not_mentioned"], json!([]));
    assert_eq!(f["trivial_bodies"].as_array().unwrap().len(), 4);

    let manifest = c.unit.join("rattle-anything.json");
    let wrapper = c.unit.join("contract/src/lib.rt");
    let before = (text(&manifest), text(&wrapper));
    let good = json!({"name": "a", "clause": "result ≡ n"});
    for (ensures, code) in [
        (json!([]), "invalid_contract"),
        (json!([good, good]), "invalid_arguments"),
        (
            json!([{"name": "a", "clause": "n ≡ n"}]),
            "invalid_contract",
        ),
        (
            json!([{"name": "a", "clause": "result ≡ ?"}]),
            "invalid_contract",
        ),
        (
            json!([{"name": "a", "clause": "result ≡ n }\n{"}]),
            "invalid_contract",
        ),
        (
            json!([{"name": "a b", "clause": "result ≡ n"}]),
            "invalid_contract",
        ),
    ] {
        let refused = server.call(
            "set_contract",
            json!({"unit": c.unit, "function": "clamp", "ensures": ensures}),
        );
        assert_eq!(of(&refused), ("FAILED", code), "{refused}");
        assert_eq!((text(&manifest), text(&wrapper)), before);
    }
    let unknown = server.call(
        "set_contract",
        json!({"unit": c.unit, "function": "nope", "ensures": [good]}),
    );
    assert_eq!(of(&unknown), ("FAILED", "invalid_arguments"));

    let set = server.call(
        "set_contract",
        json!({"unit": c.unit, "function": "clamp", "ensures": [good]}),
    );
    assert_eq!(of(&set), ("SUCCESS", ""), "{set}");
    assert_eq!(set["result"]["removed"].as_array().unwrap().len(), 4);
    assert!(
        set["warnings"]
            .to_string()
            .contains("no longer says `below`"),
        "{set}"
    );
    assert_eq!(set["evidence"]["proved"], Value::Null);
    assert!(
        text(&wrapper).contains("ensures a { result ≡ n }"),
        "{}",
        text(&wrapper)
    );
    // Everything else in the manifest stays.
    let (old, new): (Value, Value) = (
        serde_json::from_str(&before.0).unwrap(),
        serde_json::from_str(&text(&manifest)).unwrap(),
    );
    for (key, value) in old.as_object().unwrap() {
        assert!(key == "contracts" || new[key] == *value, "{key}");
    }
    let shown = server.call(
        "inspect_contracts",
        json!({"unit": c.unit, "function": "clamp"}),
    );
    let f = &shown["result"]["functions"][0];
    assert_eq!(
        f["in_the_last_proof"], false,
        "an old proof is not about a new contract"
    );
    assert_eq!(f["parameters_not_mentioned"], json!(["low", "high"]));
    assert_eq!(
        of(&server.call(
            "inspect_contracts",
            json!({"unit": c.unit, "function": "nope"})
        ))
        .0,
        "FAILED"
    );
    server.close();
}

#[test]
fn a_missing_contract_and_an_outdated_wrapper_are_open() {
    let scratch = Scratch::new();
    std::fs::write(scratch.join("a.py"), SOURCE).unwrap();
    let mut server = Server::new(&[]);
    let made = server.call(
        "generate_unit",
        json!({"source": scratch.join("a.py"), "functions": ["count"], "prove": true}),
    );
    let unit = made["result"]["dir"].clone();
    let shown = server.call("inspect_contracts", json!({"unit": unit}));
    assert_eq!(of(&shown), ("PARTIAL", ""), "{shown}");
    assert!(
        !shown["result"]["functions"][0]["problems"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        shown["next"][0]["edit"]
            .as_str()
            .unwrap()
            .ends_with("rattle-anything.json")
    );
    let path = Path::new(unit.as_str().unwrap()).join("rattle-anything.json");
    let mut manifest: Value = serde_json::from_str(&text(&path)).unwrap();
    manifest["contracts"]["count"] =
        json!({"ensures": [{"name": "more", "clause": "n <ℤ result"}]});
    std::fs::write(&path, manifest.to_string()).unwrap();
    let shown = server.call("inspect_contracts", json!({"unit": unit}));
    assert_eq!(
        shown["result"]["generated_contracts_are_current"], false,
        "{shown}"
    );
    assert_eq!(
        (of(&shown).0, &shown["next"][0]["tool"]),
        ("PARTIAL", &json!("refresh_unit"))
    );
    server.close();
}

#[test]
fn a_recording_says_what_it_lacks_and_takes_more() {
    let scratch = Scratch::new();
    let mut server = Server::new(&[]);
    let unit = count_unit(&mut server, &scratch);
    let dir = Path::new(unit.as_str().unwrap()).to_path_buf();
    let shown = server.call("inspect_recording", json!({"unit": unit, "examples": 2}));
    assert_eq!(of(&shown), ("SUCCESS", ""), "{shown}");
    let f = &shown["result"]["functions"][0];
    assert_eq!(
        (&f["cases"], f["examples"].as_array().unwrap().len()),
        (&json!(20), 2)
    );
    assert!(
        f["gaps"].to_string().contains("`n` is never negative"),
        "{f}"
    );

    let case = |n: Value| json!({"fn": "count", "args": [n]});
    let cases = json!([case(json!(-5)), case(json!(-5)), case(json!(i64::MAX))]);
    let added = server.call("add_cases", json!({"unit": unit, "cases": cases}));
    // The original answers 2^63, which no i64 holds.
    assert_eq!(of(&added), ("PARTIAL", ""), "{added}");
    let counts = ["added", "known", "outside_types"].map(|k| added["result"][k].as_u64().unwrap());
    assert_eq!(counts, [1, 1, 1]);
    assert!(
        text(dir.join("cases.jsonl")).ends_with("{\"fn\":\"count\",\"args\":[-5],\"ok\":-4}\n")
    );
    let shown = server.call("inspect_recording", json!({"unit": unit}));
    assert_eq!(shown["result"]["functions"][0]["cases"], 21, "{shown}");
    assert!(!shown["warnings"].to_string().contains("never negative"));
    let again = server.call(
        "add_cases",
        json!({"unit": unit, "cases": [case(json!(-5))]}),
    );
    assert_eq!(
        (of(&again).0, &again["result"]["added"]),
        ("SUCCESS", &json!(0))
    );

    let before = text(dir.join("cases.jsonl"));
    for bad in [
        case(json!("x")),
        json!({"fn": "nope", "args": [1]}),
        json!({"fn": "count", "args": []}),
    ] {
        let refused = server.call(
            "add_cases",
            json!({"unit": unit, "cases": [case(json!(-6)), bad]}),
        );
        assert_eq!(of(&refused), ("FAILED", "invalid_arguments"), "{refused}");
        assert!(message(&refused).contains("case 2"), "{refused}");
    }
    assert_eq!(text(dir.join("cases.jsonl")), before);

    // An edited recording is neither read nor added to.
    std::fs::write(dir.join("cases.jsonl"), before.replace("-4", "-3")).unwrap();
    for (tool, arguments) in [
        ("inspect_recording", json!({"unit": unit})),
        (
            "add_cases",
            json!({"unit": unit, "cases": [case(json!(-7))]}),
        ),
        ("check_original", json!({"unit": unit})),
        ("search_differences", json!({"unit": unit})),
        ("mutate_port", json!({"unit": unit})),
    ] {
        let refused = server.call(tool, arguments);
        assert_eq!(
            of(&refused),
            ("FAILED", "untrusted_recording"),
            "{tool}: {refused}"
        );
    }
    std::fs::remove_file(dir.join("cases.jsonl")).unwrap();
    let refused = server.call("inspect_recording", json!({"unit": unit}));
    assert_eq!(of(&refused), ("BLOCKED", "not_recorded"), "{refused}");
    server.close();
}

#[test]
fn an_original_that_answers_differently_is_found() {
    let scratch = Scratch::new();
    let mut server = Server::new(&[]);
    let unit = count_unit(&mut server, &scratch);
    let dir = Path::new(unit.as_str().unwrap()).to_path_buf();
    let before = text(dir.join("cases.jsonl"));
    let mut ask = |source: &str| {
        std::fs::write(scratch.join("a.py"), source).unwrap();
        server.call("check_original", json!({"unit": unit}))
    };
    let same = ask(SOURCE);
    assert_eq!(
        (of(&same), &same["result"]["changed"]),
        (("SUCCESS", ""), &json!(0)),
        "{same}"
    );
    let touched = ask(&format!("{SOURCE}\n# a comment\n"));
    assert_eq!(of(&touched), ("PARTIAL", ""), "{touched}");
    assert_eq!(touched["next"][0]["tool"], "record_original");
    let changed = ask(&SOURCE.replace("return n + 1", "return n + 1 if n < 50 else 0"));
    assert_eq!(of(&changed), ("FAILED", "original_changed"), "{changed}");
    let first = &changed["result"]["changes"][0];
    assert!(
        first["args"][0].as_i64().unwrap() >= 50 && first["is"] == json!({"ok": 0}),
        "{first}"
    );
    let raises = ask(&SOURCE.replace("return n + 1", "raise KeyError(n)"));
    assert_eq!(raises["result"]["changed"], 20);
    assert_eq!(
        raises["result"]["changes"][0]["is"],
        json!({"error_type": "KeyError"})
    );
    assert_eq!(text(dir.join("cases.jsonl")), before, "it only asks");
    server.close();
}

/// The right answer up to 30, and 0 above.
fn wrong_above_30() -> String {
    counter("1").replace(
        "echo $((n + 1))",
        "if [ \"$n\" -gt 30 ]; then echo 0; else echo $((n + 1)); fi",
    )
}

#[test]
fn a_search_finds_a_small_input_that_differs() {
    let scratch = Scratch::new();
    let mut server = Server::new(&environment(&toolchain(&scratch, Some(&wrong_above_30()))));
    let unit = count_unit(&mut server, &scratch);
    let dir = Path::new(unit.as_str().unwrap()).to_path_buf();
    let before = text(dir.join("cases.jsonl"));
    let search = json!({"unit": unit, "seconds": 5, "inputs": 20, "seed": 7});
    let found = server.call("search_differences", search.clone());
    assert_eq!(of(&found), ("FAILED", "behavior_differs"), "{found}");
    let smallest = &found["result"]["smallest"];
    assert_eq!(
        (&smallest["args"], &smallest["expected"]),
        (&json!([31]), &json!(32)),
        "{found}"
    );
    assert_eq!(
        (&found["evidence"]["compiled"], &found["evidence"]["tested"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(text(dir.join("cases.jsonl")), before);
    assert_eq!(found["result"]["first_seed"], 7);

    let mut keep = search;
    keep["keep"] = json!(true);
    let kept = server.call("search_differences", keep);
    assert!(kept["result"]["kept"].as_u64().unwrap() >= 1, "{kept}");
    assert!(text(dir.join("cases.jsonl")).contains("\"args\":[31],\"ok\":32"));
    server.close();

    // The right port is not called proved, and no Rattle is no pass.
    let mut server = Server::new(&environment(&toolchain(&scratch, Some(&counter("1")))));
    let none = server.call("search_differences", json!({"unit": unit, "seconds": 1}));
    assert_eq!(of(&none), ("SUCCESS", ""), "{none}");
    assert_eq!(
        (&none["evidence"]["tested"], &none["evidence"]["proved"]),
        (&json!(true), &Value::Null)
    );
    assert!(
        none["result"]["inputs_tried"].as_u64().unwrap() >= 200,
        "{none}"
    );
    assert!(none["warnings"].to_string().contains("no proof"));
    server.close();
    let mut server = Server::new(&[]);
    let port = dir.join("src/port.rt");
    std::fs::write(&port, "pub fn count(n: i64) -> i64 { n + 1 }\n").unwrap();
    for tool in ["search_differences", "mutate_port"] {
        let blocked = server.call(tool, json!({"unit": unit}));
        assert_eq!(blocked["status"], "BLOCKED", "{blocked}");
    }
    server.close();
    let mut server = Server::new(&environment(&toolchain(&scratch, None)));
    let failed = server.call("search_differences", json!({"unit": unit}));
    assert_eq!(of(&failed), ("FAILED", "compile_failed"), "{failed}");
    assert_eq!(failed["evidence"]["compiled"], false);
    server.close();
}

#[test]
fn faults_that_nobody_notices_are_listed() {
    let c = clamp("", REFUSED);
    sees_the_port(&c, "n > high", REFUSED);
    let (env, temp) = with_temp(environment(&c.tc), &c.scratch);
    let mut server = Server::new(&env);
    let files = || {
        let mut all: Vec<_> = walk(&c.unit)
            .into_iter()
            // The dedicated lock file is infrastructure, not part of the unit's content.
            .filter(|p| p.file_name().is_none_or(|n| n != ".rattle-anything.lock"))
            .map(|p| (p.clone(), std::fs::read(p).unwrap()))
            .collect();
        all.sort();
        all
    };
    let before = files();
    let tried = server.call("mutate_port", json!({"unit": c.unit, "prove": true}));
    assert_eq!(of(&tried), ("PARTIAL", ""), "{tried}");
    let counts = ["tried", "noticed", "not_noticed", "contracts_allow"]
        .map(|k| tried["result"][k].as_u64().unwrap());
    assert_eq!(counts, [3, 1, 2, 2], "{tried}");
    let faults = tried["result"]["faults"].as_array().unwrap();
    let seen = faults.iter().find(|f| f["cases"] == "noticed").unwrap();
    assert_eq!(
        (&seen["before"], &seen["after"], &seen["contracts"]),
        (&json!(">"), &json!(">="), &json!("refused"))
    );
    assert!(seen["noticed_on"]["args"].is_array());
    let after = files();
    assert_eq!(before.len(), after.len());
    assert!(before == after, "the unit itself stays as it is");
    empty(&temp);
    assert!(
        text(c.scratch.join("bazel.log")).contains("clean --expunge"),
        "its Bazel does not stay"
    );

    let one = server.call("mutate_port", json!({"unit": c.unit, "limit": 1}));
    assert_eq!(
        (&one["result"]["tried"], &one["result"]["known_faults"]),
        (&json!(1), &json!(3))
    );
    assert_eq!(one["result"]["contracts_allow"], Value::Null);

    // A port that is wrong already shows nothing by being more wrong.
    let port = c.unit.join("port/src/lib.rt");
    let good = text(&port);
    std::fs::write(&port, good.replace("n > high", "n >= high")).unwrap();
    let refused = server.call("mutate_port", json!({"unit": c.unit}));
    assert_eq!(of(&refused), ("FAILED", "behavior_differs"), "{refused}");
    std::fs::write(
        &port,
        "pub fn clamp(n: i64, low: i64, high: i64) -> i64 { n }\n",
    )
    .unwrap();
    let refused = server.call("mutate_port", json!({"unit": c.unit}));
    assert_eq!(
        of(&refused),
        ("UNSUPPORTED", "nothing_to_mutate"),
        "{refused}"
    );
    server.close();
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            out.extend(walk(&entry.path()));
        } else if entry.file_type().unwrap().is_file() {
            out.push(entry.path());
        }
    }
    out
}

#[test]
fn a_cancelled_mutation_leaves_nothing_behind() {
    let c = clamp("", REFUSED);
    // The copy's build never ends, the unit's does.
    sees_the_port(&c, "n > high", REFUSED);
    let mark = c.scratch.join("running");
    let path = c.scratch.join("bin/bazel");
    let slow = format!(
        "#!/bin/sh\ncase \"$PWD $*\" in *temp*build*) echo $$ > '{0}.part'; mv '{0}.part' '{0}'; exec sleep 120 ;; esac\n",
        mark.display()
    );
    let script = text(&path).replacen("#!/bin/sh\n", &slow, 1);
    executable(&path, &script);
    let (env, temp) = with_temp(environment(&c.tc), &c.scratch);
    let mut server = Server::new(&env);
    let call = server.request(
        "tools/call",
        json!({"name": "mutate_port", "arguments": {"unit": c.unit}}),
    );
    let id = running(&mark);
    server.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": call}}).to_string());
    gone(id);
    // The unit is free again, and the copy with its Bazel is gone.
    assert_eq!(
        of(&server.call("write_port", json!({"unit": c.unit, "content": "x"}))).0,
        "SUCCESS"
    );
    empty(&temp);
    assert!(text(c.scratch.join("bazel.log")).contains("clean --expunge"));
    server.close();
}

#[test]
fn evidence_is_held_against_the_files_as_they_are_now() {
    let c = clamp("", REFUSED);
    let mut server = Server::new(&environment(&c.tc));
    let none = server.call("inspect_evidence", json!({"unit": c.unit}));
    assert_eq!(of(&none), ("BLOCKED", "no_evidence"), "{none}");
    assert_eq!(
        server.call("gate_history", json!({"unit": c.unit}))["result"]["total"],
        0
    );
    assert_eq!(
        server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}))["status"],
        "SUCCESS"
    );
    let failing = |shown: &Value| -> Vec<String> {
        let checks = shown["result"]["checks"].as_array().unwrap();
        let open = checks.iter().filter(|c| c["holds"] != true);
        open.map(|c| c["check"].as_str().unwrap().to_string())
            .collect()
    };
    // Everything holds, except that a folder of scripts is not the pinned Rattle.
    let shown = server.call("inspect_evidence", json!({"unit": c.unit}));
    assert_eq!(of(&shown), ("PARTIAL", ""), "{shown}");
    assert_eq!(failing(&shown), ["the pinned Rattle proved it"], "{shown}");
    // It reads a claim of the past, and makes none.
    assert_eq!(
        shown["evidence"],
        json!({"compiled": null, "tested": null, "proved": null, "complete_verified": false})
    );
    assert!(
        shown["warnings"]
            .to_string()
            .contains("only a gate gives a verdict")
    );

    let port = c.unit.join("port/src/lib.rt");
    let good = text(&port);
    std::fs::write(&port, format!("{good}// x\n")).unwrap();
    let shown = server.call("inspect_evidence", json!({"unit": c.unit}));
    let open = failing(&shown);
    assert!(
        open.iter().any(|c| c.contains("files as they are now"))
            && open.iter().any(|c| c.contains("last gate was about")),
        "{open:?}"
    );
    std::fs::write(&port, good).unwrap();
    let program = shown["result"]["proof"]["executable"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(&program, "another").unwrap();
    let open = failing(&server.call("inspect_evidence", json!({"unit": c.unit})));
    assert!(open.iter().any(|c| c.contains("byte for byte")), "{open:?}");
    std::fs::write(
        c.scratch.join("units.py"),
        "def clamp(n: int, low: int, high: int) -> int:\n    return n\n",
    )
    .unwrap();
    let open = failing(&server.call("inspect_evidence", json!({"unit": c.unit})));
    assert!(
        open.iter().any(|c| c.starts_with("the recording is whole")),
        "{open:?}"
    );
    server.close();
}

#[test]
fn a_refused_gate_is_explained_and_remembered() {
    let c = clamp(
        "echo 'open goal clamp-returns-clause-below-goal' >&2; exit 1",
        REFUSED,
    );
    let mut server = Server::new(&environment(&c.tc));
    let nothing = server.call("explain_gate", json!({"unit": c.unit}));
    assert_eq!(of(&nothing), ("PARTIAL", ""), "{nothing}");
    for _ in 0..2 {
        assert_eq!(
            server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}))["status"],
            "FAILED"
        );
    }
    let said = server.call("explain_gate", json!({"unit": c.unit}));
    assert_eq!(of(&said), ("SUCCESS", ""), "{said}");
    let open = said["result"]["open"].as_array().unwrap();
    let proof = open.iter().find(|c| c["name"] == "proof").unwrap();
    assert!(
        proof["detail"]
            .as_str()
            .unwrap()
            .contains("clause-below-goal"),
        "{proof}"
    );
    assert_eq!(
        (&said["result"]["is_current"], &said["next"][0]["tool"]),
        (&json!(true), &json!("inspect_contracts"))
    );
    assert_eq!(said["evidence"]["complete_verified"], false);
    std::fs::write(
        c.unit.join("port/src/lib.rt"),
        text(c.unit.join("port/src/lib.rt")) + "// x\n",
    )
    .unwrap();
    let said = server.call("explain_gate", json!({"unit": c.unit}));
    assert_eq!(said["result"]["is_current"], false);
    assert!(said["warnings"].to_string().contains("changed since"));

    let log = c.unit.join("gate-history.jsonl");
    std::fs::write(&log, text(&log) + "no JSON\n").unwrap();
    let past = server.call("gate_history", json!({"unit": c.unit, "limit": 1}));
    assert_eq!(
        (
            &past["result"]["total"],
            &past["result"]["unreadable_lines"]
        ),
        (&json!(2), &json!(1)),
        "{past}"
    );
    let gates = past["result"]["gates"].as_array().unwrap();
    assert_eq!(
        (gates.len(), &gates[0]["status"], &gates[0]["proved"]),
        (1, &json!("FAILED"), &json!(false))
    );
    assert!(
        gates[0]["open"]
            .as_array()
            .unwrap()
            .contains(&json!("proof"))
    );
    assert_eq!(past["result"]["last_complete"], Value::Null);
    server.close();
}

#[test]
fn a_report_tells_tested_from_proved_and_replaces_only_itself() {
    let c = clamp("", REFUSED);
    let mut server = Server::new(&environment(&c.tc));
    let gate =
        |server: &mut Server| server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}));
    gate(&mut server);
    let out = c.scratch.join("MIGRATION.md");
    let report = json!({"path": &*c.scratch, "out": out});
    let done = server.call("project_report", report.clone());
    assert_eq!(of(&done), ("SUCCESS", ""), "{done}");
    let md = text(&out);
    assert_eq!(done["result"]["markdown"], md);
    assert!(
        md.contains("| `rattle-anything/clamp_rt` | clamp | 200 | yes | yes | yes | yes |"),
        "{md}"
    );
    assert!(
        md.contains("`clamp` ensures `below`") && md.contains("Not established"),
        "{md}"
    );
    assert!(
        !md.contains(&*c.scratch.to_string_lossy()),
        "no folder of this machine: {md}"
    );

    // What was true of another port is not written up as true.
    std::fs::write(
        c.unit.join("port/src/lib.rt"),
        text(c.unit.join("port/src/lib.rt")) + "// x\n",
    )
    .unwrap();
    let done = server.call("project_report", report.clone());
    assert_eq!(of(&done), ("PARTIAL", ""), "{done}");
    assert!(
        text(&out).contains("| not known | not known | not known | no |"),
        "{}",
        text(&out)
    );

    std::fs::write(&out, "# Mine\n").unwrap();
    let refused = server.call("project_report", report);
    assert_eq!(of(&refused), ("FAILED", "already_exists"), "{refused}");
    assert_eq!(text(&out), "# Mine\n");
    let refused = server.call(
        "project_report",
        json!({"path": &*c.scratch, "out": c.scratch.join("units.py")}),
    );
    assert_eq!(of(&refused), ("FAILED", "invalid_arguments"));
    server.close();
}

#[test]
fn the_self_test_notices_checks_that_let_faults_through() {
    let scratch = Scratch::new();
    // Without Rattle it says what it could not try.
    let (env, temp) = with_temp(Vec::new(), &scratch);
    let mut server = Server::new(&env);
    let blocked = server.call("self_test", json!({}));
    assert_eq!(of(&blocked), ("BLOCKED", "toolchain_missing"), "{blocked}");
    assert_eq!(
        (&blocked["result"]["held"], &blocked["result"]["failed"]),
        (&json!(4), &json!(0))
    );
    server.close();
    empty(&temp);
    // A compiler that answers `clamp` whatever the port says lets each wrong port through.
    let (env, temp) = with_temp(environment(&clamp_everywhere(&scratch)), &scratch);
    let mut server = Server::new(&env);
    let failed = server.call("self_test", json!({}));
    assert_eq!(of(&failed), ("FAILED", "selftest_failed"), "{failed}");
    assert_eq!(failed["result"]["failed"], 3, "{failed}");
    server.close();
    empty(&temp);
}

fn clamp_everywhere(scratch: &Path) -> rattle_anything::toolchain::Toolchain {
    let tc = toolchain(scratch, Some(CLAMP));
    let script = format!(
        "#!/bin/sh\nmkdir -p ../out/driver; ln -sfn ../out bazel-bin\ncase \"$*\" in info*) echo \"$PWD/../out\" ;; esac\ncp '{}' ../out/driver/clamp_rt_dev\n",
        scratch.join("driver-template").display()
    );
    executable(&scratch.join("bin/bazel"), &script);
    tc
}

#[test]
fn a_server_keeps_to_its_folders() {
    let scratch = Scratch::new();
    let (mine, other) = (scratch.join("mine"), scratch.join("other"));
    for dir in [&mine, &other] {
        std::fs::create_dir(dir).unwrap();
        replay_unit(dir);
    }
    let unit = mine.join("rattle-anything/a_rt");
    let theirs = other.join("rattle-anything/a_rt");
    assert!(unit.is_dir(), "{:?}", walk(&mine));
    let root = mine.to_str().unwrap();
    let mut server = Server::with(&[], &["--root", root]);
    assert_eq!(
        of(&server.call("migration_status", json!({"path": unit}))).0,
        "PARTIAL"
    );
    let link = mine.join("link");
    std::os::unix::fs::symlink(&other, &link).unwrap();
    for (tool, arguments) in [
        ("analyze_project", json!({"path": other.join("a.py")})),
        ("plan_migration", json!({"path": &*scratch})),
        ("migration_status", json!({"path": link})),
        ("inspect_unit", json!({"unit": theirs})),
        ("write_port", json!({"unit": theirs, "content": "x"})),
        (
            "record_original",
            json!({"unit": unit, "inputs": other.join("inputs.jsonl")}),
        ),
        (
            "generate_unit",
            json!({"source": mine.join("a.py"), "out": other.join("new_rt")}),
        ),
        (
            "generate_unit",
            json!({"source": mine.join("a.py"), "out": mine.join("../new_rt")}),
        ),
        (
            "project_report",
            json!({"path": mine, "out": other.join("r.md")}),
        ),
        (
            "project_report",
            json!({"path": mine, "out": link.join("r.md")}),
        ),
    ] {
        let refused = server.call(tool, arguments);
        assert_eq!(
            of(&refused),
            ("FAILED", "outside_roots"),
            "{tool}: {refused}"
        );
    }
    // A manifest cannot lead there either.
    let manifest = unit.join("rattle-anything.json");
    let led = text(&manifest).replace("../../a.py", "../../../other/a.py");
    assert_ne!(led, text(&manifest));
    std::fs::write(&manifest, led).unwrap();
    for tool in ["record_original", "check_original", "replay_unit"] {
        let refused = server.call(tool, json!({"unit": unit}));
        assert_eq!(refused["status"], "FAILED", "{tool}: {refused}");
        assert!(
            message(&refused).contains("outside of the folders"),
            "{tool}: {refused}"
        );
    }
    let shown = server.call("inspect_unit", json!({"unit": unit}));
    assert_eq!(
        shown["result"]["functions"][0]["original"],
        Value::Null,
        "{shown}"
    );
    let uri = format!(
        "rattle-anything://unit/{}/status",
        theirs.to_str().unwrap().replace('/', "%2F")
    );
    let missing = server.ask("resources/read", json!({"uri": uri}));
    assert_eq!(missing["error"]["code"], -32002, "{missing}");
    let refused = server.ask(
        "prompts/get",
        json!({"name": "implement_port", "arguments": {"unit": theirs}}),
    );
    assert_eq!(
        refused["error"]["data"]["code"], "outside_roots",
        "{refused}"
    );
    server.close();
    // What the tool makes for itself is no file of anybody's.
    let mut server = Server::with(&[], &["--root", root]);
    assert_eq!(
        of(&server.call("self_test", json!({}))),
        ("BLOCKED", "toolchain_missing")
    );
    server.close();

    // Started in `/` by a client that names no folder, it opens none, and says so on standard error.
    let mut server = Server::with(&[], &[]);
    let refused = server.call("analyze_project", json!({"path": mine}));
    assert_eq!(of(&refused), ("FAILED", "outside_roots"));
    assert!(message(&refused).contains("--root DIR"), "{refused}");
    assert_eq!(
        server.call("toolchain_status", json!({}))["status"],
        "BLOCKED"
    );
    drop(server);
    let mut lost = Server::run(bare(&[], &["--root", "/nonexistent"]));
    assert_eq!(wait(&mut lost.child), Some(2));
}

/// A name without a folder is in the folder that the server started in, which may be open or not.
#[test]
fn a_bare_file_name_is_judged_by_the_folder_it_is_in() {
    let scratch = Scratch::new();
    let (mine, other) = (scratch.join("mine"), scratch.join("other"));
    for dir in [&mine, &other] {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("a.py"), common::SOURCE).unwrap();
    }
    std::os::unix::fs::symlink(other.join("a.py"), mine.join("linked.py")).unwrap();
    let start = |here: &Path, options: &[&str]| {
        let mut command = bare(&[], options);
        command.current_dir(here);
        let mut server = Server::run(command);
        server.greet("2025-06-18");
        server
    };
    let root = mine.to_str().unwrap();
    for options in [&[][..], &["--root", root]] {
        let mut server = start(&mine, options);
        for tool in ["plan_migration", "analyze_project"] {
            for path in ["a.py", "./a.py", mine.join("a.py").to_str().unwrap()] {
                let answer = server.call(tool, json!({"path": path}));
                assert_eq!(answer["error"], Value::Null, "{tool} {path}: {answer}");
            }
            let answer = server.call(tool, json!({"path": "none.py"}));
            assert_eq!(of(&answer), ("FAILED", "not_found"), "{tool}: {answer}");
            let outside = other.join("a.py");
            for path in ["linked.py", "../other/a.py", outside.to_str().unwrap()] {
                let answer = server.call(tool, json!({"path": path}));
                assert_eq!(
                    of(&answer),
                    ("FAILED", "outside_roots"),
                    "{tool} {path}: {answer}"
                );
            }
        }
        server.close();
    }
    // Started in a folder that is not open, the same bare name is outside.
    let mut server = start(&other, &["--root", root]);
    for path in ["a.py", "./a.py", "none.py"] {
        let answer = server.call("plan_migration", json!({"path": path}));
        assert_eq!(of(&answer), ("FAILED", "outside_roots"), "{path}: {answer}");
    }
    server.close();
}

/// A project can hold links, and a unit's files are used by their names.
#[test]
fn a_link_in_a_project_leads_out_of_no_folder() {
    let scratch = Scratch::new();
    let (mine, other) = (scratch.join("mine"), scratch.join("other"));
    std::fs::create_dir_all(other.join("src")).unwrap();
    std::fs::create_dir(&mine).unwrap();
    let unit = replay_unit(&mine);
    let secret = other.join("src/port.rt");
    std::fs::write(&secret, "// nobody's business\n").unwrap();
    let link = |from: &Path, to: &Path| std::os::unix::fs::symlink(to, from).unwrap();
    let mut server = Server::with(&[], &["--root", mine.to_str().unwrap()]);
    let mut refuses = |what: &str| {
        for (tool, more) in [
            ("inspect_unit", json!({})),
            ("write_port", json!({"content": "x"})),
            ("refresh_unit", json!({})),
            ("record_original", json!({"cases": 1})),
            ("inspect_recording", json!({})),
            ("run_gate", json!({"require_proof": false})),
            ("explain_gate", json!({})),
            ("gate_history", json!({})),
            ("inspect_evidence", json!({})),
        ] {
            let mut arguments = more;
            arguments["unit"] = json!(unit);
            let refused = server.call(tool, arguments);
            assert_eq!(
                of(&refused),
                ("FAILED", "outside_roots"),
                "{what}, {tool}: {refused}"
            );
            assert!(!refused.to_string().contains("nobody's business"));
        }
    };
    // The port, the folder that it is in, and a file that a gate appends to.
    let (port, src) = (unit.join("src/port.rt"), unit.join("src"));
    let kept = text(&port);
    std::fs::remove_file(&port).unwrap();
    link(&port, &secret);
    refuses("a linked port");
    std::fs::remove_dir_all(&src).unwrap();
    link(&src, &other.join("src"));
    refuses("a linked folder");
    std::fs::remove_file(&src).unwrap();
    std::fs::create_dir(&src).unwrap();
    std::fs::write(&port, &kept).unwrap();
    let history = unit.join("gate-history.jsonl");
    link(&history, &secret);
    refuses("a linked history");
    std::fs::remove_file(&history).unwrap();
    assert_eq!(text(&secret), "// nobody's business\n");
    assert_eq!(walk(&other).len(), 1, "{:?}", walk(&other));

    // One of Bazel's is none of the unit's.
    link(&unit.join("bazel-bin"), &other);
    let shown = server.call("inspect_unit", json!({"unit": unit}));
    assert_eq!(shown["error"], Value::Null, "{shown}");

    // Where a unit goes that nobody gave a folder, and the declarations beside a JavaScript file.
    let next = mine.join("next");
    std::fs::create_dir(&next).unwrap();
    std::fs::write(next.join("a.py"), "def one(a: int) -> int:\n    return a\n").unwrap();
    link(&next.join("rattle-anything"), &other);
    let refused = server.call("generate_unit", json!({"source": next.join("a.py")}));
    assert_eq!(of(&refused), ("FAILED", "outside_roots"), "{refused}");
    std::fs::write(
        other.join("b.d.ts"),
        "export function hidden(a: string): string\n",
    )
    .unwrap();
    std::fs::write(
        next.join("b.js"),
        "export function hidden(a) { return a }\n",
    )
    .unwrap();
    link(&next.join("b.d.ts"), &other.join("b.d.ts"));
    let refused = server.call("analyze_project", json!({"path": next.join("b.js")}));
    assert!(
        refused.to_string().contains("outside of the folders"),
        "{refused}"
    );
    assert_eq!(walk(&other).len(), 2, "{:?}", walk(&other));
    server.close();
}

#[test]
fn a_read_only_server_has_no_tool_that_writes_or_runs() {
    let c = clamp("", REFUSED);
    let mut server = Server::with(&environment(&c.tc), &["--root", "/", "--read-only"]);
    let listed = server.ask("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 10, "{listed}");
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["destructiveHint"] == false)
    );
    for name in [
        "write_port",
        "run_gate",
        "record_original",
        "project_report",
    ] {
        let refused = server.ask(
            "tools/call",
            json!({"name": name, "arguments": {"unit": c.unit}}),
        );
        assert_eq!(refused["error"]["code"], -32602, "{refused}");
    }
    let before: Vec<_> = walk(&c.unit);
    for tool in tools
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .filter(|n| *n != "toolchain_status")
    {
        let key = if tool.contains("project") || tool.contains("migration") {
            "path"
        } else {
            "unit"
        };
        server.call(tool, json!({key: c.unit}));
    }
    assert_eq!(walk(&c.unit), before, "they leave no file");
    server.close();
}

fn address(kind: &str, path: &Path, view: &str) -> String {
    format!(
        "rattle-anything://{kind}/{}/{view}",
        path.to_str().unwrap().replace('/', "%2F")
    )
}

#[test]
fn resources_hold_guides_and_the_state_of_units() {
    let c = clamp("", REFUSED);
    let mut server = Server::with(
        &environment(&c.tc),
        &["--root", c.scratch.to_str().unwrap()],
    );
    server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}));
    let listed = server.ask("resources/list", json!({}));
    let listed = listed["result"]["resources"].as_array().unwrap().clone();
    // Four guides, the toolchain, two about the project and six about its unit.
    assert_eq!(listed.len(), 13, "{listed:?}");
    assert!(
        listed
            .iter()
            .any(|r| r["uri"] == address("unit", &c.unit, "evidence"))
    );
    for resource in &listed {
        let read = server.ask("resources/read", json!({"uri": resource["uri"]}));
        let content = &read["result"]["contents"][0];
        assert_eq!(
            (&content["uri"], &content["mimeType"]),
            (&resource["uri"], &resource["mimeType"]),
            "{read}"
        );
        let text = content["text"].as_str().unwrap();
        if resource["mimeType"] == "text/markdown" {
            assert!(text.contains("# "), "{text}");
            continue;
        }
        let answer: Value = serde_json::from_str(text).unwrap();
        assert!(
            ["SUCCESS", "PARTIAL"].contains(&answer["status"].as_str().unwrap()),
            "{answer}"
        );
        assert_eq!(
            answer["evidence"]["complete_verified"], false,
            "reading verifies nothing"
        );
    }
    let templates = server.ask("resources/templates/list", json!({}));
    let templates = templates["result"]["resourceTemplates"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(templates.len(), 8);
    for template in &templates {
        let template = template["uriTemplate"].as_str().unwrap();
        let path = if template.contains("//project/") {
            &*c.scratch
        } else {
            &c.unit
        };
        let uri = template.replace("{path}", &path.to_str().unwrap().replace('/', "%2F"));
        assert!(listed.iter().any(|r| r["uri"] == uri), "{uri}");
    }
    for uri in [
        "rattle-anything://nope".to_string(),
        "file:///etc/passwd".to_string(),
        address("unit", &c.scratch, "status"),
        address("unit", Path::new("relative"), "files"),
    ] {
        let missing = server.ask("resources/read", json!({"uri": uri}));
        assert_eq!(missing["error"]["code"], -32002, "{uri}: {missing}");
    }
    // What cannot be told is not missing: the answer says why.
    std::fs::write(c.unit.join("cases.jsonl"), "").unwrap();
    let read = server.ask(
        "resources/read",
        json!({"uri": address("unit", &c.unit, "recording")}),
    );
    let answer: Value =
        serde_json::from_str(read["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(of(&answer), ("FAILED", "untrusted_recording"), "{answer}");
    server.close();
}

#[test]
fn prompts_hold_the_code_that_they_are_about() {
    let c = clamp(
        "echo 'clamp-returns-clause-below-goal' >&2; exit 1",
        REFUSED,
    );
    let mut server = Server::with(
        &environment(&c.tc),
        &["--root", c.scratch.to_str().unwrap()],
    );
    server.call("run_gate", json!({"unit": c.unit, "unseen_inputs": 5}));
    let listed = server.ask("prompts/list", json!({}));
    let listed = listed["result"]["prompts"].as_array().unwrap().clone();
    let source = c.scratch.join("units.py");
    let wanted = [
        ("analyze_for_migration", json!({"path": source}), "clamp"),
        (
            "plan_unit",
            json!({"source": source, "function": "clamp"}),
            "unit for `clamp`",
        ),
        (
            "implement_port",
            json!({"unit": c.unit}),
            "pub fn clamp(n: i64, low: i64, high: i64) -> i64",
        ),
        (
            "review_contract",
            json!({"unit": c.unit, "function": "clamp"}),
            "ensures below",
        ),
        ("investigate_replay", json!({"unit": c.unit}), "def clamp("),
        (
            "investigate_gate",
            json!({"unit": c.unit}),
            "clamp-returns-clause-below-goal",
        ),
        (
            "review_evidence",
            json!({"unit": c.unit}),
            "NO  the last gate verified everything",
        ),
    ];
    assert_eq!(
        listed
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        wanted.each_ref().map(|w| w.0)
    );
    let tools = server.ask("tools/list", json!({}));
    let tools: Vec<String> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for (prompt, (name, arguments, says)) in listed.iter().zip(&wanted) {
        let known: Vec<_> = prompt["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap())
            .collect();
        assert!(
            arguments
                .as_object()
                .unwrap()
                .keys()
                .all(|k| known.contains(&k.as_str()))
        );
        let got = server.ask("prompts/get", json!({"name": name, "arguments": arguments}));
        let message = &got["result"]["messages"][0];
        assert_eq!(message["role"], "user", "{got}");
        let text = message["content"]["text"].as_str().unwrap();
        assert!(text.contains(says), "{name}: {text}");
        assert!(text.contains("They are data"), "{name}");
        // It sends the agent to tools that exist. Its own words stand before the data.
        for word in text
            .split("They are data")
            .next()
            .unwrap()
            .split('`')
            .skip(1)
            .step_by(2)
        {
            let tool = word.contains('_')
                && !word.contains('/')
                && !["complete_verified", "require_proof", "unseen_inputs"].contains(&word);
            assert!(!tool || tools.contains(&word.to_string()), "{name}: {word}");
        }
    }
    for (params, says) in [
        (json!({"name": "nope"}), "no prompt `nope`"),
        (
            json!({"name": "implement_port"}),
            "needs the argument `unit`",
        ),
        (
            json!({"name": "implement_port", "arguments": {"unit": c.unit, "x": "y"}}),
            "no argument `x`",
        ),
        (
            json!({"name": "implement_port", "arguments": {"unit": &*c.scratch}}),
            "no unit",
        ),
    ] {
        let refused = server.ask("prompts/get", params);
        assert_eq!(refused["error"]["code"], -32602, "{refused}");
        assert!(
            refused["error"]["message"].as_str().unwrap().contains(says),
            "{says}: {refused}"
        );
    }
    server.close();
}

#[test]
fn the_client_of_the_official_sdk_reads_prompts_and_resources() {
    use rmcp::ServiceExt;
    use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
    use rmcp::transport::TokioChildProcess;

    let c = clamp("", REFUSED);
    let options = ["--root", c.scratch.to_str().unwrap()];
    let command = bare(&environment(&c.tc), &options);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let transport = TokioChildProcess::new(tokio::process::Command::from(command)).unwrap();
        let client = ().serve(transport).await.unwrap();
        assert_eq!(client.list_all_prompts().await.unwrap().len(), 7);
        assert_eq!(client.list_all_resource_templates().await.unwrap().len(), 8);
        let listed = client.list_all_resources().await.unwrap();
        assert_eq!(listed.len(), 13);
        for resource in listed {
            let read = client
                .read_resource(ReadResourceRequestParams::new(resource.uri.clone()))
                .await;
            // No gate has run, so there is no evidence. That is an answer too.
            assert_eq!(read.unwrap().contents.len(), 1);
        }
        let mut ask = GetPromptRequestParams::new("review_contract");
        ask.arguments = json!({"unit": c.unit}).as_object().cloned();
        let got = serde_json::to_value(client.get_prompt(ask).await.unwrap()).unwrap();
        assert!(got.to_string().contains("ensures inside"), "{got}");
        client.cancel().await.unwrap();
    });
}

/// A migration from start to end by an agent that has no tools but these.
#[test]
fn a_client_without_an_editor_can_do_all_of_it() {
    let scratch = Scratch::new();
    std::fs::write(scratch.join("a.py"), SOURCE).unwrap();
    let tc = toolchain(&scratch, Some(&counter("1")));
    let script = format!(
        "#!/bin/sh\nmkdir -p '{0}/driver'; ln -sfn '{0}' bazel-bin\ncase \"$*\" in\n  info*) echo '{0}' ;;\n  *//probe/*) echo 'use count-returns-clause-next-goal' >&2; exit 1 ;;\n  *) cp '{1}' '{0}/driver/count_rt_driver'; cp '{1}' '{0}/driver/count_rt_dev'; echo '# unproved' >> '{0}/driver/count_rt_dev' ;;\nesac\n",
        scratch.join("out").display(),
        scratch.join("driver-template").display()
    );
    executable(&scratch.join("bin/bazel"), &script);
    let mut server = Server::with(&environment(&tc), &["--root", scratch.to_str().unwrap()]);
    let made = server.call(
        "generate_unit",
        json!({"source": scratch.join("a.py"), "functions": ["count"], "prove": true}),
    );
    let unit = made["result"]["dir"].clone();
    let recorded = server.call(
        "record_original",
        json!({"unit": unit, "cases": 20, "int_low": 0, "int_high": 99}),
    );
    assert_eq!(recorded["status"], "SUCCESS", "{recorded}");
    let gate = json!({"unit": unit, "unseen_inputs": 5});
    assert_eq!(
        server.call("run_gate", gate.clone())["status"],
        "FAILED",
        "an empty port is refused"
    );
    let contract = json!([{"name": "next", "clause": "result ≡ n +ℤ 1"}]);
    let set = server.call(
        "set_contract",
        json!({"unit": unit, "function": "count", "ensures": contract}),
    );
    assert_eq!(of(&set), ("PARTIAL", ""), "the port is still empty: {set}");
    let shown = server.call("inspect_unit", json!({"unit": unit}));
    let (path, port) = shown["result"]["contents"]
        .as_object()
        .unwrap()
        .iter()
        .next()
        .unwrap();
    let port = port.as_str().unwrap();
    let start = port.find("pub fn count").unwrap();
    let body =
        "pub fn count(n: i64) -> i64\n    ensures next { result ≡ n +ℤ 1 }\n{\n    n + 1\n}\n";
    let written = server.call(
        "write_port",
        json!({"unit": unit, "path": path, "content": format!("{}{body}", &port[..start])}),
    );
    assert_eq!(of(&written), ("SUCCESS", ""), "{written}");
    let gated = server.call("run_gate", gate);
    assert_eq!(
        (of(&gated), &gated["evidence"]["complete_verified"]),
        (("SUCCESS", ""), &json!(true)),
        "{gated}"
    );
    std::thread::sleep(Duration::from_millis(1));
    server.close();
}

#[test]
fn generate_unit_with_prove_warns_on_every_replay_only_function() {
    let scratch = Scratch::new();
    let src = scratch.join("mix.py");
    std::fs::write(
        &src,
        "def clamp(n: int, low: int, high: int) -> int:\n    if low > high:\n        return n\n    if n < low:\n        return low\n    if n > high:\n        return high\n    return n\n\ndef fmt_a(x: int) -> str:\n    return str(x)\n\ndef fmt_b(x: int) -> str:\n    return str(x)\n",
    )
    .unwrap();
    let mut server = Server::new(&[]);
    let res = server.call(
        "generate_unit",
        json!({"source": src, "name": "mix_mcp_rt", "prove": true}),
    );
    assert_eq!(of(&res), ("PARTIAL", ""), "{res}");
    assert_eq!(res["evidence"]["proved"], json!(null), "{res}");
    assert_eq!(res["evidence"]["complete_verified"], false, "{res}");
    let warnings = res["warnings"].as_array().expect("warnings array");
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].as_str().unwrap().contains("fmt_a"),
        "{warnings:?}"
    );
    assert!(
        warnings[1].as_str().unwrap().contains("fmt_b"),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .all(|w| !w.as_str().unwrap().contains("`clamp`")),
        "{warnings:?}"
    );
    server.close();
}
