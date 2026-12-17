#!/usr/bin/env bash
# C2b/C2c integration with compiler-emitted C. Pass --http-bench for
# the preconnected and four-worker TCP sweeps in the optimized profile.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
cc=${CC:-gcc}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

if (( $# > 1 )) || [[ $# == 1 && $1 != --http-bench ]]; then
    echo "usage: $0 [--http-bench]" >&2
    exit 2
fi
cargo build --locked -p fastc --quiet
cat > "$out/probe.fc" <<'FC'
import std.memory
import std.time.{sleep, milliseconds}

fn probe_nap(x: int) -> int {
    # The TCP probe supplies 100, 101 and 102 on successive calls.
    delay = if x == 100 then 34 else if x > 100 then 33 else 1
    sleep(milliseconds(delay))
    x * 2
}

fn scheduled_probe(n: int) -> int {
    mut b = memory.alloc(int, 3)
    for i in 0..3 {
        b[i] = n + i
    }
    mut total = 0
    for x in b {
        total += probe_nap(x)
    }
    memory.free(b)
    total
}

fn main() {
    print(scheduled_probe(11))
}
FC
FASTC_RESEARCH_FRAME_BOUNDS=1 FASTC_FORCE_RESUMABLE=0 FASTC_STRICT=1 CC="$cc" \
    target/debug/fastc explain-c "$out/probe.fc" > "$out/emitted.c"
FASTC_RESEARCH_FRAME_BOUNDS=0 FASTC_FORCE_RESUMABLE=0 FASTC_STRICT=1 CC="$cc" \
    target/debug/fastc explain-c "$out/probe.fc" > "$out/ordinary.c"
# Opt-in metadata may add only the marked section, not change any step,
# frame layout, source diagnostics or the direct entry.
python3 - "$out/emitted.c" "$out/ordinary.c" <<'PY'
import pathlib
import sys
text = pathlib.Path(sys.argv[1]).read_text()
plain = pathlib.Path(sys.argv[2]).read_text()
start = text.index("\n/* Research C1 heap-frame chain bounds;")
end = text.index("    return true;\n}\n", start) + len("    return true;\n}\n")
assert text[:start] + text[end:] == plain, "metadata changed ordinary C"
PY
# The compiler's exact frame symbol is discovered from its definition.
# Refuse unexpected shapes, rather than silently testing a different body.
python3 - "$out/emitted.c" "$out/test.c" <<'PY'
import pathlib
import re
import sys
src = pathlib.Path(sys.argv[1]).read_text()
names = re.findall(r"^typedef struct ([A-Za-z_][A-Za-z0-9_]*scheduled_probe_fn|scheduled_probe_fn)__frame \{$", src, re.M)
assert len(names) == 1, names
nap = re.findall(r"^typedef struct ([A-Za-z_][A-Za-z0-9_]*probe_nap_fn|probe_nap_fn)__frame \{$", src, re.M)
assert len(nap) == 1, nap
# std.time.sleep itself may be a third resumable frame, depending on
# whether the compiler eliminates its wrapper. Account for its layout.
sleep = re.findall(r"^typedef struct ((?:[A-Za-z_][A-Za-z0-9_]*_)?sleep_fn)__frame \{$", src, re.M)
assert len(sleep) <= 1, sleep
frames = re.findall(r"^typedef struct ([A-Za-z_][A-Za-z0-9_]*)__frame \{$", src, re.M)
assert set(frames) == set(names + nap + sleep + ["main_fn"]), frames
sleep_macro = "\n#define SLEEP_FRAME " + sleep[0] + "__frame" if sleep else ""
assert src.count("int main(void) {") == 1, "generated entry point changed"
for suffix in ("__start", "__step", "__take", "__free"):
    assert names[0] + suffix + "(" in src, suffix
src = src.replace("int main(void) {", "int fastc_direct_main(void) {", 1)
pathlib.Path(sys.argv[2]).write_text(src + "\n#define PROBE " + names[0] + "\n#define NAP " + nap[0] + sleep_macro + '\n#include "task_generated.h"\n')
PY
for profile in optimized sanitized; do
    flags=(-O3)
    if [[ $profile == sanitized ]]; then
        flags=(-O1 -g -DFC_DEBUG -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
    fi
    printf '%s / generated frames / %s\n' "$cc" "$profile"
    "$cc" -std=gnu11 -DFC_TASK_FRAME_BUDGET "${flags[@]}" -I "$root/runtime/include" -I "$root/std" -I "$root/runtime/tests" \
        "$out/test.c" runtime/src/*.c -lm -o "$out/test"
    timeout 30s "$out/test"
    # Record the sweep on GitHub too. Shared CI timing is informational.
    if [[ $profile == optimized && ( $# == 1 || ${GITHUB_ACTIONS:-} == true ) ]]; then
        timeout 60s "$out/test" http-bench
        timeout 60s python3 scripts/bench-http-shared.py "$out/test"
    fi
    rc=0
    timeout 30s "$out/test" underreserve > "$out/negative.out" 2> "$out/negative.err" || rc=$?
    if [[ $rc != 101 ]] || ! grep -q 'task frame reservation exceeded' "$out/negative.err" ||
        grep -Eq 'AddressSanitizer|runtime error:' "$out/negative.err"; then
        cat "$out/negative.out" "$out/negative.err" >&2
        printf 'underreservation negative control failed (exit %s)\n' "$rc" >&2
        exit 1
    fi
    printf 'underreservation rejected before child allocation (exit 101)\n'
done


# Independently exercise the compiler's longest path and conservative
# unknown propagation on real HIR, not only the graph algorithm unit tests.
cat > "$out/chain_cases.fc" <<'FC'
import std.time.{sleep, milliseconds, now}

fn branch_leaf(n: int) -> int {
    sleep(milliseconds(1))
    n + 1
}

fn branch_deep(n: int) -> int {
    x = branch_leaf(n)
    sleep(milliseconds(1))
    x + 1
}

fn forked(n: int) -> int {
    if n > 0 {
        return branch_deep(n)
    }
    branch_leaf(n)
}

fn self_cycle(n: int) -> int {
    sleep(milliseconds(1))
    if n == 0 {
        return 0
    }
    self_cycle(n - 1)
}

fn mutual_a(n: int) -> int {
    if n == 0 {
        return 0
    }
    mutual_b(n - 1)
}

fn mutual_b(n: int) -> int {
    sleep(milliseconds(1))
    mutual_a(n)
}

fn opaque_leaf() -> int = now().unix_nanos

fn foreign_chain() -> int {
    sleep(milliseconds(1))
    opaque_leaf()
}

fn main() {
    print(forked(1), self_cycle(1), mutual_a(1), foreign_chain())
}
FC
FASTC_RESEARCH_FRAME_BOUNDS=1 FASTC_FORCE_RESUMABLE=0 FASTC_STRICT=1 CC="$cc" \
    target/debug/fastc explain-c "$out/chain_cases.fc" > "$out/chain_cases.c"
python3 - "$out/chain_cases.c" <<'PY'
import pathlib
import re
import sys
p = pathlib.Path(sys.argv[1])
src = p.read_text()
assert src.count("int main(void) {") == 1
src = src.replace("int main(void) {", "int fastc_direct_main(void) {", 1)
symbols = re.findall(r"^#define ([A-Za-z_][A-Za-z0-9_]*)__chain_index \d+$", src, re.M)
def sym(name):
    found = [s for s in symbols if s == name + "_fn" or s.endswith("_" + name + "_fn")]
    assert len(found) == 1, (name, found)
    return found[0]

def size(name):
    return "rounded(sizeof(" + sym(name) + "__frame))"

def val(name):
    return "b[" + sym(name) + "__chain_index]"

body = """
#include <assert.h>
static size_t rounded(size_t n) { return (n + 15) & ~(size_t)15; }
int main(void) {
    size_t b[FC_CHAIN_COUNT];
    assert(fc_chain_bounds(b, FC_CHAIN_COUNT));
"""
sleep = [s for s in symbols if s == "sleep_fn" or s.endswith("_sleep_fn")]
assert len(sleep) <= 1, sleep
base = "0" if not sleep else "rounded(sizeof(" + sleep[0] + "__frame))"
body += f"    assert({val('branch_leaf')} == {size('branch_leaf')} + {base});\n"
body += f"    assert({val('branch_deep')} == {size('branch_deep')} + {val('branch_leaf')});\n"
body += f"    assert({val('forked')} == {size('forked')} + {val('branch_deep')});\n"
for name in ("self_cycle", "mutual_a", "mutual_b", "foreign_chain", "main"):
    body += f"    assert({val(name)} == SIZE_MAX);\n"
body += '    puts("frame bounds: maximum sibling chain, recursive cycles and unknown foreign descendants passed");\n    return 0;\n}\n'
p.write_text(src + body)
PY
for profile in optimized sanitized; do
    flags=(-O3)
    if [[ $profile == sanitized ]]; then
        flags=(-O1 -g -DFC_DEBUG -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
    fi
    printf '%s / compiler chain bounds / %s\n' "$cc" "$profile"
    "$cc" -std=gnu11 "${flags[@]}" -I "$root/runtime/include" -I "$root/std" \
        "$out/chain_cases.c" runtime/src/*.c -lm -o "$out/chain-test"
    timeout 30s "$out/chain-test"
done

# The C listener is an independent fixture. Also exercise the real Fastc
# server, including direct handlers, keep-alive and suspended requests.
# The overload case holds 1,030 client sockets in one process.
(
    if [[ $(ulimit -Sn) != unlimited ]] && (( $(ulimit -Sn) < 2048 )); then
        ulimit -Sn 2048 || { echo "std.http overload tests need a 2048 fd soft limit" >&2; exit 1; }
    fi
    printf '%s / std.http server and request tasks (research controls off)\n' "$cc"
    CC="$cc" timeout 360s cargo test --locked --no-default-features -p fastc \
        --test std_http --test std_http_tasks -- --test-threads=1 --nocapture
    # Check the worker entry points and the route-table overload. The
    # full worker suite also needs a host with PID namespace support.
    CC="$cc" timeout 120s cargo test --locked --no-default-features -p fastc \
        --test std_http_workers -- a_listener_bound_first_is_served_by_every_worker \
        binding_twice_or_naming_a_port_with_a_listener_is_refused --test-threads=1
)
CC="$cc" cargo test --locked --no-default-features -p fastc --bin fastc std_docs::tests
target/debug/fastc check examples/recipes/library_api.fc
CC="$cc" target/debug/fastc test examples/recipes/library_api.fc
CC="$cc" timeout 240s cargo test --locked --no-default-features -p fastc \
    --test embedded_examples -- embedded_recipes_check_run_and_pass_their_tests
python3 scripts/check-status.py target/debug/fastc
target/debug/fastc fmt --check examples/recipes/library_api.fc

# List the tracked references reviewers need to check when limits or
# entry points change, including docs outside the standard library.
if [[ ${GITHUB_ACTIONS:-} == true && $cc == gcc ]]; then
    echo 'HTTP request task documentation inventory'
    git grep -ilE 'serve_count|serve_workers|max_in_flight|handler_timeout_ms|max_(worker_)?frame_bytes|request tasks|suspending handlers' \
        -- '*.md' '*.mdx' '*.txt' '*.json' '*.fc' '*.rs' '*.html' '*.ts' '*.tsx' '*.c' '*.h'
fi
