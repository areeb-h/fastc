#!/bin/bash
# Tries docker/publish.sh against a pretended `docker`: no registry, no network.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
digest=sha256:$(printf 'a%.0s' {1..64})

cat > "$work/docker" <<'FAKE'
#!/bin/bash
echo "$*" >> "$LOG"
case "$1 $2" in
  "manifest inspect") printf '%s\n' "$LOOKUP" >&2; exit "$LOOKUP_CODE" ;;
  "buildx imagetools") echo "$OUT" ;;
  "push "*) case "$2" in *"$BREAK_PUSH"*) echo "500 Internal Server Error" >&2; exit 1 ;; esac ;;
esac
FAKE
chmod +x "$work/docker"

bad=0
# try NAME, wanted exit code, wanted pushes; the rest is `VARIABLE=value`s and the step
try() {
  local name=$1 code=$2 pushes=$3 got=0; shift 3
  : > "$work/log"
  env PATH="$work:$PATH" LOG="$work/log" IMAGE=ghcr.io/x/z27 VERSION=0.3.3 RUN=7-1 BREAK_PUSH=none \
    LOOKUP='manifest unknown' LOOKUP_CODE=1 NEWEST=v0.3.3 DIGEST="$digest" OUT=sha256:other \
    "${@:1:$#-1}" bash "$here/publish.sh" "${@: -1}" > "$work/out" 2>&1 || got=$?
  local pushed; pushed=$(sed -n 's/^push ghcr.io\/x\/z27://p' "$work/log" | xargs)
  if [ "$got" != "$code" ] || [ "$pushed" != "$pushes" ]; then
    bad=$((bad + 1)); echo "FAIL $name: exit $got (not $code), pushed '$pushed' (not '$pushes')"; cat "$work/out"
  fi
}
try "a build gets the run's name" 0 build-7-1 OUT="$digest" build
grep -qx "$digest" "$work/out" || { bad=$((bad + 1)); echo "FAIL: the digest isn't printed"; }
grep -qx "buildx imagetools inspect ghcr.io/x/z27:build-7-1 .*" "$work/log" || { bad=$((bad + 1)); echo "FAIL: another image's digest is asked for"; }
try "no digest" 1 build-7-1 OUT= build
try "a build that can't be pushed" 1 build-7-1 BREAK_PUSH=build build
try "a new version" 0 0.3.3 version
grep -qx "manifest inspect ghcr.io/x/z27:0.3.3" "$work/log" || { bad=$((bad + 1)); echo "FAIL: another tag is looked up"; }
try "a new version, in docker's own words" 0 0.3.3 LOOKUP="no such manifest: ghcr.io/x/z27:0.3.3" version
try "a version that is out" 1 "" LOOKUP='{"schemaVersion":2}' LOOKUP_CODE=0 version
try "this very image is out" 0 "" LOOKUP='{"schemaVersion":2}' LOOKUP_CODE=0 OUT="$digest" version
try "a lookup that is refused" 1 "" LOOKUP=denied version
try "a lookup that breaks" 1 "" LOOKUP="unexpected HTTP status: 503 Service Unavailable" version
try "a lookup that says nothing" 1 "" LOOKUP= version
try "the newest release" 0 latest latest
try "an older release" 0 "" NEWEST=v0.4.0 latest
try "an unknown newest release" 1 "" NEWEST= latest
try "an unknown step" 2 "" push
[ "$bad" = 0 ] && echo "publish.sh: every case as it should be"
exit "$bad"
