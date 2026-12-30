#!/bin/bash
# Publishes a finished image in three steps, for .github/workflows/image.yml.
#
#   publish.sh build     pushes it under the run's own name, prints its digest
#   publish.sh version   gives it its version, once and for good (needs DIGEST)
#   publish.sh latest    moves `latest`, if this is the newest release
#
# The version comes after the attestation, which is made between the first two:
# a run that breaks off leaves no version behind, and can be repeated.
# IMAGE, VERSION and RUN are set by the workflow; NEWEST only for `latest`.
# INSECURE=1 asks a registry without TLS, for trying this out on one machine.
set -euo pipefail

mine=$IMAGE:build-$RUN

# The digest the registry has. The one Docker remembers here can be another:
# for an image of several platforms it names the list, of which one was pushed.
published() { docker buildx imagetools inspect "$1" --format '{{.Manifest.Digest}}'; }

case "${1:-}" in
  build)
    docker tag "$IMAGE:$VERSION" "$mine"
    # What this push says it sent. A name alone could be moved in between.
    digest=$(docker push "$mine" | tee /dev/stderr | sed -n 's/^.*: digest: \(sha256:[0-9a-f]*\) size: .*$/\1/p')
    [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "no digest after the push: $digest" >&2; exit 1; }
    now=$(published "$mine")
    [ "$now" = "$digest" ] || { echo "$mine is $now now, not the $digest pushed" >&2; exit 1; }
    echo "$digest"
    ;;
  version)
    : "${DIGEST:?the digest of this run is missing}"
    # Only a clear "there is none" lets it go on. The package exists by now,
    # so "denied" or a timeout is a failure and not a missing version.
    if answer=$(docker manifest inspect ${INSECURE:+--insecure} "$IMAGE:$VERSION" 2>&1); then
      # The same run again, after `latest` failed: go on to that.
      out=$(published "$IMAGE:$VERSION")
      if [ "$out" = "$DIGEST" ]; then
        echo "$IMAGE:$VERSION is out already, and is this very image"; exit 0
      fi
      echo "$IMAGE:$VERSION is already out, and a version never changes" >&2; exit 1
    fi
    case "$answer" in
      *"manifest unknown"* | *"no such manifest"*) ;;
      *) echo "can't tell whether $IMAGE:$VERSION is out: $answer" >&2; exit 1 ;;
    esac
    docker push "$IMAGE:$VERSION"
    ;;
  latest)
    [ -n "$NEWEST" ] || { echo "can't tell which release is the newest" >&2; exit 1; }
    if [ "$NEWEST" = "v$VERSION" ]; then
      docker tag "$IMAGE:$VERSION" "$IMAGE:latest"
      docker push "$IMAGE:latest"
    else
      echo "latest stays where it is: the newest release is $NEWEST"
    fi
    ;;
  *) echo "usage: publish.sh build|version|latest" >&2; exit 2 ;;
esac
