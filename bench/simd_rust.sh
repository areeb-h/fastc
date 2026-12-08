#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
runs=${BENCH_RUNS:-30}
[[ $runs =~ ^[1-9][0-9]{0,2}$ ]] || exit 2
cargo build --release --quiet
mkdir -p target/simd-rust
out=$(mktemp -d target/simd-rust/run.XXXXXXXX)
modes=(fastc-scalar fastc-avx2 rust-iterator rust-iterator-checked rust-native rust-native-checked rust-loop-native-checked)
FASTC_SIMD_MAX=0 FASTC_SIMD_MASK=0 FASTC_SIMD_UNROLL=0 FASTC_SIMD_NARROW=0 FASTC_SIMD_DIRECT_TUNE=0 FASTC_PIPELINE_LAYOUT=0 FASTC_STRICT=1 FASTC_SYMBOLIC=1 FASTC_PREDICATE=0 FASTC_SIMD=0 FASTC_SIMD_WIDE=0 target/release/fastc build bench/pipeline_predicate.fc -o "$out/fastc-scalar"
FASTC_SIMD_MAX=0 FASTC_SIMD_MASK=0 FASTC_SIMD_UNROLL=0 FASTC_SIMD_NARROW=0 FASTC_SIMD_DIRECT_TUNE=0 FASTC_PIPELINE_LAYOUT=0 FASTC_STRICT=1 FASTC_SYMBOLIC=1 FASTC_PREDICATE=0 FASTC_SIMD=1 FASTC_SIMD_WIDE=1 target/release/fastc build bench/pipeline_predicate.fc -o "$out/fastc-avx2"
rustc -O bench/pipeline_predicate.rs -o "$out/rust-iterator"
rustc -O -C overflow-checks=yes bench/pipeline_predicate.rs -o "$out/rust-iterator-checked"
rustc -O -C target-cpu=native bench/pipeline_predicate.rs -o "$out/rust-native"
rustc -O -C target-cpu=native -C overflow-checks=yes bench/pipeline_predicate.rs -o "$out/rust-native-checked"
rustc -O -C target-cpu=native -C overflow-checks=yes --cfg loop_baseline bench/pipeline_predicate.rs -o "$out/rust-loop-native-checked"
for mode in "${modes[@]}"; do
    "$out/$mode" > "$out/$mode.out"
    printf '2700289920\n' | cmp - "$out/$mode.out"
    objdump -d "$out/$mode" > "$out/$mode.asm"
done
# Rotate and reverse order so no executable always runs first.
count=${#modes[@]}
for ((i=0; i<runs; i++)); do
    for ((j=0; j<count; j++)); do
        k=$(((i+j*(1-2*(i%2))+count*2)%count))
        mode=${modes[k]}
        s=${EPOCHREALTIME/./}
        "$out/$mode" >/dev/null
        e=${EPOCHREALTIME/./}
        ((e>=s)) || exit 1
        echo "$((e-s))" >> "$out/$mode.times"
    done
done
printf 'Commit: %s\n' "$(git rev-parse HEAD)"
printf 'OS: %s\n' "$(uname -smr)"
"${CC:-cc}" --version | head -1
rustc -Vv
printf 'Runs per mode: %s; includes construction and startup\n' "$runs"
printf 'All modes match independent oracle 2700289920\n'
for mode in "${modes[@]}"; do
    sort -n "$out/$mode.times" | awk -v m="$mode" '{a[NR]=$1} END {
        printf "%-26s min/median/max us=%.0f/%.1f/%.0f\n",m,a[1],(a[int((NR+1)/2)]+a[int(NR/2)+1])/2,a[NR]
    }'
done
printf 'Samples and disassembly: %s\n' "$out"
