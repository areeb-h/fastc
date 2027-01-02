#!/usr/bin/env bash
# Optional focused evidence runner, not a substitute for scripts/gate.sh.
# Usage: bash scripts/parallel-selfhost-baseline.sh
set -euo pipefail
cd "$(dirname "$0")/.."

if (( $# != 0 )); then
    printf 'usage: bash scripts/parallel-selfhost-baseline.sh\n' >&2
    exit 2
fi
for tool in git cargo rustc gcc clang mktemp date tee; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        printf 'missing prerequisite: %s (no tests run)\n' "$tool" >&2
        exit 2
    fi
done

# Run serially: the existing parity scripts share cargo and output paths.
mkdir -p target/parallel-selfhost
out=$(mktemp -d target/parallel-selfhost/run.XXXXXXXX)
{
    printf 'commit: '; git rev-parse HEAD
    printf 'working tree status:\n'; git status --short
    printf 'UTC: '; date -u +%FT%TZ
    uname -a
    rustc --version
    cargo --version
    gcc --version
    clang --version
} > "$out/environment.txt"
printf 'stage\texit\twall_seconds\n' > "$out/results.tsv"
failed=0

run() {
    local stage=$1 start end status
    shift
    printf '\n=== %s ===\n' "$stage"
    printf '%q ' "$@" > "$out/$stage.command"
    printf '\n' >> "$out/$stage.command"
    start=$(date +%s)
    if "$@" > "$out/$stage.log" 2>&1; then
        status=0
    else
        status=$?
        failed=1
    fi
    end=$(date +%s)
    printf '%s\t%s\t%s\n' "$stage" "$status" "$((end-start))" | tee -a "$out/results.tsv"
    printf 'log: %s/%s.log\n' "$out" "$stage"
}

for cc in gcc clang; do
    run "resumable-$cc" env "CC=$cc" cargo test -p fastc --test resumable
done
for component in lexer parser diag fmt modules symbols loader decls bodies emit; do
    run "selfhost-$component" bash "scripts/self-host-$component.sh"
done

printf '\nEvidence directory: %s\n' "$out"
printf 'Exit codes and wall time include build overhead; these are not performance benchmarks.\n'
printf 'Read logs for coverage, skips and sanitizer results; zero exit does not imply full self-hosting or multicore support.\n'
printf 'Run the full gate and security review separately before integration or release.\n'
exit "$failed"
