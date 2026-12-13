# Index of `src/`

Sources of `open-shen-plugin-host`. `PluginHost::new` discovers, checks and loads the plugins;
the game's glue asks a `LoadedPlugin` for world and thread instances.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `bindings.rs`: `bindgen!` over the SDK's `wit/` folder, re-exported as `wit`.
- `engine/cache.rs`: `CompileCache` under `[plugins] cache_dir`, keyed by module hash and engine
  config; HMAC-tagged so only files this host wrote are deserialised.
- `engine/mod.rs`: The process's `Engine` (component model, epoch interruption), its 1 ms epoch
  ticker thread, the shared `Linker` (WASI 0.2 with `wasi:http`) and `deadline_ticks`.
- `engine/sandbox.rs`: `Sandbox`: the WASI context, locked down except for the operator's mounts and
  network allowlist (service instances only) and env vars; stdout and stderr go to the plugin's log;
  `OutgoingHttp`, the `wasi:http` hooks that send only to a listed `host:port`.
- `engine/wasi_io.rs`: The `wasi:io` poll and streams that replace wasmtime's blocking ones: a world
  call never waits, a service call waits until its deadline (`Wait`, `WaitedTooLong`).
- `fixtures.rs`: Test-only (feature `fixtures`): `Fixtures`, a plugins dir of SDK fixture
  components with their grants and config, the host over it, and `command` to read a plugin's reply.
- `guest_files.rs`: Test only: renders the guest packages' generated files (packet constants for
  TypeScript, Python and C#, the C# event kinds and records from `events.wit`) and checks them;
  `OPEN_SHEN_WRITE_GUEST_FILES=1` rewrites them.
- `host/admin.rs`: Admin's plugin calls on one host: `PluginHost::reload` (the folder read and
  compiled again, the service instance moved to the new build on its thread with its snapshot, the
  old build kept when that fails; `ReloadError`), `set_enabled`, `statuses` and the `plugin.admin`
  answer (`PluginStatus` with the sandbox flags, state and fault count).
- `host/admit.rs`: `admit`, the start-up pass over plugins in `[plugins] dir` that a process's roles
  would run but `enabled` lacks: with a terminal, the enable and grant questions and the `toml_edit`
  write-back of `enabled` and `grants`; without, one log line each.
- `host/console.rs`: The console's `plugin list|enable|disable|reload`: `ConsoleCommand` and
  `run_console`, admin's list, enable, disable and reload on every host this process linked (each
  registered by `connect`, dropped with its host), the lines from `operator.ftl`.
- `host/link.rs`: `PluginHost::connect`: the broker link's tasks, the publisher, the three
  `plugin.msg`/`plugin.cast` receive loops (a request answered by the service instance's
  `on-request`, not-loaded for a plugin absent or without `message.receive`), admin's `plugin.admin`
  calls one at a time, and node's server list and changes behind `peers` and `node.server_changed`;
  the `plugin.kv` fan-out once any plugin holds `storage.kv`, and the copies of watches taken before
  the link; the ignored `plugin_messages` bench (requests a second and one-at-a-time round trips, in
  process and over the socket hub).
- `host/mod.rs`: `PluginHost` (discovery in `[plugins] dir`, the api, sha256 and capability checks,
  priority order, the audit log lines, `reloads` and `reloaded` counting reloads), `LoadError` and
  `Reloader`, what a reload loads with again.
- `host/overlay.rs`: `overlays`, the `overlay/` folders (`OVERLAY_DIR`) of the enabled plugins
  granted `data.overlay` whose `api` and `sha256` pin pass, highest priority first, for the resource
  pack.
- `host/role.rs`: `PluginHost::start` for the roles without worlds (sdk, dispatch, node, multi),
  `raise` and `listens`, `answers`, and `ask_blocking`/`ask`, each answering service instance in
  priority order with 1 s each, the first deny stopping and a replacement passed on.
- `host/scripts.rs`: `PluginHost::refuse_definitions`: a plugin defining a `ScriptLib` name the
  server binds, or one another plugin defines too, is unloaded with `LoadError::ReservedScript` or
  `SharedScript`.
- `imports/game.rs`: `GameImports`, the game's answers to the `game` reads, `run-op`,
  `send-system-message`, world timers, `storage.player-*`, `script.call` and the packets a plugin
  sends or injects, installed once by `install_game_imports`; their capabilities (`game.read`,
  `game.write.<op>`, `admin.op` as `Reach`, `script.call.<name>`) checked here; a service instance's
  `run-op` (game only, `admin.op` for every op) goes to the router and answers by ticket;
  `script.define` (`script.define.<name>`, game only, 64 names).
- `imports/kv.rs`: The `storage.kv-*` imports: `storage.kv`, the 128-byte key and 64 KiB value
  bounds, the stamped plugin id, calls to dbgate (sdk on the global roles) answered through
  `on-reply`; `kv-watch` (service instance, 16 prefixes) copying its rows into the local store and
  following the `plugin.kv` fan-out, keeping each key's newest version (`Watches`, `follow`).
