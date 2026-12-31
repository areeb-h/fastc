#!/usr/bin/env bash
# Self-hosting slice SH3c (ADR 0091): the module loader written in Fastc
# (compiler/syntax/loader.fc) must load exactly the graph of the Rust
# loader (crates/syntax/src/module_loader.rs), or fail with the same
# message and located diagnostics, for every Fastc source in the
# repository taken as an entry file and for fixture trees built here:
# missing, unreadable, non-UTF-8 and escaping modules, cycles, budgets,
# std and package rules, and editor overlays. View expansion is not
# ported; such cases print `skip view` in both dumps.
#
# usage: bash scripts/self-host-loader.sh [--timing]
set -euo pipefail
cd "$(dirname "$0")/.."

timing=0
case ${1:-} in
    '') ;;
    --timing) timing=1 ;;
    *) printf 'usage: bash scripts/self-host-loader.sh [--timing]\n' >&2; exit 2 ;;
esac

out=target/self-host/loader
rm -rf "$out/fixtures"
mkdir -p "$out/fixtures"
cargo build --quiet --release -p fastc
cargo build --quiet --release -p fastc_syntax --example loader_dump
rust_dump=target/release/examples/loader_dump
fastc_dump=$out/loader_dump_fc
target/release/fastc build compiler/drivers/loader_dump.fc -o "$fastc_dump"

repo=$(pwd -P)
fx=$(cd "$out/fixtures" && pwd -P)
std_names=$(sed -n 's/^ *("\([a-z]*\)", include_str!("..\/..\/..\/std\/\1\.fc")),$/\1/p' \
    crates/syntax/src/std_library.rs | tr '\n' ' ')
[[ -n $std_names ]] || { printf 'no std names found in std_library.rs\n' >&2; exit 1; }

cases=$out/cases
: > "$cases"
emit() { # NAME ROOT ENTRY [extra lines...]
    local name=$1 root=$2 entry=$3
    shift 3
    {
        printf 'case %s\nroot %s\nentry %s\nstddir %s/std\nstd %s\n' "$name" "$root" "$entry" "$repo" "$std_names"
        local l
        for l in "$@"; do printf '%s\n' "$l"; done
        printf 'end\n'
    } >> "$cases"
}

