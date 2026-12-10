#!/usr/bin/env bash
# Experimental source-to-native integration; no change to the stable CLI.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
if (( $# != 1 )); then printf 'usage: bash run-source.sh input.fc\n' >&2; exit 2; fi
source_path=$(realpath "$1")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$root"
cargo run --quiet -p fastc_emit_c --example continuation -- "$source_path" > "$tmp/generated.c"
extra=()
if grep -q '^#include "scheduler.h"' "$tmp/generated.c"; then
    extra+=("$root/research/continuations/scheduler.c")
fi
"${CC:-gcc}" -std=gnu11 -Wall -Wextra -Werror -O2 -DFC_DEBUG \
    -I "$root/research/continuations" -I "$root/runtime/include" \
    "$tmp/generated.c" "${extra[@]}" "$root"/runtime/src/*.c -lm -o "$tmp/program"
"$tmp/program"
