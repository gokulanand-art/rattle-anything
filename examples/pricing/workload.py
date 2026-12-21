"""Workload and test suite for examples/pricing/pricing.py.

Run directly:
    python3 workload.py          # quick functional check (also ideal for capture)
    python3 workload.py --bench  # longer loop for workload profiling (> 300 ms)
"""

import sys

from pricing import quote_summary, shipping_fee


def test_tiers() -> None:
    assert shipping_fee(-10, False) == 0
    assert shipping_fee(-10, True) == 0
    assert shipping_fee(0, False) == 0
    assert shipping_fee(0, True) == 0
    assert shipping_fee(1, False) == 500
    assert shipping_fee(1000, False) == 500
    assert shipping_fee(1001, False) == 1200
    assert shipping_fee(1, True) == 1500
    assert shipping_fee(1000, True) == 1500
    assert shipping_fee(1001, True) == 2500
    assert shipping_fee(50_000, True) == 2500
    assert quote_summary(500, False) == "standard:500"
    assert quote_summary(1500, True) == "express:2500"


def run_bench(iterations: int = 6_000_000) -> int:
    total = 0
    for i in range(iterations):
        total += shipping_fee((i % 2500) - 500, (i & 1) == 1)
    quote_summary(500, False)
    return total


if __name__ == "__main__":
    test_tiers()
    if "--bench" in sys.argv:
        print(run_bench())
    else:
        print("ok")
