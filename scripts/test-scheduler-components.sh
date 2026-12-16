#!/usr/bin/env bash
# C2a/C2b isolated scheduler components; no compiler build required.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
for cc in "${CC:-gcc}"; do
    for suite in task_timers task_ready task_budget task_lifecycle task_epoll task_loop; do
        printf '%s / %s / optimized\n' "$cc" "$suite"
        "$cc" -std=c11 -Wall -Wextra -Werror -O3 -I runtime/include "runtime/tests/$suite.c" -o "$out/test"
        timeout 30s "$out/test"
        printf '%s / %s / ASan + UBSan\n' "$cc" "$suite"
        "$cc" -std=c11 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer -I runtime/include "runtime/tests/$suite.c" -o "$out/test"
        timeout 30s "$out/test"
    done
done
