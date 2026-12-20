package main

import (
	"fmt"
	"os"
	"strconv"
)

func sieveOnce(limit uint64) (uint64, uint64, uint64) {
	isPrime := make([]byte, limit+1)
	for i := range isPrime {
		isPrime[i] = 1
	}
	isPrime[0] = 0
	if limit >= 1 {
		isPrime[1] = 0
	}
	for p := uint64(2); p*p <= limit; p++ {
		if isPrime[p] != 0 {
			for m := p * p; m <= limit; m += p {
				isPrime[m] = 0
			}
		}
	}
	var count uint64
	var last uint64
	var weighted uint64
	for i := uint64(2); i <= limit; i++ {
		if isPrime[i] != 0 {
			count++
			last = i
			weighted ^= i * count
		}
	}
	return count, last, weighted
}

func main() {
	limit := uint64(200000)
	rounds := 5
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
		rounds = v
	}
	var accCount uint64
	var accLast uint64
	var accXor uint64
	for r := 0; r < rounds; r++ {
		c, last, w := sieveOnce(limit)
		accCount += c
		accLast = last
		accXor ^= w
	}
	fmt.Printf("%d %d %d\n", accCount, accLast, accXor)
}
