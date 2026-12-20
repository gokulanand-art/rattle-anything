#include <cstdint>
#include <cstdlib>
#include <iomanip>
#include <iostream>
#include <vector>

static constexpr uint64_t LCG_A = 6364136223846793005ULL;
static constexpr uint64_t LCG_C = 1442695040888963407ULL;
static constexpr double SCALE = 1.0 / static_cast<double>(1ULL << 53);

static double next_f64(uint64_t &state) {
    state = state * LCG_A + LCG_C;
    return static_cast<double>(state >> 11) * SCALE * 2.0 - 1.0;
}

int main(int argc, char **argv) {
    size_t m = argc > 1 ? static_cast<size_t>(std::strtoull(argv[1], nullptr, 10)) : 64;
    size_t n = m * m;
    std::vector<double> a(n);
    std::vector<double> b(n);
    std::vector<double> c(n, 0.0);
    uint64_t state = 0x123456789ABCDEF0ULL;
    for (size_t i = 0; i < n; ++i) {
        a[i] = next_f64(state);
    }
    for (size_t i = 0; i < n; ++i) {
        b[i] = next_f64(state);
    }
    for (size_t i = 0; i < m; ++i) {
        size_t ci = i * m;
        size_t ai = i * m;
        for (size_t k = 0; k < m; ++k) {
            double aik = a[ai + k];
            size_t bk = k * m;
            for (size_t j = 0; j < m; ++j) {
                c[ci + j] += aik * b[bk + j];
            }
        }
    }
    double trace = 0.0;
    double total = 0.0;
    for (size_t i = 0; i < m; ++i) {
        trace += c[i * m + i];
    }
    for (double v : c) {
        total += v * v;
    }
    std::cout << std::fixed << std::setprecision(6) << trace << ' ' << total << '\n';
    return 0;
}
