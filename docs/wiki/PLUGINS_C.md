# Plugins in C

A C plugin is compiled against bindings that `wit-bindgen` generates from the plugin WIT. There is
no guest package for C; the plugin implements the `exports_plugin_*` functions of the generated
`plugin.h` itself.

## Requirements

- wasi-sdk 29, whose `clang` builds `wasm32-wasip2` components. The C# build also downloads it
  into `~/.wasi-sdk`.
- `wit-bindgen-cli` 0.64.1.

## Writing a plugin

- The plugin implements every export of `plugin.h`. An export frees the arguments it receives with
  the generated `*_free` functions.
- A value an export returns is freed by the host after the call. Its strings are copied with
  `plugin_string_dup`; a string passed to an import may point to a literal with
  `plugin_string_set`.
- An import that can fail returns `false` and writes the WIT error to its last argument.
- A host call that answers later returns a ticket. `exports_plugin_on_reply` receives the answer,
  so the plugin keeps its own table of the tickets it waits on.

## Building

```sh
wit-bindgen c ../../wit --world plugin --out-dir bindings
~/.wasi-sdk/wasi-sdk-29.0/bin/clang --target=wasm32-wasip2 -O2 -mexec-model=reactor \
    -I bindings greeter.c bindings/plugin.c bindings/plugin_component_type.o -o plugin.wasm
```

## Example: the C greeter

The greeter behaves like the [TypeScript greeter](PLUGINS_TYPESCRIPT.md#example-the-typescript-greeter),
with a table of the gifts that wait on a routed grant. Its source is
`src/open-shen-plugin-sdk/examples/greeter_c/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/greeter_c.wasm`. A C instance is small, so it suits any
`instances` mode.
