#!/bin/sh
set -eu
case "$(uname -s):$(uname -m)" in
 Linux:x86_64) platform=linux-x86_64 ;;
 *) echo "No qualified binary for this platform yet." >&2; exit 1 ;;
esac
version=${FASTC_VERSION:-}
case "$version" in v[0-9]*) ;; *) echo "Set FASTC_VERSION to a published release tag (v0.1.0-preview.1, for example)." >&2; exit 1 ;; esac
case "$version" in *[!a-zA-Z0-9.-]*) exit 1 ;; esac
base="https://github.com/areeb-h/fastc/releases/download/$version"
asset="fastc-$platform.tar.gz"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
cd "$tmp"
curl -fLsS --proto '=https' "$base/$asset" -o "$asset"
curl -fLsS --proto '=https' "$base/$asset.sha256" -o "$asset.sha256"
sha256sum -c "$asset.sha256"
tar -xzf "$asset" fastc
dest=${FASTC_BIN_DIR:-"$HOME/.local/bin"}
mkdir -p "$dest"
stage=$(mktemp "$dest/.fastc.XXXXXX")
trap 'rm -rf "$tmp"; rm -f "$stage"' EXIT HUP INT TERM
install -m 755 fastc "$stage"
"$stage" --help >/dev/null
mv -f "$stage" "$dest/fastc"
echo "Installed $dest/fastc"
echo "Ensure $dest is on PATH. Native builds require cc (GCC or Clang)."
