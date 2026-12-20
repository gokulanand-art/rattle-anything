//! Generated from rattle-anything.json; do not edit. Protocol:
//! rattle-anything/driver@1: one stdin line per case, `<fn>\t<arg>...`, one stdout line
//! with the encoded result or `error\t<Class>`.

mod port;

use std::io::Read as _;

fn protocol_error() -> String {
    "error\tProtocol".to_string()
}

fn dec_str(s: &str) -> Option<String> {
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

fn enc_str(s: &str) -> String {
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

fn run(line: &str) -> String {
    let fields: Vec<&str> = line.split('\t').collect();
    match fields.first().copied().unwrap_or("") {
        "reverseWords" => {
            if fields.len() != 2 {
                return protocol_error();
            }
            let a0 = match dec_str(fields[1]) {
                Some(value) => value,
                None => return protocol_error(),
            };
            enc_str(&port::reverseWords(&a0))
        }
        "uniqueWords" => {
            if fields.len() != 2 {
                return protocol_error();
            }
            let a0 = match dec_str(fields[1]) {
                Some(value) => value,
                None => return protocol_error(),
            };
            port::uniqueWords(&a0).iter().map(|v| enc_str(v)).collect::<Vec<String>>().join(",")
        }
        "bracketDepth" => {
            if fields.len() != 2 {
                return protocol_error();
            }
            let a0 = match dec_str(fields[1]) {
                Some(value) => value,
                None => return protocol_error(),
            };
            port::bracketDepth(&a0).to_string()
        }
        _ => "error\tUnknownFunction".to_string(),
    }
}

fn main() {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        println!("{}", protocol_error());
        return;
    }
    for line in input.lines() {
        if !line.is_empty() {
            println!("{}", run(line));
        }
    }
}
