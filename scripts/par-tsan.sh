#!/usr/bin/env bash
# std.par (ADR 0117) under ThreadSanitizer: the pool's own tests and its
# deliberate race (runtime/Makefile par-tsan), then every
# tests/golden/par_*.fc program and tests/par/float_sums.fc built as
# `fastc build` builds them, the generated C and the runtime compiled with
# -fsanitize=thread, run at several FASTC_THREADS values with the cutoff
# off. Any report fails the run (exit code 66); outputs and exit codes
# must still be the golden ones.
#
# usage: CC=gcc|clang scripts/par-tsan.sh   (needs a built target/debug/fastc
# or FASTC=path)
set -euo pipefail
cd "$(dirname "$0")/.."
cc=${CC:-gcc}
fastc=${FASTC:-target/debug/fastc}
threads=${PAR_THREADS:-1 2 3 8}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

make -s -C runtime CC="$cc" -B par-tsan PAR_THREADS="$threads"

printf '#!/bin/sh\nexec %s -fsanitize=thread -fno-omit-frame-pointer "$@"\n' "$cc" > "$out/cc"
chmod +x "$out/cc"
export TSAN_OPTIONS="halt_on_error=1 exitcode=66"
failed=0
programs=$(ls tests/golden/par_*.fc)
for src in $programs tests/par/float_sums.fc; do
    name=$(basename "$src" .fc)
    CC="$out/cc" FASTC_CACHE="$out/cache" "$fastc" build "$src" -o "$out/$name"
    want_code=0
    [ -f "tests/golden/$name.code" ] && want_code=$(cat "tests/golden/$name.code")
    for t in $threads; do
        set +e
        FASTC_THREADS=$t FASTC_PAR_CUTOFF=0 "$out/$name" > "$out/stdout" 2> "$out/stderr"
        code=$?
        set -e
        if grep -q "ThreadSanitizer" "$out/stderr"; then
            echo "par-tsan: $name at FASTC_THREADS=$t: ThreadSanitizer reported"; cat "$out/stderr"; failed=1; continue
        fi
        if [ "$code" != "$want_code" ]; then
            echo "par-tsan: $name at FASTC_THREADS=$t: exit $code, expected $want_code"; cat "$out/stderr"; failed=1; continue
        fi
        if [ -f "tests/golden/$name.out" ] && ! cmp -s "$out/stdout" "tests/golden/$name.out"; then
            echo "par-tsan: $name at FASTC_THREADS=$t: stdout differs from tests/golden/$name.out"; failed=1; continue
        fi
        echo "par-tsan: $cc / $name / FASTC_THREADS=$t: clean"
    done
done
exit $failed
