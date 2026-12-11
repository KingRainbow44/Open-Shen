# Client patch: `--server <url>` and the `offline` edition

(Local paths in the brief below are elided.)

## Feature 1: `--server <url>` launch argument (patch)
Decided by the human:
- The user passes a URL such as `https://openshen.net` or `https://openshen.net/server.json`. A URL with an empty path or `/` fetches `<url>/server.json`; any other path is fetched as given. A scheme-less `host[:port]` (what the YS Compass launcher passes today, e.g. `127.0.0.1:8085`) is treated as `http://`.
- The JSON is flat camelCase key-value pairs: `sdkServer` (URL of the SDK server), `dispatchServer` (URL of the dispatch server), `sdkKey` (RSAKeyValue XML, the same format `/starlight/patchConfig`'s `sdkKey` uses; absent means the client keeps its own SDK key, like `useSdkRsa: false` today), `dispatchKey` (SPKI PEM, the same format as today's `checkSignKey`).
- SDK traffic goes to `sdkServer`, dispatch traffic to `dispatchServer`. Today the patch sends every redirected domain to one origin (`redirect.rs`, `win/http.rs`, `win/winhttp.rs`, `win/dns.rs`): split it so each request goes to the right one. Work out from the code and the server's routes which hosts/paths are dispatch and which are SDK.
- A fetch or parse failure with `--server` given: message box naming the failure, then exit (the existing failure path in `win/mod.rs`). No fallback.
- Without `--server`, behaviour stays as today: localhost (or `config.toml` / `--ps-addr` / `--ps-port`) and `/starlight/patchConfig`, falling back to the built-in keys.
Server side (outer repo): serve `GET /server.json` next to `/starlight/patchConfig` (`src/open-shen-sdk/src/http/patch.rs`, the router in `src/open-shen-sdk/src/http/mod.rs`, the all-in-one in `src/open-shen/src/all_in_one/`) with those four keys, filled from the server's own config (its public SDK and dispatch URLs; find what config already exists for advertised addresses). Keep `/starlight/patchConfig` working.

