#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --quiet -p fastc --no-default-features
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
real_cc=$(command -v "${CC:-gcc}")
export real_cc
printf '#!/bin/sh\nexec "$real_cc" -DFC_RESEARCH_ALLOC_WORK "$@"\n' > "$out/work-cc"
chmod +x "$out/work-cc"
for f in tests/growth/*.fc; do
    base_calls=0 base_bytes=0
    k=$(basename "$f" .fc)
    n=$(sed -n 's/^    n = \([0-9]*\)$/\1/p' "$f")
    [[ -n "$n" ]]
    for size in "$n" "$((4*n))"; do
        sed "s/^    n = $n$/    n = $size/" "$f" > "$out/$k.fc"
        CC="$out/work-cc" target/release/fastc build "$out/$k.fc" -o "$out/program"
        timeout 60 "$out/program" > "$out/stdout" 2> "$out/stderr"
        printf '%s n=%s output=%s ' "$k" "$size" "$(cat "$out/stdout")"
        record=$(grep '^alloc_work calls=' "$out/stderr")
        echo "$record"
        [[ "$record" =~ ^alloc_work\ calls=([0-9]+)\ old_bytes=([0-9]+)\ new_bytes=([0-9]+)$ ]] || exit 1
        calls=${BASH_REMATCH[1]} old=${BASH_REMATCH[2]} bytes=${BASH_REMATCH[3]}
        (( calls > 0 && bytes > 0 && old == bytes )) || exit 1
        if [[ "$size" == "$n" ]]; then
            base_calls=$calls base_bytes=$bytes
        else
            (( calls <= 8 * base_calls && bytes <= 8 * base_bytes )) || {
                echo "$k: allocation work exceeds growth bound" >&2
                exit 1
            }
        fi
    done
done
