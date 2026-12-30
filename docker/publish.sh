#!/bin/bash
# Publishes a finished image in three steps, for .github/workflows/image.yml.
#
#   publish.sh build     pushes it under the run's own name, prints its digest
#   publish.sh version   gives it its version, once and for good
#   publish.sh latest    moves `latest`, if this is the newest release
#
# The version comes after the attestation, which is made between the first two:
# a run that breaks off leaves no version behind, and can be repeated.
# IMAGE, VERSION and RUN are set by the workflow; NEWEST only for `latest`.
# INSECURE=1 asks a registry without TLS, for trying this out on one machine.
set -euo pipefail

mine=$IMAGE:build-$RUN

case "${1:-}" in
  build)
    docker tag "$IMAGE:$VERSION" "$mine"
    docker push "$mine" >&2
    digest=$(docker inspect "$mine" --format '{{range .RepoDigests}}{{println .}}{{end}}' | sed -n "s|^$IMAGE@||p" | sort -u)
    [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "no single digest after the push: $digest" >&2; exit 1; }
    echo "$digest"
    ;;
  version)
    # Only a clear "there is none" lets it go on. The package exists by now,
    # so "denied" or a timeout is a failure and not a missing version.
    if answer=$(docker manifest inspect ${INSECURE:+--insecure} "$IMAGE:$VERSION" 2>&1); then
      echo "$IMAGE:$VERSION is already out, and a version never changes" >&2; exit 1
    fi
    case "$answer" in
      *"manifest unknown"* | *"no such manifest"*) ;;
      *) echo "can't tell whether $IMAGE:$VERSION is out: $answer" >&2; exit 1 ;;
    esac
    docker push "$IMAGE:$VERSION"
    ;;
  latest)
    if [ "$NEWEST" = "v$VERSION" ]; then
      docker tag "$IMAGE:$VERSION" "$IMAGE:latest"
      docker push "$IMAGE:latest"
    else
      echo "latest stays where it is: the newest release is $NEWEST"
    fi
    ;;
  *) echo "usage: publish.sh build|version|latest" >&2; exit 2 ;;
esac
