#!/usr/bin/env bash
# C2a through C2c internal scheduler and socket tests; no compiler build required.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
for cc in "${CC:-gcc}"; do
    for suite in task_timers task_ready task_budget task_permit task_chain task_lifecycle task_hierarchy task_admission task_epoll task_loop net_wait net_wait_eperm net_wait_eacces net_wait_live; do
        printf '%s / %s / optimized\n' "$cc" "$suite"
        "$cc" -std=c11 -Wall -Wextra -Werror -O3 -I runtime/include "runtime/tests/$suite.c" -o "$out/test"
        timeout 30s "$out/test"
        printf '%s / %s / ASan + UBSan\n' "$cc" "$suite"
        "$cc" -std=c11 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer -I runtime/include "runtime/tests/$suite.c" -o "$out/test"
        timeout 30s "$out/test"
    done
    # Context switching exercises the actual C1 task header and runtime,
    # including decoder ownership and the allocator. Compile all runtime
    # sources, as runtime/Makefile does. Debug frames bypass the free list
    # in the sanitized build.
    for suite in task_context task_http_exchange task_http_limits; do
        printf '%s / %s / optimized\n' "$cc" "$suite"
        "$cc" -std=gnu11 -Wall -Wextra -Werror -O3 -I runtime/include -I std "runtime/tests/$suite.c" runtime/src/*.c -lm -o "$out/test"
        timeout 30s "$out/test"
        printf '%s / %s / ASan + UBSan (FC_DEBUG)\n' "$cc" "$suite"
        "$cc" -std=gnu11 -Wall -Wextra -Werror -O1 -g -DFC_DEBUG -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer -I runtime/include -I std "runtime/tests/$suite.c" runtime/src/*.c -lm -o "$out/test"
        timeout 30s "$out/test"
    done
done
