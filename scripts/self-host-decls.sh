#!/usr/bin/env bash
# Self-hosting slice SH4a (ADR 0097): the checker's collection of
# declarations written in Fastc (compiler/check/decls.fc) must give
# exactly the type table, signatures, overload groups and diagnostics of
# the Rust checker's (`collected` in crates/check/src/lib.rs, printed by
# `fastc_check::selfhost`), for every Fastc source in the repository and
# every case in tests/self-host/decls. Files outside the sub-slice print
# `skip REASON` on both sides, and the reasons are compared too.
#
# usage: bash scripts/self-host-decls.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-decls.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/decls
mkdir -p "$out"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_check --example decls_dump
rust_dump=target/release/examples/decls_dump
fastc_dump=$out/decls_dump_fc
target/release/fastc build compiler/drivers/decls_dump.fc -o "$fastc_dump"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
"$rust_dump" "${files[@]}" > "$out/rust.txt"
# The Fastc dump reads the std sources a graph imports from std/; Rust's
# are embedded.
std_files=(std/*.fc)
if ! "$fastc_dump" --std "${std_files[@]}" -- "${files[@]}" > "$out/fastc.txt" 2> "$out/fastc.err"; then
    printf 'FAIL: the Fastc port exited with an error\n'
    sed 's/^/    /' "$out/fastc.err" | head -5
    exit 1
fi

total=${#files[@]}
skipped=$(grep -c '^skip' "$out/rust.txt" || true)
diags=$(grep -c '^diag' "$out/rust.txt" || true)
if (( timing )); then
    best() {
        local b=999999 i s e ms
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$@" "${files[@]}" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s files, in one process, best of 5: rust %s ms, fastc %s ms\n' \
        "$total" "$(best "$rust_dump")" "$(best "$fastc_dump" --std "${std_files[@]}" --)"
fi

if ! cmp -s "$out/rust.txt" "$out/fastc.txt"; then
    awk '/^== /{f=$0} {print f "\t" $0}' "$out/rust.txt" > "$out/rust.keyed"
    awk '/^== /{f=$0} {print f "\t" $0}' "$out/fastc.txt" > "$out/fastc.keyed"
    { diff -a "$out/rust.keyed" "$out/fastc.keyed" || true; } | head -40 | sed 's/^/    /'
    bad=$(diff -a "$out/rust.keyed" "$out/fastc.keyed" | sed -n 's/^[<>] \(== [^\t]*\)\t.*/\1/p' | sort -u | wc -l)
    printf 'self-hosted declarations: %d of %d files differ\n' "$bad" "$total"
    exit 1
fi
# A std that disagrees with the compiler's registry of `builtin` marks
# (ADR 0097 section 24), served to both in place of the shipped one.
fixture_std=(tests/self-host/marks/fixture_std/*.fc)
"$rust_dump" --std "${fixture_std[@]}" -- tests/self-host/marks/*.fc > "$out/rust-marks.txt"
"$fastc_dump" --std "${fixture_std[@]}" -- tests/self-host/marks/*.fc > "$out/fastc-marks.txt"
if ! cmp -s "$out/rust-marks.txt" "$out/fastc-marks.txt"; then
    { diff -a "$out/rust-marks.txt" "$out/fastc-marks.txt" || true; } | head -40 | sed 's/^/    /'
    printf 'self-hosted declarations: the fixture std of tests/self-host/marks differs\n'
    exit 1
fi
marks=$(grep -c '^diag' "$out/rust-marks.txt" || true)
printf 'self-hosted declarations: %d files (%d skipped), identical types, signatures and %d diagnostics; %d with a fixture std\n' \
    "$total" "$skipped" "$diags" "$marks"