# Every repository source as an entry file, from its own folder.
mapfile -d '' files < <(find . -name '*.fc' -not -path './target/*' -not -path './.git/*' -print0 | sort -z)
for f in "${files[@]}"; do
    emit "${f#./}" "$repo/$(dirname "${f#./}")" "$(basename "$f")"
done

# Fixture trees: one folder per case, built fresh.
tree() { # NAME then FILE=CONTENT pairs (CONTENT with \n escapes)
    local d=$fx/$1 kv
    shift
    mkdir -p "$d"
    for kv in "$@"; do
        mkdir -p "$(dirname "$d/${kv%%=*}")"
        printf '%b' "${kv#*=}" > "$d/${kv%%=*}"
    done
}

tree ok main.fc='import geo.shapes\nimport util\nfn main() {}\n' geo/shapes.fc='import util\nexport fn s() -> int = 1\n' util.fc='export fn u() -> int = 2\n'
emit fixture/ok "$fx/ok" main.fc
emit fixture/ok-absolute-entry "$fx/ok" "$fx/ok/main.fc"
emit fixture/ok-dot-entry "$fx/ok" ./geo/../main.fc
tree missing main.fc='import nothere\nfn main() {}\n'
emit fixture/missing-import "$fx/missing" main.fc
emit fixture/missing-entry "$fx/missing" absent.fc
emit fixture/missing-root "$fx/no-such-root" main.fc
tree nested-missing main.fc='import a\nfn main() {}\n' a.fc='import b.c\nexport fn f() -> int = 1\n'
emit fixture/nested-missing "$fx/nested-missing" main.fc
tree escape main.fc='import out\nfn main() {}\n' ../escape-outside.fc='export fn f() -> int = 1\n'
ln -sfn ../escape-outside.fc "$fx/escape/out.fc"
emit fixture/symlink-escape "$fx/escape" main.fc
emit fixture/entry-outside "$fx/escape" ../escape-outside.fc
tree dangling main.fc='import gone\nfn main() {}\n'
ln -sfn nowhere.fc "$fx/dangling/gone.fc"
emit fixture/dangling-link "$fx/dangling" main.fc
emit fixture/dangling-overlay "$fx/dangling" main.fc "overlay gone.fc $fx/ok/util.fc"
tree utf8 main.fc='import bad\nimport cut\nfn main() {}\n' bad.fc='export fn f() -> str = "a\xff\xfeb"\n' cut.fc='export fn g() -> int = 1 # \xe2\x82'
tree utf8b main.fc='import cut\nfn main() {}\n' cut.fc='export fn g() -> int = 1 # \xe2\x82'
emit fixture/invalid-utf8 "$fx/utf8" main.fc
emit fixture/incomplete-utf8 "$fx/utf8b" main.fc
emit fixture/invalid-utf8-entry "$fx/utf8" bad.fc
tree dir main.fc='import sub\nfn main() {}\n' sub.fc/keep='x'
emit fixture/directory-module "$fx/dir" main.fc
emit fixture/directory-entry "$fx/dir" sub.fc
emit fixture/directory-overlay "$fx/dir" main.fc "overlay sub.fc $fx/ok/util.fc"
tree through main.fc='import a.b\nfn main() {}\n' a='not a folder\n'
emit fixture/path-through-file "$fx/through" main.fc
emit fixture/entry-through-file "$fx/through" a/main.fc
tree cycle main.fc='import a\nfn main() {}\n' a.fc='import b\nexport fn f() -> int = 1\n' b.fc='\n\nimport a\nexport fn g() -> int = 2\n'
emit fixture/cycle "$fx/cycle" main.fc
tree self main.fc='import main\nfn main() {}\n'
emit fixture/self-import "$fx/self" main.fc
emit fixture/node-budget "$fx/ok" main.fc 'limits 2 256 64 16777216'
emit fixture/no-nodes "$fx/ok" main.fc 'limits 0 256 64 16777216'
emit fixture/edge-budget "$fx/ok" main.fc 'limits 64 2 64 16777216'
tree edgefirst main.fc='import util\nimport nothere\nfn main() {}\n' util.fc='export fn u() -> int = 2\n'
emit fixture/edge-budget-before-import "$fx/edgefirst" main.fc 'limits 64 1 64 16777216'
emit fixture/depth-budget "$fx/ok" main.fc 'limits 64 256 1 16777216'
emit fixture/byte-budget "$fx/ok" main.fc 'limits 64 256 64 60'
emit fixture/byte-budget-entry "$fx/ok" main.fc 'limits 64 256 64 10'
tree syntax main.fc='import broken\nfn main() {}\n' broken.fc='fn (\n'
emit fixture/syntax-import "$fx/syntax" main.fc
emit fixture/syntax-entry "$fx/syntax" broken.fc
tree stdmis main.fc='import std.net.tcp\nfn main() {}\n'
emit fixture/std-nested "$fx/stdmis" main.fc
tree stdnear main.fc='import std.nett\nfn main() {}\n'
emit fixture/std-unknown "$fx/stdnear" main.fc
tree stdlocal main.fc='import std.net\nfn main() {}\n' std/net.fc='export fn f() -> int = 1\n'
emit fixture/std-local "$fx/stdlocal" main.fc
tree stdok main.fc='import std.fs\nimport std.json\nfn main() {}\n'
emit fixture/std-ok "$fx/stdok" main.fc
# A test with parameters imports std.property without saying so (ADR 0101).
tree property main.fc='fn main() {}\n\ntest "holds" (n: int) {\n    assert n == n\n}\n'
emit fixture/property-import "$fx/property" main.fc
tree propertyown main.fc='import std.property\n\ntest "holds" (n: int) {\n    assert n == n\n}\n'
emit fixture/property-imported "$fx/propertyown" main.fc
tree stdlocal2 main.fc='import std.json\nfn main() {}\n' std/other.fc='\n'
emit fixture/std-overlay "$fx/stdlocal2" main.fc "overlay std/json.fc $fx/ok/util.fc"
tree pkg main.fc='import geo\nimport geo.area\nfn main() {}\n' \
    ../pkg-geo/lib.fc='import area\nexport fn g() -> int = 1\n' \
    ../pkg-geo/area.fc='import calc\nexport fn a() -> int = 2\n' \
    ../pkg-calc/lib.fc='export fn c() -> int = 3\n'
emit fixture/package "$fx/pkg" main.fc 'dependencies geo' "package geo $fx/pkg-geo calc" "package calc $fx/pkg-calc"
emit fixture/package-undeclared-from-package "$fx/pkg" main.fc 'dependencies geo' "package geo $fx/pkg-geo" "package calc $fx/pkg-calc"
tree pkgproj main.fc='import calc\nfn main() {}\n'
emit fixture/package-undeclared-from-project "$fx/pkgproj" main.fc 'dependencies geo' "package geo $fx/pkg-geo calc" "package calc $fx/pkg-calc"
tree pkgclash main.fc='import geo\nfn main() {}\n' geo.fc='export fn g() -> int = 1\n'
emit fixture/package-clash "$fx/pkgclash" main.fc 'dependencies geo' "package geo $fx/pkg-geo"
tree pkgmissing main.fc='import geo.nothing\nfn main() {}\n'
emit fixture/package-missing-module "$fx/pkgmissing" main.fc 'dependencies geo' "package geo $fx/pkg-geo"
tree over main.fc='import util\nfn main() {}\n'
emit fixture/overlay-entry "$fx/over" unsaved.fc "overlay unsaved.fc $fx/over/main.fc" "overlay util.fc $fx/ok/util.fc"
emit fixture/overlay-replaces "$fx/ok" main.fc "overlay util.fc $fx/stdok/main.fc"
emit fixture/overlay-duplicate "$fx/over" main.fc "overlay ./util.fc $fx/ok/util.fc" "overlay util.fc $fx/ok/util.fc"
emit fixture/overlay-outside "$fx/over" main.fc "overlay ../outside.fc $fx/ok/util.fc"
emit fixture/overlay-count "$fx/over" main.fc 'limits 1 256 64 16777216' "overlay a.fc $fx/ok/util.fc" "overlay b.fc $fx/ok/util.fc"
emit fixture/overlay-bytes "$fx/over" main.fc 'limits 64 256 64 10' "overlay util.fc $fx/ok/util.fc"
emit fixture/overlay-syntax "$fx/over" main.fc "overlay util.fc $fx/syntax/broken.fc"
mkdir -p "$fx/noread"
printf 'import secret\nfn main() {}\n' > "$fx/noread/main.fc"
printf 'export fn s() -> int = 1\n' > "$fx/noread/secret.fc"
chmod 000 "$fx/noread/secret.fc"
if [[ $(id -u) != 0 ]]; then emit fixture/unreadable "$fx/noread" main.fc; fi
# Groups of modules (ADR 0111): under `std` and a folder, a name that is
# no module, and prefixes that are modules (a file, an overlay) or
# nothing at all, which keep their old meaning and errors.
tree group main.fc='import std.{fs, json}\nimport geo.{\n    shapes,\n    units,\n}\nfn main() {}\n' \
    geo/shapes.fc='export fn area() -> int = 1\n' geo/units.fc='export fn metre() -> int = 1\n'
emit fixture/group "$fx/group" main.fc
tree groupleaf main.fc='import geo.{shapes, area}\nfn main() {}\n' geo/shapes.fc='export fn area() -> int = 1\n'
emit fixture/group-missing-name "$fx/groupleaf" main.fc
tree groupmod main.fc='import geo.{shapes}\nfn main() {}\n' geo.fc='export fn shapes() -> int = 2\n' \
    geo/shapes.fc='export fn area() -> int = 1\n'
emit fixture/group-module-prefix "$fx/groupmod" main.fc
emit fixture/group-overlay-prefix "$fx/groupleaf" main.fc "overlay geo.fc $fx/ok/util.fc"
tree groupnone main.fc='import nowhere.{a, b}\nfn main() {}\n'
emit fixture/group-no-folder "$fx/groupnone" main.fc
tree groupstd main.fc='import std.{fs, nope}\nfn main() {}\n'
emit fixture/group-std-missing "$fx/groupstd" main.fc
tree grouppkg main.fc='import geo.{a}\nfn main() {}\n'
emit fixture/group-package-prefix "$fx/grouppkg" main.fc 'dependencies geo' "package geo $fx/pkg-geo calc" "package calc $fx/pkg-calc"
# A namespace folder that is a link out of the project: its modules
# still lead outside, and are refused.
tree groupescape main.fc='import far.{f}\nfn main() {}\n' ../groupescape-far/f.fc='export fn f() -> int = 1\n'
ln -sfn ../groupescape-far "$fx/groupescape/far"
emit fixture/group-symlink-escape "$fx/groupescape" main.fc
tree groupinpkg main.fc='import shapes\nfn main() {}\n' \
    ../pkg-shapes/lib.fc='import parts.{x, y}\nexport fn s() -> int = 1\n' \
    ../pkg-shapes/parts/x.fc='export fn x() -> int = 1\n' ../pkg-shapes/parts/y.fc='export fn y() -> int = 2\n'
emit fixture/group-in-package "$fx/groupinpkg" main.fc 'dependencies shapes' "package shapes $fx/pkg-shapes"
fixtures=$(grep -c '^case fixture/' "$cases")

"$rust_dump" "$cases" > "$out/rust.txt"
if ! "$fastc_dump" "$cases" > "$out/fastc.txt" 2> "$out/fastc.err"; then
    printf 'FAIL: the Fastc port exited with an error\n'
    sed 's/^/    /' "$out/fastc.err" | head -5
    exit 1
fi
chmod 600 "$fx/noread/secret.fc"

total=$(grep -c '^case ' "$out/rust.txt")
skipped=$(grep -c '^skip view' "$out/rust.txt" || true)
if (( timing )); then
    best() {
        local b=999999 i s e ms
        for i in 1 2 3 4 5; do
            s=$(date +%s%N); "$1" "$cases" > /dev/null; e=$(date +%s%N)
            ms=$(( (e - s) / 1000000 ))
            (( ms < b )) && b=$ms
        done
        printf '%s' "$b"
    }
    printf 'timing: %s cases, in one process, best of 5: rust %s ms, fastc %s ms\n' \
        "$total" "$(best "$rust_dump")" "$(best "$fastc_dump")"
fi

if ! cmp -s "$out/rust.txt" "$out/fastc.txt"; then
    awk '/^case /{c=$0} {print c "\t" $0}' "$out/rust.txt" > "$out/rust.keyed"
    awk '/^case /{c=$0} {print c "\t" $0}' "$out/fastc.txt" > "$out/fastc.keyed"
    { diff -a "$out/rust.keyed" "$out/fastc.keyed" || true; } | head -40 | sed 's/^/    /'
    bad=$(diff -a "$out/rust.keyed" "$out/fastc.keyed" | sed -n 's/^[<>] \(case [^\t]*\)\t.*/\1/p' | sort -u | wc -l)
    printf 'self-hosted loader: %d of %d cases differ\n' "$bad" "$total"
    exit 1
fi
printf 'self-hosted loader: %d cases (%d repository files, %d fixtures; %d with views skipped), identical graphs and errors\n' \
    "$total" "${#files[@]}" "$fixtures" "$skipped"
