# Index of `open-shen-plugin-sdk/`

The `open-shen:plugin` WIT package and the Rust guest SDK server plugins are written against.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `examples/`: Standalone `wasm32-wasip2` guest crates, each its own workspace: `chat_filter`
  (answers the game checks by config rules), `greeter` (welcome line, `motd`), `group_vars` (the
  `groupvar` command over `script.call`), `item_gift` (Mora on login through `run-op`, the async
  `gift` command), `kill_counter` (monster kills, `kills`, snapshot), `noop`, `printer` (stdout,
  stderr and a chat line on login), and the fault fixtures `spin`, `memory_hog`, `panicker`,
  `sleeper`.
- `fixtures/`: The examples built as components by `tools/plugin-fixtures.sh`, committed for
  the host's tests.
- `src/builders.rs`: Helpers on generated types: `CommandSpec` builder, `CommandReply::line`,
  `CommandReply::later` (an async answer through `commands.reply`), `Verdict::deny`,
  `AdminOp::grant_item`, `teleport_to`, `announce`.
- `src/later.rs`: Ticket-answering host calls as futures: `run_op`.
- `src/lib.rs`: The `wit_bindgen::generate!` bindings, interface re-exports, `export_plugin!`.
- `src/plugin.rs`: The `Plugin` trait with default answers, `Init`, the blanket `Guest` impl.
- `src/prelude.rs`: What a plugin glob-imports.
- `src/task.rs`: The single-threaded executor: `spawn`, the `Ticket` future, and `resolve`, which
  `on-reply` calls before `Plugin::on_reply`.
- `wit/`: The package, one interface per file: `types`, `events` (event and check variants),
  `host`, `metrics`, `game` (`admin-op`), `packets`, `messages`, `storage`, `commands`,
  `script`, `http`, `replies`; the world in `plugin.wit`; `CHANGELOG.md`.
