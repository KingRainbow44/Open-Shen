# Human - Client

"Client patch + keys"

"Commit the community keys. This is what `open-shen-client` is for."

"Pull `https://github.com/KitsukiDev/hk4e-patch-universal` into workspace. You can add this to the
reference docs and this can be built to order for `open-shen-client`. This tool need to be used in
order to run client tests."

"This also means that writing `open-shen-client` is the first priority, so all future code can be
integration tested with it."

"Use `https://github.com/darfink/detour-rs` instead of whatever `hk4e-patch-universal` uses."

"Key files under `resources/`, no linking"

"Clean-room rewrite, AGPL"

"Spec in plan, implementers don't read reference"

"Message box and exit"

"Keep both. Starlight-Patch should also contain winhttp in the `hypass` module."

"Runtime, Starlight-Patch model"

"Clean-room still"

"Connect-only"

"Connect-only, plus fixes to the client's reconnect state" (2026-12-13, approving R-8)

---

# Agent - Client

## Scope

Builds `src/open-shen-client`, one package: a `cdylib` with lib name `openshen`, AGPL-3.0-only like
the workspace. It is the patch DLL that the 7.2 client loads in place of its own `Astrolabe.dll`,
whose exports it forwards to the renamed original, so the client trusts this deployment's RSA keys
and talks to its HTTP origin. Its pure parts
(runtime config, key config parsing, pattern scanning, PE sections, URL rules) build and are
tested on Linux; its hooks compile only for Windows. No server depends on it.

Human decisions this plan implements, in the ledger's words: a clean-room rewrite under the
project's licence on the `detour` crate, with nothing ported from the GPL-3.0 reference; this plan
describes behaviour only (which functions are intercepted, what each interception does, how patch
points are located) and copies no reference code or byte signatures, and implementers read
neither reference's source and derive signatures themselves from the 7.2 client; every required
signature must match exactly once, else a message box names the failed patch point and the client
exits; one DLL serves every deployment, reading `config.toml` beside the game executable (address,
port, https; default `localhost:8080`) and `--ps-addr` / `--ps-port`, then asking the server for
its public keys over HTTP, with the committed `resources/keys/` set embedded as the fallback, so
changing server keys needs no rebuild; the patch is connect-only: server key swap, signature check,
SDK key, HTTP and WinHTTP redirect, official dispatch block, plus fixes to the client's reconnect
state (the R-8 reconnect hold), and nothing else.

`ServerKeyLoad` is found by its function's prologue plus the hook point's offset, and each
candidate also carries the hook point's own bytes, its offset and its registers, so a later client
build that keeps the prologue but moves the site resolves `Missing` and reaches the message box
instead of crashing on the hook (the per-candidate site guard, FUT-14).

Starlight-Patch is the primary behavioural reference (human), hk4e-patch-universal the second;
the WinHTTP redirect is part of the HYPass handling, as the human placed it in Starlight-Patch's
`hypass` module, and is designed here together with the other redirect hooks. This plan is a
clean-room behaviour specification: it names no byte signature and copies or paraphrases no code
of either reference, and implementers do not open either reference's source; they work from this
plan and the 7.2 client alone.

This plan is milestone M0: every in-game check in every other plan runs on a client patched by it.

Left to other plans: committing the community key set and its layout (`004_CRYPTO`); what servers
do with the keys (004, `023_SDK_ACCOUNTS`, `025_DISPATCH`, `026_GATE_SESSION`, `027_GATE_ROUTING`);
the patch config endpoint (`024_SDK_ENDPOINTS`); the HTTP origin and the reverse proxy (024, 025,
`038_COMPOSE_DEPLOY`); per-version client constants servers need (`open-shen-proto`); hotfix
values, which are optional operator config in 025's `[[dispatch.hotfix]]` with none built in;
launching the game on a given machine (local instructions, untracked).

## Depends on

