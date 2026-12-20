//! Inputs for the original and the port: values at the edges of each type, the constants of the
//! source, values close to each other, and random ones. One seed always gives the same inputs.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::analyze::Constants;
use crate::types::Type;

/// SplitMix64, by Sebastiano Vigna (public domain).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Random(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

pub struct Wanted<'a> {
    pub name: &'a str,
    pub params: Vec<Type>,
    pub constants: Constants,
}

/// Integers that a recording may use, both ends included.
pub type Range = (i64, i64);

const INTS: [i64; 23] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    5,
    7,
    10,
    -10,
    100,
    255,
    256,
    1000,
    65_536,
    2_147_483_647,
    -2_147_483_648,
    2_147_483_648,
    9_007_199_254_740_991,
    9_007_199_254_740_993,
    i64::MAX,
    i64::MIN,
    i64::MIN + 1,
];
const FLOATS: [f64; 19] = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    -0.5,
    1.5,
    2.5,
    0.1,
    0.3,
    3.0,
    10.0,
    100.25,
    1e-7,
    1e21,
    1e300,
    5e-324,
    9_007_199_254_740_991.0,
    -2_147_483_649.0,
];
const STRINGS: [&str; 31] = [
    "",
    " ",
    "a",
    "A",
    "0",
    "-1",
    "3.14",
    "hello world",
    "  padded  ",
    "line1\nline2",
    "a\r\nb",
    "tab\there",
    "a,b",
    "\"quoted\"",
    "it's",
    "back\\slash",
    "a:b:c",
    "x=y&z",
    "(a(b)c)",
    "foo_bar-baz",
    "camelCaseText",
    "ünïcödé",
    "İstanbul ß",
    "Ελλάς",
    "日本語",
    "👍🏽 ok",
    "e\u{301}",
    "\u{a0}nbsp\u{a0}",
    "\u{feff}bom",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "a a a",
];
const PIECES: [&str; 30] = [
    "a", "b", "Z", "0", "9", " ", "  ", ",", ".", "-", "_", "/", "\\", "\"", "'", "\n", "\t", "\r",
    "(", ")", "[", "]", "{", "}", "$", "*", "é", "ß", "字", "🦄",
];

fn int(r: &mut Random, c: &Constants, range: Option<Range>) -> i64 {
    let value = match r.below(10) {
        0..=3 => *r.pick(&INTS),
        4..=5 if !c.ints.is_empty() => {
            let near = *r.pick(&c.ints);
            near.saturating_add(r.below(3) as i64 - 1)
        }
        4..=7 => r.below(201) as i64 - 100,
        8 => r.below(2_000_001) as i64 - 1_000_000,
        _ => r.next() as i64,
    };
    let Some((low, high)) = range else {
        return value;
    };
    if (low..=high).contains(&value) {
        return value;
    }
    match r.below(5) {
        0 => low,
        1 => high,
        _ => {
            let width = high.wrapping_sub(low) as u64;
            let step = match width.checked_add(1) {
                Some(n) => r.next() % n,
                None => r.next(),
            };
            low.wrapping_add(step as i64)
        }
    }
}

fn string(r: &mut Random, c: &Constants) -> String {
    match r.below(10) {
        0..=4 => (*r.pick(&STRINGS)).to_string(),
        n => {
            let mut out = String::new();
            for _ in 0..r.below(if n == 9 { 24 } else { 7 }) + 1 {
                if !c.strings.is_empty() && r.one_in(4) {
                    out.push_str(&r.pick(&c.strings).clone());
                } else {
                    out.push_str(r.pick(&PIECES));
                }
            }
            out
        }
    }
}

fn float(r: &mut Random, c: &Constants, range: Option<Range>) -> f64 {
    match r.below(10) {
        0..=3 => *r.pick(&FLOATS),
        4..=6 => int(r, c, Some(range.unwrap_or((-1_000_000, 1_000_000)))) as f64,
        7..=8 => (r.below(2_000_001) as f64 - 1_000_000.0) / 1000.0,
        // Any bits that are a finite number.
        _ => loop {
            let value = f64::from_bits(r.next());
            if value.is_finite() {
                break value;
            }
        },
    }
}

fn value(r: &mut Random, t: &Type, c: &Constants, range: Option<Range>) -> Value {
    match t {
        Type::Bool => json!(r.one_in(2)),
        Type::Int => json!(int(r, c, range)),
        Type::Float => json!(float(r, c, range)),
        Type::Str => json!(string(r, c)),
        Type::Unit => Value::Null,
        Type::List(element) => {
            let length = *r.pick(&[0, 1, 1, 2, 2, 3, 3, 4, 5, 8, 20]);
            let mut items: Vec<Value> = (0..length).map(|_| value(r, element, c, range)).collect();
            if items.len() > 1 && r.one_in(3) {
                let copy = r.below(items.len());
                let to = r.below(items.len());
                items[to] = items[copy].clone();
            }
            json!(items)
        }
    }
}

