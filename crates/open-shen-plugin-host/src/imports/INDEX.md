# Index of `imports/`

The host side of the WIT imports a plugin calls, mostly one file per interface.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `commands.rs`: The `commands` imports: `register` (`command.register`, in the service `init`, 64
  commands at most) and `reply`, which answers a command call.
- `game.rs`: `GameImports`, the game's answers to the `game` reads, `run-op`, `send-system-message`,
  world timers, `storage.player-*`, `script.call` and the packets a plugin sends or injects,
  installed once by `install_game_imports`; their capabilities (`game.read`, `game.write.<op>`,
  `admin.op` as `Reach`, `script.call.<name>`) checked here; a service instance's `run-op` (game
  only, `admin.op` for every op) goes to the router and answers by ticket; `script.define`
  (`script.define.<name>`, game only, 64 names).
- `host.rs`: The `host` imports: `context` (the operator's folders and network told to the service
  instance only), `peers`, `subscribe`, `subscribe-check`, `log`, `now-ms`, `random-u64`, timers
  (the service instance's own, a world or thread instance's through the game) and `post-local` both
  ways.
- `kv.rs`: The `storage.kv-*` imports: `storage.kv`, the 128-byte key and 64 KiB value bounds, the
  stamped plugin id, calls to dbgate (sdk on the global roles) answered through `on-reply`;
  `kv-watch` (service instance, 16 prefixes) copying its rows into the local store and following the
  `plugin.kv` fan-out, keeping each key's newest version (`Watches`, `follow`).
- `messages.rs`: The `messages` imports (`message.send.<plugin>`, request timeout 5 s default, 30 s
  at most), `TokenBucket` (200 a second, burst 400, drops counted), `Messaging` and its `Link`,
  `ToWorld` and the game's `WorldPost`, request answers mapped to `host-error`; key-value calls and
  a service instance's routed `run-op` share the outbox and the bucket.
- `metrics.rs`: The `metrics` imports: counters, gauges and histograms in the plugin's
  `PluginSeries`.
- `op.rs`: The WIT `admin-op` as the admin catalogue's `AdminOp`, and its `game.write.<op>` node; a
  routed op's `AdminRequest`, which ops stay with their player, and the router's answer as
  `run-op`'s.
- `packets.rs`: The `packets` imports; snake-case names both ways (`kind_of`, `name_of`), the deny
  list built from credential field names at any depth (`is_denied`), `KindSet` (one bit per
  `MessageKind`; client code, the Lua shell and `PlayerInjectFixNotify` never hooked), `PacketHooks`
  (the hooking plugins per kind for one direction), `runs_commands` (a GM talk or a line to the
  server contact), `MAX_PLAYERS` per send or exclude, and `LoadedPlugin::accept`, which checks a
  hook's answer against `packet.write.<name>` and decodes a replacement (`Hooked`, `Refused`).
- `peers.rs`: `Peers`, the region's servers by kind from node's list and changes; `region` and
  `wit_service`, a transport `Scope` and `ServiceKind` as their WIT values.
- `routes.rs`: The `http` imports (`http.route` on sdk with `http.route`, 16 prefixes;
  `http.respond`), `PluginHost::http` (the service instance's `on-http`, a `pending` answer waited
  for up to `HTTP_TIMEOUT`), `HttpError` and the body caps.
- `storage.rs`: The `storage` imports: `storage.player-*` through the game, the `kv-*` calls handed
  to `kv.rs`, `storage.local-*` and `storage.world-*` on the plugin's stores, and `StoreError` as a
  `host-error`.
- `unsupported.rs`: Every other import, linked so it answers unavailable instead of trapping.