- `004_CRYPTO`: the files under `resources/keys/` in its layout (`server.pem` or `server.der`, a
  PKCS#8 or PKCS#1 private key; `password.pem` or `password.der`), committed by 004's task;
  `password.der` is AstaPS's `keys/private_key.der`, the key the client's SDK password pairs with.
  004 has no embedding API (no `from_der`); only this crate's build script reads the files, and
  the DLL embeds public halves only.
- `024_SDK_ENDPOINTS`: `GET /starlight/patchConfig` answering `{ "sdkKey", "checkSignKey",
  "useSdkRsa" }` (Starlight's field names): `sdkKey` as `<RSAKeyValue><Exponent>..</Exponent>
  <Modulus>..</Modulus></RSAKeyValue>` with no whitespace, absent when `useSdkRsa` is `false`;
  `checkSignKey` as an SPKI PEM (`-----BEGIN PUBLIC KEY-----`).
- No workspace crate (001: the client depends on none of the others).
- External, checked on crates.io on 2026-11-16, Windows only unless noted:
  - `detour` 0.11.1 (BSD-2-Clause, edition 2024, MSRV 1.85), read from the published crate source.
    It exports `static_detour!` (a static, typed detour taking a closure, with `initialize`,
    `call`, `enable`), `TypedDetour`, `RawDetour` (`new(target, detour)`, `enable`, `trampoline`),
    `Transaction` (`enable` several detours, `commit(Threads)`, applied completely or not at all
    while the chosen threads are suspended) and `Error`. It has no register-context hook; the
    `mid_function` example the ledger names is not in the published crate.
  - `windows-sys` 0.61, the line detour 0.11.1 itself uses (features for library loading, memory,
    message boxes, threads, WinHTTP and Winsock).
  - On every target: `serde`, `serde_json`, `toml`, `tracing`, `tracing-subscriber`, `thiserror`
    (workspace versions from 022); build dependencies `rsa` 0.10.0 (004's line) and `base64`.
  - Dev dependency on every target: `iced-x86` 1.22.0, decoder only, the version detour 0.11.1
    already locks, so the `scan` example can report the instruction lengths at `ServerKeyLoad`
    on Linux (agent).

## Design

### Crate layout

```
src/open-shen-client/
  Cargo.toml          lib name "openshen", crate-type ["cdylib", "rlib"], license.workspace
  INDEX.md
  config.example.toml every key with its default, copied beside the game executable
  build.rs            resources/keys -> $OUT_DIR/server_key.bin, sdk_key.xml; export forwarders
  examples/scan.rs    offline signature report for a client executable
  src/lib.rs          pure modules always, `#[cfg(windows)] mod win`
  src/config.rs       PatchConfig, Origin, Scheme, Console, command line overrides
  src/deadline.rs     run, DeadlineError: a job on its own thread, waited for up to a deadline
  src/keys.rs         PatchKeys, embedded keys, parse_patch_config, server_key_blob_from_pem
  src/pattern.rs      Pattern, PatternError, find_all
  src/pe.rs           PeHeaders, SectionHeader, PeError
  src/proxy.rs        ORIGINAL_DLL, ASTROLABE_EXPORTS, export_arg
  src/sites.rs        Site, Section, Need, Signature, SIGNATURES
  src/scan.rs         SectionView, Resolution, SiteReport, ScanReport
  src/redirect.rs     rewrite_url, host_is_redirected, is_blocked_dispatch_host, secure_flag
  src/syscall.rs      protect_stub_head
  src/win/mod.rs      DllMain, init sequence, failure path and its watchdog
  src/win/log.rs      tracing to the log file and the optional console
  src/win/fetch.rs    the patch config request over WinHTTP
  src/win/hooks.rs    resolve every site, one Transaction
  src/win/memprotect.rs  restores NtProtectVirtualMemory
  src/win/il2cpp.rs   read_managed_string, new_managed_string
  src/win/dns.rs      getaddrinfo block
  src/win/security.rs server key register stub and swap, sign check, SDK key swap
  src/win/http.rs     MakeInitialUrl, Browser.LoadURL
  src/win/winhttp.rs  WinHttpConnect, WinHttpOpenRequest, WinHttpCloseHandle
```

The scaffold already is this package (an empty `cdylib` named `openshen` under `src/`); the
workspace glob `src/*` covers it. The `rlib` crate type lets `cargo test --workspace` and the
`scan` example link the pure modules on Linux, where the `cdylib` builds as an empty
`libopenshen.so`.

### Loading as `Astrolabe.dll` (`src/proxy.rs`)

The patch loads early by taking the place of the client's own `Astrolabe.dll` (human), which the
game P/Invokes by name (agent). `openshen.dll` exports every name the 7.2 client's `Astrolabe.dll`
exports, each one a PE forwarder to the same name in `AstrolabeOrig`, the original renamed to
`AstrolabeOrig.dll` and moved out of `Plugins/` to beside the game executable (human answer
2026-11-26, was `Astrolabe.dll.orig` beside the proxy). The loader resolves a forwarder when
the game looks the name up, so the original's code runs unchanged and the patch carries none of
it.

```rust
/// Module name of the original, `AstrolabeOrig.dll` beside the game executable.
pub const ORIGINAL_DLL: &str = "AstrolabeOrig";
/// Every export of the 7.2 client's `Astrolabe.dll`, sorted.
pub const ASTROLABE_EXPORTS: [&str; 47];
/// `/EXPORT:<name>=AstrolabeOrig.<name>`, the MSVC linker's forwarder syntax.
pub fn export_arg(name: &str) -> String;
```

`build.rs` includes `proxy.rs` with `#[path]` and, for an msvc target only, prints one
`cargo::rustc-cdylib-link-arg=` per name with `export_arg`. They are `/EXPORT` arguments, not a
`.def` file, because rustc already passes its own `.def` for `DllMain` (agent). Any other Windows
target is a build error, since it would give a DLL that forwards nothing. The module name has no
dot, so the forwarder has exactly one and no loader can split it anywhere else (a test pins
this); the loader appends `.dll` to it, as Windows and Wine both do for a name without an
extension. A `.dll` in `Plugins/` could be taken for a plugin, so the original lives beside the
executable instead (agent pick within the human answer 2026-11-26): the application folder is
the first place the default DLL search order looks, and the client starts with it as its working
folder. Its own imports are system DLLs only, so it loads from there. The list is
read from the installed client's `Astrolabe.dll` (47 names on 7.2, all `Astrolabe_*`) and a test
pins the SHA-256 of its names, sorted and joined by newlines; the game binds them by name, so
ordinals are not kept. A client build that adds an export adds it here and to that digest, and
`llvm-readobj --coff-exports` on the built DLL shows each name as forwarded.

### Key material

The patch needs two public keys: the server key the client uses to encrypt `client_rand_key` and
verify `sign` fields (025, 027), and the SDK key it encrypts the account password with (023).

Embedded fallback (`build.rs`): read `resources/keys/server.{pem,der}` and
`password.{pem,der}` (PEM by its `-----BEGIN` label, else DER, PKCS#8 then PKCS#1), take each
public half, and write two files to `$OUT_DIR`: the 268-byte server key blob and the SDK key XML.
`keys.rs` includes them with `include_bytes!` and `include_str!`. `rerun-if-changed` on both key
files. Private keys never reach the DLL. With the committed set the two derived values have the
SHA-256 sums pinned below.

The client keeps its server public key as a 2048-bit PKCS#1 `RSAPublicKey` and writes the
`30 82` SEQUENCE header itself; the patch supplies the remaining 268 bytes, which are `01 0a`
(length) + `02 82 01 01 00` + 256 modulus bytes + `02 03 01 00 01`. The length alone proves
nothing (e = 65539 also gives 270 bytes), so the parser checks that head and that tail.

```rust
pub const SERVER_KEY_BLOB_LEN: usize = 268;

#[derive(Clone, PartialEq, Eq)]
pub struct ServerKeyBlob([u8; SERVER_KEY_BLOB_LEN]);

/// What the hooks swap in: fetched from the server, else embedded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchKeys {
    pub server: ServerKeyBlob,
    pub sdk_xml: CString,             // .NET RSAKeyValue, Exponent first, no whitespace
    pub use_sdk_rsa: bool,            // false: the client keeps its own SDK key
    pub source: KeySource,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource { Fetched, Embedded }

pub fn embedded() -> PatchKeys;
/// The JSON body of 024's endpoint. `sdkKey` may be absent only with `useSdkRsa: false`, which
/// keeps the client's own SDK key; any other missing field or bad key is an error.
pub fn parse_patch_config(body: &[u8]) -> Result<PatchKeys, KeyError>;
/// `checkSignKey`: an SPKI PEM public key, re-encoded as PKCS#1 DER minus its 2-byte header.
pub fn server_key_blob_from_pem(pem: &str) -> Result<ServerKeyBlob, KeyError>;
/// Reads Modulus and Exponent in either order; used to check `sdkKey`'s shape.
pub fn check_sdk_key_xml(xml: &str) -> Result<(), KeyError>;
/// First 8 bytes of SHA-256 over the blob, as 16 lowercase hex digits; logged at start.
pub fn fingerprint(blob: &ServerKeyBlob) -> String;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    #[error("patch config: {0}")]
    Json(String),
    #[error("RSAKeyValue lacks {0}")]
    MissingPart(&'static str),
    #[error("{0} is not standard base64")]
    Base64(&'static str),
    #[error("checkSignKey is not an SPKI PEM public key")]
    Pem,
    #[error("server key ({0} PKCS#1 bytes) is not RSA-2048 with e = 65537")]
    ServerKeyShape(usize),
}
```

### Runtime config (`src/config.rs`)

One DLL for every deployment (human). At start the DLL reads `config.toml` from the folder of the
game executable; a missing file is the defaults, a file that does not parse is logged at `error!`
and also falls back to the defaults (agent: the patch has no other channel to report it before the
log exists, and a wrong origin then shows as a network error).

```toml
# config.example.toml: every key optional, these are the defaults
address = "localhost"
port = 8080
https = false
console = "hidden"          # "shown" opens a console window (agent)
require_fetched_keys = false  # true: a failed key fetch is the failure path (human)
redirected_domains = ["hoyoverse.com", "mihoyo.com", "yuanshen.com", "hoyolab.com"]
```

```rust
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PatchConfig {
    pub address: String,
    pub port: u16,
    pub https: bool,
    pub console: Console,
    pub require_fetched_keys: bool,
    pub redirected_domains: Vec<Domain>,
}
impl Default for PatchConfig { /* the values above */ }

impl PatchConfig {
    pub fn parse(text: &str) -> Result<Self, ConfigError>;
    /// `--ps-addr <host>` and `--ps-port <port>` from the game's command line win over the file.
    pub fn apply_args(&mut self, args: &[String]) -> Result<(), ConfigError>;
    pub fn origin(&self) -> Origin;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme { Http, Https }

/// `scheme://host[:port]`; the port is written only when it is not the scheme's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin { pub scheme: Scheme, pub host: String, pub port: u16 }
impl Origin { pub fn url(&self) -> String; }

/// Lowercase ASCII DNS name, at least one dot, no leading or trailing dot.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Domain(String);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Console { Shown, #[default] Hidden }

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("config.toml: {0}")]
    Toml(String),
    #[error("`{0}` is not a host name or address")]
    Address(String),
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("--ps-port `{0}` is not a port")]
    Port(String),
    #[error("redirected domain `{0}` is not a lowercase DNS name")]
    Domain(String),
}
```

### Asking the server for its keys (`win/fetch.rs`)

Before any hook is installed, the init thread requests `GET /starlight/patchConfig` from the
configured address and port with the DLL's own WinHTTP session, within one overall 3 s deadline
(human), over one scheme only (human): `https` when `https = true`, with no plain `http`
attempt, and `http` only when `https` is off. A `200` whose body passes `parse_patch_config` gives
`PatchKeys { source: Fetched, .. }` and replaces the embedded keys for this run. A 404, any other
status, no response at all (connection refused, reset, timed out, a failed TLS handshake), or a
body that does not parse (bad JSON, a `checkSignKey` that is not RSA-2048 with e = 65537), or no
answer by the deadline, is a failed fetch. With `require_fetched_keys` off (the default) it logs
`warn!` with the reason and uses `embedded()`; with it on it is the failure path, so a deployment
with its own keys is never moved onto the committed set (human). The request runs on its own
thread through `deadline::run` (pure, tested on Linux), which tells a job still running at the
deadline (`no answer within 3s`) from a fetch thread that panicked (agent). At the deadline the
init thread stops waiting; the abandoned request reads no more of the body once the deadline has
passed, so with WinHTTP's 3 s per-phase timeouts (resolve, connect, send, receive, each read) it
ends within about 15 s of its start (agent). The request is opened and sent before the WinHTTP
hooks exist, so it is never redirected or flag-stripped; an abandoned one that outlives the
install closes its handles through the hooked `WinHttpCloseHandle`, which only forgets handles it
redirected and so passes them through unchanged.

### Patch points and how they are found

Each patch point is a function of the 7.2 client found by a byte signature inside a named section,
never by a fixed offset per version. The implementer derives each signature from the 7.2 client
(disassembly, and for the il2cpp sites the method addresses in Genshin-Reverse's metadata as a
cross-check), records it in `sites.rs`, and checks it with the `scan` example. Every signature is
written so that it starts at the function's first instruction, so the hook point is the function
entry except where the table says otherwise.

| `Site` | The function | Section | Behaviour while patched | Detour | `Need` |
|---|---|---|---|---|---|
| `ServerKeyLoad` | the native RSA routine that loads the client's built-in server public key | `.text` | swaps in our 268-byte key body | `RawDetour` to the register stub | Required |
| `SignCheck` | the native routine that verifies a dispatch or token signature | `.text` | reports success without verifying | `static_detour!` at entry, no call to the original | Required |
| `SdkRsaEncrypt` | the managed SDK method that encrypts with the SDK public key | `il2cpp` | passes our SDK key XML instead of the client's | `static_detour!` at entry | Required |
| `PtrToStringAnsi` | `System.Runtime.InteropServices.Marshal.PtrToStringAnsi` | `il2cpp` | not hooked; called to make managed strings | none | Required |
| `MakeInitialUrl` | `WebRequestUtils.MakeInitialUrl` | `il2cpp` | rewrites the URL onto the origin | `static_detour!` at entry | Required |
| `BrowserLoadUrl` | `Browser.LoadURL` | `il2cpp` | rewrites the URL onto the origin | `static_detour!` at entry | Optional |

Exported functions, found with `GetProcAddress` after `LoadLibraryW`, all Required and all
`static_detour!` with their documented signatures (`extern "system"`):

| Export | Behaviour while patched |
|---|---|
| `ws2_32!getaddrinfo` | the two official global dispatch hosts resolve to `0.0.0.0` |
| `winhttp!WinHttpConnect` | a redirected domain connects to the configured address and port |
| `winhttp!WinHttpOpenRequest` | on a redirected connection to an `http` origin, the secure flag is cleared |
| `winhttp!WinHttpCloseHandle` | forgets a redirected connection |

Mapping onto detour 0.11.1, decided from its source:

- Function entries (every site but `ServerKeyLoad`): `static_detour!` with a typed signature. The
  managed sites are il2cpp static or instance methods, so their signature is the method's
  arguments in order (`this` first for an instance method) followed by a trailing
  `*const MethodInfo`, all pointer sized, `extern "C"` (the Win64 convention on x86-64). The
  implementer reads each method's arguments from the 7.2 metadata. The detour closure calls
  `HOOK.call(..)` for the original.
- `ServerKeyLoad`: the key body is only reachable inside the routine, after it has the buffer and
  its length in registers, so this site is a mid-function point. detour has no register-context
  hook, so the site uses `RawDetour::new(site, server_key_stub)` with a hand-written stub:

```rust
/// Every GPR and the flags at the site; xmm0 to xmm5 are saved in the stub's frame, not exposed.
#[repr(C)]
pub struct Registers { pub gpr: [u64; 16], pub rflags: u64 }

