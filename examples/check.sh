#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
compiler="${FASTC_BIN:-target/debug/fastc}"
check() {
    if [[ $# -ne 2 ]]; then
        printf 'check requires a source and expected output (source: %s, argc: %s)\n' "${1:-missing}" "$#" >&2
        return 2
    fi
    local source="$1" expected="$2" actual
    "$compiler" check "$source"
    actual=$("$compiler" run "$source")
    if [[ "$actual" != "$expected" ]]; then
        printf 'Mismatch: %s\nExpected: %s\nActual: %s\n' "$source" "$expected" "$actual" >&2
        return 1
    fi
}
base=examples
check "$base/collections/word_frequency.fc" $'code 2\nfast 2\nsafe 1'
check "$base/collections/pipelines.fc" '24'
check "$base/types/ownership.fc" '1 2'
check "$base/errors/validation.fc" $'42\n-1'
check "$base/text/request_line.fc" 'GET /health'
check "$base/numeric/bytes.fc" $'hi\n15'
check "$base/modules/catalog/main.fc" 'Notebook 75'
check "$base/modules/specialization/main.fc" '11'
check "$base/modules/shapes/main.fc" 'Rect(w: 2.0, h: 5.0) 13.0'
check "$base/interop/libc.fc" '5 42 256.0'
check "$base/tour/report.fc" $'parsed 6 of 7 lines\napi: slowest 900 ms\ndb: slowest 22 ms\nmean 246 ms, 1 error, 0.7 nines'
"$compiler" check "$base/types/shapes.fc"
check "$base/types/handlers.fc" $'ok\nhello, ada\ntrunc\n404 GET /missing'
check "$base/collections/inventory.fc" '12 4'
check "$base/collections/slices.fc" $'[3, 4, 5] [9, 9]\n[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] 6'
check "$base/ownership/nested_values.fc" '1 2'
check "$base/ownership/loops.fc" $'35 4 3\n[5, 10, 20, 10, 20, 40]'
check "$base/ownership/moves.fc" $'[0, 10, 20]\nitem0 0\nitem1 1\n2 1\n["shared"] shared'
check "$base/ownership/chains.fc" '38 2 2 100'
check "$base/ownership/reuse.fc" $'[7.5, 15.0, 30.0] [3, 4, 5]\n[1, 2, 3] [10, 20, 30]'
check "$base/ownership/borrow.fc" '20 900'
check "$base/ownership/region.fc" '17 ["a", "b", "c"]'
check "$base/ownership/blocks.fc" $'511068\n4096'
check "$base/types/match_values.fc" 'word HI, number 42'
check "$base/systems/wav_header.fc" $'44 44\n44100 2 176400 4000 true\nRIFF WAVE\n13 IHDR'
check "$base/applications/expense_report.fc" $'food 40\ntravel 40'
check "$base/basics/tuples.fc" $'2 8\n6 55\n[3, 2, 1]'
check "$base/basics/control_flow.fc" 'ok'
check "$base/applications/ledger.fc" $'cash 900\nfees 300'
check "$base/applications/echo.fc" 'hello world'
"$compiler" check "$base/applications/todo_server.fc"
check "$base/applications/todos.fc" $'201 1\n201 2\n409 UNIQUE constraint failed: todos.title\nTodo(id: 1, title: "buy milk", done: true)'
check "$base/collections/membership.fc" $'true true\ntrue'
check "$base/testing/prices.fc" '1250'
tested=$("$compiler" test "$base/testing/prices.fc")
if [[ "$tested" != "4 passed, 0 failed, in 1 file ("* ]]; then
    printf 'Mismatch: fastc test %s\nActual: %s\n' "$base/testing/prices.fc" "$tested" >&2
    exit 1
fi
check "$base/recipes/secure_ledger.fc" $'fees: 6.00\nmerchant: 234.00\ntreasury: 760.00\nsum: 1000.00'
"$compiler" test "$base/recipes/secure_ledger.fc" >/dev/null
check "$base/recipes/parallel_stats.fc" '36 204'
"$compiler" test "$base/recipes/parallel_stats.fc" >/dev/null
echo 'Example checks passed'
