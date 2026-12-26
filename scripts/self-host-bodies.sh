#!/usr/bin/env bash
# Self-hosting slice SH4b (ADR 0097): the checker's function bodies
# written in Fastc (compiler/check/bodies.fc) must give exactly the
# locals, typed bodies and diagnostics of the Rust checker's (`bodies` in
# crates/check/src/lib.rs, printed by `fastc_check::selfhost`), for every
# Fastc source in the repository and every case in tests/self-host/bodies.
# A file outside SH4 so far prints `skip REASON`, and a function using a
# construct a later sub-slice ports `fn NAME skip REASONS`, on both sides
# by the same rule (compiler/check/slice.fc), and those lines are
# compared too.
#
# One thing is left out: the help that names the std module exporting an
# unknown name (`std_import_help`). The port checks one file and is not
# given std's sources, so where Rust gives that help, the help alone is
# dropped from the line on both sides.
#
# usage: bash scripts/self-host-bodies.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-bodies.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/bodies
mkdir -p "$out"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_check --example bodies_dump
rust_dump=target/release/examples/bodies_dump
fastc_dump=$out/bodies_dump_fc
target/release/fastc build compiler/bodies_dump.fc -o "$fastc_dump"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
"$rust_dump" "${files[@]}" > "$out/rust.txt"
if ! "$fastc_dump" "${files[@]}" > "$out/fastc.txt" 2> "$out/fastc.err"; then
    printf 'FAIL: the Fastc port exited with an error\n'
    sed 's/^/    /' "$out/fastc.err" | head -5
    exit 1
fi

# The two files line by line: `diag START END MESSAGE | HELP`.
awk -v port="$out/fastc.txt" -v r="$out/rust.cmp" -v f="$out/fastc.cmp" '
    { there = (getline other < port) > 0 }
    there && /^diag .* \| .*`import std\./ { sub(/ \| .*/, " | (std import)"); sub(/ \| .*/, " | (std import)", other) }
    { print > r; if (there) print other > f }
    END { while ((getline other < port) > 0) print other > f }' "$out/rust.txt"

total=${#files[@]}
skipped=$(grep -c '^skip' "$out/rust.txt" || true)
checked=$(grep -c '^fn .* line ' "$out/rust.txt" || true)
fn_skipped=$(grep -c '^fn .* skip ' "$out/rust.txt" || true)
diags=$(grep -c '^diag' "$out/rust.txt" || true)
if (( timing )); then
    best() {
        local b=999999 i s e ms
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$1" "${files[@]}" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s files, in one process, best of 5: rust %s ms, fastc %s ms\n' \
        "$total" "$(best "$rust_dump")" "$(best "$fastc_dump")"
fi

if ! cmp -s "$out/rust.cmp" "$out/fastc.cmp"; then
    awk '/^== /{f=$0} {print f "\t" $0}' "$out/rust.cmp" > "$out/rust.keyed"
    awk '/^== /{f=$0} {print f "\t" $0}' "$out/fastc.cmp" > "$out/fastc.keyed"
    { diff -a "$out/rust.keyed" "$out/fastc.keyed" || true; } | head -40 | sed 's/^/    /'
    bad=$(diff -a "$out/rust.keyed" "$out/fastc.keyed" | sed -n 's/^[<>] \(== [^\t]*\)\t.*/\1/p' | sort -u | wc -l)
    printf 'self-hosted bodies: %d of %d files differ\n' "$bad" "$total"
    exit 1
fi
printf 'self-hosted bodies: %d files (%d skipped), %d functions checked (%d skipped), identical bodies and %d diagnostics\n' \
    "$total" "$skipped" "$checked" "$fn_skipped" "$diags"
