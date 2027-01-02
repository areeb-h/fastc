#!/usr/bin/env bash
# The one gate. CI runs exactly this script. Every command remains checked.
set -euo pipefail
cd "$(dirname "$0")/.."

# Full validation remains the default and is mandatory in CI, in one run or
# split over parallel jobs with --stage (.github/workflows/gate.yml, whose
# last job requires every one of them).
profile=full
only=()
case ${1:-} in
    '') ;;
    --full) profile=full ;;
    --quick) profile=quick ;;
    --dev) profile=dev ;;
    --stage) shift; (( $# )) || { printf -- '--stage needs a stage (see --list)\n' >&2; exit 2; }; only=("$@") ;;
    --list) sed -nE 's/^ *stage ([^ ]+) .*/\1/p' "$0"; exit 0 ;;
    *) printf 'Usage: bash scripts/gate.sh [--full|--quick|--dev|--list|--stage KEY...]\n' >&2; exit 2 ;;
esac
if (( $# > 1 && ${#only[@]} == 0 )); then exit 2; fi
for key in "${only[@]}"; do
    grep -qE "^ *stage $key " "$0" || { printf 'no stage named %s\n' "$key" >&2; exit 2; }
done
if [[ -n ${CI:-} && $profile != full ]]; then
    printf 'CI requires the full validation profile\n' >&2
    exit 2
fi
if [[ $profile == full ]]; then
    tools=(gcc clang cargo python3 node taskset)
    if (( ${#only[@]} == 0 )) || [[ " ${only[*]} " == *' log_cost '* ]]; then tools+=(oha); fi
    for tool in "${tools[@]}"; do
        command -v "$tool" >/dev/null 2>&1 || { printf 'Full gate requires %s\n' "$tool" >&2; exit 1; }
    done
    cargo clippy --version >/dev/null 2>&1 || { printf 'Full gate requires Clippy\n' >&2; exit 1; }
fi
api_compatibility() {
    cargo build --quiet -p fastc
    python3 scripts/test-api-compat.py
    python3 scripts/api-compat.py
    python3 scripts/test-cpu-cache.py
    python3 scripts/test-runtime-capability.py target/debug/fastc
    python3 scripts/test-crypto-diff.py target/debug/fastc
    python3 scripts/test-lsp.py target/debug/fastc
}

if [[ $profile == dev ]]; then
    printf 'Development checks only: Clippy and workspace library/binary unit tests.\n'
    cargo clippy --workspace --quiet -- -D warnings
    RUSTFLAGS="-D warnings" cargo test --workspace --lib --bins --quiet
    api_compatibility
    printf 'DEV CHECKS PASSED (not release validation)\n'
    exit 0
fi
test_args=()
if [[ $profile == quick ]]; then
    test_args=(-- --skip oracle::generated_integer_pipeline_oracle)
fi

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
{
    git rev-parse HEAD
    git status --porcelain
    uname -a
    rustc -Vv
    cargo -V
    gcc --version
    if command -v clang >/dev/null 2>&1; then clang --version; fi
} > "$logs/provenance.log"
start=$SECONDS
# One outcome per stage, including optional stages that are skipped.
# Final accounting below refuses a stale count or missing outcome.
total=26
if (( ${#only[@]} )); then total=${#only[@]}; fi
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

# Read the internal v1 progress channel, not Cargo's human-readable logs.
oracle_snapshot() {
    local dir=$1 task version phase completed count comparisons elapsed label
    local summary='' active=''
    [[ -n $dir ]] || return 0
    for task in success failure; do
        [[ -f $dir/$task.tsv ]] || continue
        if ! IFS=$'\t' read -r version phase completed count comparisons elapsed label \
            < <(tail -n 1 "$dir/$task.tsv"); then
            continue
        fi
        [[ $version == 1 && $phase =~ ^(running|verified)$ &&
           $completed =~ ^[0-9]+$ && $count =~ ^[0-9]+$ &&
           $comparisons =~ ^[0-9]+$ && $elapsed =~ ^[0-9]+$ ]] || continue
        summary+=" | $task $completed/$count ($comparisons verified)"
        if [[ $phase == running && -z $active ]]; then active=$label; fi
    done
    printf '%s' "$summary"
    if [[ -n $active ]]; then printf ' | %s' "$active"; fi
}

live_line() {
    local line=$1 cols
    cols=$(tput cols 2>/dev/null) || cols=80
    [[ $cols =~ ^[1-9][0-9]*$ ]] || cols=80
    printf '\r\033[2K%.*s' "$((cols - 1))" "$line"
}

stage() {
    local key=$1 title=$2
    shift 2
    if (( ${#only[@]} )); then
        [[ " ${only[*]} " == *" $key "* ]] || return 0
        # What earlier stages of a whole run leave built.
        case $key in
            editor|growth|log_cost) cargo build --release -p fastc --no-default-features --quiet ;;
        esac
    fi
    local log="$logs/$key.log" begin=$SECONDS status=0
    local event_dir='' last=-1 elapsed snapshot line
    if [[ $key == gcc || $key == clang ]]; then
        event_dir="$PWD/$logs/$key.events"
        mkdir -p "$event_dir"
    fi
    if (( ! interactive )); then
        printf '%s RUN   %s\n' "$(progress)" "$title"
    fi
    (
        set -e
        if [[ -n $event_dir ]]; then export FASTC_GATE_PROGRESS="$event_dir"; fi
        "$@"
    ) >"$log" 2>&1 &
    child=$!
    while kill -0 "$child" 2>/dev/null; do
        elapsed=$((SECONDS-begin))
        if (( elapsed != last )); then
            last=$elapsed
            if (( interactive || (elapsed > 0 && elapsed % 15 == 0) )); then
                snapshot=$(oracle_snapshot "$event_dir")
                line="$(progress) RUN $title ${elapsed}s$snapshot"
                if (( interactive )); then live_line "$line"; else printf '%s\n' "$line"; fi
            fi
        fi
        sleep 0.2
    done
    if wait "$child"; then status=0; else status=$?; fi
    child=''
    if (( interactive )); then printf '\r\033[2K'; fi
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
        gcc|clang|production) grep -E '^test result: ok\. [1-9][0-9]* passed' "$log" | sed 's/^/    /' || true ;;
        growth|growth_work|resources|log_cost) sed 's/^/    /' "$log" ;;
    esac
}

skip() {
    skipped+=("$1")
    done_count=$((done_count+1))
    printf '%s SKIP  %s\n' "$(progress)" "$1"
}

hygiene() {
    # No source file grows past 1000 lines: split it by concern first.
    # SQLite's amalgamation (crates/data/sqlite, ADR 0083) is vendored
    # whole, as upstream ships it, and is not ours to split.
    big=$(find crates runtime -name '*.rs' -o -name '*.c' -o -name '*.h' | grep -v -e /target/ -e '^crates/data/sqlite/' \
          | xargs wc -l | awk '$2 != "total" && $1 > 1000 { print "  " $2 " (" $1 " lines)" }')
    [ -z "$big" ] || { printf 'files over 1000 lines:\n%s\n' "$big"; exit 1; }
    # Same 1000-line hygiene rule for the self-hosted compiler under compiler/.
    # Fastc forbids cyclic module imports and mut-parameter function values, so
    # the three mutually recursive cores carry explicit ceilings until multi-file
    # modules exist.
    big_fc=$(find compiler -name '*.fc' | xargs wc -l | awk '
        $2 == "total" { next }
        $2 == "compiler/syntax/parser.fc" { if ($1 > 2200) print "  " $2 " (" $1 " > 2200 lines)"; next }
        $2 == "compiler/check/bodies.fc" { if ($1 > 6800) print "  " $2 " (" $1 " > 6800 lines)"; next }
        $2 == "compiler/emit/gen.fc" { if ($1 > 3200) print "  " $2 " (" $1 " > 3200 lines)"; next }
        $1 > 1000 { print "  " $2 " (" $1 " lines)" }
    ')
    [ -z "$big_fc" ] || { printf 'self-hosted compiler files over line budget:\n%s\n' "$big_fc"; exit 1; }
    # The compiler depends on nothing but std. Adding a crate is a design change.
    ext=$(grep '^name = ' Cargo.lock | grep -v '"fastc' || true)
    [ -z "$ext" ] || { printf 'external crates in Cargo.lock:\n%s\n' "$ext"; exit 1; }
    # Each entry's level agrees across capabilities, docs/stability.md and help (ADR 0065).
    cargo build --quiet -p fastc
    python3 scripts/check-status.py target/debug/fastc
    # Public environment variables belong in help; internal optimization controls in the inventory.
    help=$(cargo run --quiet -p fastc -- help)
    # Only the shipped compiler's sources: tests and build scripts aren't public.
    for v in $(grep -rhoE 'env::var(_os)?\("[A-Z_]+"\)' crates/*/src | grep -oE '"[A-Z_]+"' | tr -d '"' | sort -u); do
        case $v in HOME|XDG_CACHE_HOME|PATH) continue ;; esac
        { grep -q "$v" <<<"$help" || grep -Fq '`'"$v"'`' docs/optimization-inventory.md || grep -Fq "| $v |" docs/optimization-inventory.md; } || { echo "env var $v is read but not documented in help or optimization inventory"; exit 1; }
    done
    # Calling C is where fastc's guarantees end (ADR 0042), so the number of
    # extern blocks is counted here and the ADR quotes this count.
    # Tracked files only, so stray checkouts under the tree don't count, and
    # not the website's documentation examples and their published copies.
    externs=$(git ls-files -z '*.fc' ':!website/' | xargs -0 cat | grep -c '^extern "' || true)
    quoted=$(grep -oiE 'extern blocks in the repository: [0-9]+' docs/adr/0042-c-interop.md | grep -oE '[0-9]+$')
    echo "extern blocks: $externs"
    [ "$externs" = "$quoted" ] || { echo "ADR 0042 quotes $quoted extern blocks in the repository, but there are $externs"; exit 1; }
}

benchmarks() {
    mkdir -p target/bench-check
    for f in bench/*.fc; do
        FASTC_STRICT=1 cargo run --quiet -p fastc --no-default-features -- build "$f" -o "target/bench-check/$(basename "$f" .fc)"
    done
}
runtime_tests() {
    make -C runtime -s clean
    make -C runtime -s test
    make -C runtime -s metrics
}

printf '\n%sFASTC / QUALITY GATE%s\n' "$bold" "$reset"
printf '%s%s | %s | %s%s\n\n' "$dim" "$(git rev-parse --short HEAD)" "$(git branch --show-current)" "$(uname -sm)" "$reset"
printf 'Profile: %s\n' "$profile"
if [[ $profile == quick ]]; then
    printf 'Exhaustive generated success oracle excluded; failure oracle retained.\n\n'
fi
if cargo clippy --version >/dev/null 2>&1; then
    stage clippy "Compiler / Clippy" cargo clippy --workspace --quiet -- -D warnings
else
    skip "Clippy (not installed)"
fi
stage runtime "Native runtime" runtime_tests
stage sanitizers "Runtime / ASan + UBSan" make -C runtime -s check
stage compiler "Compiler / warnings as errors" env RUSTFLAGS="-D warnings" cargo build --workspace --quiet
stage gcc "Workspace tests / GCC" env CC=gcc RUSTFLAGS="-D warnings" cargo test --workspace --quiet "${test_args[@]}"
if command -v clang >/dev/null 2>&1; then
    stage clang "Workspace tests / Clang" env CC=clang RUSTFLAGS="-D warnings" cargo test --workspace --quiet "${test_args[@]}"
else
    skip "Clang golden tests (not installed)"
fi
production_checks() {
    cargo clippy -p fastc --no-default-features --quiet -- -D warnings
    CC=gcc RUSTFLAGS="-D warnings" cargo test -p fastc --no-default-features --test production_policy --quiet
    if command -v clang >/dev/null 2>&1; then
        CC=clang RUSTFLAGS="-D warnings" cargo test -p fastc --no-default-features --test production_policy --quiet
    fi
    cargo build --release -p fastc --no-default-features --quiet
}
stage production "Production compiler isolation" production_checks
stage api "Standard library API compatibility" api_compatibility
stage hygiene "Repository hygiene" hygiene
stage benchmarks "Strict benchmark builds" benchmarks
stage growth_work "Collection allocation work / n vs 4n" env CC=gcc bash scripts/growth-work.sh
stage resources "Resource counts / RI0, plain and optimized" python3 bench/resources.py --counts-only
stage format "Fastc source formatting" cargo run --quiet -p fastc -- fmt --check std/*.fc tests/golden/*.fc tests/growth/*.fc tests/ownership/*.fc tests/fusion/*.fc tests/reuse/*.fc bench/*.fc bench/resources/*.fc compiler/drivers/*.fc compiler/bench/*.fc compiler/syntax/*.fc compiler/check/*.fc compiler/emit/*.fc
editor_checks() {
    node --check editors/vscode/extension.js
    node --check editors/vscode/diagnostics.js
    node --check editors/vscode/compiler.js
    node --test editors/vscode/tests/*.test.js editors/vscode/test/*.test.js
    python3 scripts/test-lsp.py target/release/fastc
    FASTC_BIN=target/release/fastc bash examples/check.sh
}
stage editor "Editor tooling and runnable examples" editor_checks
stage self_host "Self-hosted lexer / same tokens as Rust" bash scripts/self-host-lexer.sh
stage self_host_parser "Self-hosted parser / same trees as Rust" bash scripts/self-host-parser.sh
stage self_host_diag "Self-hosted diagnostics / same rendering as Rust" bash scripts/self-host-diag.sh
stage self_host_fmt "Self-hosted formatter / same text as Rust" bash scripts/self-host-fmt.sh
stage self_host_modules "Self-hosted module paths / same answers as Rust" bash scripts/self-host-modules.sh
stage self_host_symbols "Self-hosted symbols / same resolution as Rust" bash scripts/self-host-symbols.sh
stage self_host_loader "Self-hosted module loader / same graphs and errors as Rust" bash scripts/self-host-loader.sh
stage self_host_decls "Self-hosted declarations / same types and signatures as Rust" bash scripts/self-host-decls.sh
stage self_host_bodies "Self-hosted bodies / same typed bodies as Rust" bash scripts/self-host-bodies.sh
stage self_host_emit "Self-hosted C generator / same C types as Rust" bash scripts/self-host-emit.sh
stage growth "Collection latency / n vs 4n" env CC=gcc FASTC=target/release/fastc bash scripts/growth.sh
# Statistical: an inconclusive verdict on a noisy machine doesn't fail.
if (( ${#only[@]} )) || command -v oha >/dev/null 2>&1 && command -v taskset >/dev/null 2>&1; then
    stage log_cost "Access log cost / on vs off" bash bench/http/log_overhead.sh 5 3
else
    skip "Access log cost (needs oha and taskset)"
fi

printf '\n'
if (( done_count != total || passed + ${#skipped[@]} != done_count )); then
    printf 'GATE FAILED | inconsistent stage accounting: %d declared, %d completed, %d passed, %d skipped | logs: %s\n' \
        "$total" "$done_count" "$passed" "${#skipped[@]}" "$logs"
    exit 1
fi
if (( ${#skipped[@]} )); then
    if [[ $profile == full || -n ${CI:-} ]]; then
        printf 'GATE FAILED | full validation requires every stage | logs: %s\n' "$logs"
        exit 1
    fi
    printf '%sGATE PASSED WITH SKIPS%s | %d passed | %d skipped | %ss\n' "$bold" "$reset" "$passed" "${#skipped[@]}" "$((SECONDS-start))"
else
    printf '%sGATE PASSED%s | %d/%d stages | %ss\n' "$green" "$reset" "$passed" "$total" "$((SECONDS-start))"
fi
printf 'Logs: %s\n' "$logs"
if [[ $profile == quick ]]; then
    printf 'Quick profile only; run bash scripts/gate.sh --full before graduation.\n'
fi
