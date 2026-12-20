package main

import (
	"bufio"
	"fmt"
	"os"
)

const (
	fnvOffset uint64 = 14695981039346656037
	fnvPrime  uint64 = 1099511628211
)

func quoteCSVField(s string) (string, bool) {
	needsQuotes := false
	for i := 0; i < len(s); i++ {
		switch s[i] {
		case ',', '"', '\n', '\r':
			needsQuotes = true
		}
		if needsQuotes {
			break
		}
	}
	if !needsQuotes {
		return s, false
	}
	buf := make([]byte, 0, len(s)+4)
	buf = append(buf, '"')
	for i := 0; i < len(s); i++ {
		if s[i] == '"' {
			buf = append(buf, '"')
		}
		buf = append(buf, s[i])
	}
	buf = append(buf, '"')
	return string(buf), true
}

func fnv1aUpdate(h uint64, s string) uint64 {
	for i := 0; i < len(s); i++ {
		h ^= uint64(s[i])
		h *= fnvPrime
	}
	return h
}

func main() {
	f, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	defer f.Close()

	reader := bufio.NewReaderSize(f, 64*1024)
	h := fnvOffset
	var totalBytes uint64
	var quotedCount uint64

	for {
		line, err := reader.ReadString('\n')
		if len(line) > 0 {
			if line[len(line)-1] == '\n' {
				line = line[:len(line)-1]
			}
			res, quoted := quoteCSVField(line)
			if quoted {
				quotedCount++
			}
			totalBytes += uint64(len(res))
			h = fnv1aUpdate(h, res)
			h ^= 10
			h *= fnvPrime
		}
		if err != nil {
			break
		}
	}
	fmt.Printf("%d %d %d\n", quotedCount, totalBytes, h)
}