/// Saves every GPR, flags and xmm0-5, aligns the stack and reserves 32 bytes of shadow space,
/// calls `on_server_key(&mut Registers)`, restores everything, and jumps to the trampoline.
#[unsafe(naked)]
unsafe extern "C" fn server_key_stub();

/// `RawDetour::trampoline()` of the site, written once before the transaction commits.
static SERVER_KEY_TRAMPOLINE: AtomicUsize;
```

  The trampoline is an `AtomicUsize`, not a `OnceLock`, because the stub reads it with a bare
  `jmp qword ptr [rip + sym]`, and the stub and its statics live in `win/security.rs` (agent).
  `naked_asm!` is stable since Rust 1.88, below the pinned toolchain. `RawDetour` relocates the
  first instructions at the site into the trampoline, so the site must start on an instruction
  boundary with at least 5 bytes of relocatable instructions after it and no branch into them;
  `scan` reports the instruction lengths there so the implementer can check it. Which registers
  hold the buffer and its length is read from the 7.2 client by the implementer and named in
  `sites.rs`. `on_server_key` overwrites the 268 bytes after the header only when the length is the
  built-in server key's, which no other key the routine handles has.
- The site guard (FUT-14): a `ServerKeyLoad` candidate is `Hook::ServerKey`, carrying its own
  offset, the site's own bytes (`41 8B 04 24 83 C0 9C` in the 7.2 client, the 4-byte and 3-byte
  instructions detour relocates) and the two registers. `resolve` counts a prologue match only when
  those bytes match at `start + offset`, so a build that keeps the prologue but moves the site is
  `Missing`. `hooks` passes the resolved candidate's `ServerKeySite` to `server_key_detour`, which
  keeps it in a `OnceLock` that `on_server_key` reads its registers from. Every other site is
  `Hook::Entry`.

Installation (`win/hooks.rs`): resolve every site first; then `initialize` each static detour and
create the raw one; then enable all of them in one `Transaction` committed with `Threads::All`, so
either every hook is in place or none is, and threads the game already started are suspended
while code is written. Hooks are never removed; they live as long as the process (agent).

```rust
pub struct SectionView<'a> { pub bytes: &'a [u8], pub rva: u32 }
pub enum Resolution { Found { rva: u32, candidate: usize }, Missing,
                      Ambiguous { candidate: usize, rvas: Vec<u32> } }
