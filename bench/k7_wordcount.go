// K7 — word frequency, Go: map[string]int64 and `counts[w]++`. Same corpus
// and anchor as k7_wordcount.c.
package main

import (
	"fmt"
	"os"
	"strconv"
)

const (
	defaultN = 5000000
	modulus  = 10000
)

func main() {
	n := int64(defaultN)
	if len(os.Args) > 1 {
		if v, err := strconv.ParseInt(os.Args[1], 10, 64); err == nil {
			n = v
		}
	}

	counts := make(map[string]int64)
	var s uint64 = 88172645463325252
	for i := int64(0); i < n; i++ {
		s ^= s << 13
		s ^= s >> 7
		s ^= s << 17
		id := int64((s>>11)&9007199254740991) % modulus
		w := "w" + strconv.FormatInt(id, 10)
		counts[w]++
	}

	// max stays 0 for an empty corpus (N=0) — same answer as everyone else.
	var max int64
	for _, c := range counts {
		if c > max {
			max = c
		}
	}
	fmt.Println(max)
}
