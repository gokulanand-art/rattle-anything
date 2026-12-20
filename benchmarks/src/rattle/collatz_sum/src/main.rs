fn main() {
    let limit: u64 = std::env::args()
        .nth(1)
        .map(|s| s.parse().expect("limit"))
        .unwrap_or(50_000);
    let mut total_steps: u64 = 0;
    let mut xor_peak: u64 = 0;
    let mut start: u64 = 1;
    while start <= limit {
        let mut n = start;
        let mut steps: u64 = 0;
        let mut peak = n;
        while n != 1 {
            if (n & 1) == 1 {
                n = n.wrapping_mul(3).wrapping_add(1);
            } else {
                n >>= 1;
            }
            if n > peak {
                peak = n;
            }
            steps += 1;
        }
        total_steps = total_steps.wrapping_add(steps);
        xor_peak ^= peak;
        start += 1;
    }
    println!("{} {}", total_steps, xor_peak);
}
