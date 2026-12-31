#!/usr/bin/env bash
# Self-hosting slice SH3c, its pure part (ADR 0091): module paths, the
# import graph and the std and package path rules written in Fastc
# (compiler/syntax/modules.fc) must answer exactly as the Rust code
# (crates/syntax/src/module_path.rs, module_graph.rs, std_library.rs,
# packages.rs) does: on every line and word of every Fastc source in the
# repository taken as a module path, on edge-case paths, and on 3000
# generated import graphs.
#
# usage: bash scripts/self-host-modules.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-modules.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/modules
mkdir -p "$out/rust" "$out/fastc"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example modules_dump
rust_dump=target/release/examples/modules_dump
fastc_dump=$out/modules_dump_fc
target/release/fastc build compiler/drivers/modules_dump.fc -o "$fastc_dump"

mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
compared=0
failed=0
for f in "${files[@]}"; do
    key=$(printf '%s' "${f#./}" | tr '/' '_')
    if ! iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1; then continue; fi
    "$rust_dump" "$f" > "$out/rust/$key"
    if ! "$fastc_dump" "$f" > "$out/fastc/$key" 2> "$out/fastc/$key.err"; then
        printf 'FAIL %s: the Fastc port exited with an error\n' "$f"
        sed 's/^/    /' "$out/fastc/$key.err" | head -5
        failed=$((failed + 1))
        continue
    fi
    if ! cmp -s "$out/rust/$key" "$out/fastc/$key"; then
        printf 'FAIL %s\n' "$f"
        { diff -a "$out/rust/$key" "$out/fastc/$key" || true; } | head -10 | sed 's/^/    /'
        failed=$((failed + 1))
    fi
    compared=$((compared + 1))
done

if (( timing )); then
    mapfile -t valid < <(for f in "${files[@]}"; do
        [[ $f == ./tests/self-host/* ]] && continue
        iconv -f UTF-8 -t UTF-8 "$f" >/dev/null 2>&1 && printf '%s\n' "$f"
    done)
    best() {
        local b=999999 i s e ms
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$@" "${valid[@]}" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s files, in one process, best of 5: rust %s ms, fastc %s ms\n' \
        "${#valid[@]}" "$(best "$rust_dump")" "$(best "$fastc_dump")"
fi

if (( failed )); then
    printf 'self-hosted modules: %d of %d files differ\n' "$failed" "$compared"
    exit 1
fi
printf 'self-hosted modules: %d files, identical paths, graphs and names\n' "$compared"
