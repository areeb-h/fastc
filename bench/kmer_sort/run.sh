#!/usr/bin/env bash
# ADR 0110: FastBio-style k-mer counting, each way of sorting the
# buckets, best of 5 for time and peak RSS. `nosort` is the rest of the
# program, to subtract.
#
# usage: bash bench/kmer_sort/run.sh [path/to/fastc]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
fastc="${1:-$here/../../target/release/fastc}"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
bins=()
for v in nosort own sortby inplace whole_sortby whole_inplace; do
    "$fastc" build "$here/kmer_$v.fc" -o "$out/kmer_$v"
    bins+=("$out/kmer_$v")
done
python3 "$here/best_of_5.py" "${bins[@]}"
