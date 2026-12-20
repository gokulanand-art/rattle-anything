#!/usr/bin/env python3
import math
import sys

MASK64 = (1 << 64) - 1


def sieve_once(limit: int) -> tuple[int, int, int]:
    is_prime = bytearray(b"\x01") * (limit + 1)
    if limit >= 0:
        is_prime[0] = 0
    if limit >= 1:
        is_prime[1] = 0
    bound = math.isqrt(limit)
    for p in range(2, bound + 1):
        if is_prime[p]:
            start = p * p
            is_prime[start : limit + 1 : p] = b"\x00" * ((limit - start) // p + 1)
    count = 0
    last = 0
    weighted = 0
    for i in range(2, limit + 1):
        if is_prime[i]:
            count += 1
            last = i
            weighted ^= (i * count) & MASK64
    return count, last, weighted


def main() -> None:
    limit = int(sys.argv[1]) if len(sys.argv) > 1 else 200000
    rounds = int(sys.argv[2]) if len(sys.argv) > 2 else 5
    acc_count = 0
    acc_last = 0
    acc_xor = 0
    for _ in range(rounds):
        c, last, w = sieve_once(limit)
        acc_count += c
        acc_last = last
        acc_xor ^= w
    print(f"{acc_count} {acc_last} {acc_xor}")


if __name__ == "__main__":
    main()
