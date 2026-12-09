#!/usr/bin/env bash
# Diagnose growth failures without changing the release gate threshold.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --quiet -p fastc --no-default-features
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
command -v /usr/bin/time >/dev/null
# Distinct compiler paths keep runtime object cache identities separate.
real_cc=$(command -v "${CC:-gcc}")
export real_cc
printf '#!/bin/sh\nexec "$real_cc" "$@"\n' > "$out/huge-cc"
printf '#!/bin/sh\nexec "$real_cc" -DFC_RESEARCH_NO_HUGEPAGE "$@"\n' > "$out/ordinary-cc"
chmod +x "$out/"*-cc
for n in 1000000 2000000 4000000 8000000; do
    sed "s/^    n = [0-9]*$/    n = $n/" tests/growth/arr_element.fc > "$out/$n.fc"
    for mode in huge ordinary; do
        CC="$out/$mode-cc" target/release/fastc build "$out/$n.fc" -o "$out/$mode-$n"
    done
done
uname -a
echo "Transparent huge-page policy:"
for f in /sys/kernel/mm/transparent_hugepage/enabled /sys/kernel/mm/transparent_hugepage/defrag; do
    if [[ -r "$f" ]]; then printf '%s: ' "$f"; cat "$f"; fi
done
runs=${RUNS:-30}
[[ "$runs" =~ ^[1-9][0-9]*$ ]] || { echo "invalid RUNS"; exit 2; }
for ((i=1; i<=runs; i++)); do
    sizes=(1000000 2000000 4000000 8000000)
    if ((i % 2 == 0)); then sizes=(8000000 4000000 2000000 1000000); fi
    for n in "${sizes[@]}"; do
        modes=(huge ordinary)
        if ((i % 2 == 0)); then modes=(ordinary huge); fi
        for mode in "${modes[@]}"; do
        start=${EPOCHREALTIME/./}
        /usr/bin/time -f "mode=$mode n=$n run=$i elapsed=%e user=%U system=%S rss_kib=%M minor_faults=%R major_faults=%F voluntary_cs=%w involuntary_cs=%c" \
            -o "$out/time" timeout 60 "$out/$mode-$n" > "$out/result"
        [[ $(cat "$out/result") == "$n" ]] || { echo "incorrect result at n=$n"; exit 1; }
        end=${EPOCHREALTIME/./}
        printf "wall_us=%s " "$((end-start))"
        cat "$out/time"
        done
    done
done
