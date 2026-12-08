#!/usr/bin/env bash
# The one gate. CI runs exactly this script. Every command remains checked.
set -euo pipefail
cd "$(dirname "$0")/.."

# Plain, stable logs in CI, redirected output, and dumb terminals.
interactive=0
[[ -t 1 && -z ${CI:-} && ${TERM:-dumb} != dumb ]] && interactive=1
green='' red='' dim='' bold='' reset=''
if (( interactive )) && [[ -z ${NO_COLOR+x} ]]; then
    green=$'\033[32m'; red=$'\033[31m'; dim=$'\033[2m'
    bold=$'\033[1m'; reset=$'\033[0m'
fi
mkdir -p target/gate
logs=$(mktemp -d target/gate/run.XXXXXXXX)
start=$SECONDS
total=10
done_count=0
passed=0
skipped=()
child=''
cleanup() {
    if [[ -n $child ]]; then
        kill "$child" 2>/dev/null || true
        wait "$child" 2>/dev/null || true
    fi
    if (( interactive )); then printf '\r\033[2K'; fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

progress() {
    local filled=$((done_count * 20 / total)) bar='' i
    for ((i=0; i<20; i++)); do
        if ((i < filled)); then bar+='='; else bar+='-'; fi
    done
    printf '[%s] %d/%d' "$bar" "$done_count" "$total"
}

stage() {
    local key=$1 title=$2
    shift 2
    local log="$logs/$key.log" begin=$SECONDS status=0 tick=0
    local spinner='|/-\'
    if (( interactive )); then
        # Run in a separate shell so errexit remains active inside stage
        # functions, even though the parent handles wait's exit status.
        (set -e; "$@") >"$log" 2>&1 &
        child=$!
        while kill -0 "$child" 2>/dev/null; do
            printf '\r\033[2K%s %s %s%s%s  %ss' "$(progress)" "${spinner:tick%4:1}" "$bold" "$title" "$reset" "$((SECONDS-begin))"
            sleep 0.12
            tick=$((tick+1))
        done
        if wait "$child"; then status=0; else status=$?; fi
        child=''
        printf '\r\033[2K'
    else
        printf '%s RUN   %s\n' "$(progress)" "$title"
        # Do not invoke a stage function as the test of an if statement:
        # Bash would disable errexit inside it. Capture via independent job.
        (set -e; "$@") >"$log" 2>&1 &
        child=$!
        if wait "$child"; then status=0; else status=$?; fi
        child=''
    fi
    done_count=$((done_count+1))
    if ((status != 0)); then
        printf '%s %sFAIL%s  %-38s %4ss (exit %d)\n' "$(progress)" "$red" "$reset" "$title" "$((SECONDS-begin))" "$status"
        printf '\n--- %s ---\n' "$log"
        cat "$log"
        printf '\nGATE FAILED | %d/%d passed | %ss | logs: %s\n' "$passed" "$total" "$((SECONDS-start))" "$logs"
        exit "$status"
    fi
    passed=$((passed+1))
    printf '%s %sPASS%s  %-38s %4ss\n' "$(progress)" "$green" "$reset" "$title" "$((SECONDS-begin))"
    # Keep useful counts visible; full successful logs remain on disk.
    case "$key" in
        runtime|sanitizers) grep -E '^[0-9]+ checks,' "$log" | sed 's/^/    /' || true ;;
        gcc|clang) grep -E '^test result: ok\. [1-9][0-9]* passed' "$log" | sed 's/^/    /' || true ;;
        growth) sed 's/^/    /' "$log" ;;
    esac
}

skip() {
    skipped+=("$1")
    done_count=$((done_count+1))
    printf '%s SKIP  %s\n' "$(progress)" "$1"
}

hygiene() {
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
}

benchmarks() {
    mkdir -p target/bench-check
    for f in bench/*.fc; do
        FASTC_STRICT=1 cargo run --quiet -p fastc -- build "$f" -o "target/bench-check/$(basename "$f" .fc)"
    done
}
runtime_tests() {
    make -C runtime -s clean
    make -C runtime -s test
}

printf '\n%sFASTC / QUALITY GATE%s\n' "$bold" "$reset"
printf '%s%s | %s | %s%s\n\n' "$dim" "$(git rev-parse --short HEAD)" "$(git branch --show-current)" "$(uname -sm)" "$reset"
stage runtime "Native runtime" runtime_tests
stage sanitizers "Runtime / ASan + UBSan" make -C runtime -s check
stage compiler "Compiler / warnings as errors" env RUSTFLAGS="-D warnings" cargo build --workspace --quiet
if cargo clippy --version >/dev/null 2>&1; then
    stage clippy "Compiler / Clippy" cargo clippy --workspace --quiet -- -D warnings
else
    skip "Clippy (not installed)"
fi
stage gcc "Workspace tests / default C compiler" env RUSTFLAGS="-D warnings" cargo test --workspace --quiet
if command -v clang >/dev/null 2>&1; then
    stage clang "Golden tests / Clang" env CC=clang RUSTFLAGS="-D warnings" cargo test --workspace --quiet --test golden
else
    skip "Clang golden tests (not installed)"
fi
stage hygiene "Repository hygiene" hygiene
stage benchmarks "Strict benchmark builds" benchmarks
stage growth "Collection growth / n vs 4n" bash scripts/growth.sh
stage format "Fastc source formatting" cargo run --quiet -p fastc -- fmt --check tests/golden/*.fc tests/growth/*.fc bench/*.fc

printf '\n'
if (( ${#skipped[@]} )); then
    if [[ -n ${CI:-} ]]; then
        printf 'GATE FAILED | CI requires every stage | logs: %s\n' "$logs"
        exit 1
    fi
    printf '%sGATE PASSED WITH SKIPS%s | %d passed | %d skipped | %ss\n' "$bold" "$reset" "$passed" "${#skipped[@]}" "$((SECONDS-start))"
else
    printf '%sGATE PASSED%s | %d/%d stages | %ss\n' "$green" "$reset" "$passed" "$total" "$((SECONDS-start))"
fi
printf 'Logs: %s\n' "$logs"
