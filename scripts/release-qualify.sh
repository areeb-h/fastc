#!/usr/bin/env bash
# Whether commit SHA may be published as TAG (.github/workflows/distribution.yml):
# it is on main, TAG is its version and is on it, and each check a pull
# request must pass has passed on it. Of runs started separately every one
# counts, so one that failed isn't hidden by another that passed; of one run
# started again, the last attempt. A run that was cancelled or skipped has
# not passed: run it again. Waits for runs that
# haven't finished, up to WAIT_MINUTES (default 90).
# usage: scripts/release-qualify.sh TAG SHA   (needs gh and GITHUB_REPOSITORY)
set -euo pipefail
tag=$1 sha=$2
# `gate` is the full gate (.github/workflows/gate.yml).
required=(lint memory release-asan boundaries self-host aarch64 gate)

fail() { printf 'not publishable: %s\n' "$1" >&2; exit 1; }

[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-preview\.[0-9]+)?$ ]] || fail "not a release tag"
[[ $sha =~ ^[0-9a-f]{40}$ ]] || fail "not a full commit id"
git merge-base --is-ancestor "$sha" refs/remotes/origin/main || fail "$sha is not on main"
at=$(git rev-parse -q --verify "refs/tags/$tag^{commit}" || true)
[[ $at == "$sha" ]] || fail "$tag is ${at:-no tag yet: an administrator creates it}, not $sha"

cargo=$(git show "$sha:Cargo.toml")
changelog=$(git show "$sha:CHANGELOG.md")
version=$(sed -n '/^version = /{s/^version = "\(.*\)"$/\1/p;q}' <<<"$cargo")
[[ -n $version && ${tag%-preview.*} == "v$version" ]] || fail "$tag is not version $version"
grep -qF "## $version " <<<"$changelog" || fail "CHANGELOG.md has no entry for $version"

# `name<TAB>conclusion, or status while it runs` of each check run that
# GitHub Actions made on the commit, in `runs`. All of them, or it fails.
read_runs() {
    local page got total=1 seen=0
    runs=''
    for ((page = 1; seen < total; page++)); do
        got=$(gh api "repos/$GITHUB_REPOSITORY/commits/$sha/check-runs?per_page=100&page=$page" \
            --jq '"\(.total_count)\t\(.check_runs | length)", (.check_runs[] | select(.app.slug == "github-actions") | "\(.name)\t\(if .status == "completed" then .conclusion else "running" end)")') \
            || fail "the checks could not be read"
        local head=${got%%$'\n'*}
        total=${head%%$'\t'*}
        (( ${head##*$'\t'} > 0 || total == 0 )) || fail "the checks could not all be read"
        seen=$((seen + ${head##*$'\t'}))
        runs+=${got#"$head"}$'\n'
    done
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
printf 'publishable: %s is %s\n' "$sha" "$tag"
