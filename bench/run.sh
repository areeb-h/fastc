#!/usr/bin/env bash
# fastc vs hand-written C, and Rust and Go where a kernel has them and the
# toolchain is installed. C is compiled by the same cc at -O3 as fastc's
# output, Rust with `rustc -O`, Go with `go build`. Outputs must be
# byte-identical before a time counts. Median of 5 wall-clock runs (configurable).
# KERNELS="k5_montecarlo k7_wordcount" runs only those.
set -euo pipefail
cd "$(dirname "$0")"
# A stale compiler once published a wrong result in Helix, so the default
# compiler is always rebuilt first. The runtime is cached by its hash.
if [[ -z "${FASTC:-}" ]]; then
    (cd .. && cargo build --release --quiet)
fi
FASTC=${FASTC:-../target/release/fastc}
CC=${CC:-cc}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
# BENCH_RUNS enables repeated median measurements (default 5).
# BENCH_STATS=1 prints the min/median/max to stderr.
runs=${BENCH_RUNS:-5}
[[ $runs =~ ^[1-9][0-9]{0,2}$ ]] || { echo "BENCH_RUNS must be 1..999" >&2; exit 1; }
measure() {
    local s e us i
    local -a samples sorted
    for ((i=0; i<runs; i++)); do
        s=${EPOCHREALTIME/./}; "$@" >/dev/null; e=${EPOCHREALTIME/./}
        us=$((e - s))
        (( us >= 0 )) || { echo "clock moved backwards" >&2; return 1; }
        samples+=("$us")
    done
    mapfile -t sorted < <(printf '%s\n' "${samples[@]}" | sort -n)
    local median=$(( (sorted[(runs-1)/2] + sorted[runs/2]) / 2 ))
    if [[ ${BENCH_STATS:-0} == 1 ]]; then
        printf '%s: n=%s min/median/max us=%s/%s/%s\n' "$(basename "$1")" "$runs" "${sorted[0]}" "$median" "${sorted[runs-1]}" >&2
    fi
    awk -v us="$median" 'BEGIN {printf "%.3f", us/1000}'
}
printf '%-16s %9s %9s %9s %9s %10s\n' kernel "fastc ms" "C ms" "Rust ms" "Go ms" "fastc/C"
for k in ${KERNELS:-fib loop sieve errors k1_dot k2_mandelbrot k3_basel k4_allpairs k5_montecarlo k7_wordcount k9_matmul_naive}; do
    "$FASTC" build "$k.fc" -o "$out/$k-fc"
    "$CC" -O3 "$k.c" -o "$out/$k-c"
    want=$("$out/$k-c")
    times=()
    for lang in fc rs go; do
        bin="$out/$k-$lang"
        case $lang in
            rs) [[ -f $k.rs ]] && command -v rustc >/dev/null && rustc -O "$k.rs" -o "$bin" 2>/dev/null || { times+=(-); continue; } ;;
            go) [[ -f $k.go ]] && command -v go >/dev/null && (cd "$out" && cp "$OLDPWD/$k.go" . && go build -o "$bin" "$k.go") || { times+=(-); continue; } ;;
        esac
        got=$("$bin")
        [[ "$got" == "$want" ]] || { echo "$k ($lang): output differs: $got vs $want"; exit 1; }
        times+=("$(measure "$bin")")
    done
    tc=$(measure "$out/$k-c")
    printf '%-16s %9s %9s %9s %9s %10s\n' "$k" "${times[0]}" "$tc" "${times[1]}" "${times[2]}" \
        "$(awk "BEGIN{printf \"%.2fx\", ${times[0]}/($tc>0?$tc:1)}")"
done
