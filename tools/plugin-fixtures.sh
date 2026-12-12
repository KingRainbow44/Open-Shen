#!/usr/bin/env bash
# Rebuilds the plugin SDK examples, or the ones named, as components into the test fixtures.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sdk="$root/src/open-shen-plugin-sdk"
export CARGO_TARGET_DIR="$root/target/plugin-fixtures"

# The guest-language toolchains; the .NET ones are pinned in guests/dotnet/OpenShen.Plugins.targets.
jco="@bytecodealliance/jco@1.43.0"
# 0.26.0 panics on duplicate items while linking this WIT.
componentize_py="componentize-py@0.25.0"
# C: the wasi-sdk the .NET build also downloads.
wit_bindgen="${WIT_BINDGEN:-wit-bindgen}"
wit_bindgen_version="0.64.1"
wasi_sdk="${WASI_SDK:-$HOME/.wasi-sdk/wasi-sdk-29.0}"
wasi_sdk_version="29.0"

wizer=false
names=()
for arg in "$@"; do
    case "$arg" in
        --wizer) wizer=true ;;
        -*) echo "usage: $0 [--wizer] [example...]" >&2; exit 2 ;;
        *) names+=("$arg") ;;
    esac
done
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

# Builds one example by the language its files show, into the fixture `$2`.
component() {
    local example="$1" out="$2" name
    name="$(basename "$example")"
    cd "$example"
    if [[ -f Cargo.toml ]]; then
        cargo build --release --target wasm32-wasip2
        cp "$CARGO_TARGET_DIR/wasm32-wasip2/release/$name.wasm" "$out"
    elif [[ -f package.json ]]; then
        bun install --frozen-lockfile
        # The bundler hides async, so only the types catch an async `onCheck`.
        bunx tsc --noEmit
        bunx "$jco" componentize plugin.ts --wit "$sdk/wit" --world-name plugin -o "$out"
    elif [[ -f app.py ]]; then
        uvx "$componentize_py" -d "$sdk/wit" -w plugin componentize app \
            -p . -p "$sdk/guests/python" -o "$out"
    elif [[ -f "$name.csproj" ]]; then
        dotnet build -c Release
        cp "bin/Release/net10.0/wasi-wasm/native/$name.wasm" "$out"
    elif compgen -G "*.c" > /dev/null; then
        if [[ "$("$wit_bindgen" --version)" != "wit-bindgen-cli $wit_bindgen_version" ]] \
            || [[ "$(head -n 1 "$wasi_sdk/VERSION")" != "$wasi_sdk_version" ]]; then
            echo "$name: needs wit-bindgen $wit_bindgen_version and wasi-sdk $wasi_sdk_version" >&2
            exit 1
        fi
        local bindings="$CARGO_TARGET_DIR/c/$name"
        mkdir -p "$bindings"
        "$wit_bindgen" c "$sdk/wit" --world plugin --out-dir "$bindings"
        "$wasi_sdk/bin/clang" --target=wasm32-wasip2 -O2 -mexec-model=reactor -I "$bindings" \
            ./*.c "$bindings/plugin.c" "$bindings/plugin_component_type.o" -o "$out"
    else
        echo "$name: no Cargo.toml, package.json, app.py, $name.csproj or C source" >&2
        exit 1
    fi
}

if [[ ${#names[@]} -eq 0 ]]; then
    for example in "$sdk"/examples/*/; do
        names+=("$(basename "$example")")
    done
fi

for name in "${names[@]}"; do
    example="$sdk/examples/$name"
    (component "$example" "$sdk/fixtures/$name.wasm")
    if $wizer && [[ -f "$example/wizer.init" ]]; then
        preinit "$example" "$sdk/fixtures/$name.wasm"
    fi
    echo "$name.wasm: $(wc -c < "$sdk/fixtures/$name.wasm") bytes"
done
