# Index of `open-shen-plugin-host/`

The role-independent WebAssembly plugin host: it loads the `open-shen:plugin` components a server's
`[plugins]` section enables and runs them under deadlines, memory caps and capabilities.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Cargo.toml`: wasmtime with the component model, wasmtime-wasi p2 (sync), wasmtime-wasi-http
  p2 with its default sender and `http` for its request types; `open-shen-data` for the
  key-value bounds.
- `src/`: The crate source, indexed in `src/INDEX.md`.
