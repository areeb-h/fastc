package main
import ("bufio"; "fmt"; "os")
func main() {
	w := bufio.NewWriterSize(os.Stdout, 65536)
	defer w.Flush()
	for i := 0; i < 1000000; i++ { fmt.Fprintf(w, "line %d of the output\n", i) }
	for i := 0; i < 1000000; i++ { fmt.Fprintln(w, i) }
}
