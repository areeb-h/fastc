#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
for cc in gcc clang; do
    "$cc" -std=c11 -Wall -Wextra -Werror -O2 file_io.c file_io_test.c -o "$dir/test"
    "$dir/test"
    "$cc" -std=c11 -Wall -Wextra -Werror -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer file_io.c file_io_test.c -o "$dir/test"
    "$dir/test"
done
printf 'Native file read: GCC and Clang release and sanitizer checks passed\n'
