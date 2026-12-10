#!/usr/bin/env bash
# n vs 4n: each way a value can grow must stay linear (helix-lessons.md).
# Each program in tests/growth has one line `    n = <number>`; it runs at
# n and at 4n, and 4n may take at most 8x as long: linear is 4x,
# quadratic 16x. Median of 5 interleaved runs each.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z "${FASTC:-}" ]]; then
    cargo build --release --quiet
fi
FASTC=${FASTC:-target/release/fastc}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
# Read-only environment evidence. Never tune the host or waive a failed gate.
environment() {
    printf 'Benchmark environment: %s\n' "$(uname -sm)"
    for path in /sys/kernel/mm/transparent_hugepage/enabled \
                /sys/kernel/mm/transparent_hugepage/defrag \
                /proc/pressure/memory /proc/pressure/cpu; do
        if [[ -r $path ]]; then
            printf '%s:\n' "$path"
            cat "$path" || true
        fi
    done
    if [[ -r /proc/cpuinfo ]]; then
        awk '/^model name[[:space:]]*:/ {print; exit}' /proc/cpuinfo
        awk '/^flags[[:space:]]*:/ {print "hypervisor flag:", ($0 ~ /(^|[[:space:]])hypervisor([[:space:]]|$)/ ? "present" : "absent"); exit}' /proc/cpuinfo
    fi
}
vm_snapshot() {
    if [[ -r /proc/vmstat ]]; then
        awk '$1 ~ /^(compact_|thp_|allocstall|pgscan_|pgsteal_|pgfault$|pgmajfault$)/ {print $1, $2}' /proc/vmstat || true
    fi
}
vm_delta() {
    awk 'FILENAME == ARGV[1] {before[$1]=$2; next}
         ($1 in before) && $2 != before[$1] {printf "  %s: %+.0f\n", $1, $2-before[$1]}' "$1" "$2"
}
environment
measure() {
    local s e
    s=${EPOCHREALTIME/./}
    timeout 60 "$1" >/dev/null || return $?
    e=${EPOCHREALTIME/./}
    echo "$((e-s))"
}
median() {
    printf '%s\n' "$@" | sort -n | sed -n '3p'
}
fail=0
for f in tests/growth/*.fc; do
    k=$(basename "$f" .fc)
    n=$(sed -n 's/^    n = \([0-9]*\)$/\1/p' "$f")
    [[ -n $n ]] || { echo "$f: no line '    n = <number>'"; exit 1; }
    sed "s/^    n = $n\$/    n = $(( n * 4 ))/" "$f" > "$out/$k.fc"
    "$FASTC" build "$f" -o "$out/$k-n"
    "$FASTC" build "$out/$k.fc" -o "$out/$k-4n"
    vm_snapshot > "$out/vm-before"
    small=() large=()
    for ((i=0; i<5; i++)); do
        if ((i % 2 == 0)); then
            sample=$(measure "$out/$k-n")
            small+=("$sample")
            sample=$(measure "$out/$k-4n")
            large+=("$sample")
        else
            sample=$(measure "$out/$k-4n")
            large+=("$sample")
            sample=$(measure "$out/$k-n")
            small+=("$sample")
        fi
    done
    vm_snapshot > "$out/vm-after"
    t1=$(median "${small[@]}")
    t4=$(median "${large[@]}")
    printf '%s samples (us): n=[%s] 4n=[%s]\n' "$k" "${small[*]}" "${large[*]}"
    printf '%-12s n: %7d us   4n: %8d us   %s\n' "$k" "$t1" "$t4" "$(awk "BEGIN{printf \"%.1fx\", $t4 / $t1}")"
    if (( t4 > 8 * t1 )); then
        echo "  $k exceeds the wall-clock growth threshold (complexity not established)"
        echo '  System-wide VM counter changes (correlation only):'
        vm_delta "$out/vm-before" "$out/vm-after"
        fail=1
    fi
done
exit $fail
