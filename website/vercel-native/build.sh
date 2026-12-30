#!/usr/bin/env bash
# Builds the Fastc native UI lab for Vercel:
#   1. the compiler, from this repository (locked dependencies);
#   2. the class inventory of the views, then Tailwind (pinned in
#      package-lock.json with integrity hashes) over exactly that inventory;
#   3. content-hashed CSS, the compiler-generated enhancement script and
#      the WebAssembly build of the client view, plus the ui_assets module
#      that gives the app their URLs;
#   4. the home page's live editor, built from website/play;
#   5. the native app, verified before it is published.
set -Eeuo pipefail
trap 'echo "Fastc lab build failed at line $LINENO: $BASH_COMMAND" >&2' ERR
export PATH="$HOME/.cargo/bin:$PATH"
root="$(cd ../.. && pwd)"
rm -rf .fastc
mkdir -p .fastc
# Rust with the WebAssembly target the home page's editor needs: a pinned one
# when the machine has none.
if ! { command -v rustup >/dev/null && rustup target add wasm32-unknown-unknown; }; then
 curl -fsSLo .fastc/rustup-init https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init
 echo '20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  .fastc/rustup-init' | sha256sum -c -
 chmod +x .fastc/rustup-init
 export RUSTUP_HOME="$PWD/.fastc/rustup" CARGO_HOME="$PWD/.fastc/cargo"
 .fastc/rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.97.0 --target wasm32-unknown-unknown
 export PATH="$CARGO_HOME/bin:$PATH"
fi
cargo build --manifest-path "$root/Cargo.toml" --release --locked
fastc="$root/target/release/fastc"
rm -rf native public
mkdir -p native public
"$fastc" build probe.fc -o native/probe
test "$(native/probe)" = "Fastc native execution"
cp ../index.html ../brand.html ../versions.html ../site.css ../site.js ../home.css ../home.js ../home-data.js ../brand.js public/
cp -R ../fonts public/fonts
# The home page's live editor: the compiler's checker as WebAssembly.
(cd ../play && CARGO_TARGET_DIR="$OLDPWD/.fastc/play" cargo build --quiet --locked --profile web --lib --target wasm32-unknown-unknown)
cp .fastc/play/wasm32-unknown-unknown/web/fastc_play.wasm public/fastc-play.wasm
# Its memory limit comes from ../play/.cargo/config.toml, which cargo drops
# without a word when RUSTFLAGS is set.
node check-memory.js public/fastc-play.wasm
for page in index.html brand.html versions.html site.css site.js home.css home.js home-data.js brand.js fastc-play.wasm fonts/geist.woff2; do
 test -s "public/$page"
done
# Use fingerprinted filenames, not query strings, for immutable caching.
# Retain the unhashed aliases for older pages, but require revalidation.
css_v="$(sha256sum public/site.css | cut -c1-12)"
js_v="$(sha256sum public/site.js | cut -c1-12)"
css_asset="site.$css_v.css"
js_asset="site.$js_v.js"
cp public/site.css "public/$css_asset"
cp public/site.js "public/$js_asset"
for page in public/versions.html; do
 sed -i -e "s#href=\"site.css\"#href=\"$css_asset\"#" -e "s#src=\"site.js\"#src=\"$js_asset\"#" "$page"
 grep -qF "href=\"$css_asset\"" "$page"
 grep -qF "src=\"$js_asset\"" "$page"
 ! grep -qE '(href="site\.css"|src="site\.js")' "$page" || exit 1
done
test "$(sha256sum "public/$css_asset" | cut -c1-12)" = "$css_v"
test "$(sha256sum "public/$js_asset" | cut -c1-12)" = "$js_v"
grep -q 'id="v0-2-7"' public/versions.html
# The same for the home page's files: every name in a page or script becomes
# the fingerprinted one, the script last because it names the others.
for file in fastc-play.wasm home-data.js home.css brand.js home.js; do
 v="$(sha256sum "public/$file" | cut -c1-12)"
 hashed="${file%.*}.$v.${file##*.}"
 cp "public/$file" "public/$hashed"
 sed -i -e "s#\([\"']\)$file\([\"']\)#\1$hashed\2#g" public/index.html public/brand.html public/home.js
