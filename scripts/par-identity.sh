#!/usr/bin/env bash
# std.par (ADR 0117) changes nothing for programs that don't import it:
# every tests/golden program that compiles and doesn't import std.par
# gets byte-identical C, and byte-identical release and debug binaries,
# from this compiler and from a compiler built at BASE (default: the
# commit this branch started from). Both build in the same cache path,
# emptied between them, so the runtime's paths compiled into binaries
# are the same.
#
# usage: scripts/par-identity.sh BASE_FASTC [NEW_FASTC]
#   BASE_FASTC: a fastc built from the base revision
#   (git archive BASE | tar -x -C dir; cargo build -p fastc there).
#   PAR_IDENTITY_BINARIES=0 compares the C only.
set -euo pipefail
cd "$(dirname "$0")/.."
base=$(realpath "$1")
new=$(realpath "${2:-target/debug/fastc}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cache="$work/cache"
names=()
for src in tests/golden/*.fc; do
    name=$(basename "$src" .fc)
    [ -f "tests/golden/$name.err" ] && continue
    grep -q "^import std.par" "$src" && continue
    names+=("$name")
done
echo "par-identity: ${#names[@]} programs"
c_diff=0
for name in "${names[@]}"; do
    "$base" explain-c "tests/golden/$name.fc" > "$work/base.c" 2> /dev/null || true
    "$new" explain-c "tests/golden/$name.fc" > "$work/new.c" 2> /dev/null || true
    if ! cmp -s "$work/base.c" "$work/new.c"; then
        echo "par-identity: the C of $name differs"; c_diff=$((c_diff + 1))
    fi
done
echo "par-identity: C differs for $c_diff of ${#names[@]}"
[ "${PAR_IDENTITY_BINARIES:-1}" = 0 ] && exit $((c_diff > 0))
bin_diff=0
built=0
for mode in release debug; do
    flag=""
    [ "$mode" = debug ] && flag="--debug"
    for which in base new; do
        rm -rf "$cache"
        mkdir -p "$work/$which-$mode"
        compiler=$base
        [ "$which" = new ] && compiler=$new
        for name in "${names[@]}"; do
            FASTC_CACHE="$cache" "$compiler" build $flag "tests/golden/$name.fc" -o "$work/$which-$mode/$name" > /dev/null 2>&1 || true
        done
    done
    for name in "${names[@]}"; do
        b="$work/base-$mode/$name"; n="$work/new-$mode/$name"
        if [ -f "$b" ] || [ -f "$n" ]; then
            built=$((built + 1))
            if ! cmp -s "$b" "$n"; then
                echo "par-identity: the $mode binary of $name differs"; bin_diff=$((bin_diff + 1))
            fi
        fi
    done
done
echo "par-identity: binaries differ for $bin_diff of $built (release and debug)"
exit $(( c_diff + bin_diff > 0 ))
