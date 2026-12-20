#!/usr/bin/env python3
import sys

MASK64 = (1 << 64) - 1
LCG_A = 6364136223846793005
LCG_C = 1442695040888963407
SCALE = 1.0 / float(1 << 53)


def next_f64(state: int) -> tuple[float, int]:
    state = (state * LCG_A + LCG_C) & MASK64
    val = ((state >> 11) * SCALE) * 2.0 - 1.0
    return val, state


def main() -> None:
    m = int(sys.argv[1]) if len(sys.argv) > 1 else 64
    state = 0x123456789ABCDEF0
    a = [0.0] * (m * m)
    b = [0.0] * (m * m)
    c = [0.0] * (m * m)
    for i in range(m * m):
        a[i], state = next_f64(state)
    for i in range(m * m):
        b[i], state = next_f64(state)

    for i in range(m):
        ci = i * m
        ai = i * m
        for k in range(m):
            aik = a[ai + k]
            bk = k * m
            for j in range(m):
                c[ci + j] += aik * b[bk + j]

    trace = 0.0
    total = 0.0
    for i in range(m):
        trace += c[i * m + i]
    for v in c:
        total += v * v
    print(f"{trace:.6f} {total:.6f}")


if __name__ == "__main__":
    main()
