#!/usr/bin/env bash
# Self-hosting slice SH2a (ADR 0071): the expression, type and pattern
# parser written in Fastc (compiler/syntax/parser.fc) must produce exactly
# the trees, spans and diagnostics of the Rust parser
# (crates/syntax/src/parser.rs) for every expression, type and pattern in
# the repository's Fastc sources and every case in tests/self-host/parser.
#
# usage: bash scripts/self-host-parser.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-parser.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/parser
mkdir -p "$out"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example parse_dump
rust_parser=target/release/examples/parse_dump
fastc_parser=$out/parse_dump_fc
target/release/fastc build compiler/parse_dump.fc -o "$fastc_parser"
fastc_bench=$out/parse_bench_fc
target/release/fastc build compiler/parse_bench.fc -o "$fastc_bench"

# Every expression, type and pattern of every Fastc source the Rust parser
# accepts, as fragments, then the hand-written edge and malformed cases.
mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
"$rust_parser" --harvest "${files[@]}" > "$out/harvest.frag"
mapfile -d '' cases < <(find tests/self-host/parser -name '*.frag' -print0 | sort -z)

compared=0
failed=0
for f in "$out/harvest.frag" "${cases[@]}"; do
    key=$(basename "$f" .frag)
    "$rust_parser" "$f" > "$out/$key.rust"
    if ! "$fastc_parser" < "$f" > "$out/$key.fastc" 2> "$out/$key.err"; then
        printf 'FAIL %s: the Fastc parser exited with an error\n' "$f"
        sed 's/^/    /' "$out/$key.err" | head -5
        failed=$((failed + 1))
        continue
    fi
    if ! cmp -s "$out/$key.rust" "$out/$key.fastc"; then
        printf 'FAIL %s\n' "$f"
        { diff "$out/$key.rust" "$out/$key.fastc" || true; } | head -10 | sed 's/^/    /'
        failed=$((failed + 1))
    fi
    n=$(grep -c '^%% ' "$out/$key.rust" || true)
    compared=$((compared + n))
done
unsupported=$(cat "$out"/*.rust | grep -c '^UNSUPPORTED$' || true)
diags=$(cat "$out"/*.rust | grep -c '^(diag ' || true)

if (( timing )); then
    best() {
        local b=999999 i s e ms
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$@" > /dev/null 2>&1; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    h=$out/harvest.frag
    printf 'timing: %s fragments, best of 5 (lex, parse and dump, process included): rust %s ms, fastc %s ms\n' \
        "$(grep -c '^%% ' "$h")" "$(best "$rust_parser" "$h")" "$(best sh -c "\"$fastc_parser\" < \"$h\"")"
    printf 'timing: lex and parse only, 20 passes, best of 5: rust %s ms, fastc %s ms\n' \
        "$(best "$rust_parser" --bench 20 "$h")" "$(best sh -c "\"$fastc_bench\" < \"$h\"")"
fi

if (( failed )); then
    printf 'self-hosted parser: %d of %d fragment files differ\n' "$failed" "$((${#cases[@]} + 1))"
    exit 1
fi
printf 'self-hosted parser: %d fragments (%d diagnostics, %d block-arm matches left to SH2b), identical trees and diagnostics\n' \
    "$compared" "$diags" "$unsupported"
