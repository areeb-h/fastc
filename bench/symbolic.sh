#!/usr/bin/env bash
# Compare two fastc builds of the SAME source, with symbolic rewrite off/on.
# Do not modify the ordinary quadratic comparator cache.
set -euo pipefail
cd "$(dirname "$0")/.."
kernel=${1:-k4_allpairs}
case "$kernel" in k4_allpairs|k1_dot|pipeline_filter|pipeline_range|pipeline_runtime|pipeline_polynomial|pipeline_virtual) ;; *) echo "usage: $0 [k4_allpairs|k1_dot|pipeline_filter|pipeline_range|pipeline_runtime|pipeline_polynomial|pipeline_virtual]" >&2; exit 2 ;; esac
runs=${BENCH_RUNS:-100}
[[ $runs =~ ^[1-9][0-9]{0,2}$ ]] || { echo "BENCH_RUNS must be 1..999" >&2; exit 1; }
cargo build --release --quiet
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
for flag in 0 1; do
    FASTC_STRICT=1 FASTC_SYMBOLIC=$flag target/release/fastc build "bench/$kernel.fc" -o "$out/pair-$flag"
    "$out/pair-$flag" > "$out/result-$flag"
done
cmp "$out/result-0" "$out/result-1"
# Alternate order to reduce systematic drift. Times include process startup.
sample() {
    local flag=$1 s e
    s=${EPOCHREALTIME/./}; "$out/pair-$flag" >/dev/null; e=${EPOCHREALTIME/./}
    (( e >= s )) || { echo "clock moved backwards" >&2; return 1; }
    echo "$((e-s))" >> "$out/times-$flag"
}
for ((i=0; i<runs; i++)); do
    sample "$((i%2))"
    sample "$((1-i%2))"
done
printf 'Kernel: %s\n' "$kernel"
printf 'Commit: %s\n' "$(git rev-parse HEAD)"
printf 'OS: %s\n' "$(uname -smr)"
printf 'C compiler: %s\n' "$("${CC:-cc}" --version | sed -n '1p')"
printf 'Runs per mode: %s (includes process startup)\n' "$runs"
printf 'Output: '; cat "$out/result-0"
for flag in 0 1; do
    sort -n "$out/times-$flag" | awk -v mode="$flag" '{a[NR]=$1} END {
        printf "symbolic=%s min/median/max us=%.0f/%.1f/%.0f\n",mode,a[1],(a[int((NR+1)/2)]+a[int(NR/2)+1])/2,a[NR]
    }'
done
