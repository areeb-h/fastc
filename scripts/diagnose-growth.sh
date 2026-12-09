#!/usr/bin/env bash
# Diagnose growth failures without changing the release gate threshold.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --quiet -p fastc --no-default-features
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
command -v /usr/bin/time >/dev/null
for n in 1000000 2000000 4000000 8000000; do
    sed "s/^    n = [0-9]*$/    n = $n/" tests/growth/arr_element.fc > "$out/$n.fc"
    target/release/fastc build "$out/$n.fc" -o "$out/$n"
done
uname -a
for i in {1..5}; do
    sizes=(1000000 2000000 4000000 8000000)
    if ((i % 2 == 0)); then sizes=(8000000 4000000 2000000 1000000); fi
    for n in "${sizes[@]}"; do
        /usr/bin/time -f "n=$n run=$i elapsed=%e user=%U system=%S rss_kib=%M minor_faults=%R major_faults=%F voluntary_cs=%w involuntary_cs=%c" \
            -o "$out/time" timeout 60 "$out/$n" > "$out/result"
        [[ $(cat "$out/result") == "$n" ]] || { echo "incorrect result at n=$n"; exit 1; }
        cat "$out/time"
    done
done
