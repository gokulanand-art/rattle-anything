#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void sieve_once(uint64_t limit, uint64_t *out_count, uint64_t *out_last, uint64_t *out_xor) {
    unsigned char *is_prime = (unsigned char *)malloc((size_t)(limit + 1));
    if (!is_prime) {
        fprintf(stderr, "oom\n");
        exit(1);
    }
    memset(is_prime, 1, (size_t)(limit + 1));
    is_prime[0] = 0;
    if (limit >= 1) {
        is_prime[1] = 0;
    }
    for (uint64_t p = 2; p * p <= limit; ++p) {
        if (is_prime[p]) {
            for (uint64_t m = p * p; m <= limit; m += p) {
                is_prime[m] = 0;
            }
        }
    }
    uint64_t count = 0;
    uint64_t last = 0;
    uint64_t weighted = 0;
    for (uint64_t i = 2; i <= limit; ++i) {
        if (is_prime[i]) {
            ++count;
            last = i;
            weighted ^= i * count;
        }
    }
    free(is_prime);
    *out_count = count;
    *out_last = last;
    *out_xor = weighted;
}

int main(int argc, char **argv) {
    uint64_t limit = argc > 1 ? strtoull(argv[1], NULL, 10) : 200000ULL;
    int rounds = argc > 2 ? atoi(argv[2]) : 5;
    uint64_t acc_count = 0;
    uint64_t acc_last = 0;
    uint64_t acc_xor = 0;
    for (int r = 0; r < rounds; ++r) {
        uint64_t c = 0, last = 0, w = 0;
        sieve_once(limit, &c, &last, &w);
        acc_count += c;
        acc_last = last;
        acc_xor ^= w;
    }
    printf("%" PRIu64 " %" PRIu64 " %" PRIu64 "\n", acc_count, acc_last, acc_xor);
    return 0;
}
