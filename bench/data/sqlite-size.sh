#!/usr/bin/env bash
# DB0 size and sandbox measurements for ADR 0083 (native data). Results are
# recorded in docs/native-data/db0-size.md. Measures, ships nothing:
#
#  1. the compiler with SQLite's amalgamation linked in (scratch copies of
#     the tree, patched with bench/data/sqlite_probe*.rs), built and packed
#     exactly as .github/workflows/distribution.yml does, for several flag
#     variants, with cold `cargo build --release` times;
#  2. a std.sqlite application (examples/applications/todos.fc) linked to
#     the system libsqlite3, statically to the amalgamation (glibc) and
#     fully static with musl;
#  3. bench/data/sqlite-sandbox.c: the memdb sandbox `fastc check` would use.
#
# Usage: bash bench/data/sqlite-size.sh [work dir]
# Env: REV (git revision to measure, default HEAD), DEADLINE (progress
# handler deadline in seconds, default 10), SKIP_COMPILER=1 (parts 2-3 only),
# ONLY="baseline Os+colmeta+trim" (only those compiler variants).
# Needs: cargo, cc, ar, strip, tar, gzip, curl, sha256sum, musl-gcc.
# Fetches libsqlite3-sys from crates.io (checked against a fixed sha256).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
rev="${REV:-HEAD}"
deadline="${DEADLINE:-10}"
work="${1:-$(mktemp -d)}"
mkdir -p "$work"
work="$(cd "$work" && pwd)"
out="$work/results.txt"
: > "$out"
log() { echo "$*" | tee -a "$out"; }
need() { command -v "$1" >/dev/null || { echo "sqlite-size.sh needs $1" >&2; exit 2; }; }
for tool in cargo cc ar strip tar gzip curl sha256sum musl-gcc git; do need "$tool"; done

# The amalgamation, from the crate rusqlite bundles (feature `bundled`).
crate_version=0.41.0
crate_sha=7afda52a0fe64b054cb7027592478e1121f85e3a81cb767e9920eeb4578572aa
src="$work/libsqlite3-sys-$crate_version/sqlite3"
if [[ ! -f "$src/sqlite3.c" ]]; then
    curl -sSfL -A "fastc-bench" -o "$work/libsqlite3-sys.crate" \
        "https://crates.io/api/v1/crates/libsqlite3-sys/$crate_version/download"
    echo "$crate_sha  $work/libsqlite3-sys.crate" | sha256sum -c --quiet
    tar -xzf "$work/libsqlite3-sys.crate" -C "$work"
fi
sqlite_version="$(sed -n 's/^#define SQLITE_VERSION  *"\(.*\)"/\1/p' "$src/sqlite3.h")"
sqlite_source="$(sed -n 's/^#define SQLITE_SOURCE_ID  *"\(.*\)"/\1/p' "$src/sqlite3.h")"

log "# DB0 SQLite size run, $(date -u +%Y-%m-%dT%H:%MZ)"
log "revision: $(git -C "$root" rev-parse "$rev")"
log "amalgamation: libsqlite3-sys $crate_version, SQLite $sqlite_version ($sqlite_source)"
log "rustc: $(rustc -V); cargo: $(cargo -V)"
log "cc: $(cc --version | head -1); ld: $(ld --version | head -1)"
log "musl: $(dpkg-query -W -f='${Version}' musl 2>/dev/null || echo unknown)"
log "cpus: $(nproc)"

common="-DSQLITE_OMIT_LOAD_EXTENSION -DSQLITE_OMIT_SHARED_CACHE -DSQLITE_OMIT_DEPRECATED -DSQLITE_THREADSAFE=0 -DSQLITE_DEFAULT_MEMSTATUS=0"
sections="-fPIC -ffunction-sections -fdata-sections"
colmeta="-DSQLITE_ENABLE_COLUMN_METADATA"
# Parts the closed-off schema database never uses, none of which changes
# the SQL SQLite accepts: the UTF-16 API, sqlite3_complete,
# sqlite3_get_table, tracing, WAL (the schema database is in memory) and
# test-only hooks.
trim="-DSQLITE_OMIT_UTF16 -DSQLITE_OMIT_COMPLETE -DSQLITE_OMIT_GET_TABLE -DSQLITE_OMIT_TRACE -DSQLITE_OMIT_WAL -DSQLITE_UNTESTABLE"
log "common SQLite flags: $common $sections"
log ""

