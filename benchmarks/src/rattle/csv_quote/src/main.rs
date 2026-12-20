const FNV_OFFSET: u64 = 14695981039346656037;
const FNV_PRIME: u64 = 1099511628211;

fn fnv1a_byte(h: u64, b: u8) -> u64 {
    (h ^ (b as u64)).wrapping_mul(FNV_PRIME)
}

fn quote_csv_field(text: &str, out: &mut String) -> bool {
    let mut needs_quotes = false;
    for b in text.bytes() {
        if b == b',' || b == b'"' || b == b'\n' || b == b'\r' {
            needs_quotes = true;
            break;
        }
    }
    if !needs_quotes {
        return false;
    }
    out.clear();
    out.reserve(text.len() + 4);
    out.push('"');
    for ch in text.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
    true
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: csv_quote INPUT");
    let data = std::fs::read_to_string(&path).expect("read input");
    let mut buf = String::new();
    let mut h = FNV_OFFSET;
    let mut total_bytes: u64 = 0;
    let mut quoted_count: u64 = 0;
    for line in data.split('\n') {
        if line.is_empty() {
            continue;
        }
        let was_quoted = quote_csv_field(line, &mut buf);
        let res = if was_quoted { buf.as_str() } else { line };
        if was_quoted {
            quoted_count += 1;
        }
        total_bytes += res.len() as u64;
        for b in res.bytes() {
            h = fnv1a_byte(h, b);
        }
        h = fnv1a_byte(h, b'\n');
    }
    println!("{} {} {}", quoted_count, total_bytes, h);
}
