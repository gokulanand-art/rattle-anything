fn sieve_once(limit: usize) -> (u64, u64, u64) {
    let mut is_prime: Vec<u8> = Vec::with_capacity(limit + 1);
    is_prime.resize(limit + 1, 1);
    is_prime[0] = 0;
    if limit >= 1 {
        is_prime[1] = 0;
    }
    let mut p = 2usize;
    while p * p <= limit {
        if is_prime[p] != 0 {
            let mut m = p * p;
            while m <= limit {
                is_prime[m] = 0;
                m += p;
            }
        }
        p += 1;
    }
    let mut count: u64 = 0;
    let mut last: u64 = 0;
    let mut weighted: u64 = 0;
    let mut i = 2usize;
    while i <= limit {
        if is_prime[i] != 0 {
            count += 1;
            last = i as u64;
            weighted ^= (i as u64).wrapping_mul(count);
        }
        i += 1;
    }
    (count, last, weighted)
}

fn main() {
    let limit: usize = std::env::args()
        .nth(1)
        .map(|s| s.parse().expect("limit"))
        .unwrap_or(200_000);
    let rounds: usize = std::env::args()
        .nth(2)
        .map(|s| s.parse().expect("rounds"))
        .unwrap_or(5);
    let mut acc_count: u64 = 0;
    let mut acc_last: u64 = 0;
    let mut acc_xor: u64 = 0;
    let mut r = 0usize;
    while r < rounds {
        let (c, last, w) = sieve_once(limit);
        acc_count += c;
        acc_last = last;
        acc_xor ^= w;
        r += 1;
    }
    println!("{} {} {}", acc_count, acc_last, acc_xor);
}
