#!/usr/bin/env bash
# The caller builds the compiler. Exercise the same golden inputs with
# production lowering and the additional debug ownership checks.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
for profile in release debug; do
    flags=()
    if [[ $profile == debug ]]; then flags=(--debug); fi
    for name in decoded_arrays std_json_fuzz; do
        printf '%s / %s / %s\n' "${CC:-cc}" "$profile" "$name"
        timeout 120s target/debug/fastc run "${flags[@]}" "tests/golden/$name.fc" > "$out/$name.out"
        diff -u "tests/golden/$name.out" "$out/$name.out"
    done
done
