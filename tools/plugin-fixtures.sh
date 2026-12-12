#!/usr/bin/env bash
# Rebuilds the plugin SDK examples as components into the fixtures the host tests embed.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sdk="$root/src/open-shen-plugin-sdk"
export CARGO_TARGET_DIR="$root/target/plugin-fixtures"

wizer=false
case "${1:-}" in
    "") ;;
    --wizer) wizer=true ;;
    *) echo "usage: $0 [--wizer]" >&2; exit 2 ;;
esac
if $wizer && ! command -v wasmtime > /dev/null; then
    echo "--wizer needs wasmtime: cargo install wasmtime-cli --version 51.0.1 --locked" >&2
    exit 1
fi

# The standalone wizer only takes core modules; `wasmtime wizer` takes components too.
preinit() {
    local example="$1" wasm="$2"
    local init_func
    init_func="$(tr -d '[:space:]' < "$example/wizer.init")"
    wasmtime wizer --init-func "$init_func" -o "$wasm.init" "$wasm"
    mv "$wasm.init" "$wasm"
}

for example in "$sdk"/examples/*/; do
    name="$(basename "$example")"
    (cd "$example" && cargo build --release --target wasm32-wasip2)
    cp "$CARGO_TARGET_DIR/wasm32-wasip2/release/$name.wasm" "$sdk/fixtures/$name.wasm"
    if $wizer && [[ -f "$example/wizer.init" ]]; then
        preinit "$example" "$sdk/fixtures/$name.wasm"
    fi
    echo "$name.wasm: $(wc -c < "$sdk/fixtures/$name.wasm") bytes"
done
