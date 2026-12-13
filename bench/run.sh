#!/usr/bin/env bash
# fastc vs hand-written C, and Rust and Go where a kernel has them and the
# toolchain is installed. C is compiled by the same cc at -O3 with
# -ffp-contract=off, as fastc's output is, Rust with `rustc -O`, Go with `go build`. Outputs must be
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
# Local baseline is intentionally machine-specific and lives under target.
mode=${1:-full}
case "$mode" in
    quick|regression|full) ;;
    *) echo "usage: $0 [quick|regression|full]" >&2; exit 1 ;;
esac
if [[ -z ${BENCH_RUNS:-} && $mode == regression ]]; then runs=30; fi
baseline=../target/bench-baseline
mkdir -p "$baseline"
# Invalidate saved timings and output if any benchmark source changes.
# C is held to fastc's float contract: no fused multiply-add.
c_flags=(-O3 -ffp-contract=off)
fingerprint() {
    echo "cc ${c_flags[*]}"
    for src in "$1.fc" "$1.c" "$1.rs" "$1.go"; do
        if [[ -f $src ]]; then sha256sum "$src"; fi
    done
}
printf '%-16s %9s %9s %9s %9s %9s %10s\n' kernel "fastc ms" "prev ms" "C ms" "Rust ms" "Go ms" "change %"
for k in ${KERNELS:-fib loop sieve errors k1_dot k2_mandelbrot k3_basel k4_allpairs k5_montecarlo k7_wordcount k9_matmul_naive}; do
    [[ $k =~ ^[a-zA-Z0-9_]+$ ]] || exit 1
    key=$(fingerprint "$k")
    prev=-
    if [[ -f $baseline/$k.sources && $(cat "$baseline/$k.sources") == "$key" && -f $baseline/$k.latest ]]; then
        read -r prev < "$baseline/$k.latest"
    fi
    if [[ $mode != full ]]; then
        [[ -f $baseline/$k.sources && $(cat "$baseline/$k.sources") == "$key" && -f $baseline/$k.times && -f $baseline/$k.stdout ]] || {
            echo "$k: missing or stale baseline; run full first" >&2; exit 1;
        }
        read -r tc tr tg < "$baseline/$k.times"
    else
        "$CC" "${c_flags[@]}" "$k.c" -o "$out/$k-c"
        "$out/$k-c" > "$out/$k.want"
        tc=$(measure "$out/$k-c")
        tr=-; tg=-
        if [[ -f $k.rs ]] && command -v rustc >/dev/null; then
            rustc -O "$k.rs" -o "$out/$k-rs"
            "$out/$k-rs" > "$out/$k.got"
            cmp "$out/$k.want" "$out/$k.got"
            tr=$(measure "$out/$k-rs")
        fi
        if [[ -f $k.go ]] && command -v go >/dev/null; then
            go build -o "$out/$k-go" "$k.go"
            "$out/$k-go" > "$out/$k.got"
            cmp "$out/$k.want" "$out/$k.got"
            tg=$(measure "$out/$k-go")
        fi
    fi
    "$FASTC" build "$k.fc" -o "$out/$k-fc"
    "$out/$k-fc" > "$out/$k.got"
    if [[ $mode == full ]]; then
        cmp "$out/$k.want" "$out/$k.got"
    else
        cmp "$baseline/$k.stdout" "$out/$k.got"
    fi
    tf=$(measure "$out/$k-fc")
    if [[ $mode == full ]]; then
        cp "$out/$k.want" "$baseline/$k.stdout"
        printf '%s %s %s\n' "$tc" "$tr" "$tg" > "$baseline/$k.times"
        printf '%s\n' "$key" > "$baseline/$k.sources"
    fi
    printf '%s\n' "$tf" > "$baseline/$k.latest"
    change=$(awk -v now="$tf" -v old="$prev" 'BEGIN {if(old>0 && old!="-") printf "%+.1f%%",100*(now/old-1); else printf "-"}')
    printf '%-16s %9s %9s %9s %9s %9s %10s\n' "$k" "$tf" "$prev" "$tc" "$tr" "$tg" "$change"
done