# ---------------------------------------------------------------- 1. compiler
# Labels and SQLite flags; "baseline" builds the tree unchanged.
variants=(
    "baseline|"
    "Os+colmeta|-Os $common $colmeta $sections"
    "Os+colmeta+trim|-Os $common $colmeta $trim $sections"
    "Os|-Os $common $sections"
    "O2+colmeta|-O2 $common $colmeta $sections"
    "O2|-O2 $common $sections"
)
compiler() { # label flags
    local label="$1" flags="$2" tree="$work/tree-$1"
    rm -rf "$tree"
    mkdir -p "$tree"
    git -C "$root" archive "$rev" | tar -x -C "$tree"
    if [[ -n "$flags" ]]; then
        cp "$here/sqlite_probe_build.rs" "$tree/crates/cli/build.rs"
        cp "$here/sqlite_probe.rs" "$tree/crates/cli/src/sqlite_probe.rs"
        sed -i 's/^mod artifact_identity;$/mod artifact_identity;\nmod sqlite_probe;/' "$tree/crates/cli/src/main.rs"
        sed -i 's/^fn main() {$/fn main() {\n    if std::env::var_os("FASTC_SQLITE_PROBE").is_some() { sqlite_probe::run(); return; }/' "$tree/crates/cli/src/main.rs"
        grep -q 'sqlite_probe::run' "$tree/crates/cli/src/main.rs"
    fi
    local t0 t1
    t0=$(date +%s.%N)
    # distribution.yml: cargo build --release --locked -p fastc --no-default-features
    (cd "$tree" && SQLITE_PROBE_SRC="$src" SQLITE_PROBE_CFLAGS="$flags" CARGO_TARGET_DIR="$tree/target" \
        cargo build -q --release --locked -p fastc --no-default-features)
    t1=$(date +%s.%N)
    # distribution.yml: cp, strip, tar -C dist -czf dist/fastc-linux-x86_64.tar.gz fastc
    mkdir -p "$tree/dist"
    cp "$tree/target/release/fastc" "$tree/dist/fastc"
    strip "$tree/dist/fastc"
    tar -C "$tree/dist" -czf "$tree/dist/fastc-linux-x86_64.tar.gz" fastc
    local bin tgz secs
    bin=$(stat -c %s "$tree/dist/fastc")
    tgz=$(stat -c %s "$tree/dist/fastc-linux-x86_64.tar.gz")
    secs=$(echo "$t0 $t1" | awk '{printf "%.1f", $2 - $1}')
    log "compiler $label: stripped $bin bytes, archive $tgz bytes, cold build $secs s"
    if [[ -n "$flags" ]]; then
        log "  flags: $flags"
        FASTC_SQLITE_PROBE=1 "$tree/dist/fastc" | sed 's/^/  probe: /' | tee -a "$out"
    fi
    rm -rf "$tree/target"
}
if [[ "${SKIP_COMPILER:-0}" != 1 ]]; then
    for v in "${variants[@]}"; do
        # ONLY="label label": build just those variants.
        if [[ -n "${ONLY:-}" && " $ONLY " != *" ${v%%|*} "* ]]; then continue; fi
        compiler "${v%%|*}" "${v#*|}"
    done
    log ""
fi

# ---------------------------------------------------------------- 2. application
fastc_tree="$work/fastc-app"
if [[ ! -x "$fastc_tree/target/release/fastc" ]]; then
    rm -rf "$fastc_tree"
    mkdir -p "$fastc_tree"
    git -C "$root" archive "$rev" | tar -x -C "$fastc_tree"
    (cd "$fastc_tree" && CARGO_TARGET_DIR="$fastc_tree/target" cargo build -q --release --locked -p fastc --no-default-features)