- `imports/messages.rs`: The `messages` imports (`message.send.<plugin>`, request timeout 5 s
  default, 30 s at most), `TokenBucket` (200 a second, burst 400, drops counted), `Messaging` and
  its `Link`, `ToWorld` and the game's `WorldPost`, request answers mapped to `host-error`;
  key-value calls and a service instance's routed `run-op` share the outbox and the bucket.
- `imports/op.rs`: The WIT `admin-op` as the admin catalogue's `AdminOp`, and its `game.write.<op>`
  node; a routed op's `AdminRequest`, which ops stay with their player, and the router's answer as
  `run-op`'s.
- `imports/packets.rs`: The `packets` imports; snake-case names both ways (`kind_of`, `name_of`),
  the deny list built from credential field names at any depth (`is_denied`), `KindSet` (one bit per
  `MessageKind`; client code, the Lua shell and `PlayerInjectFixNotify` never hooked), `PacketHooks`
  (the hooking plugins per kind for one direction), `runs_commands` (a GM talk or a line to the
  server contact), `MAX_PLAYERS` per send or exclude, and `LoadedPlugin::accept`, which checks a
  hook's answer against `packet.write.<name>` and decodes a replacement (`Hooked`, `Refused`).
- `imports/peers.rs`: `Peers`, the region's servers by kind from node's list and changes.
- `imports/routes.rs`: The `http` imports (`http.route` on sdk with `http.route`, 16 prefixes;
  `http.respond`), `PluginHost::http` (the service instance's `on-http`, a `pending` answer waited
  for up to `HTTP_TIMEOUT`), `HttpError` and the body caps.
- `imports/unsupported.rs`: Every other import, linked so it answers unavailable instead of
  trapping.
- `instance/mod.rs`: `PluginInstance` (`on_event`, `on_check`, `on_packet`, `on_message`,
  `on_request`, `deliver`, `on_timer`, `on_command`, `on_reply`, `on_script_call`, `on_http`; lazy
  creation, the call deadline, fault, drop and recreate; `warm_up`, a start ahead of the first call
  that counts no fault; `is_stale`, `renew` and `adopt`, the move to a reloaded build through
  `on-snapshot`, `on-unload` and `on-restore`), `CallError`, `FaultKind`, the memory caps per
  instance kind and the `Limits` limiter.
- `instance/service.rs`: `ServiceHandle`: the service instance's own thread and job queue, `Timers`,
  and `timer_delay` (1 ms one-shot, 50 ms repeating floors), shared with the game's world timers.
- `instance/session.rs`: A gate worker's call for one session: `SessionRef` (its `session` or
  `player` target), `Sent` (what the plugin sent toward the session, kept for the gate) and
  `PluginInstance::on_session_packet`.
- `instance/state.rs`: `InstanceState`, the store data, and the `host` (`peers`, `post-local` both
  ways), `metrics`, `storage` and `commands` imports.
- `instance/thread.rs`: `ThreadInstance`, a plugin's instance on this worker thread, made on the
  thread's first call, lent to one world's call at a time and parked again on drop (`discard` drops
  it); `asking_instance` lends one to an answer for the ticket it took, from any thread, waiting 100
  ms (or the plugin's longer deadline) while it is out on another thread.
- `lib.rs`: Module list and re-exports.
- `plugin/breaker.rs`: `FaultWindow`: more than 5 faults inside 60 s trips the breaker.
- `plugin/capability.rs`: `Capabilities::resolve`, the manifest's asks intersected with the
  operator's grants; `CapabilityError` names a missing required node.
- `plugin/log.rs`: `PluginLog`: a plugin's lines through tracing in a `plugin{id}` span, 100 a
  second; `printable`, a line cut at 1 KiB with its control characters escaped, for every plugin
  string the server logs.
- `plugin/manifest.rs`: `plugin.toml`: `Manifest`, `PluginId`, `ApiVersion` and its compatibility
  rule, `InstanceMode`, `ManifestError`; sandbox keys refuse the load.
- `plugin/mod.rs`: `LoadedPlugin`: one plugin's current `Code` (manifest, sha256, grants, compiled
  component and registrations, swapped by a reload), local store, world-local stores, watched
  prefixes, tickets, command calls awaiting `commands.reply`, HTTP requests awaiting `http.respond`,
  fault window and count, `PluginState` (running, disabled by an operator, faulted), service queue
  and message rate bucket.
- `plugin/registrations.rs`: `Registrations` from the service `init` (events, checks, commands,
  `PacketHook`s, HTTP route prefixes and `ScriptLib` names, `serves`), and the capability node of
  every event and check kind (`event_node`, `check_node`).
- `plugin/series.rs`: `PluginSeries`: `open_shen_plugin_<id>__<name>` series capped at 32, and the
  host's per-plugin calls, faults, memory and dropped messages series.
- `plugin/store.rs`: `LocalStore`, the key-value rows behind `storage.local-*` and
  `storage.world-*`.
- `testing.rs`: Test helpers: fixture components, a temp plugins dir, loaded plugins, a game
  broker on the in-process bus, `eventually` and a `WorldPost` that collects deliveries.
