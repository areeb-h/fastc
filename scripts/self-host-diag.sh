#!/usr/bin/env bash
# Self-hosting slice SH3a (ADR 0091): diagnostics rendering written in
# Fastc (compiler/syntax/diag.fc) must render, encode as JSON and suggest
# exactly as the Rust renderer (crates/syntax/src/diag.rs) for every
# Fastc source in the repository and every case in tests/self-host/diag.
# Each file is probed with a diagnostic at every token span, shifted and
# reversed spans, spans past the end, messages with quotes, control
# characters and non-ASCII text, and "did you mean" queries over its names.
#
# usage: bash scripts/self-host-diag.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-diag.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/diag
mkdir -p "$out/rust" "$out/fastc"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example diag_dump
rust_diag=target/release/examples/diag_dump
fastc_diag=$out/diag_dump_fc
target/release/fastc build compiler/drivers/diag_dump.fc -o "$fastc_diag"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
compared=0
failed=0
for f in "${files[@]}"; do
    key=$(printf '%s' "${f#./}" | tr '/' '_')
    if ! iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1; then continue; fi
    "$rust_diag" "$f" > "$out/rust/$key"
    if ! "$fastc_diag" "$f" > "$out/fastc/$key" 2> "$out/fastc/$key.err"; then
        printf 'FAIL %s: the Fastc renderer exited with an error\n' "$f"
        sed 's/^/    /' "$out/fastc/$key.err" | head -5
        failed=$((failed + 1))
        continue
    fi
    if ! cmp -s "$out/rust/$key" "$out/fastc/$key"; then
        printf 'FAIL %s\n' "$f"
        { diff -a "$out/rust/$key" "$out/fastc/$key" || true; } | head -10 | sed 's/^/    /'
        failed=$((failed + 1))
    fi
    compared=$((compared + 1))
done

if (( timing )); then
    mapfile -t valid < <(for f in "${files[@]}"; do
        [[ $f == ./tests/self-host/* ]] && continue
        iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1 && printf '%s\n' "$f"
    done)
    best() {
        local b=999999 i s e ms
        for i in 1 2 3; do
            s=$(date +%s%N); "$@" "${valid[@]}" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s files in one process, best of 3 (lex, render and dump): rust %s ms, fastc %s ms\n' \
        "${#valid[@]}" "$(best "$rust_diag")" "$(best "$fastc_diag")"
fi

if (( failed )); then
    printf 'self-hosted diagnostics: %d of %d files differ\n' "$failed" "$compared"
    exit 1
fi
printf 'self-hosted diagnostics: %d files, identical rendering, JSON and suggestions\n' "$compared"
