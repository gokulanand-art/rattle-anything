#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <tuple>
#include <vector>

static std::tuple<uint64_t, uint64_t, uint64_t> sieve_once(uint64_t limit) {
    std::vector<uint8_t> is_prime(static_cast<size_t>(limit + 1), 1);
    is_prime[0] = 0;
    if (limit >= 1) {
        is_prime[1] = 0;
    }
    for (uint64_t p = 2; p * p <= limit; ++p) {
        if (is_prime[static_cast<size_t>(p)]) {
            for (uint64_t m = p * p; m <= limit; m += p) {
                is_prime[static_cast<size_t>(m)] = 0;
            }
        }
    }
    uint64_t count = 0;
    uint64_t last = 0;
    uint64_t weighted = 0;
    for (uint64_t i = 2; i <= limit; ++i) {
        if (is_prime[static_cast<size_t>(i)]) {
            ++count;
            last = i;
            weighted ^= i * count;
        }
    }
    return {count, last, weighted};
}

int main(int argc, char **argv) {
    uint64_t limit = argc > 1 ? std::strtoull(argv[1], nullptr, 10) : 200000ULL;
    int rounds = argc > 2 ? std::atoi(argv[2]) : 5;
    uint64_t acc_count = 0;
    uint64_t acc_last = 0;
    uint64_t acc_xor = 0;
    for (int r = 0; r < rounds; ++r) {
        auto [c, last, w] = sieve_once(limit);
        acc_count += c;
        acc_last = last;
        acc_xor ^= w;
    }
    std::cout << acc_count << ' ' << acc_last << ' ' << acc_xor << '\n';
    return 0;
}
