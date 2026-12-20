const MOD: u64 = 1_000_000_007;

fn is_prime(n: u64) -> bool {
    if n < 2 {
        return false;
    }
    if n == 2 {
        return true;
    }
    if (n & 1) == 0 {
        return false;
    }
    let mut d: u64 = 3;
    while d * d <= n {
        if n % d == 0 {
            return false;
        }
        d += 2;
    }
    true
}

fn worker(lo: u64, hi: u64) -> (u64, u64) {
    let mut c: u64 = 0;
    let mut s: u64 = 0;
    let mut n = lo;
    while n < hi {
        if is_prime(n) {
            c += 1;
            s = (s + n) % MOD;
        }
        n += 1;
    }
    (c, s)
}

fn main() {
    let limit: u64 = std::env::args()
        .nth(1)
        .map(|s| s.parse().expect("limit"))
        .unwrap_or(200_000);
    let threads: usize = std::env::args()
        .nth(2)
        .map(|s| s.parse().expect("threads"))
        .unwrap_or(1)
        .max(1);
    let span = limit - 2 + 1;
    let (total_count, total_sum) = if threads == 1 {
        worker(2, limit + 1)
    } else {
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            let mut t = 0usize;
            while t < threads {
                let lo = 2 + (span * (t as u64)) / (threads as u64);
                let hi = 2 + (span * ((t + 1) as u64)) / (threads as u64);
                handles.push(scope.spawn(move || worker(lo, hi)));
                t += 1;
            }
            let mut tc: u64 = 0;
            let mut ts: u64 = 0;
            for h in handles {
                let (c, s) = h.join().unwrap();
                tc += c;
                ts = (ts + s) % MOD;
            }
            (tc, ts)
        })
    };
    println!("{} {}", total_count, total_sum);
}
