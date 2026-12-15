#!/usr/bin/env bash
# Build the web app into dist/, a folder any static file host can serve.
set -euo pipefail
cd "$(dirname "$0")"

version=$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' Cargo.toml)
bindgen=.tools/bin/wasm-bindgen
if [ "$("$bindgen" --version 2>/dev/null)" != "wasm-bindgen $version" ]; then
  cargo install wasm-bindgen-cli --version "$version" --locked --root .tools
fi

./fetch-fonts.sh
cargo build --release --target wasm32-unknown-unknown -p bookmaker-pdf -p bookmaker-typeset

# Scripts, styles and WebAssembly go in a folder named by their content hash,
# so a new release has new URLs: browsers can't mix it with cached files from
# the last one. The page and the fonts keep fixed paths.
stage=$(mktemp -d)
cp -R site/js site/style.css "$stage/"
for module in pdf typeset; do
  "$bindgen" --target web --no-typescript --remove-name-section --out-dir "$stage/wasm" --out-name "$module" \
    "target/wasm32-unknown-unknown/release/bookmaker_$module.wasm"
done
sed -i '' 's|url(fonts/|url(../../fonts/|' "$stage/style.css"
hash=$(cd "$stage" && find . -type f | LC_ALL=C sort | xargs shasum -a 256 | shasum -a 256 | cut -c1-8)
version="$hash · $(date -u '+%Y-%m-%d %H:%M') UTC"

rm -rf dist
mkdir -p dist/v
cp -R site/fonts dist/fonts
mv "$stage" "dist/v/$hash"
sed -e "s|href=\"style.css\"|href=\"v/$hash/style.css\"|" \
    -e "s|src=\"js/app.js\"|src=\"v/$hash/js/app.js\"|" \
    -e "s|<meta charset=\"utf-8\">|&\\
<meta name=\"version\" content=\"$version\">|" \
    site/index.html > dist/index.html
grep -q "v/$hash/js/app.js" dist/index.html && grep -q 'name="version"' dist/index.html
du -h dist/v/$hash/wasm/*.wasm
echo "Built dist/, version $version. Try it: python3 -m http.server -d dist 8000"
