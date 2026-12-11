#!/usr/bin/env bash
# Rebuilds the plugin SDK examples as components into the fixtures the host tests embed.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sdk="$root/src/open-shen-plugin-sdk"
export CARGO_TARGET_DIR="$root/target/plugin-fixtures"

for example in "$sdk"/examples/*/; do
    name="$(basename "$example")"
    bq run -C "$example" -- cargo build --release --target wasm32-wasip2
    cp "$CARGO_TARGET_DIR/wasm32-wasip2/release/$name.wasm" "$sdk/fixtures/$name.wasm"
    echo "$name.wasm: $(stat -c %s "$sdk/fixtures/$name.wasm") bytes"
done
