#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
compiler="${FASTC_BIN:-target/debug/fastc}"
check() {
    local source="$1" expected="$2" actual
    "$compiler" check "$source"
    actual=$("$compiler" run "$source")
    if [[ "$actual" != "$expected" ]]; then
        printf 'Mismatch: %s\nExpected: %s\nActual: %s\n' "$source" "$expected" "$actual" >&2
        return 1
    fi
}
base=examples/modern
check "$base/collections/word_frequency.fc" $'code 2\nfast 2\nsafe 1'
check "$base/collections/pipelines.fc" '24'
check "$base/types/ownership.fc" '1 2'
check "$base/errors/validation.fc" $'42\n-1'
check "$base/text/request_line.fc" 'GET /health'
check "$base/numeric/bytes.fc" $'hi\n15'
check "$base/modules/catalog/main.fc" 'Notebook 75'
check "$base/modules/specialization/main.fc" '11'
"$compiler" check "$base/types/shapes.fc"
echo 'Modern example checks passed'
