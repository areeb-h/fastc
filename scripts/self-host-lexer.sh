#!/usr/bin/env bash
# Self-hosting slice SH1 (ADR 0071): the lexer written in Fastc
# (compiler/syntax/lexer.fc) must produce exactly the tokens, spans and
# diagnostics of the Rust lexer (crates/syntax/src/lexer.rs) for every
# Fastc source in the repository and every case in tests/self-host/lexer.
#
# usage: bash scripts/self-host-lexer.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-lexer.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host
mkdir -p "$out/rust" "$out/fastc"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example lex_dump
rust_lexer=target/release/examples/lex_dump
fastc_lexer=$out/lex_dump_fc
target/release/fastc build compiler/drivers/lex_dump.fc -o "$fastc_lexer"
fastc_bench=$out/lex_bench_fc
target/release/fastc build compiler/bench/lex_bench.fc -o "$fastc_bench"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
compared=0
failed=0
for f in "${files[@]}"; do
    key=$(printf '%s' "${f#./}" | tr '/' '_')
    # The Rust lexer reads only UTF-8; so does the Fastc one.
    if ! iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1; then continue; fi
    "$rust_lexer" < "$f" > "$out/rust/$key"
    if ! "$fastc_lexer" < "$f" > "$out/fastc/$key" 2> "$out/fastc/$key.err"; then
        printf 'FAIL %s: the Fastc lexer exited with an error\n' "$f"
        sed 's/^/    /' "$out/fastc/$key.err" | head -5
        failed=$((failed + 1))
        continue
    fi
    if ! cmp -s "$out/rust/$key" "$out/fastc/$key"; then
        printf 'FAIL %s\n' "$f"
        { diff "$out/rust/$key" "$out/fastc/$key" || true; } | head -10 | sed 's/^/    /'
        failed=$((failed + 1))
    fi
    compared=$((compared + 1))
done

if (( timing )); then
    # One input: every compared file but the malformed edge cases,
    # concatenated (about 95,000 tokens, under the 262,144 budget).
    corpus=$out/corpus.fc
    : > "$corpus"
    for f in "${files[@]}"; do
        [[ $f == ./tests/self-host/* ]] && continue
        if iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1; then cat "$f" >> "$corpus"; printf '\n' >> "$corpus"; fi
    done
    bytes=$(wc -c < "$corpus")
    best() {
        local b=999999 i s e ms
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$@" < "$corpus" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s bytes, best of 5 (lex and dump, process included): rust %s ms, fastc %s ms\n' \
        "$bytes" "$(best "$rust_lexer")" "$(best "$fastc_lexer")"
    # Lexing alone, 20 passes in one process: no dump, no output.
    printf 'timing: lex only, 20 passes, best of 5: rust %s ms, fastc %s ms\n' \
        "$(best "$rust_lexer" --bench 20)" "$(best "$fastc_bench")"
fi

if (( failed )); then
    printf 'self-hosted lexer: %d of %d files differ\n' "$failed" "$compared"
    exit 1
fi
printf 'self-hosted lexer: %d files, identical tokens and diagnostics\n' "$compared"
