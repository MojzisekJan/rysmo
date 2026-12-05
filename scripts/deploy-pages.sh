#!/usr/bin/env bash
# Publish the site, manual and production eframe web build to the gh-pages branch.
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/build-eframe-web.sh web-release
dist=target/eframe-web
[[ -f $dist/index.html ]] || { echo "The eframe web build did not produce $dist/index.html." >&2; exit 1; }
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cp site/index.html site/site.css site/theme.js "$out/"
python3 scripts/build-manual.py "$out/manual"
cp docs/screenshot.png "$out/"
cp crates/rysmo_app/brand/logo.svg crates/rysmo_app/brand/favicon.svg "$out/"
cp -R "$dist" "$out/editor"
touch "$out/.nojekyll"
remote=$(git remote get-url origin)
git -C "$out" init -q -b gh-pages
git -C "$out" add -A
git -C "$out" commit -q -m "Publish $(git rev-parse --short HEAD)"
git -C "$out" push -q -f "$remote" gh-pages
echo "Published to gh-pages."
