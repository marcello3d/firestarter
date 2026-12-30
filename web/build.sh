#!/bin/sh
# Builds the site into dist/. Needs: rustup target add wasm32-unknown-unknown
set -e
cd "$(dirname "$0")"
python3 -I tools/convert.py ../data assets
cargo build --release --target wasm32-unknown-unknown
mkdir -p dist/assets
cp index.html main.js social.png dist/
cp assets/siren.wav assets/fire.wav dist/assets/
cp target/wasm32-unknown-unknown/release/firestarter.wasm dist/
