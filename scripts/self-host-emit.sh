#!/usr/bin/env bash
# Self-hosting step 3 (ADR 0097): the C generator written in Fastc
# (compiler/emit) must write exactly the C of the Rust one
# (crates/emit_c), for every Fastc source in the repository. So far: the
# whole C of each program with every optimization off
# (`fastc_emit_c::selfhost::plain`), but for the text of std's C files and
# the compiler's version. The Rust side is the
# real checker's program, so a program refused prints the diagnostics
# `fastc check` would, and those are compared too. A file or a function
# outside the port so far prints `skip REASON` on both sides, by the rules
# of scripts/self-host-bodies.sh.
#
# usage: bash scripts/self-host-emit.sh
set -euo pipefail
cd "$(dirname "$0")/.."

out=target/self-host/emit
mkdir -p "$out"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_emit_c --example emit_dump
fastc_dump=$out/emit_dump_fc
target/release/fastc build compiler/drivers/emit_dump.fc -o "$fastc_dump"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
# In four parts at once: the C of every program is long. Files are dealt
# out in turn, as each of compiler/'s modules is a program of its own.
parts=4
jobs=()
for (( k = 0; k < parts; k++ )); do
    part=()
    for (( i = k; i < ${#files[@]}; i += parts )); do part+=("${files[i]}"); done
    target/release/examples/emit_dump "${part[@]}" > "$out/rust.$k" & jobs+=($!)
    # The Fastc dump reads the std sources a graph imports from std/;
    # Rust's are embedded.
    "$fastc_dump" --std std/*.fc -- "${part[@]}" > "$out/fastc.$k" 2> "$out/fastc.err.$k" & jobs+=($!)
done
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
if (( failed )); then
    printf 'FAIL: a dump exited with an error\n'
    cat "$out"/fastc.err.* | head -5 | sed 's/^/    /'
    exit 1
fi

bad=0
for (( k = 0; k < parts; k++ )); do
    cmp -s "$out/rust.$k" "$out/fastc.$k" && continue
    for side in rust fastc; do
        awk '/^== /{f=$0} {print f "\t" $0}' "$out/$side.$k" > "$out/$side.keyed"
    done
    { diff -a "$out/rust.keyed" "$out/fastc.keyed" || true; } > "$out/diff.txt"
    cut -c1-300 "$out/diff.txt" | head -20 | sed 's/^/    /'
    bad=$(( bad + $(sed -n 's/^[<>] \(== [^\t]*\)\t.*/\1/p' "$out/diff.txt" | sort -u | wc -l) ))
done
if (( bad )); then
    printf 'self-hosted C generator: %d of %d files differ\n' "$bad" "${#files[@]}"
    exit 1
fi
count() { cat "$out"/rust.[0-3] | grep -acE "$1" || true; }
refused=$(cat "$out"/rust.[0-3] | awk '/^== /{new=1; next} new && /^diag/{n++} {new=0} END{print n+0}')
printf 'self-hosted C generator: %d files (%d skipped, %d refused), identical in %d lines of C; %d diagnostics\n' \
    "${#files[@]}" "$(count '^skip ')" "$refused" "$(cat "$out"/rust.[0-3] | grep -avcE '^(== |skip |diag )')" "$(count '^diag ')"
