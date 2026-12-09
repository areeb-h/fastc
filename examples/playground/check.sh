#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
for file in [0-9][0-9]_*.fc; do
    printf '\n=== %s ===\n' "$file"
    fastc check "$file"
    fastc run "$file"
done
