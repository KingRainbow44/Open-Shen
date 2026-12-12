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
- If a value is absent: behave like the regular edition and log it. If the recorded `ServerPath` or `UserDir` can't be opened: message box (under Wine with the `flatpak override` that shows them), exit. If the hash doesn't match: message box, exit, never run the file.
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
  - `server_arg(&[String]) -> Result<Option<ServerUrl>, ConfigError>`: `--server <url>` or
    `--server=<url>`, read apart from `apply_args`, so a bad `--ps-port` before it cannot hide
    it; any error is the failure box. Never read from `config.toml`.
  - `ServerUrl::without_query()`: what the log and the box show, since a query may carry a token.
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
    byte for byte, so Compass later takes it as its own file. Its test checks the pack path
    quoting and the local listeners, not a golden copy of Compass's file.
  - `http_port(&str) -> Option<u16>` (`[sdk.http] listen`), `stop_wait(&str) -> Duration`
    (`[server] shutdown_timeout_ms`, default 90 s, plus 5 s).
  - `command_line(&[&str]) -> String`: MSVC argv quoting, which Wine's `build_argv` reads back.
  - `environment_block(Vec<(String, String)>, &str) -> Vec<u16>`: drops any case of an inherited
    `OPEN_SHEN_ADMIN_TOKEN`, adds ours, sorts by upper-cased name as Windows expects.
  - `WINE_WRAPPER`: the `/bin/sh -c` script that runs a native server (below), `WINE_IDLE_BEATS`.

Windows only:

- `win/fetch.rs`: `get(&Origin, &str path, deadline)` returning the body; `patch_config(&Origin)`
  and `server_json(&ServerUrl)` on top of it.
- `win/offline.rs` (feature `offline`): `start() -> Result<Option<Local>, OfflineError>`,
  `Local::wait_ready()`. Nothing runs at DLL detach.
- `win/fetch.rs`: `FetchError::server_json_headline`, the box's first line per cause.

## Init order

- Config and arguments; a bad `--server` is the failure box here, before anything else.
- memprotect, then the hooks, always first: no request leaves unhooked.
- `--server`: fetch `server.json` (3 s deadline) -> origins, keys, or the failure box naming the
  cause (404, invalid JSON, timeout, unreachable).
- Otherwise: offline only, start the server -> origins (the configured one, or
  `127.0.0.1:<port>` of the started server) -> offline only, wait for `/healthz` -> fetch
  `/starlight/patchConfig` -> keys.
- Origins and keys sit in two `OnceLock`s, origins set first. Every hook that moves a request
  waits on the origins, every hook that reaches a server or swaps a key on the keys
  (`OnceLock::wait`). The game's own thread blocks at its first request, not before, for at most
  the 3 s fetch with `--server`, or the offline start plus 300 s of readiness plus the 3 s key
  fetch. A failure in that window is the failure box, which suspends the waiting threads.

## Offline edition

Registry contract: `HKLM\Software\Open Shen` (64-bit view), REG_SZ `ServerPath`, `ServerSha256`,
`UserDir`. Read with `RegGetValueW`, nothing from HKCU.

