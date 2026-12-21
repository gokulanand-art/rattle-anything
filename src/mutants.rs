//! Small deliberate faults in a port, to see whether the recorded cases and the contracts notice them.
//! Only code inside function bodies is changed: never a contract, a comment, a text or an attribute.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mutant {
    pub line: usize,
    pub before: String,
    pub after: String,
    #[serde(skip)]
    at: usize,
}

impl Mutant {
    /// The port with this one fault.
    pub fn apply(&self, port: &str) -> String {
        let (head, tail) = port.split_at(self.at);
        format!("{head}{}{}", self.after, &tail[self.before.len()..])
    }
}

/// Operators stand between spaces, as in formatted code. So `->`, `=>` and a type's `<` are not meant.
const OPERATORS: [(&str, &str); 11] = [
    ("<=", "<"),
    (">=", ">"),
    ("==", "!="),
    ("!=", "=="),
    ("&&", "||"),
    ("||", "&&"),
    ("<", "<="),
    (">", ">="),
    ("+", "-"),
    ("-", "+"),
    ("*", "+"),
];

/// The bytes of `port` that are code inside a function's body.
fn bodies(port: &str) -> Vec<bool> {
    let bytes = port.as_bytes();
    let mut code = vec![false; bytes.len()];
    // For each open brace, whether it belongs to a body. A clause of a contract has braces too.
    let mut open: Vec<bool> = Vec::new();
    let mut clause = false;
    let mut at = 0;
    while at < bytes.len() {
        let rest = &port[at..];
        let skip = |to: Option<usize>| to.unwrap_or(rest.len());
        if rest.starts_with("//") {
            at += skip(rest.find('\n'));
            continue;
        }
        if rest.starts_with("/*") {
            at += skip(rest.find("*/").map(|n| n + 2));
            continue;
        }
        if rest.starts_with("#[") {
            let mut depth = 0_usize;
            let mut end = 1;
            let raw = rest.as_bytes();
            while end < raw.len() {
                match raw[end] {
                    b'"' => {
                        end += 1;
                        while end < raw.len() && raw[end] != b'"' {
                            end += if raw[end] == b'\\' { 2 } else { 1 };
                        }
                        end += 1;
                    }
                    b'[' => {
                        depth += 1;
                        end += 1;
                    }
                    b']' => {
                        end += 1;
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    _ => end += 1,
                }
            }
            at += end.min(rest.len());
            while !port.is_char_boundary(at) {
                at += 1;
            }
            continue;
        }
        // Raw strings: r"...", r#"..."#, br"...", br#"..."#
        if (bytes[at] == b'r' || rest.starts_with("br"))
            && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric())
            && rest.len() > 1
        {
            let after_prefix = if rest.starts_with("br") { 2 } else { 1 };
            let hashes = rest.as_bytes()[after_prefix..]
                .iter()
                .take_while(|b| **b == b'#')
                .count();
            if rest.as_bytes().get(after_prefix + hashes) == Some(&b'"') {
                let closer = format!("\"{}", "#".repeat(hashes));
                let body_start = after_prefix + hashes + 1;
                let end = rest[body_start..]
                    .find(&closer)
                    .map_or(rest.len(), |n| body_start + n + closer.len());
                at += end;
                while !port.is_char_boundary(at) {
                    at += 1;
                }
                continue;
            }
        }
        if bytes[at] == b'"' {
            let mut end = 1;
            while end < rest.len() && rest.as_bytes()[end] != b'"' {
                end += if rest.as_bytes()[end] == b'\\' { 2 } else { 1 };
            }
            at += (end + 1).min(rest.len());
            while !port.is_char_boundary(at) {
                at += 1;
            }
            continue;
        }
        // A character, not a lifetime.
        if bytes[at] == b'\'' {
            let mut chars = rest.char_indices().skip(1);
            let length = match chars.next() {
                Some((_, '\\')) => rest[2..].find('\'').filter(|n| *n < 12).map(|n| {
                    // `'\''` closes one later.
                    if n == 0 { 4 } else { n + 3 }
                }),
                Some(_) => chars.next().filter(|(_, c)| *c == '\'').map(|(n, _)| n + 1),
                None => None,
            };
            if let Some(length) = length {
                at += length.min(rest.len());
                continue;
            }
        }
        let word = |w: &str| {
            rest.starts_with(w)
                && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric())
                && rest[w.len()..].starts_with(|c: char| c.is_whitespace())
        };
        if open.is_empty()
            && ["ensures", "requires", "decreases", "where"]
                .iter()
                .any(|w| word(w))
        {
            clause = true;
        }
        match bytes[at] {
            b'{' => {
                let body = open.last().copied().unwrap_or(!clause);
                open.push(body);
                clause = false;
            }
            b'}' => {
                open.pop();
            }
            _ => code[at] = open.last() == Some(&true),
        }
        at += 1;
        while !port.is_char_boundary(at) {
            at += 1;
        }
    }
    code
}

