#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <thread>
#include <utility>
#include <vector>

static constexpr uint64_t MOD = 1000000007ULL;

static bool is_prime(uint64_t n) {
    if (n < 2) return false;
    if (n == 2) return true;
    if ((n & 1ULL) == 0) return false;
    for (uint64_t d = 3; d * d <= n; d += 2) {
        if (n % d == 0) return false;
    }
    return true;
}

static std::pair<uint64_t, uint64_t> worker(uint64_t lo, uint64_t hi) {
    uint64_t c = 0;
    uint64_t s = 0;
    for (uint64_t n = lo; n < hi; ++n) {
        if (is_prime(n)) {
            ++c;
            s = (s + n) % MOD;
        }
    }
    return {c, s};
}

int main(int argc, char **argv) {
    uint64_t limit = argc > 1 ? std::strtoull(argv[1], nullptr, 10) : 200000ULL;
    int threads = argc > 2 ? std::atoi(argv[2]) : 1;
    if (threads < 1) threads = 1;

    uint64_t span = limit - 2 + 1;
    std::vector<std::pair<uint64_t, uint64_t>> results(static_cast<size_t>(threads));
    if (threads == 1) {
        results[0] = worker(2, limit + 1);
    } else {
        std::vector<std::thread> handles;
        handles.reserve(static_cast<size_t>(threads));
        for (int i = 0; i < threads; ++i) {
            uint64_t lo = 2 + (span * static_cast<uint64_t>(i)) / static_cast<uint64_t>(threads);
            uint64_t hi = 2 + (span * static_cast<uint64_t>(i + 1)) / static_cast<uint64_t>(threads);
            handles.emplace_back([&, i, lo, hi]() { results[static_cast<size_t>(i)] = worker(lo, hi); });
        }
        for (auto &t : handles) {
            t.join();
        }
    }
    uint64_t total_count = 0;
    uint64_t total_sum = 0;
    for (auto [c, s] : results) {
        total_count += c;
        total_sum = (total_sum + s) % MOD;
    }
    std::cout << total_count << ' ' << total_sum << '\n';
    return 0;
}
