#!/usr/bin/env bash
# Self-hosting slice SH3b (ADR 0091): the formatter written in Fastc
# (compiler/syntax/fmt.fc) must give exactly the text of the Rust
# formatter (crates/syntax/src/fmt.rs) for every Fastc source in the
# repository and every case in tests/self-host/fmt, each as written,
# formatted twice, and in three unformatted variants (indentation
# removed, spaces after `,` `=` `:` removed, indentation doubled with
# trailing spaces and CRLF endings), so the formatter has work to do.
#
# usage: bash scripts/self-host-fmt.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-fmt.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/fmt
mkdir -p "$out/rust" "$out/fastc"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example fmt_dump
rust_fmt=target/release/examples/fmt_dump
fastc_fmt=$out/fmt_dump_fc
target/release/fastc build compiler/drivers/fmt_dump.fc -o "$fastc_fmt"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
compared=0
failed=0
for f in "${files[@]}"; do
    key=$(printf '%s' "${f#./}" | tr '/' '_')
    if ! iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1; then continue; fi
    "$rust_fmt" "$f" > "$out/rust/$key"
    if ! "$fastc_fmt" "$f" > "$out/fastc/$key" 2> "$out/fastc/$key.err"; then
        printf 'FAIL %s: the Fastc formatter exited with an error\n' "$f"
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
    printf 'timing: %s files, 5 formats each, in one process, best of 5: rust %s ms, fastc %s ms\n' \
        "${#valid[@]}" "$(best "$rust_fmt")" "$(best "$fastc_fmt")"
fi

if (( failed )); then
    printf 'self-hosted formatter: %d of %d files differ\n' "$failed" "$compared"
    exit 1
fi
printf 'self-hosted formatter: %d files, identical text\n' "$compared"