/// Every fault that is known for `port`, in its order.
pub fn all(port: &str) -> Vec<Mutant> {
    let code = bodies(port);
    let bytes = port.as_bytes();
    let space = |at: Option<usize>| {
        at.and_then(|at| bytes.get(at))
            .is_some_and(|b| b.is_ascii_whitespace())
    };
    let word = |at: Option<usize>| {
        at.and_then(|at| bytes.get(at))
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'.')
    };
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !code[at] || !port.is_char_boundary(at) {
            at += 1;
            continue;
        }
        let rest = &port[at..];
        let mut found: Option<(String, String)> = None;
        for (before, after) in OPERATORS {
            if rest.starts_with(before)
                && space(at.checked_sub(1))
                && space(Some(at + before.len()))
            {
                found = Some((before.to_string(), after.to_string()));
                break;
            }
        }
        if !word(at.checked_sub(1)) {
            for (before, after) in [("true", "false"), ("false", "true")] {
                if rest.starts_with(before) && !word(Some(at + before.len())) {
                    found = Some((before.to_string(), after.to_string()));
                }
            }
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let (Ok(n), false) = (digits.parse::<u32>(), word(Some(at + digits.len()))) {
                found = Some((digits, (u64::from(n) + 1).to_string()));
            }
        }
        let length = found.as_ref().map_or(1, |(before, _)| before.len());
        if let Some((before, after)) = found {
            let line = port[..at].matches('\n').count() + 1;
            out.push(Mutant {
                line,
                before,
                after,
                at,
            });
        }
        at += length;
    }
    out
}

/// At most `limit` of them, from all over the port.
pub fn some(all: Vec<Mutant>, limit: usize) -> Vec<Mutant> {
    let (total, limit) = (all.len(), limit.min(all.len()));
    let mut all: Vec<_> = all.into_iter().map(Some).collect();
    (0..limit)
        .filter_map(|n| all[n * total / limit].take())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_code_in_bodies_is_changed() {
        let port = "//! a < b\n#[total]\npub fn f(a: i64, b: &str) -> Vec<i64>\n    ensures low { 1 < result }\n    ensures high { result < 9 }\n{\n    // x < 1\n    let s = \"a < b \\\" + 1\";\n    let c = '\\'';\n    let d = '\"';\n    if a < 10 && b == s { return g::<i64>(a1) }\n    match a { 0 => true, _ => é }\n}\nconst N: i64 = 5;\npub fn g() -> bool { 1.5 > x - 2 }\n";
        let got: Vec<_> = all(port)
            .into_iter()
            .map(|m| (m.line, m.before, m.after))
            .collect();
        let want = [
            (11, "<", "<="),
            (11, "10", "11"),
            (11, "&&", "||"),
            (11, "==", "!="),
            (12, "0", "1"),
            (12, "true", "false"),
            (15, ">", ">="),
            (15, "-", "+"),
            (15, "2", "3"),
        ];
        let want: Vec<_> = want
            .iter()
            .map(|(l, b, a)| (*l, b.to_string(), a.to_string()))
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn a_fault_changes_one_place() {
        let port = "fn f(n: i64) -> i64 { if n < 1 { n + 1 } else { n } }\n";
        let all = all(port);
        assert_eq!(
            all[0].apply(port),
            "fn f(n: i64) -> i64 { if n <= 1 { n + 1 } else { n } }\n"
        );
        assert_eq!(
            all.last().unwrap().apply(port),
            "fn f(n: i64) -> i64 { if n < 1 { n + 2 } else { n } }\n"
        );
        assert_eq!(some(all.clone(), 2).len(), 2);
        assert_eq!(some(all.clone(), 99), all);
        assert!(some(Vec::new(), 3).is_empty());
    }

    #[test]
    fn the_examples_contracts_are_left_alone() {
        let port = include_str!("../examples/python/rattle-anything/middle_rt/port/src/lib.rt");
        let all = all(port);
        assert_eq!(all.len(), 3, "{all:?}");
        for mutant in all {
            let text = mutant.apply(port);
            let contract = |t: &str| t.split("\n{\n").next().unwrap().to_string();
            assert_eq!(contract(&text), contract(port));
        }
    }

    #[test]
    fn raw_strings_and_bracketed_attributes_do_not_desync() {
        let port = "#[doc = \"a ] b\"]\npub fn f(n: i64) -> i64 {\n    let s = r#\"1 < 2 \" + 3\"#;\n    if n < 5 { n + 1 } else { s.len() as i64 }\n}\n";
        let got: Vec<_> = all(port)
            .into_iter()
            .map(|m| (m.line, m.before, m.after))
            .collect();
        let want = vec![
            (4, "<".to_string(), "<=".to_string()),
            (4, "5".to_string(), "6".to_string()),
            (4, "+".to_string(), "-".to_string()),
            (4, "1".to_string(), "2".to_string()),
        ];
        assert_eq!(got, want);
    }
}