## Feature 2: `offline` cargo feature (patch)
A compile flag; the offline edition lets the patch run the whole server stack. Decided:
- At startup the patch reads `HKEY_LOCAL_MACHINE\Software\Open Shen` (HKLM ONLY, never HKCU: the game, and so the patch, runs elevated, and HKCU is writable by any unelevated process; that would be a privilege escalation): `ServerPath` (REG_SZ, full path of the server executable), `ServerSha256` (REG_SZ, lowercase hex SHA-256 of that file), `UserDir` (REG_SZ, the server's data folder holding `resources.zip`). The installer (another agent, in parallel) writes these in its elevated step; use exactly these names.
- If the keys are absent or the file doesn't exist: behave like the regular edition and log it. If the hash doesn't match: message box, exit, never run the file.
- Open the file with a share mode that denies write and delete, hash it through that handle, and start the process from the same path while still holding the handle (no swap between check and launch). Verify on Windows semantics that `CreateProcessW` can still open it.
- Start the server so it uses `UserDir`; mirror how the YS Compass launcher starts its Local server (search for where it spawns `open-shen`: arguments, config, ports, resources) and the installer layout (the installer's `README.md`). Read only; don't edit those repos.
- Wait for the server's HTTP to answer (within a deadline, via `deadline.rs`) before the game continues, then route the client to it (localhost, the port the server uses) and fetch its keys from it.
- When the game exits, stop the server gracefully (it saves on Ctrl+C/INT; a hard kill loses unsaved players), with a job object or similar as the backstop so it never outlives the game.
- Linux too (human: "both now"): under Wine the installer writes the same keys into the prefix's registry with a `Z:\` path, and `ServerPath` may be a native Linux ELF. Detect that, verify the hash the same way, and start it as a native process from inside Wine (research how: Wine can start Unix executables; check what works in Proton/Wine today, e.g. `CreateProcessW` on an ELF, `start.exe /unix`). Graceful stop must work there too (SIGINT to the native process). Under Wine there is no privilege boundary, so the HKLM rule is about Windows.

## Process (`testing.md`)
1. Design first: write `docs/agents/091_SERVER_URL_AND_OFFLINE.md` in the outer worktree (plan format per `docs/agents/README.md`): types, signatures, routing table, registry contract, launch/stop sequence for Windows and Wine, which parts get unit tests and which get in-game checks.
2. Tests first for the pure parts (URL normalisation, `server.json` parsing, routing decisions, hash compare, registry value parsing, ELF detection, the server's `/server.json` body): watch them fail, then implement.
3. `win/` code builds only for Windows: build both editions with `cargo xwin` through bq. Linux unit tests via bq too.
4. Record in-game checks, unticked, in `docs/CATALOGUE.md` under a client patch feature (add one if missing; read the catalogue's "How to use"), and update `docs/CHECKLIST.md` per its rules. Update the INDEX.md files and `config.example.toml`/`README.md` for the new flag and feature.
5. Commit on your branches in small commits following `git log --oneline -30` style in each repo, signed: `git commit -S -F <msgfile>`. No co-author or session lines. Never push, never merge to main.

---

# Agent - Design

## Routing

The server side already draws the line: the compose's Caddy sends `/query_region_list`,
`/query_cur_region` and `/query_security_file` to dispatch and everything else to sdk.

| Request | Hooked at | Goes to |
|---|---|---|
| URL path `/query_region_list` or `/query_security_file` | `MakeInitialUrl`, `BrowserLoadUrl` | `dispatchServer` |
| URL path `/query_cur_region...` | same | left alone (its host comes from the region list) |
| Any other http(s) URL | same | `sdkServer` |
| A URL already on either origin | same | left alone |
| `WinHttpConnect` to a redirected domain | `winhttp.rs` | `sdkServer`, secure flag cleared only for an http `sdkServer` |
| `getaddrinfo` of the two global dispatch hosts | `dns.rs` | `0.0.0.0`, unchanged |

WinHTTP only sees the host at connect time, and only the SDK's own requests use it, so it goes to
`sdkServer`. Without `--server` both origins are the configured one, which is today's behaviour.

## Types and signatures (client crate)

Pure, tested on Linux:

- `config.rs`
  - `ServerUrl { origin: Origin, path: String }`, `ServerUrl::parse(&str) -> Result<Self, ConfigError>`:
    scheme-less is http, an empty path or `/` becomes `/server.json`, the query is kept, the
    fragment dropped, only http and https.
  - `parse_origin(&str) -> Result<Origin, ConfigError>`: a `sdkServer`/`dispatchServer` value,
    scheme required, no path past `/`.
  - `Origins { sdk: Origin, dispatch: Origin }`, `Origins::single(Origin)`.
  - `PatchConfig::server: Option<ServerUrl>`, set by `--server <url>` in `apply_args`, never read
    from `config.toml`.
- `keys.rs`: `parse_server_json(&[u8]) -> Result<(Origins, PatchKeys), KeyError>`.
- `redirect.rs`: `rewrite_url(&Origins, &str) -> Rewrite`, `Service::{Sdk, Dispatch}`,
  `service_for_path(&str) -> Service`.
- `offline.rs`
  - `Install { server_path: String, server_sha256: [u8; 32], user_dir: String }`,
    `Install::from_values(Option<String> x3) -> Result<Option<Install>, OfflineError>`: any value
    missing is `None` (regular edition), a malformed hash or an empty path is an error.
  - `parse_sha256_hex(&str) -> Option<[u8; 32]>` (64 lowercase hex digits only).
  - `is_elf(&[u8]) -> bool` (`7f 45 4c 46`).
  - `server_config(resources: &str) -> String`: YS Compass's local-only default `open-shen.toml`,
    byte for byte, so Compass later takes it as its own file.
  - `http_port(&str) -> Option<u16>` (`[sdk.http] listen`), `stop_wait(&str) -> Duration`
    (`[server] shutdown_timeout_ms`, default 90 s, plus 5 s).
  - `command_line(&[&str]) -> String`: MSVC argv quoting, which Wine's `build_argv` reads back.
  - `WINE_WRAPPER`: the `/bin/sh -c` script that runs a native server (below).

Windows only:

- `win/fetch.rs`: `get(&Origin, &str path, deadline)` returning the body; `patch_config(&Origin)`
  and `server_json(&ServerUrl)` on top of it.
- `win/offline.rs` (feature `offline`): `start(game_dir) -> Result<Option<Local>, OfflineError>`,
  `Local::wait_ready(deadline)`, `stop()` (DLL detach).

## Init order

- `--server`: fetch `server.json` (3 s deadline) -> keys and origins, or the failure box -> hooks.
- Otherwise: hooks with the configured origin (offline: `127.0.0.1:<port>` of the started server)
  -> offline only: wait for `/healthz` -> fetch `/starlight/patchConfig` -> keys.
- The keys sit in a `OnceLock`; every hook that sends the game to a server, or swaps a key, waits
  on it (`OnceLock::wait`). So the game blocks at its first request, not before, while the local
  server loads its pack, and never reaches a server unhooked.

## Offline edition

Registry contract: `HKLM\Software\Open Shen` (64-bit view), REG_SZ `ServerPath`, `ServerSha256`,
`UserDir`. Read with `RegGetValueW`, nothing from HKCU.

Server layout, as YS Compass runs its Local server: working folder `<UserDir>\server`, argument
`--config <UserDir>\server\open-shen.toml`, `[resources] path = <UserDir>\resources.zip`, keys
from `resources/keys` under the working folder, `OPEN_SHEN_ADMIN_TOKEN` set to 32 random
alphanumerics (Compass's config has an `[admin]` token the server refuses to start without). A
missing `open-shen.toml` is written from `server_config`; an existing one is used as it is, and
its `[sdk.http] listen` port is where the client goes.

Windows:

1. Open `ServerPath` with `GENERIC_READ` and `FILE_SHARE_READ` only: no writer, no delete, no
   rename while the handle lives. Hash it through the handle.
2. Mismatch: message box and exit. An ELF outside Wine: message box and exit.
3. Start it from the same path while the handle is held. The image open asks for execute and
   read access with read and delete sharing: execute counts as read for sharing, our handle holds
   read only, so it succeeds. The server never runs elevated (human, 2026-12-11): the exe, its
   folder and `UserDir` are user-writable (a swap before the hash, a DLL beside the exe, hostile
   files in `UserDir`), so an elevated server is an escalation path whatever the hash says. The
   hash stays as an integrity check. `launch(game_elevated, shell_token)` decides:

   | Game elevated | Unelevated shell token | Launch |
   |---|---|---|
   | no | any | `Plain`: `CreateProcessW` with the game's own token |
   | yes | yes | `ShellToken`: `CreateProcessWithTokenW` with the shell's token |
   | yes | no | `Refuse`: message box and exit, never an elevated server |

   The shell's token: `GetShellWindow` -> `GetWindowThreadProcessId` -> `OpenProcess` ->
   `OpenProcessToken` -> `DuplicateTokenEx` (primary), refused when `TokenElevation` says the
   shell itself is elevated (UAC off). An unelevated game never tries it:
   `CreateProcessWithTokenW` needs `SeImpersonatePrivilege`, which only the elevated token holds,
   and its own token is already the user's. Flags: suspended, new hidden console, new process
   group, Unicode environment; stdout and stderr to `<UserDir>\server\open-shen.log`. On the
   plain path that log is the only inherited handle (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`); the
   secondary logon service takes no attribute list and passes the std handles alone.
4. Assign it to a job with `KILL_ON_JOB_CLOSE`, resume it, close the file handle.
5. Stop: on `DLL_PROCESS_DETACH` at process exit, attach to the server's console, send
   `CTRL_BREAK_EVENT` to its process group (the server takes Ctrl+Break as its shutdown signal),
   wait up to `stop_wait`. A game that dies without running DLL detach (crash, `TerminateProcess`)
   closes the job handle, which kills the server: the backstop.

Wine (`wine_get_version` in ntdll):

1. Same open and hash. `ServerPath` converts with `wine_get_unix_file_name`.
2. An ELF starts through `CreateProcessW` on `/bin/sh` (its DOS path from
   `wine_get_dos_file_name`): Wine's `NtCreateUserProcess` forks and execs a non-PE image. It
   hands back no process handle and no pid, so `WINE_WRAPPER` does the watching:
   - runs the server in the background with its output in `open-shen.log`;
   - reads the heartbeat file once a second; the game rewrites it once a second from its own
     thread. Five reads in a row without a change mean the game is gone: `SIGTERM`, then
     `SIGKILL` once `stop_wait` passes. Not `SIGINT`: a non-interactive `sh` starts its
     background jobs with `SIGINT` ignored, and the server takes `SIGTERM` the same way;
   - writes the server's exit code to `.offline-exit`, which the readiness wait reads to stop
     early.
   Counting unchanged reads instead of comparing clocks keeps a suspended machine from stopping
   a live game's server on resume.
3. A PE server under Wine takes the Windows path without the token change.

Readiness: `GET /healthz` on `127.0.0.1:<port>` every 500 ms within one 300 s deadline through
`deadline::run` (Compass waits as long: pack loading); a server that exits first ends the wait.
Failure: message box naming the log, then exit.

`--server` wins over the offline server: with it given, nothing is started.

## Server side

- `[dispatch] public_url` is the only advertised address in the config. `sdkServer` is the
  request's own origin (the announcement board's `base_url`: trusted proxy headers, then `Host`,
  then the listen address); `dispatchServer` is `[dispatch] public_url` when the shared file
  sets one, else the same origin (the all-in-one and the compose's Caddy serve both there).
- `patch::ServerKeys::new(&PublicKey, Option<&PublicKey>)`, encoded once at startup into
  `SdkState::server_keys`; `patch::server_json_body(sdk, dispatch, &ServerKeys) -> String`.
  `GET /server.json` answers it, 404 without a server key like `/starlight/patchConfig`.
- `SdkConfig::dispatch_url`, read by the sdk's `load_config` from `[dispatch] public_url` through
  a lenient struct, so the rest of `[dispatch]` stays dispatch's to check.

## Tests and in-game checks

Unit tests: URL normalisation, origin parsing, `server.json` parsing, routing, registry value
parsing and the hash format, ELF detection, the config template (golden against Compass's
default), port and stop-wait reading, command-line quoting, and the sdk's `/server.json` body and
route.

In-game (unticked in `docs/CATALOGUE.md`, PLT-320 and PLT-322 in 14.1, PLT-321 in 14.4): `--server` against a server with
`/server.json`, split origins, a bad URL's failure box; the offline edition starting, routing to,
and stopping the local server on Windows and under Proton, the hash-mismatch box, and the absent
registry keys falling back to the regular edition.
