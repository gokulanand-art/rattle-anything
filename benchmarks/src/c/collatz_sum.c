#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    uint64_t limit = argc > 1 ? strtoull(argv[1], NULL, 10) : 50000ULL;
    uint64_t total_steps = 0;
    uint64_t xor_peak = 0;
    for (uint64_t start = 1; start <= limit; ++start) {
        uint64_t n = start;
        uint64_t steps = 0;
        uint64_t peak = n;
        while (n != 1) {
            if (n & 1ULL) {
                n = 3ULL * n + 1ULL;
            } else {
                n >>= 1;
            }
            if (n > peak) {
                peak = n;
            }
            ++steps;
        }
        total_steps += steps;
        xor_peak ^= peak;
    }
    printf("%" PRIu64 " %" PRIu64 "\n", total_steps, xor_peak);
    return 0;
}
