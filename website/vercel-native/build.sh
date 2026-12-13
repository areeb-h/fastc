#!/usr/bin/env bash
# Builds the Fastc native UI lab for Vercel:
#   1. the compiler, from this repository (locked dependencies);
#   2. the class inventory of the views, then Tailwind (pinned in
#      package-lock.json with integrity hashes) over exactly that inventory;
#   3. content-hashed CSS and the compiler-generated enhancement script,
#      plus the ui_assets module that gives the app their URLs;
#   4. the native app, verified before it is published.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null; then
 curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
root="$(cd ../.. && pwd)"
cargo build --manifest-path "$root/Cargo.toml" --release --locked
fastc="$root/target/release/fastc"
rm -rf native public .fastc
mkdir -p native public .fastc
"$fastc" build probe.fc -o native/probe
test "$(native/probe)" = "Fastc native execution"
cp ../index.html public/index.html

# Styles: views -> class inventory -> Tailwind; ordinary CSS stays separate.
"$fastc" ui classes views.fc -o .fastc/classes.txt
if [ ! -x node_modules/.bin/tailwindcss ]; then
 npm ci --ignore-scripts --no-audit --no-fund
fi
node_modules/.bin/tailwindcss -i app.css -o .fastc/tailwind.css --minify
"$fastc" ui assets --out-dir public/assets --url-prefix /assets/ --module ui_assets.fc \
 --client views.fc --css .fastc/tailwind.css --css dashboard.css
"$fastc" ui facts views.fc > public/ui-facts.json

"$fastc" build app.fc -o native/app
out="$(printf '%s' '{"method":"GET","path":"/api/app"}' | native/app)"
grep -qF 'Rendered by Fastc' <<<"$out"
grep -qF 'data-fc-view=\"SavingsPlanner\"' <<<"$out"
grep -qF '/assets/fastc-ui.' <<<"$out"
# An interaction is answered natively: state from the query, the handler
# run, then a redirect to the settled state without the event.
out="$(printf '%s' '{"method":"GET","path":"/api/app","query":"SavingsPlanner.deposit=1500&SavingsPlanner.months=12&fc-event=SavingsPlanner.h1"}' | native/app)"
grep -qF '"status":303' <<<"$out"
grep -qF 'SavingsPlanner.deposit=2000&SavingsPlanner.months=12' <<<"$out"
grep -qF '#fc-SavingsPlanner' <<<"$out"
out="$(printf '%s' '{"method":"GET","path":"/api/app","query":"AccountsPanel.query=business"}' | native/app)"
grep -qF '1 of 3' <<<"$out"
"$fastc" build html_test.fc -o native/html_test
test "$(native/html_test)" = "HTML H1 checks passed"
rm native/html_test
