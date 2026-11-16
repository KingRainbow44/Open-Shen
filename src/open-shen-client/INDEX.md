# Index of `open-shen-client/`

The patch DLL `openshen.dll` the 7.2 client loads in place of its `Astrolabe.dll`: server key
swap, signature check, SDK key, HTTP and WinHTTP redirect, official dispatch block.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Cargo.toml`: `cdylib` and `rlib` named `openshen`. Windows build: once per machine
  `rustup target add x86_64-pc-windows-msvc`, then
  `cargo xwin build -p open-shen-client --release --target x86_64-pc-windows-msvc`, giving
  `target/x86_64-pc-windows-msvc/release/openshen.dll`.
- `build.rs`: Public halves of `resources/keys/server` and `password` into `$OUT_DIR`, as the
  268-byte server key blob and the SDK key XML; on msvc, one `/EXPORT` forwarder per
  `src/proxy.rs` name, so `llvm-readobj --coff-exports openshen.dll` lists 47 forwarded to
  `Astrolabe.dll.orig`, plus `DllMain`.
- `config.example.toml`: Every `config.toml` key with its default; copied beside the game
  executable as `config.toml`.
- `examples/scan.rs`: Offline signature report for a client executable, one line per site; exit
  code 1 when a Required site is not `ok`, and the instruction lengths detour relocates at
  `ServerKeyLoad`. On 7.2 every site is `ok` at candidate 0: `ServerKeyLoad` `0x575aa2`
  (relocates `[4, 3]` bytes), `SignCheck` `0x78cb90`, `PtrToStringAnsi` `0x19c54ad0`,
  `SdkRsaEncrypt` `0x199af3d0`, `MakeInitialUrl` `0x1a378620`, `BrowserLoadUrl` `0x1a3983f0`.
- `src/`: The crate source, indexed in `src/INDEX.md`.