done
grep -qE 'src="home\.[0-9a-f]{12}\.js"' public/index.html
grep -qE "fetch\('fastc-play\.[0-9a-f]{12}\.wasm'\)" public/home.*.js
# Machine-readable entry points for AI agents and crawlers. The
# release-pinned files come from website/agent-resources.sh.
cp "$root/llms.txt" public/llms.txt
cp ../agent-guide.md ../capabilities.json ../llms-full.txt ../robots.txt ../sitemap.xml public/
python3 -m json.tool public/capabilities.json >/dev/null
for resource in llms.txt agent-guide.md capabilities.json llms-full.txt robots.txt sitemap.xml; do
 test -s "public/$resource"
done
grep -q 'v0.3.3' public/agent-guide.md
# Every local resource llms.txt names must be published.
for resource in $(grep -oE 'fastc-native-lab\.vercel\.app/[A-Za-z0-9._-]+\.(txt|md|json)' public/llms.txt | sed 's#.*/##' | sort -u); do
 test -s "public/$resource"
done

# The documentation (website/docs, built by website/docs/_source/build.py
# and committed): every version's pages, without the generator's sources.
cp -R ../docs public/docs
rm -rf public/docs/_source
for page in index.html latest/index.html versions.json v0.3.3/index.html v0.3.3/search-index.js next/index.html next/search-index.js; do
 test -s "public/docs/$page"
done
# Every page the home page's search opens is there.
python3 - <<'PY'
import json, pathlib, sys
data = json.loads(pathlib.Path('../home-data.js').read_text().split('const DATA=', 1)[1].rstrip().rstrip(';'))
gone = [u for u, *_ in data['docs'] if not pathlib.Path(f'public/docs/v0.3.3/{u}.html').is_file()]
sys.exit(f'the search opens pages that are not there: {gone}' if gone or not data['docs'] else 0)
PY

# Styles: views -> class inventory -> Tailwind; ordinary CSS stays separate.
"$fastc" ui classes views.fc -o .fastc/classes.txt
if [ ! -x node_modules/.bin/tailwindcss ]; then
 npm ci --ignore-scripts --no-audit --no-fund
fi
node_modules/.bin/tailwindcss -i app.css -o .fastc/tailwind.css --minify
# Client views run in the browser as WebAssembly, built from the same C
# with a wasm32 C compiler and linker: clang and wasm-ld when present,
# else zig's (pinned by hash, from PyPI).
wasm_probe="$(mktemp -d)"
printf 'int fc_probe(void){return 1;}\n' > "$wasm_probe/p.c"
if ! { clang --target=wasm32 -c "$wasm_probe/p.c" -o "$wasm_probe/p.o" && wasm-ld --no-entry --export=fc_probe "$wasm_probe/p.o" -o "$wasm_probe/p.wasm"; } 2>/dev/null; then
 printf 'ziglang==0.13.0 --hash=sha256:3ce0c9f16547e5d61b32e0d226926e9a2552ef4b91fccf7ab5ea1a623a77824b\n' > .fastc/zig-requirements.txt
 python3 -m pip install --quiet --disable-pip-version-check --no-deps --require-hashes --only-binary :all: --target .fastc/zig -r .fastc/zig-requirements.txt
 printf '#!/usr/bin/env bash\nexec env PYTHONPATH="%s" python3 -m ziglang cc -target wasm32-freestanding "$@"\n' "$PWD/.fastc/zig" > .fastc/wasm-cc
 printf '#!/usr/bin/env bash\nexec env PYTHONPATH="%s" python3 -m ziglang wasm-ld "$@"\n' "$PWD/.fastc/zig" > .fastc/wasm-ld
 chmod +x .fastc/wasm-cc .fastc/wasm-ld
 export FASTC_WASM_CC="$PWD/.fastc/wasm-cc" FASTC_WASM_LD="$PWD/.fastc/wasm-ld"
fi
rm -rf "$wasm_probe"
"$fastc" ui assets --out-dir public/assets --url-prefix /assets/ --module ui_assets.fc \
 --client views.fc --css .fastc/tailwind.css --css dashboard.css
"$fastc" ui facts views.fc > public/ui-facts.json

"$fastc" build app.fc -o native/app
out="$(printf '%s' '{"method":"GET","path":"/api/app"}' | native/app)"
grep -qF 'One language. Native execution.' <<<"$out"
grep -qF 'Typed JSON decoding' <<<"$out"
grep -qF 'Release status' <<<"$out"
grep -qF 'data-fc-view=\"SavingsPlanner\"' <<<"$out"
grep -qF '/assets/fastc-ui.' <<<"$out"
grep -qF 'data-fc-client=\"BillSplitter\"' <<<"$out"
ls public/assets/fastc-ui.*.wasm >/dev/null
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
