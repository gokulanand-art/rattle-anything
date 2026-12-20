const LCG_A: u64 = 6364136223846793005;
const LCG_C: u64 = 1442695040888963407;
const SCALE: f64 = 1.0 / ((1u64 << 53) as f64);

fn next_f64(state: &mut u64) -> f64 {
    *state = state.wrapping_mul(LCG_A).wrapping_add(LCG_C);
    ((*state >> 11) as f64) * SCALE * 2.0 - 1.0
}

fn main() {
    let m: usize = std::env::args()
        .nth(1)
        .map(|s| s.parse().expect("m"))
        .unwrap_or(64);
    let n = m * m;
    let mut a: Vec<f64> = Vec::with_capacity(n);
    let mut b: Vec<f64> = Vec::with_capacity(n);
    let mut c: Vec<f64> = Vec::with_capacity(n);
    let mut state: u64 = 0x123456789ABCDEF0;
    let mut idx = 0usize;
    while idx < n {
        a.push(next_f64(&mut state));
        idx += 1;
    }
    idx = 0;
    while idx < n {
        b.push(next_f64(&mut state));
        idx += 1;
    }
    c.resize(n, 0.0);
    let mut i = 0usize;
    while i < m {
        let ci = i * m;
        let ai = i * m;
        let mut k = 0usize;
        while k < m {
            let aik = a[ai + k];
            let bk = k * m;
            let mut j = 0usize;
            while j < m {
                c[ci + j] += aik * b[bk + j];
                j += 1;
            }
            k += 1;
        }
        i += 1;
    }
    let mut trace = 0.0f64;
    let mut total = 0.0f64;
    i = 0;
    while i < m {
        trace += c[i * m + i];
        i += 1;
    }
    idx = 0;
    while idx < n {
        let v = c[idx];
        total += v * v;
        idx += 1;
    }
    println!("{:.6} {:.6}", trace, total);
}
