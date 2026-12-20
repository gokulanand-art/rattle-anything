package main

import (
	"fmt"
	"os"
	"runtime"
	"strconv"
	"sync"
)

const mod uint64 = 1_000_000_007

func isPrime(n uint64) bool {
	if n < 2 {
		return false
	}
	if n == 2 {
		return true
	}
	if n%2 == 0 {
		return false
	}
	for d := uint64(3); d*d <= n; d += 2 {
		if n%d == 0 {
			return false
		}
	}
	return true
}

type result struct {
	count uint64
	sum   uint64
}

func main() {
	limit := uint64(200000)
	threads := 1
	if len(os.Args) > 1 {
		v, err := strconv.ParseUint(os.Args[1], 10, 64)
		if err != nil {
			panic(err)
		}
		limit = v
	}
	if len(os.Args) > 2 {
		v, err := strconv.Atoi(os.Args[2])
		if err != nil {
			panic(err)
		}
		threads = v
	}
	runtime.GOMAXPROCS(threads)

	span := limit - 2 + 1
	results := make([]result, threads)
	var wg sync.WaitGroup
	for t := 0; t < threads; t++ {
		lo := 2 + (span*uint64(t))/uint64(threads)
		hi := 2 + (span*uint64(t+1))/uint64(threads)
		if threads == 1 {
			var c, s uint64
			for n := lo; n < hi; n++ {
				if isPrime(n) {
					c++
					s = (s + n) % mod
				}
			}
			results[t] = result{count: c, sum: s}
		} else {
			wg.Add(1)
			go func(idx int, lo, hi uint64) {
				defer wg.Done()
				var c, s uint64
				for n := lo; n < hi; n++ {
					if isPrime(n) {
						c++
						s = (s + n) % mod
					}
				}
				results[idx] = result{count: c, sum: s}
			}(t, lo, hi)
		}
	}
	wg.Wait()
	var totalCount, totalSum uint64
	for _, r := range results {
		totalCount += r.count
		totalSum = (totalSum + r.sum) % mod
	}
	fmt.Printf("%d %d\n", totalCount, totalSum)
}
