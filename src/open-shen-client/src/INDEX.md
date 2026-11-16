# Index of `src/`

The crate's modules. Everything outside `win/` is pure and tested on Linux; `win/` builds only
for Windows.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `config.rs`: `PatchConfig` (`config.toml`, `--ps-addr`, `--ps-port`), `Origin`, `Scheme`,
  `Domain`, `Console`.
- `keys.rs`: `PatchKeys`, the embedded keys, `parse_patch_config` for `/starlight/patchConfig`,
  `server_key_blob_from_pem`, `fingerprint`.
- `lib.rs`: Module list only.
- `pattern.rs`: `Pattern`, hex byte signatures with `?` wildcards, `find_all`.
- `pe.rs`: `PeHeaders` and `SectionHeader`, the AMD64 PE section table.
- `proxy.rs`: `ASTROLABE_EXPORTS`, the 7.2 `Astrolabe.dll` export names, and `export_arg`, which
  `build.rs` uses to forward each one to `Astrolabe.dll.orig`.
  - [x] **In-game:** deploy as `Astrolabe.dll` beside `Astrolabe.dll.orig` with a listener on the
    origin; the client reaches its login screen, and the patch log shows `patched: 9 hooks` before
    the listener receives the first `GET /query_region_list`.
- `redirect.rs`: `rewrite_url`, `host_is_redirected`, `is_blocked_dispatch_host`, `secure_flag`.
- `scan.rs`: `resolve`, `ScanReport`; a signature resolves only when it matches exactly once.
- `sites.rs`: `Site`, `Signature` and the `SIGNATURES` table, in resolve order.
- `syscall.rs`: `is_stub_head`, `protect_stub_head`, a system call stub rebuilt from its neighbour.
- `win/dns.rs`: `getaddrinfo` detour; the two global dispatch hosts resolve to `0.0.0.0`.
- `win/fetch.rs`: `GET /starlight/patchConfig` over WinHTTP, over the origin's scheme only, 3 s per
  WinHTTP phase; any failure falls back to the embedded keys.
  - [ ] **In-game:** run the servers with a `crypto.keys_dir` holding a freshly generated RSA-2048
    key set and the same unmodified DLL; the patch log names the fetched keys and login works.
  - [x] **In-game:** with `https = true` and a plain HTTP listener on the port, the listener
    receives no plain `GET /starlight/patchConfig` and the patch log names the embedded keys.
- `win/hooks.rs`: `install`: resolves every site and export, `InstallError`, then one `Transaction`
  committed with every other thread suspended.
- `win/http.rs`: `MakeInitialUrl` and `BrowserLoadUrl` detours: `rewrite_url` onto the origin, the
  query kept out of the log.
  - [ ] **In-game:** start the all-in-one on `http://localhost:8080`, then the patched client; sdk's
    log shows `/starlight/patchConfig`, the SDK and `/query_region_list` requests arriving, the patch
    log names the fetched keys, and the login screen offers the Open Shen region.
  - [ ] **In-game:** open an in-game web page (announcements); the log shows the `BrowserLoadUrl`
    redirect and the page request reaches the origin.
- `win/il2cpp.rs`: `read_managed_string`, `new_managed_string` through the game's own
  `PtrToStringAnsi`, and the throttled warning for a string that fails.
- `win/log.rs`: Tracing to `open-shen-patch.log` beside the executable, plus a console on
  `console = "shown"`.
- `win/memprotect.rs`: Rebuilds the head of a hooked `NtProtectVirtualMemory` from
  `NtQuerySection`, on Windows and under Wine; an intact stub is left alone.
- `win/mod.rs`: `DllMain`, the init thread (config, log, keys, memprotect, hooks) and the failure
  path: `MessageBoxW` naming the failed sites, then `ExitProcess(1)`.
  - [x] **In-game:** deploy the DLL with no `config.toml` and no server running and start the
    client; `open-shen-patch.log` appears in the game folder, names the embedded keys with
    fingerprint `c2fa85c0e7092238`, lists every Required site as installed, and the client shows a
    network error instead of reaching an official server.
  - [ ] **In-game:** start the client with `--ps-addr 127.0.0.2 --ps-port 8081` and a server
    listening there; the log shows that origin and login works.
  - [ ] **In-game:** restore `Astrolabe.dll.orig`; the client starts as before the patch.
- `win/security.rs`: `ServerKeyLoad` register stub swapping the 268-byte server key body, the
  `SignCheck` detour reporting valid, the `SdkRsaEncrypt` detour passing our SDK key XML.
  - [ ] **In-game:** log in with an account and its password; sdk decrypts the password with the
    committed `password.der`, `GetPlayerTokenRsp` is accepted and the avatar spawns.
- `win/winhttp.rs`: `WinHttpConnect`, `WinHttpOpenRequest` and `WinHttpCloseHandle` detours: a
  redirected domain connects to the origin, with the secure flag cleared for an http origin.
  - [ ] **In-game:** on the login screen use the account login dialog; the log shows
    `WinHttpConnect` redirected to the origin with the secure flag stripped, and sdk answers it.
  - [ ] **In-game:** with the compose proxy serving HTTPS on a domain and `config.toml` set to
    that address with `https = true` and port 443, log in; the secure flag is kept and login
    succeeds.
