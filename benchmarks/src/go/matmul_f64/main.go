package main

import (
	"fmt"
	"os"
	"strconv"
)

const (
	lcgA  uint64 = 6364136223846793005
	lcgC  uint64 = 1442695040888963407
	scale        = 1.0 / float64(uint64(1)<<53)
)

func nextF64(state *uint64) float64 {
	*state = *state*lcgA + lcgC
	return float64(*state>>11)*scale*2.0 - 1.0
}

func main() {
	m := 64
	if len(os.Args) > 1 {
		v, err := strconv.Atoi(os.Args[1])
		if err != nil {
			panic(err)
		}
		m = v
	}
	state := uint64(0x123456789ABCDEF0)
	n := m * m
	a := make([]float64, n)
	b := make([]float64, n)
	c := make([]float64, n)
	for i := 0; i < n; i++ {
		a[i] = nextF64(&state)
	}
	for i := 0; i < n; i++ {
		b[i] = nextF64(&state)
	}
	for i := 0; i < m; i++ {
		ci := i * m
		ai := i * m
		for k := 0; k < m; k++ {
			aik := a[ai+k]
			bk := k * m
			for j := 0; j < m; j++ {
				c[ci+j] += aik * b[bk+j]
			}
		}
	}
	trace := 0.0
	total := 0.0
	for i := 0; i < m; i++ {
		trace += c[i*m+i]
	}
	for _, v := range c {
		total += v * v
	}
	fmt.Printf("%.6f %.6f\n", trace, total)
}
