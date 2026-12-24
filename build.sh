#!/usr/bin/env bash
# Build the plugin into a ready-to-install WASM component under dist/.
#
# Requires Python 3, Cargo and the wasm32-wasip2 Rust standard library.
set -euo pipefail
cd "$(dirname "$0")"

echo "==> Building (release, wasm32-wasip2)…"
cargo build --locked --release --target wasm32-wasip2

# The cdylib produces exactly one .wasm; find it regardless of the crate name.
artifact="target/wasm32-wasip2/release/ferrofin_enhanced.wasm"
mkdir -p dist
name="$(basename "$artifact")"
cp "$artifact" "dist/$name"

echo
echo "✅ Built dist/$name  ($(du -h "dist/$name" | cut -f1))"
echo
echo "Install it:"
echo "  1. Copy dist/$name into your Ferrofin data dir's plugins/ folder:"
echo "       cp dist/$name {ferrofin_data_dir}/plugins/"
echo "  2. Restart the Ferrofin server."
echo "  3. Enable the plugin in the dashboard (Dashboard → Plugins)."
