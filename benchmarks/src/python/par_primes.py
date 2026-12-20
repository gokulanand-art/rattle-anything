#!/usr/bin/env python3
from concurrent.futures import ThreadPoolExecutor
import sys

MOD = 1_000_000_007


def is_prime(n: int) -> bool:
    if n < 2:
        return False
    if n == 2:
        return True
    if n % 2 == 0:
        return False
    d = 3
    while d * d <= n:
        if n % d == 0:
            return False
        d += 2
    return True


def worker(lo: int, hi: int) -> tuple[int, int]:
    count = 0
    s = 0
    for n in range(lo, hi):
        if is_prime(n):
            count += 1
            s = (s + n) % MOD
    return count, s


def main() -> None:
    limit = int(sys.argv[1]) if len(sys.argv) > 1 else 200000
    threads = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    span = limit - 2 + 1
    ranges = []
    for t in range(threads):
        lo = 2 + (span * t) // threads
        hi = 2 + (span * (t + 1)) // threads
        ranges.append((lo, hi))

    if threads == 1:
        results = [worker(ranges[0][0], ranges[0][1])]
    else:
        with ThreadPoolExecutor(max_workers=threads) as ex:
            results = list(ex.map(lambda r: worker(r[0], r[1]), ranges))

    total_count = sum(r[0] for r in results)
    total_sum = sum(r[1] for r in results) % MOD
    print(f"{total_count} {total_sum}")


if __name__ == "__main__":
    main()