Server layout, as YS Compass runs its Local server: working folder `<UserDir>\server`, argument
`--config <UserDir>\server\open-shen.toml`, `[resources] path = <UserDir>\resources.zip`, keys
from `resources/keys` under the working folder, `OPEN_SHEN_ADMIN_TOKEN` set to 32 random
alphanumerics (Compass's config has an `[admin]` token the server refuses to start without). A
missing `open-shen.toml` is written from `server_config`; an existing one is used as it is, and
its `[sdk.http] listen` port is where the client goes. The config stays byte for byte Compass's,
`token_env` included, so Compass keeps taking the file as its own: the token travels in the
environment, never in the file and never on a command line (any local user can read another's
`/proc/<pid>/cmdline`).

A missing value is no install (regular edition, a log line). With all three values recorded, a
`ServerPath` or `UserDir` the game can't open (`NotFound`) is a box, never the regular edition:
under Proton it is usually a Flatpak launcher (Twintail) whose sandbox only sees the folders it
was given, and the installer's Linux defaults (`~/.local/share/...`, `~/.config/...`) are not
among them. Under Wine the box gives `flatpak override --user --filesystem='<folder>' ...
<FLATPAK_ID>` for every unseen folder (`flatpak_override` over the `wine_get_unix_file_name`
paths, which Wine builds for folders it can't see too); without
`FLATPAK_ID` it names the folders; on Windows it says to run the installer again.

Windows:

1. Open `ServerPath` with `GENERIC_READ` and `FILE_SHARE_READ` only: no writer, no delete, no
   rename while the handle lives. Hash it through the handle.
2. Mismatch: message box and exit. An ELF outside Wine: message box and exit.
3. Start it from the same path while the handle is held. The image open asks for execute and
   read access with read and delete sharing: execute counts as read for sharing, our handle holds
   read only, so it succeeds. The server never runs elevated when a lower level exists (human,
   2026-12-11): the exe, its folder and `UserDir` are user-writable (a swap before the hash, a DLL
   beside the exe, hostile files in `UserDir`), so an elevated server is an escalation path
   whatever the hash says. The hash stays as an integrity check. With UAC really off the server
   starts anyway (human, 2026-12-11): every process of that user already runs elevated, so there
   is no lower privilege level to protect. `elevation(elevated, kind, enable_lua,
   same_user_as_shell)` decides from the game's `TokenElevation` and `TokenElevationType`,
   `EnableLUA` (REG_DWORD under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System`)
   and whether the game's `TokenUser` SID equals the desktop shell's. `UacOff` needs all three:
   `EnableLUA` is 0 (missing or unreadable counts as UAC on), the game's token is elevated with
   `TokenElevationTypeDefault`, and its user is the shell's. Anything else elevated is
   `Elevated`, among it the built-in Administrator with UAC on (also `Default`, unsplit), a game
   run as SYSTEM or as another admin through runas or a credential prompt, a full-token network
   logon, any other elevation type, and a shell that can't be read. The UAC slider at "Never notify" leaves
   `EnableLUA` at 1, so it is not UAC off. `launch(game, unelevated_shell_token)` then decides:

   | Game | Unelevated shell token | Launch |
   |---|---|---|
   | `Unelevated` | not asked | `Plain`: `CreateProcessW` with the game's own token |
   | `UacOff` | ignored (the shell is elevated too) | `Plain`: `CreateProcessW` with the game's own, elevated token |
   | `Elevated` | yes | `ShellToken`: `CreateProcessWithTokenW` with the shell's token |
   | `Elevated` | no | `Refuse`: message box and exit, never an elevated server |

   `UacOff` uses the game's token, not the shell's: nothing of that user runs lower, so the
   seclogon detour gains nothing. `UserDir` is then touched as the game, unimpersonated, which is
   safe for the same reason. `Elevated` with another user than the shell's runs the server as
   the desktop user when the shell is unelevated. Refusing stays for `Elevated` without an
   unelevated shell token (no shell window, the shell unreadable, or an elevated shell): the box
   says to start the game without "Run as administrator", or to make sure Explorer is running.

   The shell's token: `GetShellWindow` -> `GetWindowThreadProcessId` -> `OpenProcess` ->
   `OpenProcessToken` -> `DuplicateTokenEx` (primary). It serves the SID check whatever its
   elevation, and is used to start the server only when `TokenElevation` says it is unelevated.
   Only an elevated game looks it up: `CreateProcessWithTokenW` needs `SeImpersonatePrivilege`,
   which only the elevated token holds, and an unelevated game's token is already the user's.
   The token is taken before any file is touched, so a refused launch writes nothing.
4. `UserDir` is user-writable, so a junction or object-manager link there could turn an elevated
   create into an arbitrary one. With the shell's token, every `UserDir` operation (the `server`
   folder, the config read and write, the log create) runs while impersonating it
   (`ImpersonateLoggedOnUser`, `RevertToSelf` on drop), and the log handle the server gets was
   opened with the user's access only. The spawn itself runs unimpersonated:
   `CreateProcessWithTokenW` needs the game's `SeImpersonatePrivilege`.
5. One server at a time: `CreateMutexW("Local\OpenShenOfflineServer")`, already there (or
   access denied, another session's) is a box. The mutex is duplicated into the server while it
   is suspended, so it stays claimed until the server's last save, and a quick relaunch waits.
   Then nothing may answer on `127.0.0.1:<port>` (500 ms connect probe), else a box: a stale
   server's `/healthz` must not pass for ours.
6. Flags: suspended, new hidden console, Unicode environment (sorted, any case of an inherited
   admin token dropped); stdout and stderr to `<UserDir>\server\open-shen.log`, inheritable only
   across the `CreateProcess*` call. On the plain path that log is the only inherited handle
   (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`); the secondary logon service takes no attribute list and
   passes the std handles alone. Arguments: `--config <path> --watch-pid <game pid>`.
7. Resume it, close the file handle. A failed `ResumeThread` terminates the suspended server and
   is a start failure, so the instance mutex isn't held by a child that never runs.
8. Stop: the server watches the game itself. `--watch-pid` (bootstrap, both the all-in-one and
   the lone servers) opens the pid with `SYNCHRONIZE` on Windows, polls `kill(pid, 0)` every
   500 ms on Unix, and requests the normal graceful shutdown once it exits, however it exits:
   quit, crash, `TerminateProcess`, Task Manager. A pid it cannot open fails the server's start,
   which the readiness wait reports. Elevated game, unelevated server: a process's
   `SYNCHRONIZE` maps to execute access, which the mandatory label leaves open to a medium
   process; that the elevated game's DACL grants it too is unverified until the in-game Task
   Manager check runs. If it does not, every offline start fails loudly, never silently.
   There is no job: `KILL_ON_JOB_CLOSE` kills before the save, and without it a job does nothing.
   Nothing runs at `DLL_PROCESS_DETACH` (no wait under the loader lock, nothing read from the
   user-writable config there).

Wine (`wine_get_version` in ntdll):

1. Same open and hash. `ServerPath` converts with `wine_get_unix_file_name`.
2. An ELF starts through `CreateProcessW` on `/bin/sh` (its DOS path from
   `wine_get_dos_file_name`): Wine's `NtCreateUserProcess` forks and execs a non-PE image. It
   hands back no process handle and no pid, so `WINE_WRAPPER` does the watching:
   - makes the admin token itself (`tr -dc A-Za-z0-9 </dev/urandom | head -c 32`) and sets it
     on the server's command alone. Proton hands a native child the game's Unix environment and
     drops the `CreateProcessW` block (seen 2026-12-12 with a probe program: neither
     `CreateProcessW` with an explicit block nor `start /unix` passed a variable), so the Wine
     path passes no block at all;
   - runs the server in the background with its output in `open-shen.log`;
   - reads the heartbeat file once a second; the game rewrites it once a second from its own
     thread. `WINE_IDLE_BEATS` (30) reads in a row without a change mean the game is gone, long
     enough for a pack load or a busy wineserver to stall the heartbeat thread: `SIGTERM`, then
     `SIGKILL` once `stop_wait` more seconds pass, counted in the same loop. Not `SIGINT`: a
     non-interactive `sh` starts its background jobs with `SIGINT` ignored, and the server takes
     `SIGTERM` the same way. The Wine pid the patch knows is not a Unix pid, so `--watch-pid`
     cannot serve here;
   - a `sleep 1` that fails waits out the current second on `/proc/uptime` (read with the
     `read` builtin) and counts as that second, so the idle and kill counts keep real time; it
     forks nothing then, but spins one core until `sleep` works again or the server is gone. The
     heartbeat is read with `read` too, so a live game keeps its server while every exec fails. On 2026-12-12 `sleep` failed at once with
     `libc.so.6: cannot open shared object file` 30 times in a row inside the Proton container
     (game.log, as a second `proton runinprefix` injected a DLL), so the first loop counted 30
     still reads in milliseconds, sent `SIGTERM`, and its killer's failing `sleep` sent
     `SIGKILL` at once: the server died 13 s after answering, exit 137. Skipping failed reads
     instead left a wrapper whose `sleep` never worked again spinning forever, never stopping
     the server;
   - leaves no process behind: the old `(sleep $6; kill -KILL) &` timer was a subshell, and
     killing it left its `sleep` running for the whole `stop_wait`, which kept the
     pressure-vessel container (and Twintail's "running" state) alive ~2 minutes after a quit.
     The loop now exits within a second of the server;
   - appends to `open-shen.log`, so a server still saving from the last session keeps its lines
     (the mutex dies with the game here, so the port probe is the second-instance guard);
   - writes the server's exit code to `.offline-exit-<run>`, a name new for each start, which
     the readiness wait reads to stop early. A wrapper left from the last game writes its own
     name, so it can't fail the new wait; the start removes earlier runs' files.
   Counting unchanged reads instead of comparing clocks keeps a suspended machine from stopping
   a live game's server on resume.
3. A PE server under Wine takes the Windows path without the token change, `--watch-pid`
   included (Wine pids work between Wine processes).
4. The executable handle guards nothing under Wine: the native exec runs after the patch has
   closed it and Unix ignores share modes. Wine has no privilege boundary, so the hash stays an
   integrity check only.

Readiness: `GET /healthz` on `127.0.0.1:<port>` every 500 ms within one 300 s deadline through
`deadline::run` (Compass waits as long: pack loading). Each round checks the server's exit
first, then `/healthz`, so ours exiting on a taken port never passes on another server's answer.
Failure: message box naming the log, then exit. A server that exited is named with
`exit_reason` over the log from the length it had before the start (the Wine log is appended
to), read as the shell's token when the server got it: its first `ERROR`, else the first line
tracing didn't write (the dynamic loader's or a panic's), else the last line. An `ERROR`
line shows its message without the tracing target; only the level field counts, not the word.

The Linux server runs inside the launcher's Steam Runtime container (pressure-vessel), not on
the host, so it must be built against a glibc no newer than the runtime's: 2.41 in `steamrt4`
(Twintail's Proton-CachyOS SLR), 2.31 in `sniper`. A build on a newer host fails with
``libm.so.6: version `GLIBC_2.43' not found``, which the box now shows. The release CI builds the
Linux server on `ubuntu-24.04` (2.39), not `ubuntu-latest` (26.04, 2.43), and fails when
`objdump -T` shows a `GLIBC_` version above 2.41: fine for `steamrt4`, too new for `sniper`.

Known and left as they are (human to decide):

- Offline trusts whatever answers on the local port once ours is up, as the regular edition
  trusts `localhost`.
- With UAC really off the server runs elevated. Another standard account on the PC that can
  write the server's folder or `UserDir` (a custom folder on a non-system drive, say) could plant
  files the elevated server loads. No owner or ACL check is done on either.

`--server` wins over the offline server: with it given, nothing is started.

## Server side

- `sdkServer` is `[sdk] public_url` when set, else the request's own origin (the announcement
  board's `base_url`: trusted proxy headers, then `Host`, then the listen address), which must
  pass `patch::http_origin` (`scheme://host[:port]`, the client's `parse_origin` rules) or the
  answer is 400. `dispatchServer` is `[dispatch] public_url` when the shared file sets one, else
  the same origin (the all-in-one and the compose's Caddy serve both there). The infra compose
  sets `OPEN_SHEN__SDK__PUBLIC_URL` to `https://$PUBLIC_DOMAIN` when a domain is set, empty
  otherwise; empty counts as unset. `Cache-Control: no-store`.
- `load_config` holds both `public_url`s to bare origins (trailing `/` dropped, scheme
  lowercased), so the sdk never serves a value the patch refuses.
- `patch::ServerKeys::new(&PublicKey, Option<&PublicKey>)`, encoded once at startup into
  `SdkState::server_keys`; `patch::server_json_body(sdk, dispatch, &ServerKeys) -> String`.
  `GET /server.json` answers it, 404 without a server key like `/starlight/patchConfig`.
- `SdkConfig::dispatch_url`, read by the sdk's `load_config` from `[dispatch] public_url` through
  a lenient struct, so the rest of `[dispatch]` stays dispatch's to check; `SdkConfig::public_url`.
- bootstrap: `ServerArgs::watch_pid` (`--watch-pid <pid>`), `shutdown_when_exits(pid)`.

## Tests and in-game checks

Unit tests: URL normalisation, origin parsing, `--server` argument forms and errors, the URL
without its query, `server.json` parsing, routing, registry value parsing and the hash format,
ELF detection, the config template's quoting and listeners, port and stop-wait reading,
command-line quoting, the environment block, the Wine wrapper's exit code, its `SIGTERM` on a
still heartbeat, its own admin token, no process left once the server stops, `SIGKILL` for a
server that ignores `SIGTERM`, no `SIGTERM` for a short `sleep` failure or a live heartbeat while
every `sleep` fails, and `SIGTERM` then `SIGKILL` without a spin when `sleep` never works (Linux), `exit_reason`, `flatpak_override`, bootstrap's `--watch-pid` parsing and process watch (Unix), and the
sdk's `/server.json` body, route, `public_url`, origin check, forwarded origin and no-store.

In-game (unticked in `docs/CATALOGUE.md`, PLT-320 and PLT-322 in 14.1, PLT-321 in 14.4): `--server` against a server with
`/server.json`, split origins, a bad URL's failure box; the offline edition starting, routing to,
and stopping the local server on Windows and under Proton, the Proton container gone within
seconds of the server, a DLL injected right after the start, a killed or crashed game still
saving (Windows and Proton), the Flatpak box with its `flatpak override`, the glibc box, the hash-mismatch box and a matching hash starting, the absent
registry keys falling back to the regular edition, an older server's 404, an invalid `--server`,
the `--server=` form, a port in use, a second instance, and a restart under Proton while the last
server is still saving.

## Bare host fallback and the third-party login page

Decided by the human (12-11):

- `--server <bare host>`, no scheme and no port (`openshen.net`, `openshen.net/eu.json`), tries
  `https://host`, `http://host`, then `http://host:8080`, each with the typed path (an empty path
  or `/` is `/server.json`). The first to answer 200 with a valid `server.json` wins and is logged.
  An explicit scheme or port is tried alone, as typed. When none answers, the box says none of
  the addresses served a valid `server.json` and lists every URL tried with its cause (with a
  hint when every cause was a 404); a single URL keeps today's headline.
- The login panel's Google, X and Facebook buttons open the player's browser through the native
  SDK's `ShellExecuteW` on `<web_host>/single-page/third-party-oauth.html?...`. A detour on
  `shell32!ShellExecuteW` moves only that path, on a redirected domain, onto `sdkServer` with
  `rewrite_url`; every other call passes through untouched.

Types and signatures:

- `config.rs`: `ServerUrl::candidates(&str) -> Result<Vec<ServerUrl>, ConfigError>`, never empty;
  `server_arg` returns `Option<Vec<ServerUrl>>`.
- `redirect.rs`: `THIRD_PARTY_OAUTH_PATH`, `is_third_party_oauth_page(&str, &[Domain]) -> bool`.
- `win/mod.rs`: `first_server_json(&[ServerUrl], &Path) -> (Origins, PatchKeys)`, each try within
  the existing 3 s fetch deadline, so a bare host waits 9 s at most.
- `win/shell.rs`: the `ShellExecuteW` detour, one more optional hook, logged and counted only
  when installed (`patched: 10 hooks` with `BrowserLoadUrl` found and `ShellExecuteW` installed).
  A login page on a host that is not a redirected domain passes through and logs that host once.
  A bare host that wins over plain http after a failed https warns.

Unit tests: the candidate list (bare host, bare host with a path, explicit scheme, explicit
port, IPv6), the third-party page decision (path, redirected host, port and case, other paths and
hosts, non-http files) and its rewrite keeping the query. In-game (PLT-320, PLT-325): a bare host
reaching an https server, one reaching only `:8080`, none answering; a third-party button opening
the SDK's page.
