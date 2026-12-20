//! The generated program around a port, and the encoding of its lines.
//!
//! A line is fields between tabs. In a string, a backslash starts an escape: `\\`, `\t`, `\n`, `\r`,
//! `\c` for a comma, and `\e` for the empty string. So a field holds a comma only between the items
//! of a list, and a list with one empty string differs from an empty list.

use std::collections::BTreeSet;

use crate::types::Type;
use crate::unit::{DRIVER_PROTOCOL, Unit};

/// The driver, in the Rust dialect: it reads lines, calls the functions in `path` and prints. A field
/// that it can't decode is an error, and never a default value.
pub fn main_rs(unit: &Unit, path: &str, items: &str) -> String {
    let mut arms = String::new();
    let mut used = Vec::new();
    for f in &unit.functions {
        let need = f.params.len() + 1;
        arms.push_str(&format!(
            "        \"{}\" => {{\n            if fields.len() != {need} {{\n                return protocol_error();\n            }}\n",
            f.name
        ));
        for (i, p) in f.params.iter().enumerate() {
            used.push(Use::Decode(p.ty.clone()));
            arms.push_str(&format!(
                "            let a{i} = match {}(fields[{}]) {{\n                Some(value) => value,\n                None => return protocol_error(),\n            }};\n",
                decoder(&p.ty),
                i + 1
            ));
        }
        let args: Vec<String> = f
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| match p.ty {
                Type::Str => format!("&a{i}"),
                _ => format!("a{i}"),
            })
            .collect();
        used.push(Use::Encode(f.returns.clone()));
        let call = format!("{path}::{}({})", f.name, args.join(", "));
        let shown = match &f.returns {
            Type::Int | Type::Float => format!("{call}.to_string()"),
            Type::Bool => format!("enc_bool({call})"),
            Type::Str => format!("enc_str(&{call})"),
            Type::Unit => format!("{{ {call}; \"unit\".to_string() }}"),
            Type::List(item) => {
                let one = match **item {
                    Type::Str => "enc_str(v)",
                    Type::Bool => "enc_bool(*v)",
                    _ => "v.to_string()",
                };
                format!("{call}.iter().map(|v| {one}).collect::<Vec<String>>().join(\",\")")
            }
        };
        arms.push_str(&format!("            {shown}\n        }}\n"));
    }
    let helpers = helpers(&used);
    format!(
        "//! Generated from rattle-anything.json; do not edit. Protocol:\n\
         //! {DRIVER_PROTOCOL}: one stdin line per case, `<fn>\\t<arg>...`, one stdout line\n\
         //! with the encoded result or `error\\t<Class>`.\n\n\
         {items}use std::io::Read as _;\n\n\
         fn protocol_error() -> String {{\n    \"error\\tProtocol\".to_string()\n}}\n\n\
         {helpers}\
         fn run(line: &str) -> String {{\n\
         \x20   let fields: Vec<&str> = line.split('\\t').collect();\n\
         \x20   match fields.first().copied().unwrap_or(\"\") {{\n{arms}\
         \x20       _ => \"error\\tUnknownFunction\".to_string(),\n\
         \x20   }}\n\
         }}\n\n\
         fn main() {{\n\
         \x20   let mut input = String::new();\n\
         \x20   if std::io::stdin().read_to_string(&mut input).is_err() {{\n\
         \x20       println!(\"{{}}\", protocol_error());\n\
         \x20       return;\n\
         \x20   }}\n\
         \x20   for line in input.lines() {{\n\
         \x20       if !line.is_empty() {{\n\
         \x20           println!(\"{{}}\", run(line));\n\
         \x20       }}\n\
         \x20   }}\n\
         }}\n"
    )
}

enum Use {
    Decode(Type),
    Encode(Type),
}

fn decoder(t: &Type) -> &'static str {
    match t {
        Type::Int => "dec_int",
        Type::Float => "dec_float",
        Type::Bool => "dec_bool",
        Type::Str | Type::Unit => "dec_str",
        Type::List(item) => match **item {
            Type::Int => "dec_ints",
            Type::Float => "dec_floats",
            Type::Bool => "dec_bools",
            _ => "dec_strs",
        },
    }
}

/// Only what this unit needs: in a proved unit, every function here is proved safe with the rest.
fn helpers(used: &[Use]) -> String {
    let mut out = BTreeSet::new();
    for u in used {
        match u {
            Use::Decode(t) => {
                let item = match t {
                    Type::List(item) => {
                        let (many, one) = (decoder(t), decoder(item));
                        out.insert(format!(
                            "fn {many}(s: &str) -> Option<{}> {{\n    let mut out = Vec::new();\n    if s.is_empty() {{\n        return Some(out);\n    }}\n    for part in s.split(',') {{\n        match {one}(part) {{\n            Some(value) => out.push(value),\n            None => return None,\n        }}\n    }}\n    Some(out)\n}}\n\n",
                            t.rattle()
                        ));
                        item
                    }
                    scalar => scalar,
                };
                out.insert(
                    match item {
                        Type::Int => "fn dec_int(s: &str) -> Option<i64> {\n    s.parse::<i64>().ok()\n}\n\n",
                        Type::Float => "fn dec_float(s: &str) -> Option<f64> {\n    s.parse::<f64>().ok()\n}\n\n",
                        Type::Bool => "fn dec_bool(s: &str) -> Option<bool> {\n    match s {\n        \"true\" => Some(true),\n        \"false\" => Some(false),\n        _ => None,\n    }\n}\n\n",
                        _ => DEC_STR,
                    }
                    .to_string(),
                );
            }
            Use::Encode(t) => {
                let item = match t {
                    Type::List(item) => item,
                    scalar => scalar,
                };
                match item {
                    Type::Bool => {
                        out.insert("fn enc_bool(v: bool) -> String {\n    if v { \"true\".to_string() } else { \"false\".to_string() }\n}\n\n".to_string());
                    }
                    Type::Str => {
                        out.insert(ENC_STR.to_string());
                    }
                    _ => {}
                }
            }
        }
    }
    out.into_iter().collect()
}