pub struct SiteReport { pub signature: &'static Signature, pub resolution: Resolution }
pub struct ScanReport { pub sites: Vec<SiteReport> }

pub enum Section { Text, Il2cpp }                 // section names ".text", "il2cpp"
pub enum Need { Required, Optional }
pub enum Site { ServerKeyLoad, SignCheck, SdkRsaEncrypt, PtrToStringAnsi, MakeInitialUrl,
                BrowserLoadUrl }
pub struct Signature {
    pub site: Site, pub section: Section, pub need: Need,
    pub candidates: &'static [Candidate],         // oldest first; a new client build appends one
}
pub struct Candidate { pub prologue: &'static str, pub hook: Hook }
impl Candidate { pub const fn entry(prologue: &'static str) -> Self; }
pub enum Hook { Entry, ServerKey(ServerKeySite) }
impl Hook { pub const fn offset(self) -> u32; }    // 0 for an entry
pub struct ServerKeySite {
    pub offset: u32,                              // from the prologue's first byte
    pub bytes: &'static str,                      // must match at `offset`, covering the 5-byte jmp
    pub buffer: Gpr, pub len: Gpr,                // the DER buffer and its length at the site
}
pub static SIGNATURES: [Signature; 6];

pub fn resolve(view: &SectionView<'_>, signature: &Signature) -> Resolution;
impl ScanReport { pub fn failed_required(&self) -> impl Iterator<Item = &SiteReport>; }

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("{site:?}: {resolution:?}")]
    Site { site: Site, resolution: Resolution },
    #[error("export {0} not found")]
    Export(&'static str),
    #[error("detour at {addr:#x}: {source}")]
    Hook { addr: usize, #[source] source: detour::Error },
    #[error("pe headers: {0}")]
    Pe(#[from] PeError),
}
```

`Pattern`, `PeHeaders`, `SectionHeader`, `PatternError` and `PeError` (pure):

```rust
pub struct Pattern { bytes: Vec<u8>, mask: Vec<bool> }
impl Pattern {
    /// Hex bytes and `?`/`??` wildcards; a leading wildcard is refused (first byte filters).
    pub fn parse(text: &str) -> Result<Self, PatternError>;
    pub fn find_all(&self, haystack: &[u8]) -> Vec<usize>;   // every start, overlaps included
}

pub struct SectionHeader { pub name: [u8; 8], pub virtual_address: u32, pub virtual_size: u32,
                           pub raw_offset: u32, pub raw_size: u32 }
pub struct PeHeaders { pub sections: Vec<SectionHeader> }
impl PeHeaders {
    /// MZ, e_lfanew, PE signature, machine 0x8664, then the table after SizeOfOptionalHeader.
    pub fn parse(headers: &[u8]) -> Result<Self, PeError>;
    pub fn find(&self, section: Section) -> Result<&SectionHeader, PeError>;
}
impl SectionHeader {
    pub fn file_range(&self) -> Range<usize>;            // raw_offset .. + raw_size
    pub fn mapped_len(&self) -> usize;                   // min(virtual_size, raw_size)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PatternError {
    #[error("empty pattern")] Empty,
    #[error("pattern starts with a wildcard")] LeadingWildcard,
    #[error("`{0}` is not a hex byte or a wildcard")] Token(String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PeError {
    #[error("headers end at byte {0}")] Truncated(usize),
    #[error("no MZ signature")] NotMz,
    #[error("no PE signature at {0:#x}")] NotPe(u32),
    #[error("machine {0:#06x} is not AMD64")] Machine(u16),
    #[error("no {0} section")] MissingSection(&'static str),
}
```

`resolve`: try candidates in order; the first with exactly one match gives
`Found { rva: view.rva + start + offset, candidate }`, with the candidate's own offset; a match
whose site bytes do not match at `start + offset`, or fall outside the section, does not count
(agent). A candidate with several matches is
skipped; when no candidate is unique, the result is `Ambiguous` with the first four RVAs if any
candidate matched more than once, else `Missing`. A first match is never taken (agent): a
signature that matches twice is lengthened until it is unique.

The client executable on disk is not encrypted, so `cargo run -p open-shen-client --example scan
-- <path to the 7.2 client executable>` checks a build offline: one line per site (`ok`,
`MISSING`, `AMBIGUOUS` with RVAs and the candidate index, and for `ServerKeyLoad` the lengths of
the instructions the detour relocates) and exit code 1 when a Required site is not `ok`. Pattern
parse errors are programmer errors: `every_signature_parses` pins them, and runtime parsing uses
`expect("signatures are checked by a unit test")`.

### Redirect rules (`src/redirect.rs`)

```rust
pub enum Rewrite { Keep, Replace(String) }
pub fn rewrite_url(origin: &str, url: &str) -> Rewrite;
pub fn host_is_redirected(host: &str, domains: &[Domain]) -> bool;
pub fn is_blocked_dispatch_host(host: &str) -> bool;
pub enum SecureFlag { Keep, Strip }
pub fn secure_flag(origin: Scheme) -> SecureFlag;   // Strip only for an http origin
pub const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
pub const BLOCKED_DISPATCH_HOSTS: [&str; 2] =
    ["dispatchosglobal.yuanshen.com", "dispatchcnglobal.yuanshen.com"];
```

- `rewrite_url`: `Keep` unless the URL starts with `http://` or `https://` (ASCII
  case-insensitive); `Keep` when the path contains `/query_cur_region` (its host comes from our
  own region list) or the URL already starts with `origin`; otherwise `origin` followed by
  everything after the authority, path, query and fragment kept: `https://hoyoverse.com?lang=en`
  gives `<origin>?lang=en`, and a URL with nothing after the authority the bare origin (human).
- `host_is_redirected`: lowercase, drop one trailing dot, then equal to a domain or ending in
  `.` + domain. `evilhoyoverse.com` is not redirected.
- `is_blocked_dispatch_host`: exact, case-insensitive match on the two hosts only.

### Windows side (`src/win/`)

`DllMain` (`#[unsafe(no_mangle)] pub unsafe extern "system" fn`, edition 2024) does nothing on any
reason but `DLL_PROCESS_ATTACH`, where it spawns the init thread and returns TRUE, also when the
thread cannot start (human); no work runs under the loader lock (agent). The DLL checks no
executable name: it patches whatever process loads it, and the repository holds no client
executable names (human). Init, in order:

1. Config: `PatchConfig::parse` of `config.toml` beside the executable, then `apply_args` with
   `GetCommandLineW` split by `CommandLineToArgvW`.
2. `log::init(console)`: tracing to `open-shen-patch.log` beside the executable (agent), truncated
   at each start, plus `AllocConsole` and stdout when `Console::Shown`. First line: crate version,
   the origin.
3. Keys: `fetch` (above); a failed fetch is the failure path when `require_fetched_keys` is on,
   else `embedded()`. Log the key source and `fingerprint(&keys.server)`; store the keys in a
   `OnceLock<PatchKeys>` the hooks read.
4. `memprotect::restore()`: the client's protector hooks `NtProtectVirtualMemory`, which detour
   calls to make code writable. A head that still starts `4C 8B D1 B8` (`syscall::is_stub_head`)
   is intact and never rewritten. Otherwise rebuild its first 8 bytes from the neighbouring system
   call stub, `NtQuerySection` on Windows and under Wine alike (Wine numbers its system calls as
   Windows does), with `syscall::protect_stub_head`, which keeps the neighbour's bytes and
   decrements the system call number in byte 4, and gives `None` for a neighbour that does not
   start `4C 8B D1 B8`. The bytes are written with `WriteProcessMemory`, which itself goes
   through `NtProtectVirtualMemory`; this stays as built (human), confirmed on Windows when it is
   first tested there.
5. Read `PeHeaders` at the module base; for each `Signature` in table order, view the section at
   `base + virtual_address` for `mapped_len` bytes, `resolve`, and log the `SiteReport`. Load
   `ws2_32.dll` and `winhttp.dll` and look up the four exports.
6. Any Required site not `Found`, or any missing export: the failure path.
7. Install every hook in one transaction (above); an `InstallError::Hook` is the failure path too.
8. `info!("patched: {n} hooks")`.

Failure path (human): `error!` per failed site naming the site, its resolution and "this client
build is not supported by the patch", then every other thread of the process is suspended (human),
then `MessageBoxW` listing the failed sites and the log path, then `TerminateProcess(1)`. Not
`ExitProcess`, whose DLL detach code could wait on a lock a suspended thread holds (agent); only
if `TerminateProcess` fails does `ExitProcess(1)` follow, so the path never returns, panics or
shows a second box (agent). The key fetch with `require_fetched_keys` and a panic in init take
the same path with their own message. Nothing has been hooked at that point, since the
transaction runs last. An Optional site that is not found logs `warn!` and is left out of the
transaction.

The order stays as the human set it, with two additions (agent). Suspension repeats its thread
snapshot, up to 8 passes, until a pass finds no thread it has not already seen, since a thread
not yet suspended can start another after a snapshot. A thread suspended while it holds the
process heap or loader lock would leave the box, which needs both, frozen forever with no exit,
most likely during early Unity startup and under Wine. So before the snapshot the init thread
installs a `WH_CBT` hook on itself and starts a watchdog thread, which is spared from suspension;
the hook sets a flag when the box activates, and the watchdog polls that flag with `Sleep` and
atomics only, no heap and no loader work. If the box has not activated within 5 s, the watchdog
calls `TerminateProcess(1)`; once it has, the watchdog stands down so the box stays until closed.
Without the hook, or when the watchdog has not started within 1 s, the path runs unwatched.

What each interception does:

- `ServerKeyLoad`: `on_server_key` copies `keys.server` over the key body as described above.
- `SignCheck`: returns the routine's success value; the client then accepts our signatures on
  `QueryCurrRegionHttpRsp` (025) and `GetPlayerTokenRsp` (027).
- `SdkRsaEncrypt`: when `keys.use_sdk_rsa`, calls the original with the key argument replaced by
  `new_managed_string(&keys.sdk_xml)`; otherwise calls it unchanged.
- `MakeInitialUrl` and `BrowserLoadUrl`: `read_managed_string` of the URL argument, `rewrite_url`;
  on `Replace` call the original with `new_managed_string(new)`. `debug!` logs scheme, host and
  path, never the query (it carries tokens, as in 024).
- `getaddrinfo`: when `is_blocked_dispatch_host(node)`, call the original with a static
  `c"0.0.0.0"` instead of the caller's string.
- `WinHttpConnect`: when `host_is_redirected(server_name, &config.redirected_domains)`, call the
  original with the configured address (UTF-16, built once in a `LazyLock`) and port, and insert
  the returned non-zero handle into `REDIRECTED: LazyLock<Mutex<HashSet<usize>>>`; otherwise call
  it unchanged.
- `WinHttpOpenRequest`: clear `WINHTTP_FLAG_SECURE` from the flags argument when the connection
  handle is in `REDIRECTED` and `secure_flag(origin.scheme)` is `Strip`, so an `https` origin keeps
  TLS.
- `WinHttpCloseHandle`: remove the handle from `REDIRECTED`, then call the original.

`il2cpp.rs`: a managed `System.String` keeps an `i32` length at +16 and UTF-16LE units at +20;
`read_managed_string` returns `None` for null, a negative length or more than 8192 units (agent).
`new_managed_string(&CStr)` calls the resolved `PtrToStringAnsi`, so the string lives on the game's
managed heap; its address sits in a `OnceLock<usize>`. A hook that cannot read or allocate a string
calls the original unchanged and warns through the power-of-two throttle from rust.md.

Proton: the same msvc DLL runs under Proton, which is Wine, with no Wine-specific path; the log
file (not the console, which Proton may not show) is the place to read results.

Panics: every detour is a non-unwinding `extern` function, so a panic aborts the game instead of
unwinding through its frames; hook bodies use no `unwrap` and fall through to the original on any
failure.

### Building

```sh
rustup target add x86_64-pc-windows-msvc            # once, for the pinned toolchain
cargo xwin build -p open-shen-client --release --target x86_64-pc-windows-msvc
# on Windows: cargo build -p open-shen-client --release --target x86_64-pc-windows-msvc
# output: target/x86_64-pc-windows-msvc/release/openshen.dll
```

The msvc route from Linux uses cargo-xwin 0.23.1 (agent). `rust-toolchain.toml` is not changed:
the Windows target is a per-machine `rustup` step, written in the crate's `INDEX.md`, so
server-only developers do not download it. The gnu target is not verified and not documented.

Extra gate for any change in this crate, beside rust.md's three commands:
`cargo clippy -p open-shen-client --target x86_64-pc-windows-msvc --all-targets -- -D warnings`.
It needs only the rustup target, no linker. Without the target it is reported as not run.

### Deploying for in-game checks

Generic, for any machine (launching the game itself is in the local instructions):

1. Build `openshen.dll`.
2. Find the client's own `Astrolabe.dll` in the `Plugins/` folder of its Unity data folder
   (another copy under `BeyondAssets/` belongs to an editor tool and is left alone). Move it once
   to the folder of the game executable as `AstrolabeOrig.dll`; never overwrite that backup.
   Leave no `Astrolabe.dll.orig` from an older install in `Plugins/`.
3. Copy `openshen.dll` in its place as `Plugins/Astrolabe.dll`, so the forwarders find
   `AstrolabeOrig.dll` beside the executable, and `config.example.toml` there as `config.toml`
   when the server is not on `localhost:8080`.
4. Start the game the local way and read `open-shen-patch.log` before anything else.
5. Before an official update, move `AstrolabeOrig.dll` back to `Plugins/Astrolabe.dll`, so the
   launcher sees an intact install.

## Persistence

None. The DLL reads `config.toml` and writes only its log.

## Events and intents

None.

## Packets

None handled or sent. The patch decides which keys the client uses for values other plans read:
`client_rand_key` in `GetPlayerTokenReq` is encrypted to the server key (027), the client verifies
`QueryCurrRegionHttpRsp`'s `sign` (025) and `GetPlayerTokenRsp.sign` (027) against it, and the sdk
password arrives encrypted to the SDK key (023).

## Data

None from the resource pack. The embedded keys come from `resources/keys/` (004).

## Tests

Unit tests, all on Linux:

- `keys.rs`: `the_embedded_server_blob_is_the_pkcs1_der_without_its_first_two_bytes`,
  `embedded_keys_match_their_recorded_sha256`, for the committed set:
  - server key blob `c2fa85c0e70922380c10ffdc8f20b9ada0be2db3e226132587f10fd77a2ef017`
  - SDK key XML `5560cdf92420b36855d50a28a487f1980746c8b1cedbf7f337fea7f0367bc052`

  Then `the_embedded_fingerprint_is_c2fa85c0e7092238`,
  `a_patch_config_body_parses_into_fetched_keys`,
  `use_sdk_rsa_false_keeps_the_clients_sdk_key`,
  `a_body_without_sdk_key_parses_only_when_use_sdk_rsa_is_false`,
  `a_body_missing_check_sign_key_is_an_error`, `xml_parts_are_read_in_either_order`,
  `a_check_sign_key_that_is_not_rsa_2048_is_refused`,
  `fetched_spki_pem_converts_to_the_268_byte_blob`,
  `the_body_024_serves_for_the_committed_keys_parses_back_to_the_embedded_values`.
- `config.rs`: `no_file_means_localhost_8080_over_http`, `an_unparsable_file_gives_the_defaults`,
  `the_example_config_equals_the_default`,
  `require_fetched_keys_is_off_unless_the_file_turns_it_on`,
  `unknown_config_keys_are_ignored_and_named`, `another_patchs_sections_keep_the_chainload_list`,
  `a_file_of_known_keys_has_no_unknown_keys`, `the_known_keys_are_the_example_configs_keys`,
  `a_type_error_names_the_line_it_is_on`,
  `ps_addr_and_ps_port_override_the_file`,
  `a_ps_port_that_is_not_a_port_is_an_error`, `https_true_gives_an_https_origin_on_the_same_port`,
  `origin_url_omits_a_default_port`, `domains_must_be_lowercase_dns_names_with_a_dot`.
- `deadline.rs`: `a_result_in_time_is_returned`,
  `a_job_still_running_at_the_deadline_is_reported_as_passed`,
  `a_panicking_job_is_reported_as_a_panic_not_as_the_deadline`.
- `pattern.rs`: `pattern_parses_hex_bytes_and_both_wildcard_spellings`,
  `pattern_rejects_an_empty_or_leading_wildcard_pattern`, `wildcards_match_any_byte`,
  `find_all_reports_every_overlapping_match`, `a_pattern_longer_than_the_haystack_finds_nothing`,
  `matches_at_is_false_past_the_haystack_end`.
- `sites.rs`: `every_signature_parses`, `required_sites_come_before_the_sites_that_use_them`
  (`PtrToStringAnsi` before the string hooks),
  `only_server_key_load_is_hooked_inside_its_function_never_at_its_entry`,
  `every_server_key_site_covers_the_jump_detour_writes`.
- `pe.rs` (hand-built images): `sections_are_read_from_a_minimal_amd64_image`,
  `the_section_table_is_found_through_size_of_optional_header`,
  `a_truncated_section_table_is_an_error`, `a_non_amd64_image_is_rejected`,
  `mapped_length_is_the_smaller_of_virtual_and_raw_size`.
- `scan.rs`: `a_single_match_resolves_to_section_rva_plus_start_plus_offset`,
  `a_match_whose_site_falls_past_its_section_is_not_found`,
  `two_matches_are_reported_as_ambiguous_never_as_the_first`,
  `a_later_candidate_is_used_when_an_earlier_one_is_missing`,
  `a_missing_required_site_fails_the_report`, `a_missing_optional_site_does_not_fail_the_report`,
  `a_prologue_match_without_the_site_bytes_is_missing`,
  `the_site_bytes_pick_the_one_prologue_match_that_holds_them`,
  `each_candidate_is_resolved_at_its_own_offset`.
- `redirect.rs`: `http_urls_keep_path_and_query_on_the_origin`,
  `query_cur_region_urls_are_left_alone`, `non_http_urls_are_left_alone`,
  `urls_already_on_the_origin_are_left_alone`, `a_url_without_a_path_becomes_the_bare_origin`,
  `a_url_without_a_path_keeps_its_query_on_the_origin`,
  `subdomains_of_a_redirected_domain_are_redirected`, `a_lookalike_domain_is_not_redirected`,
  `host_matching_ignores_case_and_one_trailing_dot`,
  `only_the_two_global_dispatch_hosts_are_blocked`,
  `the_secure_flag_is_stripped_only_for_an_http_origin`.
- `syscall.rs`: `protect_stub_head_decrements_the_neighbours_syscall_number`
  (`4C 8B D1 B8 51 00 00 00` gives `4C 8B D1 B8 50 00 00 00`).
- `proxy.rs`: `export_arg_forwards_a_name_to_the_same_name_in_the_original`,
  `every_forwarder_has_one_dot_between_module_and_name`,
  `the_export_list_matches_the_7_2_client_astrolabe_dll`.

Nothing in `win/` gets a unit test (testing.md: wiring and behaviour only visible against the real
client). Offline check, a task step rather than a test: the `scan` example against the 7.2 client
executable reports every Required site `ok`; its output goes into the crate's `INDEX.md`.

In-game checks live in `docs/CATALOGUE.md` (14.1, the client patch) under the feature each proves:

- `win/mod.rs`: PLT-1 (the restored original), PLT-3, PLT-4, PLT-5, PLT-6.
- `win/fetch.rs`: PLT-5.
- `win/http.rs`: PLT-8.
- `win/security.rs`: PLT-7.
- `win/winhttp.rs`: PLT-9.
- `win/dns.rs`: PLT-10.
- `win/memprotect.rs`: PLT-11.
- `proxy.rs`: PLT-1, PLT-238 (native Windows).

## References

Implementers read neither patch reference's source (human); both are listed for their
README-level description only.

- Starlight-Patch, the primary behavioural reference: `README.md` (the runtime model:
  `config.toml` beside the executable, `--ps-addr` and `--ps-port`, the `/starlight/patchConfig`
  key request with the embedded keys as fallback, the WinHTTP redirect in its `hypass` module).
- hk4e-patch-universal, the second reference: `README.md` (what the patch does, the DLL it
  replaces, credits).
- Starlight (kitkat-multiverse): `Source/Starlight.SDK/Http/Endpoints/StarlightPatchEndpoints.cs`
  (the server half of the key config: field names, `sdkKey` as XML, `checkSignKey` as SPKI PEM).
- Grasscutter: `src/main/resources/keys/SigningKey.der`, `src/main/resources/keys/game_keys/`
  (`<id>_Pub.der`), the sources of the committed key files (004).
- AstaPS: `src/main/resources/keys/private_key.der` (the SDK key pair, 004),
  `src/main/java/emu/grasscutter/auth/MaPassportAuthenticator.java` (account and password both
  RSA-encrypted).
- Starlight (Magix-Archive): `Source/Starlight.SDK/DispatchService.cs` (keys embedded as
  resources).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `gateserver/src/service/login_handler.cpp` and `dispatch/src/network/http_session.cpp` (the
  server halves of the RSA steps the patch re-keys).
- Genshin-Reverse: `versions/7.1.0-global/windows-x64/metadata/methods.csv` (method addresses of
  `WebRequestUtils.MakeInitialUrl`, `Browser.LoadURL`, `Marshal.PtrToStringAnsi`, used to
  cross-check the implementer's own signatures).

## Tasks

- [x] `Cargo.toml`: crate types `cdylib` and `rlib`, the dependencies above (detour and
  windows-sys under `[target.'cfg(windows)'.dependencies]`); `INDEX.md` with the Windows target
  step.
- [x] `build.rs` and `keys.rs`: the golden key tests with `todo!()` bodies, watch them fail, then
  the build script and the parsers (after 004 has committed `resources/keys/`).
- [x] `config.rs` and `config.example.toml`: tests, then implementation.
- [x] `pattern.rs` and `sites.rs`: tests, then implementation.
- [x] `pe.rs` and `scan.rs`: tests on hand-built images, then implementation.
- [x] Derive every signature from the 7.2 client, cross-check the il2cpp ones against the metadata
  method table, and confirm the `ServerKeyLoad` registers and relocatable bytes; `examples/scan.rs`
  reports every site `ok`; record the report in `INDEX.md`.
- [x] `redirect.rs` and `syscall.rs`: tests, then implementation.
- [x] `proxy.rs` and the forwarders in `build.rs`: tests, then implementation; the built DLL
  forwards every export of the client's `Astrolabe.dll`.
- [x] `win/fetch.rs`: the key fetch uses the configured scheme only.
- [x] `win/`: `log`, `fetch`, `memprotect`, `il2cpp`, `hooks`, `dns`,
  `security` with the register stub, `http`, `winhttp`, then `mod.rs`; Windows clippy gate clean.
- [x] Record the in-game checks in `docs/CATALOGUE.md` (PLT-1 to PLT-11, PLT-238); their runs are
  tracked there, ticked only for what a screenshot showed.
- [x] Full gate plus the Windows clippy gate.
- [x] `require_fetched_keys` in `config.toml`, default off: test, then implementation; on, a failed
  fetch is the failure path.
- [x] `win/`: one overall 3 s fetch deadline; the failure path suspends the game's other threads;
  `DllMain` returns TRUE when the init thread cannot start.
- [x] Review fixes: failure path watchdog, repeated suspension passes, no re-entry after a failed
  `TerminateProcess`; `deadline::run` with tests; the abandoned fetch stops reading at the deadline.
- [x] The `ServerKeyLoad` per-candidate site guard (FUT-14): tests, then `Candidate`, `Hook` and
  `ServerKeySite` in `sites.rs`, the site byte check in `resolve`, the registers read from the
  resolved candidate in `win/security.rs`.

## Open questions

- Answered (human answer 2026-11-26): give the original a different name now rather than test
  `Astrolabe.dll.orig` on native Windows. Built: `AstrolabeOrig.dll` beside the executable (the
  agent's pick of the two the answer offered). Native Windows still needs its in-game check.

## Progress

- [11-16-2026] (06:55:09) Review fixes on `feat/client-connect-patch`: `checkSignKey` must have
  the RSA-2048, e = 65537 head and tail; `Pattern::parse` refuses `+1`; addresses refuse empty
  labels and a leading or trailing `-`, and `port = 0` in the file is an error; `Ambiguous` names
  its candidate; the build script watches `resources/keys/` as a folder; an unreadable response
  ends the fetch; hook errors name their own target and a failed commit is `InstallError::Commit`;
  the stub rebuild refuses a neighbour that is not a stub; a panic in init reaches the failure
  box; `server_key_load_is_never_hooked_at_the_function_entry` guards the unrecovered offset.
- [11-16-2026] (07:46:25) Signatures for the four il2cpp sites, from the method addresses of the
  7.2 metadata dump: `PtrToStringAnsi` `0x19c54ad0`, `SdkRsaEncrypt`
  (`MiHoYo.SDK.SDKUtil.RSAEncrypt`) `0x199af3d0`, `MakeInitialUrl` `0x1a378620`, `BrowserLoadUrl` (`Browser.LoadURL(string, bool)`)
  `0x1a3983f0`, each `ok` in `scan`; call, jump and RIP-relative displacements are wildcards.
  `ServerKeyLoad` and `SignCheck` are still `MISSING` (open questions).
- [11-16-2026] (08:07:28) The disassembly pass for the two `.text` sites. `ServerKeyLoad` is the
  routine at `0x572eb0` that rebuilds a key's DER from a length-prefixed body (writes `30 82`, then
  copies the rest), checks that DER's SHA-256 signature against a root key it assembles as an
  obfuscated `RSA PUBLIC KEY` PEM, and then runs the requested RSA operation (`'d'`, `'e'`, `'f'`
  or `'g'`, verify) with it. The site is `+0x2bf2` (`0x575aa2`), after the root check passed and
  before the operation, so the root check still sees the client's own key: there `rdi` holds the
  DER buffer from its header and `rbx` its length (270 for RSA-2048), and detour relocates a
  4-byte and a 3-byte instruction with no branch into them. `SignCheck` is the `'g'` routine at
  `0x78cb90`, `extern "C" fn(digest, digest_len, signature, signature_len, der, der_len) -> u32`,
  1 meaning valid. Both, and the four il2cpp sites, are `ok` in `scan`. The key routine first
  jumps elsewhere through a `.data` slot that nothing in the image writes; if something sets it at
  run time neither hook runs, because `SignCheck`'s one caller (`0x575b8c`, the `'g'` case) is in
  that routine's body too; the first in-game check shows which. Built:
  `cargo xwin build -p open-shen-client --release --target x86_64-pc-windows-msvc`, giving
  `target/x86_64-pc-windows-msvc/release/openshen.dll`. In-game checks recorded, not run.
- [11-16-2026] (08:24:30) Review fixes: `resolve` drops a match whose site falls past its section,
  which made `scan` panic; the stub's `gpr[4]` is now the site's `rsp`; the plan records the
  `iced-x86` dev dependency, the `AtomicUsize` trampoline and the stub's home in `win/security.rs`;
  the two answered open questions are gone and the `ServerKeyLoad` site guard is a new one; the
  slot note now says it would skip `SignCheck` too; the crate index carries the full scan report.
- [11-16-2026] (08:58:46) Cross-branch critique: the http-first fetch and the unguarded
  `ServerKeyLoad` site are open questions one and two; both keep the plan's behaviour until answered.
- [11-16-2026] (09:21:23) Hook install fixed on `fix/client-hook-install`. Root cause: every Wine
  build tried (Proton 11 included) numbers its system calls as Windows does
  (`NtProtectVirtualMemory` 0x50, `NtQuerySection` 0x51, `NtPulseEvent` 0xbb), so init step 4's
  Wine branch rebuilt an unhooked `NtProtectVirtualMemory` as system call 0xba, after which every
  `VirtualProtect` failed: the hang at an early inject and "memory operation failed" at a late one.
  Step 4 now always uses `NtQuerySection` and leaves a head that still starts `4C 8B D1 B8` alone
  (`syscall::is_stub_head`, test `a_head_is_unhooked_while_its_stub_prefix_is_intact`); a failed
  site or commit now logs its OS error. Observed with the DLL injected 3 s after the process
  appears (the 7.2 client, under Proton): the protector had not hooked `NtProtectVirtualMemory`
  (`4c 8b d1 b8 50 00 00 00`), every site resolved, `patched: 9 hooks`, and a local listener on
  `localhost:8080` received `GET /starlight/patchConfig`, `GET /query_region_list`,
  `POST /common/h5log/log/batch` (WinHTTP, secure flag stripped), `POST /log` and
  `POST /crash/dataUpload`; `getaddrinfo` blocked `dispatchosglobal.yuanshen.com`; the login
  screen showed network error 4201. With no listener the same, keys embedded, so the first
  `win/mod.rs` check is ticked. Injected 25 s after start, the hooks go in after the client's
  dispatch and SDK requests, which then reach the official servers: the patch must load early.
  Not tried: deploying as `Astrolabe.dll`, which waits on the exports open question.
- [11-16-2026] (12:26:42) `Astrolabe.dll` proxy and https-only fetch on
  `feat/client-astrolabe-proxy`. The 7.2 client's `Astrolabe.dll` in its plugins folder
  exports 47 `Astrolabe_*` names, not the 38 the human's decision counted; all 47 are forwarded.
  Deployed as `Astrolabe.dll` beside `Astrolabe.dll.orig` with no `config.toml` (the 7.2 client
  under Proton, a logging listener on `127.0.0.1:8080`): the game loaded the patch and found the
  original through the forwarders with no preload, `patched: 9 hooks` came 18 s before the first
  `GET /query_region_list`, and the listener got `GET /starlight/patchConfig` (answered 404, so the
  keys were embedded), the redirected `/log` and `/crash/dataUpload` posts, and `getaddrinfo`
  blocked `dispatchosglobal.yuanshen.com`; the login screen came up. With `https = true` the fetch
  sent one TLS handshake and no plain request, failed with WinHTTP error 12157, and fell back to the
  embedded keys. Original `Astrolabe.dll` restored afterwards; the restored client was not started.
- [11-16-2026] (12:33:16) Review fixes on `feat/client-astrolabe-proxy`: the deploy steps no
  longer name the client's data folder; the forwarder's last-dot split is marked as seen under
  Proton, with native Windows a new open question; the export test pins the SHA-256 of the 7.2
  names instead of their shape; a non-msvc Windows build fails in `build.rs`; the Proton note no
  longer names step 4 as Wine-specific.
- [11-16-2026] (13:26:41) Cross-branch critique: a failed fetch moving a deployment with its own
  keys onto the committed community set is a new open question; the fallback stays as the ledger
  decided until answered.
- [11-17-2026] (15:55:30) Answers applied on `feat/client-require-fetched-keys`:
  `require_fetched_keys` (default off) makes a failed fetch the failure path; the fetch has one
  overall 3 s deadline; the failure path suspends the game's other threads before the message box
  and ends with `TerminateProcess`; `DllMain` always returns TRUE. Settled without code changes:
  `rewrite_url` keeps a query after the authority, the `NtProtectVirtualMemory` repair stays as
  built. The `ServerKeyLoad` per-candidate site guard is shelved (human) and not built. In-game
  checks recorded, not run.
- [11-17-2026] (19:24:36) Review fixes on `feat/client-require-fetched-keys`: the failure path
  starts a watchdog and a `WH_CBT` hook before suspending, and the watchdog ends the process if the
  box has not activated within 5 s; suspension repeats its snapshot until a pass finds no new
  thread; a failed `TerminateProcess` falls back to `ExitProcess` instead of panicking into a
  second box; the fetch deadline lives in `deadline::run`, which reports a panicked fetch thread as
  a panic, with three Linux tests; the abandoned request stops reading at the deadline; the
  `ServerKeyLoad` limitation is back in the spec. Gate and Windows build clean; in-game checks
  recorded, not run.
- [11-18-2026] (14:15:54) From 024's build: `GET /starlight/patchConfig` is served in the shape
  above; it answers 404 when sdk's `crypto.keys_dir` has no server key, so the patch falls back to
  its embedded copy.
- [11-18-2026] (17:43:05) The scope note no longer calls hotfix revisions per-version client
  constants: they are optional operator config in 025's `[[dispatch.hotfix]]`, none built in.
- [11-26-2026] (19:04:39) Human answer 2026-11-26 to the native Windows question applied: the
  original gets a different name now. `ORIGINAL_DLL` is `AstrolabeOrig`, a dotless module name the loader
  completes to `AstrolabeOrig.dll`, moved out of `Plugins/` to beside the executable; the
  deploy steps and `DEV_SETUP.md` say so. Both proxy tests were seen failing on the old name
  first. The Proton deploy check is unticked for a rerun with the new layout; native Windows
  (PLT-238) stays unchecked.
- [11-28-2026] (08:55:41) Coverage sweep of the 16 open items against main
  (`docs/plan-sweep-077-070-009-072-066-050`). No GAP, so no code changed.
  - DONE, the record task: every check of the Tests list is in `docs/CATALOGUE.md` under PLT-1 to
    PLT-11 and PLT-238, where their runs are ticked (PLT-5's two and PLT-7's, PLT-8's first).
  - STALE, the 15 `**In-game:**` items of the Tests list: copies of those catalogue checks, which
    hold their state; the list now names the features per file. None was run in this task.
- [11-30-2026] (10:38:23) The `ServerKeyLoad` per-candidate site guard (FUT-14) built on
  `feat/map-data-key-guard`. Shelved by the human on 11-17 ("No guard"); built now because the
  build-first sprint (human, 11-30) builds every catalogue feature, on the design `078` recorded
  for its revival, whose entry moves here. Each candidate carries its prologue and a `Hook`; the
  `ServerKeyLoad` one carries its offset, the site's own bytes (`41 8B 04 24 83 C0 9C`, read from
  the 7.2 client at `0x575aa2`) and its registers, and `resolve` drops a prologue match whose site
  bytes differ, so a moved site is `Missing` and reaches the failure box. `SERVER_KEY_BUFFER` and
  `SERVER_KEY_LEN` are gone; `on_server_key` reads the resolved candidate's registers. `scan` on
  the 7.2 client still reports every site `ok` at candidate 0, `ServerKeyLoad` relocating `[4, 3]`
  bytes. Linux gate and the Windows clippy gate clean; the in-game check is recorded, not run.
- [11-30-2026] (10:52:25) FUT-14 review fixes: `every_server_key_site_covers_the_jump_detour_writes`
  decodes each site's bytes and requires the instructions the 5-byte jmp overlaps to end exactly
  at the pattern's end, refusing wildcards; `resolve`'s loop binding is `(index, candidate)` and
  its doc names the site bytes; `on_server_key` warns before leaving the key alone with no site.
  PLT-7's in-game check is unticked (its code changed) and now carries FUT-14's log lines; the
  16.3 header names the revived design. Held unmerged on `feat/map-data-key-guard` for the human's
  ack, since 078 recorded "No guard" (11-17).
- [12-07-2026] (20:43:23) The human revived FUT-14 ("Merge the guard"), reversing the 11-17 "No
  guard", so it no longer waits for an ack. Built on `feat/client-server-key-site-guard`, cut from
  current main in place of `feat/map-data-key-guard`.
- [12-13-2026] (03:40:00) R-8 (stale disconnect prompt after a server restart) on
  `fix/client-restart-dialog`, client branch `fix/client-restart-dialog`. Held for the human's ack:
  it adds three hooks outside the connect-only scope this plan's human section set. Acked by the
  human on 2026-12-13, who widened the scope to reconnect-state fixes; merged.
  - Cause, read in the 7.2 client and seen live: the KCP close (reason 6 on a restart, 5 on a kick)
    reaches the network manager's disconnect callback, whose next tick opens the "You have
    disconnected" dialog with the go-home handler as its button. The dialog is opened with repeat
    allowed and nothing closes it on a new session. When the window regains focus the manager
    starts its own reconnect after 6 s (reason `EnetPingTimeout`) whatever the dialog, and the
    timeout reasons (0, 3, 8, 10, 11 in the client's reconnect table) reconnect up to 5 times too.
    After a quick restart that reconnect logs in, so the player is back in the world under the old
    dialog; it surfaces when the UI changes, and its button logs the live session out (the gate's
    `closed by KCP: Peer { code: 1 }`). Reproduced with `kick @<uid>`: dialog at 08:18:48, focus,
    reconnect, `PlayerLoginRsp` and `PostEnterSceneRsp` at 08:19:06 under the dialog.
  - The server can't tell that relogin from the player's own: same `GetPlayerTokenReq` and
    `PlayerLoginReq` fields. So the fix is in the patch: `ErrorDialog` sets the hold once it
    returned, when the dialog's callback delegate points at `GoHome` (method pointer at +0x10;
    only the deferred disconnect handler builds that delegate), the network manager's
    `ClearOnBackHome` (every route back to the login screen, the prompt's button included) clears
    it, and `Reconnect` returns at once while it is set. `GoHome` is only resolved for its address.
    `ClearOnBackHome` also stops the reconnect timer and clears its handle, so a skipped timer
    leaves nothing behind. All four sites or none; the three detours are `extern "C-unwind"`, so a
    managed exception in an original unwinds through them.
  - Not covered: the "-1-4302" variant, a silent relogin that reaches a server still starting and
    gets `PlayerLoginRsp` -1 under a dialog with another callback. PLT-90 already keeps the gate
    from answering -1 while no game is registered, which was that dialog's cause after a restart.
  - Pure part: `ReconnectHold` in `src/reconnect.rs`, three tests written against `todo!()` and
    seen failing first. The hooks are in-game only: PLT-370's two checks, both run on the test
    client (kick and restart), with ACC-34's restart check.

