#!/usr/bin/env bash
# n vs 4n: each way a value can grow must stay linear (helix-lessons.md).
# Each program in tests/growth has one line `    n = <number>`; it runs at
# n and at 4n, and 4n may take at most 8x as long: linear is 4x,
# quadratic 16x. Best of 3 runs each.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z "${FASTC:-}" ]]; then
    cargo build --release --quiet
fi
FASTC=${FASTC:-target/release/fastc}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
best() {
    local b=999999999
    for _ in 1 2 3; do
        local s e
        s=${EPOCHREALTIME/./}; timeout 60 "$1" >/dev/null; e=${EPOCHREALTIME/./}
        (( e - s < b )) && b=$(( e - s ))
    done
    echo "$b"
}
fail=0
for f in tests/growth/*.fc; do
    k=$(basename "$f" .fc)
    n=$(sed -n 's/^    n = \([0-9]*\)$/\1/p' "$f")
    [[ -n $n ]] || { echo "$f: no line '    n = <number>'"; exit 1; }
    sed "s/^    n = $n\$/    n = $(( n * 4 ))/" "$f" > "$out/$k.fc"
    "$FASTC" build "$f" -o "$out/$k-n"
    "$FASTC" build "$out/$k.fc" -o "$out/$k-4n"
    t1=$(best "$out/$k-n")
    t4=$(best "$out/$k-4n")
    printf '%-12s n: %7d us   4n: %8d us   %s\n' "$k" "$t1" "$t4" "$(awk "BEGIN{printf \"%.1fx\", $t4 / $t1}")"
    if (( t4 > 8 * t1 )); then
        echo "  $k is not linear"
        fail=1
    fi
done
exit $fail
