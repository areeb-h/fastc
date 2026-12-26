#!/usr/bin/env bash
# Isolated regression tests; never contact GitHub or create a real tag.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export MOCK_SHA=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
export MOCK_OTHER=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
export GITHUB_REPOSITORY=areeb-h/fastc GITHUB_REF=refs/heads/main GITHUB_EVENT_NAME=workflow_dispatch GITHUB_RUN_ID=123 GITHUB_RUN_ATTEMPT=1 WAIT_MINUTES=0
mkdir "$tmp/bin"
cat > "$tmp/bin/git" <<'MOCK'
#!/usr/bin/env bash
case "$1" in
  ls-remote)
    case "${CASE:-}" in
      tag-api-error) exit 1;;
      wrong-tag) printf '%s\trefs/tags/v0.3.2\n' "$MOCK_OTHER";;
      annotated) printf '%s\trefs/tags/v0.3.2\n%s\trefs/tags/v0.3.2^{}\n' "$MOCK_OTHER" "$MOCK_SHA";;
      missing-tag) ;;
      *) printf '%s\trefs/tags/v0.3.2\n' "$MOCK_SHA";;
    esac;;
  show)
    case "$2" in
      *:Cargo.toml) printf 'version = "0.3.2"\n';;
      *:CHANGELOG.md) printf '## 0.3.2 (test)\n';;
      *) exit 1;;
    esac;;
  *) exit 1;;
esac
MOCK
cat > "$tmp/bin/gh" <<'MOCK'
#!/usr/bin/env bash
[[ "$1" == api ]] || exit 1
case "$2" in
  */git/ref/heads/main)
    if [[ "${CASE:-}" == wrong-main ]]; then echo "$MOCK_OTHER"; else echo "$MOCK_SHA"; fi;;
  */check-runs\?*)
    [[ "$2" == *filter=all* ]] || exit 1
    case "${CASE:-}" in
      check-api-error) exit 1;;
      missing-check) printf '6\t6\n';;
      same-suite-retry|separate-suite-failure|latest-running) printf '8\t8\n';;
      *) printf '7\t7\n';;
    esac
    id=1
    for n in lint memory release-asan boundaries self-host aarch64 gate; do
      [[ "${CASE:-}" == missing-check && "$n" == gate ]] && continue
      s=success
      if [[ "$n" == gate ]]; then
        case "${CASE:-}" in
          failure|same-suite-retry) s=failure;;
          cancelled) s=cancelled;;
        esac
      fi
      printf '1\t%s\t%s\t%s\n' "$id" "$n" "$s"
      id=$((id+1))
    done
    case "${CASE:-}" in
      same-suite-retry) printf '1\t8\tgate\tsuccess\n';;
      separate-suite-failure) printf '2\t8\tgate\tfailure\n';;
      latest-running) printf '1\t8\tgate\trunning\n';;
    esac;;
  */environments/production-release)
    [[ "${CASE:-}" != bad-environment ]] && echo true || echo false;;
  */deployment-branch-policies)
    [[ "${CASE:-}" != bad-branch ]] && echo true || echo false;;
  */approvals)
    [[ "${CASE:-}" != no-approval ]] && echo true || echo false;;
  *) exit 1;;
esac
MOCK
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"
passed=0
expect() {
  local want=$1 name=$2 status=0
  shift 2
  CASE="$name" "$@" >"$tmp/output" 2>&1 || status=$?
  if [[ ("$want" == success && $status != 0) || ("$want" == failure && $status == 0) ]]; then
    echo "FAIL $name (expected $want, exit $status)" >&2
    cat "$tmp/output" >&2
    exit 1
  fi
  printf 'PASS %s\n' "$name"
  passed=$((passed+1))
}
qualify=(bash scripts/release-qualify.sh v0.3.2 "$MOCK_SHA")
expect success qualified "${qualify[@]}"
expect success annotated "${qualify[@]}"
expect success missing-tag "${qualify[@]}" --allow-missing-tag
expect failure missing-tag "${qualify[@]}"
for c in wrong-tag tag-api-error wrong-main missing-check failure cancelled separate-suite-failure latest-running check-api-error; do
  expect failure "$c" "${qualify[@]}"
done
expect success same-suite-retry "${qualify[@]}"
approve=(bash scripts/release-approval-check.sh)
expect success owner-approval "${approve[@]}"
for c in no-approval bad-environment bad-branch; do expect failure "$c" "${approve[@]}"; done
expect failure rerun env GITHUB_RUN_ATTEMPT=2 "${approve[@]}"
expect failure wrong-ref env GITHUB_REF=refs/heads/dev "${approve[@]}"
expect failure wrong-repo env GITHUB_REPOSITORY=other/fastc "${approve[@]}"
printf '%s release guard tests passed\n' "$passed"
