#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null; then
 curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
root="$(cd ../.. && pwd)"
cargo build --manifest-path "$root/Cargo.toml" --release --locked
mkdir -p native public
"$root/target/release/fastc" build probe.fc -o native/probe
test "$(native/probe)" = "Fastc native execution"
cp ../index.html public/index.html
cp dashboard.css public/dashboard.css
"$root/target/release/fastc" build app.fc -o native/app
printf '%s' '{"method":"GET","path":"/api/app"}' | native/app | grep -F 'Rendered by Fastc'
"$root/target/release/fastc" build html_test.fc -o native/html_test
test "$(native/html_test)" = "HTML H1 checks passed"
rm native/html_test
