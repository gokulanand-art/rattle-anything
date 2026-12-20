#!/usr/bin/env python3
import sys

MASK64 = (1 << 64) - 1


def main() -> None:
    limit = int(sys.argv[1]) if len(sys.argv) > 1 else 50000
    total_steps = 0
    xor_peak = 0
    for start in range(1, limit + 1):
        n = start
        steps = 0
        peak = n
        while n != 1:
            if n & 1:
                n = 3 * n + 1
            else:
                n >>= 1
            if n > peak:
                peak = n
            steps += 1
        total_steps = (total_steps + steps) & MASK64
        xor_peak ^= peak & MASK64
    print(f"{total_steps} {xor_peak}")


if __name__ == "__main__":
    main()
