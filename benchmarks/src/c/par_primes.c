#include <inttypes.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static const uint64_t MOD = 1000000007ULL;

static int is_prime(uint64_t n) {
    if (n < 2) return 0;
    if (n == 2) return 1;
    if ((n & 1ULL) == 0) return 0;
    for (uint64_t d = 3; d * d <= n; d += 2) {
        if (n % d == 0) return 0;
    }
    return 1;
}

typedef struct {
    uint64_t lo;
    uint64_t hi;
    uint64_t count;
    uint64_t sum;
} task_t;

static void *worker(void *arg) {
    task_t *t = (task_t *)arg;
    uint64_t c = 0;
    uint64_t s = 0;
    for (uint64_t n = t->lo; n < t->hi; ++n) {
        if (is_prime(n)) {
            ++c;
            s = (s + n) % MOD;
        }
    }
    t->count = c;
    t->sum = s;
    return NULL;
}

int main(int argc, char **argv) {
    uint64_t limit = argc > 1 ? strtoull(argv[1], NULL, 10) : 200000ULL;
    int threads = argc > 2 ? atoi(argv[2]) : 1;
    if (threads < 1) threads = 1;

    uint64_t span = limit - 2 + 1;
    task_t *tasks = (task_t *)calloc((size_t)threads, sizeof(task_t));
    pthread_t *handles = (pthread_t *)calloc((size_t)threads, sizeof(pthread_t));
    if (!tasks || !handles) {
        free(tasks);
        free(handles);
        return 1;
    }
    for (int i = 0; i < threads; ++i) {
        tasks[i].lo = 2 + (span * (uint64_t)i) / (uint64_t)threads;
        tasks[i].hi = 2 + (span * (uint64_t)(i + 1)) / (uint64_t)threads;
    }
    if (threads == 1) {
        worker(&tasks[0]);
    } else {
        for (int i = 0; i < threads; ++i) {
            if (pthread_create(&handles[i], NULL, worker, &tasks[i]) != 0) {
                perror("pthread_create");
                free(tasks);
                free(handles);
                return 1;
            }
        }
        for (int i = 0; i < threads; ++i) {
            pthread_join(handles[i], NULL);
        }
    }
    uint64_t total_count = 0;
    uint64_t total_sum = 0;
    for (int i = 0; i < threads; ++i) {
        total_count += tasks[i].count;
        total_sum = (total_sum + tasks[i].sum) % MOD;
    }
    free(tasks);
    free(handles);
    printf("%" PRIu64 " %" PRIu64 "\n", total_count, total_sum);
    return 0;
}
