#!/usr/bin/env bash
# fastc vs hand-written C. Both are compiled by the same cc at -O2; outputs
# must be byte-identical before a time counts. Best of 3 wall-clock runs.
set -euo pipefail
cd "$(dirname "$0")"
FASTC=${FASTC:-../target/release/fastc}
CC=${CC:-cc}
out=$(mktemp -d)
best() {
    local b=999999
    for _ in 1 2 3; do
        local s e
        s=${EPOCHREALTIME/./}; "$@" >/dev/null; e=${EPOCHREALTIME/./}
        local ms=$(( (e - s) / 1000 ))
        (( ms < b )) && b=$ms
    done
    echo "$b"
}
printf '%-8s %10s %10s %8s\n' kernel "fastc ms" "C ms" ratio
for k in fib loop sieve; do
    "$FASTC" build "$k.fc" -o "$out/$k-fc"
    "$CC" -O2 "$k.c" -o "$out/$k-c"
    a=$("$out/$k-fc"); b=$("$out/$k-c")
    [[ "$a" == "$b" ]] || { echo "$k: outputs differ: $a vs $b"; exit 1; }
    tf=$(best "$out/$k-fc"); tc=$(best "$out/$k-c")
    printf '%-8s %10s %10s %8s\n' "$k" "$tf" "$tc" "$(awk "BEGIN{printf \"%.2fx\", $tf/($tc>0?$tc:1)}")"
done
rm -rf "$out"
