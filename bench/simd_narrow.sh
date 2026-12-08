#!/usr/bin/env bash
# Hold all vector widths, mask elision and unrolling on; change only mixed precision. Includes construction/startup.
set -euo pipefail
cd "$(dirname "$0")/.."
runs=${BENCH_RUNS:-30}
[[ $runs =~ ^[1-9][0-9]{0,2}$ ]] || { echo "BENCH_RUNS must be 1..999" >&2; exit 2; }
cargo build --release --quiet
mkdir -p target/narrow-simd-bench
out=$(mktemp -d target/narrow-simd-bench/run.XXXXXXXX)
for flag in 0 1; do
    FASTC_SIMD_DIRECT_TUNE=0 FASTC_PIPELINE_LAYOUT=0 FASTC_STRICT=1 FASTC_SYMBOLIC=1 FASTC_PREDICATE=0 FASTC_SIMD=1 FASTC_SIMD_WIDE=1 FASTC_SIMD_MAX=1 FASTC_SIMD_MASK=1 FASTC_SIMD_UNROLL=1 FASTC_SIMD_NARROW=$flag target/release/fastc build bench/pipeline_predicate.fc -o "$out/mode-$flag"
    "$out/mode-$flag" > "$out/mode-$flag.out"
    objdump -d "$out/mode-$flag" > "$out/mode-$flag.asm"
done
cmp "$out/mode-0.out" "$out/mode-1.out"
printf '2700289920\n' | cmp - "$out/mode-1.out"
sample() {
    local flag=$1 s e
    s=${EPOCHREALTIME/./}; "$out/mode-$flag" >/dev/null; e=${EPOCHREALTIME/./}
    (( e >= s )) || { echo "clock moved backwards" >&2; return 1; }
    echo "$((e-s))" >> "$out/times-$flag"
}
for ((i=0; i<runs; i++)); do
    sample "$((i%2))"
    sample "$((1-i%2))"
done
printf 'Commit: %s\n' "$(git rev-parse HEAD)"
printf 'OS: %s\n' "$(uname -smr)"
printf 'C compiler: %s\n' "$("${CC:-cc}" --version | sed -n '1p')"
printf 'CPU flags: %s\n' "$(grep -m1 '^flags' /proc/cpuinfo 2>/dev/null || true)"
printf 'Runs per mode: %s (includes process startup and construction)\n' "$runs"
printf 'Output: '; cat "$out/mode-0.out"
for flag in 0 1; do
    sort -n "$out/times-$flag" | awk -v mode="$flag" '{a[NR]=$1} END {
        printf "narrow=%s min/median/max us=%.0f/%.1f/%.0f\n",mode,a[1],(a[int((NR+1)/2)]+a[int(NR/2)+1])/2,a[NR]
    }'
done
printf 'Samples and disassembly: %s\n' "$out"