const DEC_STR: &str = r#"fn dec_str(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('c') => out.push(','),
                Some('e') => {}
                _ => return None,
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

"#;

const ENC_STR: &str = r#"fn enc_str(s: &str) -> String {
    let mut out = String::new();
    if s.is_empty() {
        out.push_str("\\e");
    }
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ',' => out.push_str("\\c"),
            _ => out.push(c),
        }
    }
    out
}

"#;

pub fn escape(s: &str) -> String {
    if s.is_empty() {
        return "\\e".to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ',' => out.push_str("\\c"),
            _ => out.push(c),
        }
    }
    out
}

/// `None` for an escape that no driver writes.
pub fn unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            'c' => out.push(','),
            'e' => {}
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_round_trip() {
        for s in [
            "plain",
            "a\tb",
            "x,y",
            "back\\slash",
            "\\c",
            "line\r\nbreak",
            "",
            "é🦄",
        ] {
            let sent = escape(s);
            assert!(!sent.contains([',', '\t', '\n', '\r']) && !sent.is_empty());
            assert_eq!(unescape(&sent).as_deref(), Some(s), "{s:?}");
        }
        assert_eq!(unescape("a\\x"), None);
        assert_eq!(unescape("a\\"), None);
    }

    fn unit(functions: serde_json::Value) -> Unit {
        serde_json::from_value(serde_json::json!({
            "schema": crate::unit::SCHEMA, "crate_name": "a_rt", "source": "../a.py",
            "language": "python", "driver_protocol": DRIVER_PROTOCOL, "functions": functions
        }))
        .unwrap()
    }

    #[test]
    fn arguments_come_after_the_name_and_helpers_are_the_ones_used() {
        let text = main_rs(
            &unit(serde_json::json!([{
                "name": "at", "returns": "bool",
                "params": [{"name": "text", "type": "string"}, {"name": "ns", "type": "list<int>"}]
            }])),
            "port",
            "mod port;\n\n",
        );
        for part in [
            "dec_str(fields[1])",
            "dec_ints(fields[2])",
            "fn dec_int(",
            "enc_bool(port::at(&a0, a1))",
            "fields.len() != 3",
            "mod port;",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(
            !text.contains("enc_str") && !text.contains("dec_float"),
            "{text}"
        );
    }

    /// The driver's dialect is close enough to Rust for `rustc` to run the same code.
    #[test]
    fn the_generated_code_works_as_rust() {
        let dir =
            std::env::temp_dir().join(format!("rattle-anything-driver-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut functions = Vec::new();
        let mut port = String::new();
        for (n, t) in ["int", "float", "bool", "string"].iter().enumerate() {
            for (m, wire) in [t.to_string(), format!("list<{t}>")].iter().enumerate() {
                let ty = Type::try_from(wire.clone()).unwrap();
                let body = if ty == Type::Str {
                    "v.to_string()"
                } else {
                    "v"
                };
                port.push_str(&format!(
                    "pub fn f{n}{m}(v: {}) -> {} {{ {body} }}\n",
                    ty.parameter(),
                    ty.rattle()
                ));
                functions.push(serde_json::json!({
                    "name": format!("f{n}{m}"), "returns": wire,
                    "params": [{"name": "v", "type": wire}]
                }));
            }
        }
        let text = main_rs(&unit(functions.into()), "port", "mod port;\n\n");
        std::fs::write(dir.join("main.rs"), text).unwrap();
        std::fs::write(dir.join("port.rs"), port).unwrap();
        let mut rustc = std::process::Command::new("rustc");
        rustc
            .args(["--edition", "2024", "main.rs", "-o", "driver"])
            .current_dir(&dir);
        let built =
            crate::process::output(&mut rustc, std::time::Duration::from_secs(120)).unwrap();
        assert!(built.success(), "{}", built.stderr_text());
        let lines = [
            "f00\t-9223372036854775808",
            "f01\t1,-2,3",
            "f01\t",
            "f10\t-0",
            "f11\t0.5,0.000001",
            "f20\ttrue",
            "f21\tfalse,true",
            "f30\ta\\cb\\\\\\n",
            "f30\t\\e",
            "f31\t\\e",
            "f31\t",
            "f31\ta\\cb,\\e,c",
        ];
        let mut driver = std::process::Command::new(dir.join("driver"));
        let bad = ["f00\tx", "f00", "f20\t1", "f30\t\\x", "nope"];
        let input = lines
            .iter()
            .chain(&bad)
            .map(|l| format!("{l}\n"))
            .collect::<String>();
        let limit = std::time::Duration::from_secs(20);
        let ran = crate::process::output_with_input(&mut driver, input.as_bytes(), limit).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let text = ran.stdout_text();
        let got: Vec<&str> = text.lines().collect();
        for (line, answer) in lines.iter().zip(&got) {
            assert_eq!(line.split_once('\t').unwrap().1, *answer, "{line}");
        }
        assert!(
            got[lines.len()..].iter().all(|a| a.starts_with("error\t")),
            "{got:?}"
        );
        assert_eq!(got.len(), lines.len() + bad.len());
    }
}
