// Error handling, Go style: (value, error), custom error types, errors.As.
package main

import (
	"errors"
	"fmt"
	"strconv"
)

type ParseError struct {
	Line int
	Text string
}

func (e *ParseError) Error() string { return fmt.Sprintf("line %d: %q", e.Line, e.Text) }

type TooBig struct{ Value int64 }

func (e *TooBig) Error() string { return fmt.Sprintf("%d is too big", e.Value) }

func parse(line int, s string) (int64, error) {
	n, err := strconv.ParseInt(s, 10, 64)
	if err != nil {
		return 0, &ParseError{line, s}
	}
	return n, nil
}

func limited(n int64) (int64, error) {
	if n > 900000 {
		return 0, &TooBig{n}
	}
	return n, nil
}

func score(line int, s string) (int64, error) {
	n, err := parse(line, s)
	if err != nil {
		return 0, err
	}
	m, err := limited(n)
	if err != nil {
		return 0, err
	}
	return m % 1000, nil
}

func step(line int, s string) (int64, error) {
	v, err := score(line, s)
	if err != nil {
		return 0, err
	}
	return v + 1, nil
}

func main() {
	n := 200000
	xs := make([]string, n)
	for i := 0; i < n; i++ {
		if i%10 == 7 {
			xs[i] = fmt.Sprintf("x%d", i)
		} else {
			xs[i] = strconv.Itoa(i * 7919 % 1000000)
		}
	}
	var sum, bad, big int64
	for r := 0; r < 50; r++ {
		for i := 0; i < n; i++ {
			v, err := step(i, xs[i])
			var pe *ParseError
			var tb *TooBig
			switch {
			case err == nil:
				sum += v
			case errors.As(err, &pe):
				bad++
			case errors.As(err, &tb):
				big++
			}
		}
	}
	fmt.Println(sum, bad, big)
}
