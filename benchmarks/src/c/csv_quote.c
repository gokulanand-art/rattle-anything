#define _POSIX_C_SOURCE 200809L
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const uint64_t FNV_OFFSET = 14695981039346656037ULL;
static const uint64_t FNV_PRIME = 1099511628211ULL;

static uint64_t fnv1a_byte(uint64_t h, unsigned char b) {
    h ^= (uint64_t)b;
    return h * FNV_PRIME;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: csv_quote INPUT\n");
        return 2;
    }
    FILE *fp = fopen(argv[1], "rb");
    if (!fp) {
        perror("fopen");
        return 1;
    }
    char *line = NULL;
    size_t cap = 0;
    ssize_t nread;
    char *buf = NULL;
    size_t buf_cap = 0;

    uint64_t h = FNV_OFFSET;
    uint64_t total_bytes = 0;
    uint64_t quoted_count = 0;

    while ((nread = getline(&line, &cap, fp)) != -1) {
        size_t len = (size_t)nread;
        if (len > 0 && line[len - 1] == '\n') {
            --len;
        }
        int needs_quotes = 0;
        for (size_t i = 0; i < len; ++i) {
            char c = line[i];
            if (c == ',' || c == '"' || c == '\n' || c == '\r') {
                needs_quotes = 1;
                break;
            }
        }
        const unsigned char *out = (const unsigned char *)line;
        size_t out_len = len;
        if (needs_quotes) {
            ++quoted_count;
            size_t needed = len * 2 + 2;
            if (needed > buf_cap) {
                char *next = realloc(buf, needed);
                if (!next) {
                    free(buf);
                    free(line);
                    fclose(fp);
                    return 1;
                }
                buf = next;
                buf_cap = needed;
            }
            size_t pos = 0;
            buf[pos++] = '"';
            for (size_t i = 0; i < len; ++i) {
                if (line[i] == '"') {
                    buf[pos++] = '"';
                }
                buf[pos++] = line[i];
            }
            buf[pos++] = '"';
            out = (const unsigned char *)buf;
            out_len = pos;
        }
        total_bytes += (uint64_t)out_len;
        for (size_t i = 0; i < out_len; ++i) {
            h = fnv1a_byte(h, out[i]);
        }
        h = fnv1a_byte(h, (unsigned char)'\n');
    }

    free(buf);
    free(line);
    fclose(fp);
    printf("%" PRIu64 " %" PRIu64 " %" PRIu64 "\n", quoted_count, total_bytes, h);
    return 0;
}