fi
fastc="$fastc_tree/target/release/fastc"
app="$root/examples/applications/todos.fc"
apps="$work/apps"
rm -rf "$apps"
mkdir -p "$apps"

# The amalgamation built as the compiler's main variant, for glibc and musl.
app_flags="-Os $common $colmeta -fPIE -ffunction-sections -fdata-sections"
cc $app_flags -c "$src/sqlite3.c" -o "$apps/sqlite3-glibc.o"
ar rcs "$apps/libsqlite3-glibc.a" "$apps/sqlite3-glibc.o"
musl-gcc $app_flags -c "$src/sqlite3.c" -o "$apps/sqlite3-musl.o"
ar rcs "$apps/libsqlite3-musl.a" "$apps/sqlite3-musl.o"
# fastc build runs $CC for the runtime and the program and links with
# -lsqlite3 (std/sqlite.fc: extern ... link "sqlite3"). These wrappers put
# the amalgamation's sqlite3.h first and link the archive instead.
wrapper() { # name real-cc archive
    cat > "$apps/$1" <<EOF
#!/usr/bin/env bash
args=()
for a in "\$@"; do
    if [[ "\$a" == -lsqlite3 ]]; then args+=("$3"); else args+=("\$a"); fi
done
exec $2 -I "$src" "\${args[@]}"
EOF
    chmod +x "$apps/$1"
}
wrapper cc-amal cc "$apps/libsqlite3-glibc.a"
wrapper cc-musl-amal "musl-gcc -static" "$apps/libsqlite3-musl.a"

appbuild() { # label CC
    local label="$1" bin="$apps/todos-$1"
    CC="$2" FASTC_CACHE="$apps/cache-$1" "$fastc" build "$app" -o "$bin"
    local raw
    raw=$(stat -c %s "$bin")
    strip "$bin"
    log "app $label: unstripped $raw bytes, stripped $(stat -c %s "$bin") bytes"
    if ldd "$bin" >/dev/null 2>&1; then
        log "  links: $(ldd "$bin" | awk '{print $1}' | tr '\n' ' ')"
    else
        log "  links: nothing (static)"
    fi
    log "  amalgamation source id inside: $(grep -a -c "${sqlite_source:20:10}" "$bin" || true)"
    "$bin" > "$apps/todos-$1.out"
}
appbuild dynamic cc
appbuild static-amalgamation "$apps/cc-amal"
appbuild musl-static-amalgamation "$apps/cc-musl-amal"
for v in static-amalgamation musl-static-amalgamation; do
    cmp -s "$apps/todos-dynamic.out" "$apps/todos-$v.out" && log "  output of $v matches dynamic" || log "  output of $v DIFFERS"
done
syslib="$(readlink -f "$(cc -print-file-name=libsqlite3.so.0)")"
log "system library: $syslib, $(stat -c %s "$syslib") bytes"
printf '#include <sqlite3.h>\n#include <stdio.h>\nint main(void){printf("%%s %%s\\n", sqlite3_libversion(), sqlite3_sourceid());return 0;}\n' > "$apps/version.c"
cc "$apps/version.c" -lsqlite3 -o "$apps/version"
log "system sqlite3_libversion: $("$apps/version")"
log ""

# ---------------------------------------------------------------- 3. sandbox
sb="$work/sandbox"
rm -rf "$sb"
mkdir -p "$sb/scratch"
cc -O2 -I "$src" "$here/sqlite-sandbox.c" "$apps/sqlite3-glibc.o" -lm -o "$sb/sqlite-sandbox"
for memstatus in 0 1; do
    log "sandbox, deadline $deadline s, SQLITE_CONFIG_MEMSTATUS=$memstatus:"
    "$sb/sqlite-sandbox" "$sb/scratch" "$deadline" "$memstatus" | sed 's/^/  /' | tee -a "$out" || true
done
log "files left in the scratch directory: $(ls -A "$sb/scratch" | wc -l)"
echo "results: $out"
