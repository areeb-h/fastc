#!/bin/sh
set -eu
case "$(uname -s):$(uname -m)" in
 Linux:x86_64) platform=linux-x86_64 ;;
 *) echo "No qualified binary for this platform yet." >&2; exit 1 ;;
esac
version=${FASTC_VERSION:-}
case "$version" in v[0-9]*) ;; *) echo "Set FASTC_VERSION to a published release tag (v0.2.11, for example)." >&2; exit 1 ;; esac
case "$version" in *[!a-zA-Z0-9.-]*) exit 1 ;; esac
base="https://github.com/areeb-h/fastc/releases/download/$version"
asset="fastc-$platform.tar.gz"
tmp=$(mktemp -d)
trap 'cd /; rm -rf "$tmp"' EXIT HUP INT TERM
cd "$tmp"
curl -fLsS --proto '=https' "$base/$asset" -o "$asset"
curl -fLsS --proto '=https' "$base/$asset.sha256" -o "$asset.sha256"
# Compare the digest itself: `sha256sum -c` would check whatever file the
# checksum line names.
expected=$(cut -d' ' -f1 "$asset.sha256")
actual=$(sha256sum "$asset" | cut -d' ' -f1)
case "$expected" in *[!0-9a-f]*|"") echo "The checksum file is malformed." >&2; exit 1 ;; esac
[ "${#expected}" -eq 64 ] && [ "$expected" = "$actual" ] || { echo "$asset doesn't match its checksum." >&2; exit 1; }
# The checksum comes from the same place as the archive. FASTC_VERIFY=attestation
# also checks the build's GitHub attestation (releases after v0.2.7), which
# needs the GitHub CLI signed in; any failure stops the install.
case "${FASTC_VERIFY:-}" in
 "") ;;
 attestation)
  command -v gh >/dev/null 2>&1 || { echo "FASTC_VERIFY=attestation needs the GitHub CLI (gh)." >&2; exit 1; }
  # `gh attestation` is public from GitHub CLI 2.49.0; a gh that can't run it
  # is reported as such, not as an archive without a valid attestation.
  gh attestation verify --help >/dev/null 2>&1 || { echo "FASTC_VERIFY=attestation needs \`gh attestation\`, which this GitHub CLI ($(gh --version 2>/dev/null | head -n 1)) couldn't run: \`gh attestation\` arrived in 2.49.0, so upgrade an older gh." >&2; exit 1; }
  gh attestation verify "$asset" --repo areeb-h/fastc >/dev/null || { echo "$asset has no valid attestation from areeb-h/fastc." >&2; exit 1; }
  echo "Verified the attestation of $asset" ;;
 *) echo "FASTC_VERIFY is empty or \`attestation\`." >&2; exit 1 ;;
esac
tar -xzf "$asset" fastc
dest=${FASTC_BIN_DIR:-"$HOME/.local/bin"}
mkdir -p "$dest"
stage=$(mktemp "$dest/.fastc.XXXXXX")
trap 'cd /; rm -rf "$tmp"; rm -f "$stage"' EXIT HUP INT TERM
install -m 755 fastc "$stage"
"$stage" --help >/dev/null
mv -f "$stage" "$dest/fastc"
echo "Installed $dest/fastc"
# A fastc found first on PATH that isn't this one (an older release, or a
# `cargo install` in ~/.cargo/bin) would run instead of it.
first=$(command -v fastc 2>/dev/null || true)
if [ -n "$first" ] && [ "$first" != "$dest/fastc" ]; then
 echo ""
 echo "Warning: $first comes first on your PATH, so \`fastc\` runs it, not $dest/fastc:"
 echo "  (installed: $("$dest/fastc" --version))"
 case "$first" in
  "$HOME/.cargo/bin/fastc") echo "Remove it with: cargo uninstall fastc" ;;
  *) echo "Remove it, or put $dest before its directory on PATH." ;;
 esac
 echo "Or call this one by its full path: $dest/fastc --help"
fi
case ":${PATH:-}:" in
 *":$dest:"*) [ "$first" = "$dest/fastc" ] && echo "fastc is on your PATH: run fastc --help" ;;
 *)
  echo ""
  echo "$dest is not on your PATH yet. For this shell, run:"
  echo ""
  echo "  export PATH=\"$dest:\$PATH\""
  echo ""
  case "${SHELL:-}" in
   */zsh) rc="$HOME/.zshrc" ;;
   */bash) rc="$HOME/.bashrc" ;;
   *) rc="$HOME/.profile" ;;
  esac
  echo "To keep it for new shells, add that line to $rc:"
  echo ""
  echo "  echo 'export PATH=\"$dest:\$PATH\"' >> $rc"
  echo ""
  echo "Or call it by its full path: $dest/fastc --help"
  ;;
esac
if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1; then
 echo ""
 echo "No C compiler found. fastc needs GCC or Clang to build programs: sudo apt install gcc"
fi
# The VS Code extension is attached to the same release (releases after v0.2.10).
# Nothing is fetched or installed for it here: the commands are printed for
# the user to run, checking the download against its digest as above.
# One command, so a failed download stops it, and the digest must be 64
# hex digits, so two missing files can't compare equal.
numbers=${version#v}; numbers=${numbers%%-*}
major=${numbers%%.*}; rest=${numbers#*.}; minor=${rest%%.*}; patch=${rest#*.}; patch=${patch%%.*}
case "$major$minor$patch" in ''|*[!0-9]*) has_vsix=false ;; *)
 if [ "$major" -gt 0 ] || [ "$minor" -gt 2 ] || { [ "$minor" -eq 2 ] && [ "$patch" -gt 10 ]; }; then has_vsix=true; else has_vsix=false; fi ;;
esac
if [ "$has_vsix" = true ] && command -v code >/dev/null 2>&1; then
 echo ""
 echo "VS Code is installed. To add the Fastc extension from this release, run:"
 echo ""
 cat <<EOF
  curl -fLsS --proto '=https' -O $base/fastc-language.vsix -O $base/fastc-language.vsix.sha256 \\
    && d=\$(cut -d' ' -f1 fastc-language.vsix.sha256) && printf '%s\\n' "\$d" | grep -Eqx '[0-9a-f]{64}' \\
    && [ "\$(sha256sum fastc-language.vsix | cut -d' ' -f1)" = "\$d" ] && code --install-extension fastc-language.vsix
EOF
 if grep -qi microsoft /proc/version 2>/dev/null; then
  echo ""
  echo "From WSL, \`code\` installs it on VS Code's WSL side, where it finds $dest/fastc."
 fi
fi
