//! Generated from rattle-anything.json; do not edit. Protocol:
//! rattle-anything/driver@1: one stdin line per case, `<fn>\t<arg>...`, one stdout line
//! with the encoded result or `error\t<Class>`.

use std::io::Read as _;

fn protocol_error() -> String {
    "error\tProtocol".to_string()
}

fn dec_int(s: &str) -> Option<i64> {
    s.parse::<i64>().ok()
}

fn run(line: &str) -> String {
    let fields: Vec<&str> = line.split('\t').collect();
    match fields.first().copied().unwrap_or("") {
        "middle" => {
            if fields.len() != 4 {
                return protocol_error();
            }
            let a0 = match dec_int(fields[1]) {
                Some(value) => value,
                None => return protocol_error(),
            };
            let a1 = match dec_int(fields[2]) {
                Some(value) => value,
                None => return protocol_error(),
            };
            let a2 = match dec_int(fields[3]) {
                Some(value) => value,
                None => return protocol_error(),
            };
            middle_rt_contract::middle(a0, a1, a2).to_string()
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
