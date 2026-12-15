// UUID benchmark (bench/uuid/README.md): the same work as uuid.fc with
// github.com/google/uuid. `uuid-bench MODE N` prints a checksum.
package main

import (
	"bytes"
	"fmt"
	"os"
	"strconv"

	"github.com/google/uuid"
)

func later(u, prev uuid.UUID) bool { return bytes.Compare(u[:], prev[:]) > 0 }

func made(mode string, n int) int {
	var prev uuid.UUID
	count := 0
	for i := 0; i < n; i++ {
		var u uuid.UUID
		switch mode {
		case "v4":
			u = uuid.New()
		case "v7":
			u = uuid.Must(uuid.NewV7())
		case "v1":
			u = uuid.Must(uuid.NewUUID())
		default:
			u = uuid.Must(uuid.NewV6())
		}
		if later(u, prev) {
			count++
		}
		prev = u
	}
	return count
}

func named(n int) int {
	names := make([][]byte, 1024)
	for i := range names {
		names[i] = []byte(fmt.Sprintf("name-%d.example.com", i))
	}
	var prev uuid.UUID
	count := 0
	for i := 0; i < n; i++ {
		u := uuid.NewSHA1(uuid.NameSpaceDNS, names[i&1023])
		if later(u, prev) {
			count++
		}
		prev = u
	}
	return count
}

func formatted(n int) int {
	ids := make([]uuid.UUID, 1024)
	for i := range ids {
		ids[i] = uuid.New()
	}
	sum := 0
	for i := 0; i < n; i++ {
		sum += int(ids[i&1023].String()[i%36])
	}
	return sum
}

func parsed(n int) int {
	texts := make([]string, 1024)
	for i := range texts {
		texts[i] = uuid.New().String()
	}
	var prev uuid.UUID
	count := 0
	for i := 0; i < n; i++ {
		u := uuid.Must(uuid.Parse(texts[i&1023]))
		if later(u, prev) {
			count++
		}
		prev = u
	}
	return count
}

func main() {
	n, _ := strconv.Atoi(os.Args[2])
	var r int
	switch os.Args[1] {
	case "v5":
		r = named(n)
	case "format":
		r = formatted(n)
	case "parse":
		r = parsed(n)
	default:
		r = made(os.Args[1], n)
	}
	fmt.Println(r)
}
