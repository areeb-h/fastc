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
target/release/fastc build compiler/drivers/bodies_dump.fc -o "$fastc_dump"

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
checked=$(grep -c '^fn .* line ' "$out/rust.txt" || true)
# The reasons end the line, which a function named `skip`'s doesn't.
fn_skipped=$(grep -cE '^fn ([0-9]+ )?[^ ]+ skip [a-z,-]+$' "$out/rust.txt" || true)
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
    printf 'self-hosted bodies: %d of %d files differ\n' "$bad" "$total"
    exit 1
fi
# std.json's own refusals (ADR 0097 section 24) and std.http's task calls
# (section 25): the shipped std with tests/self-host/marks/json_calls.fc
# appended to std.json and tests/self-host/marks/http_tasks.fc to
# std.http, served to both.
fixture=$out/fixture_std
rm -rf "$fixture"
mkdir -p "$fixture"
cp std/*.fc "$fixture"/
cat tests/self-host/marks/json_calls.fc >> "$fixture/json.fc"
cat tests/self-host/marks/http_tasks.fc >> "$fixture/http.fc"
fixture_std=("$fixture"/*.fc)
fixture_in=(tests/self-host/marks/scratch.fc tests/self-host/marks/http_graph.fc)
"$rust_dump" --std "${fixture_std[@]}" -- "${fixture_in[@]}" > "$out/rust-marks.txt"
"$fastc_dump" --std "${fixture_std[@]}" -- "${fixture_in[@]}" > "$out/fastc-marks.txt"
if ! cmp -s "$out/rust-marks.txt" "$out/fastc-marks.txt"; then
    { diff -a "$out/rust-marks.txt" "$out/fastc-marks.txt" || true; } | head -40 | sed 's/^/    /'
    printf 'self-hosted bodies: the fixture std of tests/self-host/marks differs\n'
    exit 1
fi
marks=$(grep -c '^diag' "$out/rust-marks.txt" || true)
printf 'self-hosted bodies: %d files (%d skipped), %d functions checked (%d skipped), identical bodies and %d diagnostics; %d with a fixture std\n' \
    "$total" "$skipped" "$checked" "$fn_skipped" "$diags" "$marks"
