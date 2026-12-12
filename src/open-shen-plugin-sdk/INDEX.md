# Index of `open-shen-plugin-sdk/`

The `open-shen:plugin` WIT package and the Rust guest SDK server plugins are written against.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `examples/`: Standalone `wasm32-wasip2` guest crates, each its own workspace: `address_guard`
  (refuses the gate's `session.token` check for its config's addresses), `announcer` (a
  `ServerAnnounceNotify` built with `open-shen-plugin-proto`, once a scene loads), `chat_filter` (answers the
  game checks by config rules), `do_not_disturb` (excludes its config's uids from
  `private_chat_notify`), `greeter` (welcome line, `motd`), `group_vars` (the `groupvar` command
  over `script.call`), `http_routes` (sdk routes under `hooks`: `now` answers at once, `later` through
  `http.respond` from a timer, `never` not at all), `item_gift` (Mora on login through `run-op`, the async `gift` command),
  `kill_counter` (monster kills, `kills`, snapshot), `kv_counter` (counts each player's logins
  in the key-value table with `kv-cas`, watches them from `init`, and tells the player the count;
  a posted `count` message counts its payload's key), `login_relay` (the gate tells every game of
  a login, and the game greets the player from its world instance with the gate's server id),
  `noop`, `packet_rules` (passes, drops,
  replaces, sends or injects by its config's rules, both ways), `pinger` (asks the plugin its
  config names, `ponger` by default, on any game for a pong, on `ping` or a posted message),
  `ponger` (answers requests with `pong` and their payload, keeps who sent the last message),
  `printer` (stdout, stderr and a
  chat line on login), `service_rules` (answers the sdk, dispatch and multi checks by its config's
  rules, records their events and node's, lists them with `heard`), `script_define` (defines the
  `ScriptLib` names its config lists, answering the integers' sum and the calling group),
  `session_log` (logs the gate's
  session events, lists them with `sessions`), and the fault fixtures `spin`, `memory_hog`, `panicker` (also in `on-restore`), `sleeper`.
- `fixtures/`: The examples built as components by `tools/plugin-fixtures.sh`, committed for
  the host's tests.
- `src/builders.rs`: Helpers on generated types: `CommandSpec` builder, `CommandReply::line`,
  `CommandReply::later` (an async answer through `commands.reply`), `Verdict::deny`,
  `AdminOp::grant_item`, `teleport_to`, `announce`.
- `src/later.rs`: Ticket-answering host calls as futures: `run_op`, `request`, `kv_get`,
  `kv_put`, `kv_delete`, `kv_list`, `kv_cas`.
- `src/lib.rs`: The `wit_bindgen::generate!` bindings, interface re-exports, `export_plugin!`.
- `src/plugin.rs`: The `Plugin` trait with default answers, `Init` (`listen`, `check`,
  `command`, `packet`, `define`), the blanket `Guest` impl.
- `src/prelude.rs`: What a plugin glob-imports.
- `src/task.rs`: The single-threaded executor: `spawn`, the `Ticket` future, and `resolve`, which
  `on-reply` calls before `Plugin::on_reply`.
- `wit/`: The package, one interface per file: `types`, `events` (event and check variants),
  `host`, `metrics`, `game` (`admin-op`), `packets`, `messages`, `storage`, `commands`,
  `script`, `http`, `replies`; the world in `plugin.wit`; `CHANGELOG.md`.
