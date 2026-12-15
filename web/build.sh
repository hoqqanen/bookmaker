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

rm -rf dist
cp -R site dist
for module in pdf typeset; do
  "$bindgen" --target web --no-typescript --remove-name-section --out-dir dist/wasm --out-name "$module" \
    "target/wasm32-unknown-unknown/release/bookmaker_$module.wasm"
done
du -h dist/wasm/*.wasm
echo "Built dist/. Try it: python3 -m http.server -d dist 8000"
