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
  "buildx imagetools") echo "$OUT"; exit "$OUT_CODE" ;;
  "push "*) case "$2" in *"$BREAK_PUSH"*) echo "500 Internal Server Error" >&2; exit 1 ;; esac
    echo "${2##*:}: digest: $PUSHED size: 1022" ;;
esac
FAKE
chmod +x "$work/docker"

bad=0
# try NAME, wanted exit code, wanted pushes; the rest is `VARIABLE=value`s and the step
try() {
  local name=$1 code=$2 pushes=$3 got=0; shift 3
  : > "$work/log"
  env PATH="$work:$PATH" LOG="$work/log" IMAGE=ghcr.io/x/z27 VERSION=0.3.3 RUN=7-1 BREAK_PUSH=none \
    LOOKUP='manifest unknown' LOOKUP_CODE=1 NEWEST=v0.3.3 DIGEST="$digest" OUT=sha256:other OUT_CODE=0 PUSHED="$digest" \
    "${@:1:$#-1}" bash "$here/publish.sh" "${@: -1}" > "$work/stdout" 2> "$work/out" || got=$?
  local pushed; pushed=$(sed -n 's/^push ghcr.io\/x\/z27://p' "$work/log" | xargs)
  if [ "$got" != "$code" ] || [ "$pushed" != "$pushes" ]; then
    bad=$((bad + 1)); echo "FAIL $name: exit $got (not $code), pushed '$pushed' (not '$pushes')"; cat "$work/out"
  fi
}
# asked LINE: the last run gave docker exactly this
asked() { grep -qxF -- "$1" "$work/log" || { bad=$((bad + 1)); echo "FAIL: missing: docker $1"; }; }
image=ghcr.io/x/z27
format='--format {{.Manifest.Digest}}'

try "a build gets the run's name" 0 build-7-1 OUT="$digest" build
asked "tag $image:0.3.3 $image:build-7-1"
asked "buildx imagetools inspect $image:build-7-1 $format"
[ "$(cat "$work/stdout")" = "$digest" ] || { bad=$((bad + 1)); echo "FAIL: not only the digest is printed"; }
try "the name moved after the push" 1 build-7-1 build
try "a push that names no digest" 1 build-7-1 PUSHED= OUT= build
try "a push with half a digest" 1 build-7-1 PUSHED=sha256:aaaa OUT=sha256:aaaa build
try "a registry that breaks after the push" 1 build-7-1 OUT="$digest" OUT_CODE=1 build
try "a build that can't be pushed" 1 build-7-1 BREAK_PUSH=build OUT="$digest" build
try "a new version" 0 0.3.3 version
asked "manifest inspect $image:0.3.3"
try "a new version, in docker's own words" 0 0.3.3 LOOKUP="no such manifest: $image:0.3.3" version
try "a version that is out" 1 "" LOOKUP='{"schemaVersion":2}' LOOKUP_CODE=0 version
try "this very image is out" 0 "" LOOKUP='{"schemaVersion":2}' LOOKUP_CODE=0 OUT="$digest" version
asked "buildx imagetools inspect $image:0.3.3 $format"
try "a version that is out, digest unknown" 1 "" LOOKUP='{"schemaVersion":2}' LOOKUP_CODE=0 OUT="$digest" OUT_CODE=1 version
try "no digest from this run" 1 "" DIGEST= OUT= LOOKUP='{"schemaVersion":2}' LOOKUP_CODE=0 version
try "a lookup that is refused" 1 "" LOOKUP=denied version
try "a lookup that breaks" 1 "" LOOKUP="unexpected HTTP status: 503 Service Unavailable" version
try "a lookup that says nothing" 1 "" LOOKUP= version
try "the newest release" 0 latest latest
asked "tag $image:0.3.3 $image:latest"
try "an older release" 0 "" NEWEST=v0.4.0 latest
try "an unknown newest release" 1 "" NEWEST= latest
try "an unknown step" 2 "" push
[ "$bad" = 0 ] && echo "publish.sh: every case as it should be"
exit "$bad"
