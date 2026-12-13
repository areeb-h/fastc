#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null; then
 curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
git clone https://github.com/areeb-h/fastc.git /tmp/fastc-build
git -C /tmp/fastc-build checkout ad39901
cargo build --manifest-path /tmp/fastc-build/Cargo.toml --release --locked
mkdir -p native public
/tmp/fastc-build/target/release/fastc build probe.fc -o native/probe
test "$(native/probe)" = "Fastc native execution"
cp index.html public/index.html
