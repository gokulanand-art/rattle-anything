package main

import (
	"fmt"
	"os"
	"strconv"
)

func main() {
	limit := uint64(50000)
	if len(os.Args) > 1 {
		v, err := strconv.ParseUint(os.Args[1], 10, 64)
		if err != nil {
			panic(err)
		}
		limit = v
	}
	var totalSteps uint64
	var xorPeak uint64
	for start := uint64(1); start <= limit; start++ {
		n := start
		var steps uint64
		peak := n
		for n != 1 {
			if n&1 == 1 {
				n = 3*n + 1
			} else {
				n >>= 1
			}
			if n > peak {
				peak = n
			}
			steps++
		}
		totalSteps += steps
		xorPeak ^= peak
	}
	fmt.Printf("%d %d\n", totalSteps, xorPeak)
}
