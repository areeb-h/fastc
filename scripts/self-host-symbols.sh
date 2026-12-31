#!/usr/bin/env bash
# Self-hosting slice SH3c (ADR 0091): declaration-level name resolution
# written in Fastc (compiler/syntax/symbols.fc) must give exactly the
# tables, first error, lookups and stable keys of the Rust resolver
# (crates/syntax/src/module_symbols.rs), over the import graph of every
# Fastc source in the repository and every case in tests/self-host/symbols,
# built by a small loader both dumps share. Each module is read from the
# Fastc parser's tree, with the hidden functions for defaults.
#
# usage: bash scripts/self-host-symbols.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-symbols.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/symbols
mkdir -p "$out/rust" "$out/fastc"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example symbols_dump
rust_dump=target/release/examples/symbols_dump
fastc_dump=$out/symbols_dump_fc
target/release/fastc build compiler/drivers/symbols_dump.fc -o "$fastc_dump"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
compared=0
failed=0
for f in "${files[@]}"; do
    key=$(printf '%s' "${f#./}" | tr '/' '_')
    if ! iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1; then continue; fi
    "$rust_dump" "$f" > "$out/rust/$key"
    if ! "$fastc_dump" "$f" > "$out/fastc/$key" 2> "$out/fastc/$key.err"; then
        printf 'FAIL %s: the Fastc port exited with an error\n' "$f"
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
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$@" "${valid[@]}" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s files, in one process, best of 5: rust %s ms, fastc %s ms\n' \
        "${#valid[@]}" "$(best "$rust_dump")" "$(best "$fastc_dump")"
fi

if (( failed )); then
    printf 'self-hosted symbols: %d of %d files differ\n' "$failed" "$compared"
    exit 1
fi
printf 'self-hosted symbols: %d files, identical tables, errors and lookups\n' "$compared"
