#!/usr/bin/env bash
# The full gate's stages, split into jobs that run at the same time
# (.github/workflows/gate.yml). Prints the job matrix as JSON; fails if a
# stage of scripts/gate.sh is in no job, in two, or doesn't exist, so a new
# stage can't be left out.
set -euo pipefail
cd "$(dirname "$0")/.."
jobs=(
    'base|clippy runtime sanitizers compiler production api hygiene benchmarks growth_work resources format'
    'gcc|gcc'
    'clang|clang'
    'ports|self_host self_host_parser self_host_diag self_host_fmt self_host_modules self_host_symbols self_host_loader self_host_decls self_host_bodies self_host_emit'
    'tools|editor growth log_cost'
)
stages=$(printf '%s\n' "${jobs[@]#*|}" | tr ' ' '\n' | sort)
if ! difference=$(diff <(bash scripts/gate.sh --list | sort) <(printf '%s\n' "$stages")); then
    printf 'scripts/gate-jobs.sh does not run each gate stage once:\n%s\n' "$difference" >&2
    exit 1
fi
# As gate.sh counts them for a whole run, which nothing in CI is.
total=$(sed -n 's/^total=\([0-9]*\)$/\1/p' scripts/gate.sh)
if [[ $(wc -l <<<"$stages") != "$total" ]]; then
    printf 'scripts/gate.sh declares %s stages, and its jobs run %s\n' "$total" "$(wc -l <<<"$stages")" >&2
    exit 1
fi
printf '{"include":['
comma=''
for job in "${jobs[@]}"; do
    printf '%s{"job":"%s","stages":"%s"}' "$comma" "${job%%|*}" "${job#*|}"
    comma=,
done
printf ']}\n'
