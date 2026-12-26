#!/usr/bin/env bash
# Whether commit SHA may be published as TAG (.github/workflows/distribution.yml):
# it is the current main, TAG names its version, and each check a pull
# request must pass has passed on it. Of runs started separately every one
# counts, so one that failed isn't hidden by another that passed; of one run
# started again, the last attempt. A run that was cancelled or skipped has
# not passed: run it again. Waits for runs that
# haven't finished, up to WAIT_MINUTES (default 90).
# usage: scripts/release-qualify.sh TAG SHA [--allow-missing-tag] (needs gh and GITHUB_REPOSITORY)
set -euo pipefail
tag=$1 sha=$2
mode=${3:-}
[[ $# -le 3 && ( -z $mode || $mode == --allow-missing-tag ) ]] || exit 2
# `gate` is the full gate (.github/workflows/gate.yml).
required=(lint memory release-asan boundaries self-host aarch64 gate)

fail() { printf 'not publishable: %s\n' "$1" >&2; exit 1; }

[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-preview\.[0-9]+)?$ ]] || fail "not a release tag"
[[ $sha =~ ^[0-9a-f]{40}$ ]] || fail "not a full commit id"
# Query current remote state, not just the checkout's snapshot.
main=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/heads/main" --jq .object.sha) || fail "main could not be read"
[[ $main == "$sha" ]] || fail "$sha is not the current main"
# ls-remote returns no lines for a missing tag, but fails on transport errors.
# Annotated tags have both the tag-object ref and the peeled commit ref.
refs=$(git ls-remote --tags origin "refs/tags/$tag" "refs/tags/$tag^{}") || fail "tags could not be read"
at=$(awk -v ref="refs/tags/$tag" '$2 == ref { raw=$1 } $2 == ref "^{}" { peeled=$1 } END { print (peeled ? peeled : raw) }' <<<"$refs")
if [[ -z $at && $mode == --allow-missing-tag ]]; then
    :
else
    [[ $at == "$sha" ]] || fail "$tag is ${at:-missing}, not $sha"
fi

cargo=$(git show "$sha:Cargo.toml")
changelog=$(git show "$sha:CHANGELOG.md")
version=$(sed -n '/^version = /{s/^version = "\(.*\)"$/\1/p;q}' <<<"$cargo")
[[ -n $version && ${tag%-preview.*} == "v$version" ]] || fail "$tag is not version $version"
grep -qF "## $version " <<<"$changelog" || fail "CHANGELOG.md has no entry for $version"

# Suite ID, run ID, name, and conclusion/status of each check run that
# GitHub Actions made on the commit, in `runs`. All of them, or it fails.
read_runs() {
    local page got total=1 seen=0
    runs=''
    for ((page = 1; seen < total; page++)); do
        got=$(gh api "repos/$GITHUB_REPOSITORY/commits/$sha/check-runs?filter=all&per_page=100&page=$page" \
            --jq '"\(.total_count)\t\(.check_runs | length)", (.check_runs[] | select(.app.slug == "github-actions") | "\(.check_suite.id)\t\(.id)\t\(.name)\t\(if .status == "completed" then .conclusion else "running" end)")') \
            || fail "the checks could not be read"
        local head=${got%%$'\n'*}
        total=${head%%$'\t'*}
        (( ${head##*$'\t'} > 0 || total == 0 )) || fail "the checks could not all be read"
        seen=$((seen + ${head##*$'\t'}))
        runs+=${got#"$head"}$'\n'
    done
    # Retain only the newest attempt for a job within each check suite.
    # Independent suites still all count, whether or not a newer one passed.
    runs=$(awk -F'\t' 'NF == 4 { k=$1 FS $3; if (!(k in id) || $2+0 > id[k]+0) { id[k]=$2; name[k]=$3; status[k]=$4 } } END { for(k in id) print name[k] FS status[k] }' <<<"$runs")
}

deadline=$((SECONDS + ${WAIT_MINUTES:-90} * 60))
while :; do
    read_runs
    waiting=0 bad=0
    for name in "${required[@]}"; do
        got=$(awk -F'\t' -v n="$name" '$1 == n { print $2 }' <<<"$runs" | sort -u | paste -sd' ')
        printf '%-14s %s\n' "$name" "${got:-missing}"
        [[ $got == success ]] && continue
        if [[ -z $got || " $got " == *" running "* ]]; then waiting=1; fi
        [[ $got =~ ^(success|running|running\ success|)$ ]] || bad=1
    done
    (( bad == 0 )) || fail "a required check did not pass on $sha"
    (( waiting )) || break
    (( SECONDS < deadline )) || fail "a required check has not finished on $sha"
    printf 'waiting for checks to finish\n'
    sleep 60
done
main=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/heads/main" --jq .object.sha) || fail "main could not be read"
[[ $main == "$sha" ]] || fail "main changed during qualification"
printf 'qualified: %s for %s\n' "$sha" "$tag"
