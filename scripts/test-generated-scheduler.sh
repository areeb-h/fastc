#!/usr/bin/env bash
# C2b generated-frame integration, using the actual emitted C, not a mock.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
cc=${CC:-gcc}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

cargo build --locked -p fastc --quiet
cat > "$out/probe.fc" <<'FC'
import std.memory
import std.time.{sleep, milliseconds}

fn probe_nap(x: int) -> int {
    sleep(milliseconds(1))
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
