#!/usr/bin/env bash
# Self-hosting slices SH2a to SH2c (ADR 0072): the parser written in
# Fastc (compiler/syntax/parser.fc) must produce exactly the trees, spans
# and diagnostics of the Rust parser (crates/syntax/src/parser.rs) for
# every Fastc source file in the repository as a whole (declarations as
# parsed, before views are expanded), every function and test body,
# expression, type and pattern in them, and every case in
# tests/self-host/parser.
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
target/release/fastc build compiler/drivers/parse_dump.fc -o "$fastc_parser"
fastc_bench=$out/parse_bench_fc
target/release/fastc build compiler/bench/parse_bench.fc -o "$fastc_bench"

# Every Fastc source as a whole file, then every body, expression, type
# and pattern of each source the Rust parser accepts, as fragments, then the hand-written edge and malformed
# cases.
mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
"$rust_parser" --harvest "${files[@]}" > "$out/harvest.frag"
mapfile -d '' cases < <(find tests/self-host/parser -name '*.frag' -print0 | sort -z)
# The structural walk's node budget (262,144) needs files too large to
# keep. Below the lexer's token budget, asserts reach it: the walk
# visits each one's rewriting node by node, more nodes than tokens.
{
    printf '%%%% file\nfn main() {\n'
    for ((i = 0; i < 300; i++)); do
        printf '    while c%d {\n' "$i"
        for ((j = 0; j < 60; j++)); do printf '        assert x.f(%d) != y\n' "$j"; done
        printf '    }\n'
    done
    printf '}\n%%%% file\nfn main() {\n'
    for ((i = 0; i < 23900; i++)); do printf '    assert a == %d\n' "$i"; done
    printf '}\n%%%% file\nfn main() {\n'
    for ((i = 0; i < 13200; i++)); do printf '    assert f(a) == g(%d), "m"\n' "$i"; done
    # `assert … fails` (ADR 0093 T2): its rewriting by count, then by
    # depth, running out among the rewritten nodes and in its pattern.
    printf '}\n%%%% file\nfn main() {\n'
    for ((i = 0; i < 9000; i++)); do printf '    assert f(a) fails Busy(%d), "m"\n' "$i"; done
    printf '}\n%%%% file\nfn main() {\n'
    for ((i = 0; i < 56; i++)); do printf 'while c {\n'; done
    printf 'assert f(g(x)) fails Busy(Gone(1)), "m {n}"\n'
    for ((i = 0; i < 56; i++)); do printf '}\n'; done
    printf '}\n%%%% file\nfn main() {\n'
    for ((i = 0; i < 55; i++)); do printf 'while c {\n'; done
    printf 'if c {\n} else {\nassert f(x) fails Busy(_)\n}\n'
    for ((i = 0; i < 55; i++)); do printf '}\n'; done
    printf '}\n'
    # Types are walked first, functions last statement first: here the
    # budget runs out inside the typed binding.
    printf '%%%% file\ntype Big('
    printf 'f0: int'
    for ((i = 1; i < 50; i++)); do printf ', f%d: int' "$i"; done
    printf ')\nfn main() {\n    w: (int'
    for ((i = 1; i < 20; i++)); do printf ', int'; done
    printf ') = (0'
    for ((i = 1; i < 20; i++)); do printf ', %d' "$i"; done
    printf ')\n'
    for ((i = 0; i < 23825; i++)); do printf '    assert a == %d\n' "$i"; done
    printf '}\n'
} > "$out/budget.frag"
cases+=("$out/budget.frag")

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
blocks=$(cat "$out"/*.rust | grep -c '^(Block ' || true)
whole=$(cat "$out"/*.rust | grep -c '^(File' || true)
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
printf 'self-hosted parser: %d fragments (%d files, %d blocks, %d diagnostics), identical trees and diagnostics\n' \
    "$compared" "$whole" "$blocks" "$diags"
