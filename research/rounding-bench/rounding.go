package main

import (
    "fmt"
    "math"
)

func main() {
    total := 0.0
    for i := 0; i < 10000000; i++ {
        x := float64(i%1024)/8.0 - 64.0
        total = total + math.Floor(x) + math.Ceil(x) + math.Trunc(x)
    }
    fmt.Println(int64(total))
}
