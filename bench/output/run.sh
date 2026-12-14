#!/usr/bin/env bash
# Output benchmark (ADR 0081): 2,000,000 lines to a file, a pipe and
# /dev/null, 30 runs each, against C, Rust and Go; then a terminal (200,000
# lines), syscalls, allocations, peak RSS and lines torn by shared pipes.
#   bench/output/run.sh [fastc ...]   compilers to compare (default: target/release/fastc)
# Needs gcc, clang, rustc, go, strace and valgrind; REPS=n changes the run count.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
compilers=("${@:-$root/target/release/fastc}")
cp "$here"/*.py "$w"/
sed 's/1000000/100000/g' "$here/print.fc" > "$w/tty.fc"
spec=() ; tty=()
for i in "${!compilers[@]}"; do
  fc=${compilers[$i]}; v=$("$fc" --version | tr ' ' '-')
  for cc in gcc clang; do
    CC=$cc "$fc" build "$here/print.fc" -o "$w/fc$i-$cc"
    spec+=("$v ($cc)|fc$i-$cc")
  done
  "$fc" build "$w/tty.fc" -o "$w/tty$i"; tty+=("$v|tty$i")
done
for cc in gcc clang; do
  $cc -O2 -o "$w/c-$cc" "$here/c_full.c"
  $cc -O2 -o "$w/c-line-$cc" -DLINE "$here/c_full.c"
  $cc -O2 -o "$w/c-fast-$cc" "$here/c_fast.c"
  spec+=("C stdio ($cc)|c-$cc" "C stdio _IOLBF ($cc)|c-line-$cc" "C hand-buffered ($cc)|c-fast-$cc")
done
rustc -C opt-level=3 -o "$w/rs-line" "$here/rs_line.rs"; rustc -C opt-level=3 -o "$w/rs-buf" "$here/rs_buf.rs"
for g in go_line go_buf; do mkdir -p "$w/$g"; cp "$here/$g.go" "$w/$g/main.go"; (cd "$w/$g" && go mod init x >/dev/null 2>&1 && go build -o "$w/${g/_/-}" .); done
spec+=("Rust println!|rs-line" "Rust BufWriter|rs-buf" "Go fmt.Println|go-line" "Go bufio.Writer|go-buf")
python3 - "$w" "${spec[@]}" -- "${tty[@]}" <<'PY'
import json, sys
w = sys.argv[1]; args = sys.argv[2:]; cut = args.index("--")
main = [dict(name=s.split("|")[0], argv=[f"{w}/{s.split('|')[1]}"], dests=["file", "pipe", "null"]) for s in args[:cut]]
tty = [dict(name=s.split("|")[0], argv=[f"{w}/{s.split('|')[1]}"], dests=["tty"]) for s in args[cut + 1:]]
json.dump(main, open(f"{w}/main.json", "w")); json.dump(tty, open(f"{w}/tty.json", "w"))
PY
echo "== time (2,000,000 lines)"; python3 "$w/run.py" "$w/main.json" "$w/main-out.json"
echo "== terminal (200,000 lines)"; python3 "$w/run.py" "$w/tty.json" "$w/tty-out.json"
gcc -O2 -o "$w/rss" "$here/rss.c"
echo "== syscalls, allocations, peak RSS, torn lines (four writers, one pipe)"
for x in "$w"/fc*-gcc "$w"/c-gcc "$w"/c-fast-gcc "$w"/rs-line "$w"/rs-buf "$w"/go-line "$w"/go-buf; do
  strace -f -c -o "$w/s.txt" "$x" > "$w/out.bin"; file=$(awk '$NF=="total"{print $4}' "$w/s.txt")
  strace -f -c -o "$w/s.txt" "$x" | cat > /dev/null; pipe=$(awk '$NF=="total"{print $4}' "$w/s.txt")
  case $(basename "$x") in
    go-*) allocs="n/a (Go's garbage-collected heap)";;
    *) allocs=$(valgrind "$x" 2>&1 >/dev/null | sed -n 's/.*total heap usage: \([0-9,]*\) allocs.*/\1/p');;
  esac
  torn=$( ("$x" & "$x" & "$x" & "$x" & wait) | python3 "$w/torn.py")
  echo "$(basename "$x"): syscalls file ${file} pipe ${pipe}; allocations ${allocs:-n/a}; peak RSS $("$w/rss" "$x") KiB; $torn"
done