fn arguments(r: &mut Random, f: &Wanted, range: Option<Range>) -> Vec<Value> {
    let mut args: Vec<Value> = f
        .params
        .iter()
        .map(|t| value(r, t, &f.constants, range))
        .collect();
    // Comparisons between arguments need arguments that are equal, or next to each other.
    for i in 1..args.len() {
        if f.params[i] == f.params[i - 1] && r.one_in(4) {
            args[i] = match (args[i - 1].as_i64(), range) {
                (Some(n), _) if f.params[i] == Type::Int => {
                    let (low, high) = range.unwrap_or((i64::MIN, i64::MAX));
                    json!(n.saturating_add(r.below(3) as i64 - 1).clamp(low, high))
                }
                _ => args[i - 1].clone(),
            };
        }
    }
    args
}

fn key(name: &str, args: &[Value]) -> String {
    json!([name, args]).to_string()
}

pub fn case(name: &str, args: Vec<Value>) -> Value {
    json!({"fn": name, "args": args})
}

/// Up to `count` different inputs for each function. One without parameters has a single input.
pub fn generate(functions: &[Wanted], count: usize, seed: u64, range: Option<Range>) -> Vec<Value> {
    draw(
        functions,
        count,
        &mut Random::new(seed),
        range,
        &mut BTreeSet::new(),
    )
}

fn draw(
    functions: &[Wanted],
    count: usize,
    r: &mut Random,
    range: Option<Range>,
    seen: &mut BTreeSet<String>,
) -> Vec<Value> {
    let mut out = Vec::new();
    for f in functions {
        let mut made = 0;
        // Some types have few values, so this ends without `count` of them.
        for _ in 0..count * 20 {
            if made == count {
                break;
            }
            let args = arguments(r, f, range);
            if seen.insert(key(f.name, &args)) {
                out.push(case(f.name, args));
                made += 1;
            }
        }
    }
    out
}

/// Inputs that `recorded` doesn't hold: new ones, and recorded ones with one argument changed.
pub fn held_out(
    functions: &[Wanted],
    recorded: &[Value],
    count: usize,
    seed: u64,
    range: Option<Range>,
) -> Vec<Value> {
    let r = &mut Random::new(seed);
    let mut seen: BTreeSet<String> = recorded
        .iter()
        .map(|c| json!([c["fn"], c["args"]]).to_string())
        .collect();
    let mut out = draw(functions, count, r, range, &mut seen);
    for f in functions.iter().filter(|f| !f.params.is_empty()) {
        let own: Vec<&Value> = recorded.iter().filter(|c| c["fn"] == f.name).collect();
        for _ in 0..if own.is_empty() { 0 } else { count } {
            let Some(mut args) = r.pick(&own)["args"].as_array().cloned() else {
                continue;
            };
            if args.len() != f.params.len() {
                continue;
            }
            let i = r.below(args.len());
            args[i] = value(r, &f.params[i], &f.constants, range);
            if seen.insert(key(f.name, &args)) {
                out.push(case(f.name, args));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(params: &[Type]) -> Vec<Wanted<'static>> {
        vec![Wanted {
            name: "f",
            params: params.to_vec(),
            constants: Constants {
                ints: vec![4242],
                strings: vec!["needle".into()],
            },
        }]
    }

    #[test]
    fn one_seed_gives_one_set_and_no_input_comes_twice() {
        let f = wanted(&[Type::Int, Type::Str]);
        let a = generate(&f, 200, 7, None);
        assert_eq!(a, generate(&f, 200, 7, None));
        assert_ne!(a, generate(&f, 200, 8, None));
        assert_eq!(a.len(), 200);
        let different: BTreeSet<String> = a.iter().map(Value::to_string).collect();
        assert_eq!(different.len(), 200);
        let text = format!("{a:?}");
        assert!(text.contains("4242") && text.contains("needle"));
    }

    #[test]
    fn small_types_run_out() {
        assert_eq!(generate(&wanted(&[Type::Bool]), 50, 1, None).len(), 2);
        assert_eq!(generate(&wanted(&[]), 50, 1, None).len(), 1);
    }

    #[test]
    fn a_range_holds_for_new_and_changed_inputs() {
        let f = wanted(&[Type::Int, Type::Int, Type::List(Box::new(Type::Int))]);
        for range in [(-5, 5), (0, i64::MAX), (i64::MIN, i64::MAX), (3, 3)] {
            let recorded = generate(&f, 60, 1, Some(range));
            let more = held_out(&f, &recorded, 60, 2, Some(range));
            assert!(range == (3, 3) || more.len() > 60, "{range:?}");
            for case in recorded.iter().chain(&more) {
                let args = case["args"].as_array().unwrap();
                let all = args[..2].iter().chain(args[2].as_array().unwrap());
                for n in all.map(|n| n.as_i64().unwrap()) {
                    assert!((range.0..=range.1).contains(&n), "{n} {range:?}");
                }
            }
            assert!(more.iter().all(|c| !recorded.contains(c)));
        }
    }
}
