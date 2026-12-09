#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for cc in gcc clang; do
    "$cc" -std=c11 -Wall -Wextra -Werror -O2 scheduler.c test.c -o "$tmp/test"
    "$tmp/test"
    "$cc" -std=c11 -Wall -Wextra -Werror -O0 -g -fsanitize=address,undefined -fno-sanitize-recover=all scheduler.c test.c -o "$tmp/test"
    "$tmp/test"
done
