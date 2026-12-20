#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static const uint64_t LCG_A = 6364136223846793005ULL;
static const uint64_t LCG_C = 1442695040888963407ULL;
static const double SCALE = 1.0 / (double)(1ULL << 53);

static double next_f64(uint64_t *state) {
    *state = (*state) * LCG_A + LCG_C;
    return (double)((*state) >> 11) * SCALE * 2.0 - 1.0;
}

int main(int argc, char **argv) {
    size_t m = argc > 1 ? (size_t)strtoull(argv[1], NULL, 10) : 64;
    size_t n = m * m;
    double *a = (double *)malloc(n * sizeof(double));
    double *b = (double *)malloc(n * sizeof(double));
    double *c = (double *)calloc(n, sizeof(double));
    if (!a || !b || !c) {
        fprintf(stderr, "oom\n");
        free(a);
        free(b);
        free(c);
        return 1;
    }
    uint64_t state = 0x123456789ABCDEF0ULL;
    for (size_t i = 0; i < n; ++i) {
        a[i] = next_f64(&state);
    }
    for (size_t i = 0; i < n; ++i) {
        b[i] = next_f64(&state);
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
    for (size_t i = 0; i < n; ++i) {
        total += c[i] * c[i];
    }
    printf("%.6f %.6f\n", trace, total);
    free(a);
    free(b);
    free(c);
    return 0;
}
