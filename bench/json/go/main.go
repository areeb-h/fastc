// The std.json benchmark in Go with encoding/json: same data, same output.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
)

type Item struct {
	Sku        string `json:"sku"`
	Qty        int64  `json:"qty"`
	PriceCents int64  `json:"price_cents"`
}

type Order struct {
	ID       int64    `json:"id"`
	Customer string   `json:"customer"`
	Email    string   `json:"email"`
	Paid     bool     `json:"paid"`
	Note     *string  `json:"note"`
	Tags     []string `json:"tags"`
	Items    []Item   `json:"items"`
	Total    float64  `json:"total"`
}

func orders(n int64) []Order {
	var s uint64 = 88172645463325252
	out := []Order{}
	for i := int64(0); i < n; i++ {
		s ^= s << 13
		s ^= s >> 7
		s ^= s << 17
		r := int64(s >> 11)
		tags := []string{}
		for k := int64(0); k < i%3; k++ {
			tags = append(tags, fmt.Sprintf("t%d", (r>>(8*k))%5))
		}
		items := []Item{}
		for k := int64(0); k < 1+i%4; k++ {
			x := r >> (5 * k)
			items = append(items, Item{Sku: fmt.Sprintf("SKU-%d", x%100000), Qty: 1 + x%9, PriceCents: x % 100000})
		}
		customer := fmt.Sprintf("Customer %d", i)
		if i%7 == 0 {
			customer = fmt.Sprintf("José \"VIP\" %d", i)
		}
		var note *string
		if i%3 == 0 {
			t := "leave at door\nring twice"
			note = &t
		}
		out = append(out, Order{ID: i, Customer: customer, Email: fmt.Sprintf("user%d@example.com", i), Paid: r%2 == 0, Note: note, Tags: tags, Items: items, Total: float64(i%1000) + 0.25})
	}
	return out
}

func env(name, def string) string {
	if v, ok := os.LookupEnv(name); ok {
		return v
	}
	return def
}

// encode is json.Marshal without HTML escaping, as the other two write.
func encode(v any) []byte {
	var b bytes.Buffer
	e := json.NewEncoder(&b)
	e.SetEscapeHTML(false)
	if err := e.Encode(v); err != nil {
		panic(err)
	}
	return bytes.TrimSuffix(b.Bytes(), []byte("\n"))
}

func main() {
	n, err := strconv.ParseInt(env("BENCH_N", "20000"), 10, 64)
	if err != nil {
		n = 20000
	}
	repeat, err := strconv.Atoi(env("BENCH_REPEAT", "10"))
	if err != nil {
		repeat = 10
	}
	all := orders(n)
	switch env("BENCH_MODE", "encode") {
	case "gen":
		fmt.Println(len(all))
	case "dump":
		fmt.Println(string(encode(all)))
	case "encode":
		total := 0
		for j := 0; j < repeat; j++ {
			total += len(encode(all))
		}
		fmt.Println(total)
	default:
		text := encode(all)
		qty := int64(0)
		for j := 0; j < repeat; j++ {
			var back []Order
			if err := json.Unmarshal(text, &back); err != nil {
				panic(err)
			}
			for _, o := range back {
				for _, it := range o.Items {
					qty += it.Qty
				}
			}
		}
		fmt.Println(qty)
	}
}
