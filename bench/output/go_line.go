package main
import "fmt"
func main() {
	for i := 0; i < 1000000; i++ { fmt.Printf("line %d of the output\n", i) }
	for i := 0; i < 1000000; i++ { fmt.Println(i) }
}
