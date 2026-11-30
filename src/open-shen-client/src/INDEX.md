# Index of `src/`

The crate's modules. Everything outside `win/` is pure and tested on Linux; `win/` builds only
for Windows.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `config.rs`: `PatchConfig` (`config.toml`, `--ps-addr`, `--ps-port`, `require_fetched_keys`),
  `Origin`, `Scheme`, `Domain`, `Console`.
- `deadline.rs`: `run`, a job on its own thread waited for up to a deadline; `DeadlineError` tells
  the deadline from a panicked job.
- `keys.rs`: `PatchKeys`, the embedded keys, `parse_patch_config` for `/starlight/patchConfig`,
  `server_key_blob_from_pem`, `fingerprint`.
- `lib.rs`: Module list only.
- `pattern.rs`: `Pattern`, hex byte signatures with `?` wildcards, `find_all`.
- `pe.rs`: `PeHeaders` and `SectionHeader`, the AMD64 PE section table.
- `proxy.rs`: `ASTROLABE_EXPORTS`, the 7.2 `Astrolabe.dll` export names, and `export_arg`, which
  `build.rs` uses to forward each one to `AstrolabeOrig`, the original moved beside the executable.
- `redirect.rs`: `rewrite_url`, `host_is_redirected`, `is_blocked_dispatch_host`, `secure_flag`.
- `scan.rs`: `resolve`, `ScanReport`; a signature resolves only when it matches exactly once, with
  a mid-function site's own bytes in place.
- `sites.rs`: `Site`, `Signature`, `Candidate`, `Hook`, `ServerKeySite` and the `SIGNATURES` table,
  in resolve order.
- `syscall.rs`: `is_stub_head`, `protect_stub_head`, a system call stub rebuilt from its neighbour.
- `win/dns.rs`: `getaddrinfo` detour; the two global dispatch hosts resolve to `0.0.0.0`.
- `win/fetch.rs`: `GET /starlight/patchConfig` over WinHTTP, over the origin's scheme only, within
  one 3 s deadline through `deadline::run`; an abandoned request stops reading at the deadline;
  `FetchError` for every way it fails.
- `win/hooks.rs`: `install`: resolves every site and export, `InstallError`, then one `Transaction`
  committed with every other thread suspended.
- `win/http.rs`: `MakeInitialUrl` and `BrowserLoadUrl` detours: `rewrite_url` onto the origin, the
  query kept out of the log.
- `win/il2cpp.rs`: `read_managed_string`, `new_managed_string` through the game's own
  `PtrToStringAnsi`, and the throttled warning for a string that fails.
- `win/log.rs`: Tracing to `open-shen-patch.log` beside the executable, plus a console on
  `console = "shown"`.
- `win/memprotect.rs`: Rebuilds the head of a hooked `NtProtectVirtualMemory` from
  `NtQuerySection`, on Windows and under Wine; an intact stub is left alone.
- `win/mod.rs`: The `.drectve` holding the `Astrolabe.dll` forwarders, `DllMain`, the init thread
  (config, log, keys, memprotect, hooks) and the failure path: every other thread suspended over
  repeated snapshots, `MessageBoxW` naming the failure, `TerminateProcess(1)`; a watchdog ends the
  process if the box has not shown within 5 s.
- `win/security.rs`: `ServerKeyLoad` register stub swapping the 268-byte server key body, the
  `SignCheck` detour reporting valid, the `SdkRsaEncrypt` detour passing our SDK key XML.
- `win/winhttp.rs`: `WinHttpConnect`, `WinHttpOpenRequest` and `WinHttpCloseHandle` detours: a
  redirected domain connects to the origin, with the secure flag cleared for an http origin.
