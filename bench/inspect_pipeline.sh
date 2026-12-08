#!/usr/bin/env bash
# Diagnostic only: inspect generated C and native main, not runtime-wide SIMD counts.
set -euo pipefail
cd "$(dirname "$0")/.."
kernel=${1:-pipeline_range}
case "$kernel" in pipeline_filter|pipeline_range) ;; *) echo "usage: bash $0 [pipeline_filter|pipeline_range]" >&2; exit 2 ;; esac
cargo build --release --quiet
out="target/pipeline-inspect/$kernel"
mkdir -p "$out"
target/release/fastc explain-c "bench/$kernel.fc" > "$out/generated.c"
for flag in 0 1; do
    FASTC_STRICT=1 FASTC_SYMBOLIC=$flag target/release/fastc build "bench/$kernel.fc" -o "$out/mode-$flag"
    objdump -d "$out/mode-$flag" > "$out/mode-$flag.asm"
    "$out/mode-$flag" > "$out/mode-$flag.out"
done
cmp "$out/mode-0.out" "$out/mode-1.out"
printf 'Commit: %s\n' "$(git rev-parse HEAD)"
printf 'Compiler: %s\n' "$("${CC:-cc}" --version | sed -n '1p')"
printf 'Output: '; cat "$out/mode-1.out"
printf 'Generated C and full disassembly: %s\n' "$out"
printf 'Function labels in optimized binary (first 40):\n'
awk '/^[[:xdigit:]]+ <[^>]+>:/ { if (++n <= 40) print }' "$out/mode-1.asm"
printf 'Inspect the actual pipeline loop, not unrelated runtime instructions.\n'
