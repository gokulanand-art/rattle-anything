#include <cstdint>
#include <fstream>
#include <iostream>
#include <string>

static constexpr uint64_t FNV_OFFSET = 14695981039346656037ULL;
static constexpr uint64_t FNV_PRIME = 1099511628211ULL;

static uint64_t fnv1a_byte(uint64_t h, unsigned char b) {
    h ^= static_cast<uint64_t>(b);
    return h * FNV_PRIME;
}

static bool quote_csv_field(const std::string &line, std::string &out) {
    bool needs_quotes = false;
    for (char c : line) {
        if (c == ',' || c == '"' || c == '\n' || c == '\r') {
            needs_quotes = true;
            break;
        }
    }
    if (!needs_quotes) {
        return false;
    }
    out.clear();
    out.reserve(line.size() + 4);
    out.push_back('"');
    for (char c : line) {
        if (c == '"') {
            out.push_back('"');
        }
        out.push_back(c);
    }
    out.push_back('"');
    return true;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        std::cerr << "usage: csv_quote INPUT\n";
        return 2;
    }
    std::ifstream in(argv[1], std::ios::binary);
    if (!in) {
        std::cerr << "cannot open " << argv[1] << '\n';
        return 1;
    }
    std::string line;
    std::string buf;
    uint64_t h = FNV_OFFSET;
    uint64_t total_bytes = 0;
    uint64_t quoted_count = 0;
    while (std::getline(in, line)) {
        const bool was_quoted = quote_csv_field(line, buf);
        const std::string &res = was_quoted ? buf : line;
        if (was_quoted) {
            ++quoted_count;
        }
        total_bytes += static_cast<uint64_t>(res.size());
        for (unsigned char b : res) {
            h = fnv1a_byte(h, b);
        }
        h = fnv1a_byte(h, static_cast<unsigned char>('\n'));
    }
    std::cout << quoted_count << ' ' << total_bytes << ' ' << h << '\n';
    return 0;
}
