#!/usr/bin/env bash
# The one gate. Run it before every commit; CI runs exactly this script.
# Every step's exit status is checked (no `cmd | tail` hiding a failure).
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$*"; }

step "C runtime: unit tests, then again under ASan + UBSan"
make -C runtime -s clean
make -C runtime -s test
make -C runtime -s check

step "compiler: build with warnings as errors"
RUSTFLAGS="-D warnings" cargo build --workspace --quiet

if cargo clippy --version >/dev/null 2>&1; then
    step "compiler: clippy"
    cargo clippy --workspace --quiet -- -D warnings
fi

step "unit + golden tests (gcc; debug = ASan/UBSan/leak tracker, and -O2)"
RUSTFLAGS="-D warnings" cargo test --workspace --quiet

if command -v clang >/dev/null 2>&1; then
    step "golden tests again with clang"
    CC=clang RUSTFLAGS="-D warnings" cargo test --workspace --quiet --test golden
fi

step "hygiene: small files, no external crates, every setting documented"
# No source file grows past 1000 lines: split it by concern first.
big=$(find crates runtime -name '*.rs' -o -name '*.c' -o -name '*.h' | grep -v /target/ \
      | xargs wc -l | awk '$2 != "total" && $1 > 1000 { print "  " $2 " (" $1 " lines)" }')
[ -z "$big" ] || { printf 'files over 1000 lines:\n%s\n' "$big"; exit 1; }
# The compiler depends on nothing but std. Adding a crate is a design change.
ext=$(grep '^name = ' Cargo.lock | grep -v '"fastc' || true)
[ -z "$ext" ] || { printf 'external crates in Cargo.lock:\n%s\n' "$ext"; exit 1; }
# Every environment variable the compiler reads is listed in `fastc help`.
help=$(cargo run --quiet -p fastc -- help)
for v in $(grep -rhoE 'env::var(_os)?\("[A-Z_]+"\)' crates | grep -oE '"[A-Z_]+"' | tr -d '"' | sort -u); do
    case $v in HOME|XDG_CACHE_HOME) continue ;; esac
    grep -q "$v" <<<"$help" || { echo "env var $v is read but not documented in \`fastc help\`"; exit 1; }
done

step "golden sources are formatted"
cargo run --quiet -p fastc -- fmt --check tests/golden/*.fc

printf '\nGATE PASSED\n'
