#!/usr/bin/env bash
# Build the app and copy it to ../docs, which GitHub Pages serves from main.
set -euo pipefail
cd "$(dirname "$0")"
./build.sh
rm -rf ../docs
cp -R dist ../docs
touch ../docs/.nojekyll  # serve files as-is, no Jekyll processing
echo "Updated docs/. Commit and push it to publish."
