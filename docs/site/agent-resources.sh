#!/usr/bin/env bash
# Makes the release-pinned AI agent resources that z27.dev serves, in target/site/:
#   agent-guide.md     install header + what the release's `fastc agent` prints
#   capabilities.json  the release's `fastc capabilities --json`
#   llms-full.txt      agent-guide.md + capabilities + std/README.md at the tag
# Every file comes from the published binary (checksum verified) or the
# release tag, never from the development branch, so agents read exactly
# what the compiler they install will accept.
#
# Usage: docs/site/agent-resources.sh
# Environment: FASTC_VERSION (default v0.3.4).
set -Eeuo pipefail
version="${FASTC_VERSION:-v0.3.4}"
here="$(cd "$(dirname "$0")" && pwd)"
repo="areeb-h/fastc"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

out="$here/../../target/site"
mkdir -p "$out"

base="https://github.com/$repo/releases/download/$version"
curl -fsSL "$base/fastc-linux-x86_64.tar.gz" -o "$work/fastc.tar.gz"
curl -fsSL "$base/fastc-linux-x86_64.tar.gz.sha256" -o "$work/fastc.sha256"
expected="$(cut -d' ' -f1 "$work/fastc.sha256")"
actual="$(sha256sum "$work/fastc.tar.gz" | cut -d' ' -f1)"
if [ "$expected" != "$actual" ]; then
  echo "checksum mismatch for $version: expected $expected, got $actual" >&2
  exit 1
fi
mkdir -p "$work/bin"
tar xzf "$work/fastc.tar.gz" -C "$work/bin"
fastc="$work/bin/fastc"

revision="$(git -C "$here" rev-parse --verify -q "$version^{commit}" \
  || curl -fsSL "https://api.github.com/repos/$repo/commits/$version" | python3 -c 'import json,sys;print(json.load(sys.stdin)["sha"])')"
std_readme="$(curl -fsSL "https://raw.githubusercontent.com/$repo/$version/std/README.md")"

{
  cat <<EOF
# Fastc release onboarding

Release: $version. Source revision: $revision.

Ubuntu 24.04 x86-64, GCC or Clang required. The installer can be read at https://z27.dev/install:

\`\`\`sh
curl -fsSL https://z27.dev/install | sh -s -- --no-path
export PATH="\$HOME/.local/bin:\$PATH"
fastc --help
fastc capabilities --json
\`\`\`

The \`export\` line lasts for the current shell only. \`--no-path\` leaves the shell profile alone; \`--yes\` adds the line to it. The script installs the version z27.dev is about and refuses an archive with another SHA-256.

Create main.fc:

\`\`\`fastc
fn main() { print("Hello, Fastc!") }
\`\`\`

Run \`fastc check main.fc --json-v1\`, \`fastc run main.fc\`, then \`fastc build main.fc -o hello\`. Expected output: Hello, Fastc!

The following reference is copied from the release tag. Compiler diagnostics are authoritative; experimental features are not stable promises. Clean-machine installer testing remains pending.

EOF
  "$fastc" agent
} > "$out/agent-guide.md"

"$fastc" capabilities --json > "$out/capabilities.json"

{
  cat "$out/agent-guide.md"
  printf '\n\n# Machine-readable capabilities\n\n'
  cat "$out/capabilities.json"
  printf '\n\n# Standard library reference\n\n'
  printf '%s\n' "$std_readme"
} > "$out/llms-full.txt"

# The hello world above must still compile with this release.
printf 'fn main() { print("Hello, Fastc!") }\n' > "$work/main.fc"
test "$("$fastc" run "$work/main.fc")" = "Hello, Fastc!"
echo "agent resources of $version are in target/site"
