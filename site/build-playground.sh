#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo rustc --locked --release --target wasm32-unknown-unknown -p perk-compiler --features playground --crate-type cdylib -- -C strip=symbols
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/perk_compiler.wasm" site/public/playground.wasm
