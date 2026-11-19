# Index of `open-shen-game/`

The game server: world tasks, login and save, offline operations.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.game` with `InternalBuild`.
- `proto/save.proto`: Save envelopes `PlayerData`, `PartData`, `GroupData`, `BlockData`,
  `HomeData`; pinned by `proto/schema.lock`.
  - [ ] **In-game:** open a chest, log out, restart every server, log in; the chest is still opened
    and the Mora from it is still in the bag.
  - [ ] **In-game:** as a guest, join another player's world, leave, return to your own world; a
    chest you opened in your world before joining is still opened.
- `src/config.rs`: `GameConfig` (`[game]` as `GameSections` plus `[resources]`, the presence
  heartbeat and the shared file's `[[dispatch.hotfix]]` entries), the `[game.*]` section structs
  with their owners' defaults, `LoginSaveConfig`, `load_config` (which also refuses a
  `[game.audit]` url that is not http or https, a zero `timeout_ms`, and an empty or duplicate
  hotfix `version`).
- `src/console/`: Admin command specs, registry, argument parsing and the region's command
  table, indexed in `src/console/INDEX.md`.
- `src/lib.rs`: `GameServer` (`run`: pack, vision table and scene layout load, the world preset,
  saver, tunnel listener, presence, accept loop, then the shutdown order: logins, worlds, save
  flush with the audit `POST`s in flight up to the same deadline, readers), `GameError` and
  `stock_registry`, the stock plugins with the seam last.
- `src/login/`: Player login, online directory, node bookkeeping, ping, indexed in
  `src/login/INDEX.md`.
- `src/main.rs`: The stock binary through the bootstrap's `main`, `/metrics` included, on
  `stock_registry`.
- `src/preset.rs`: `WorldPreset` (`[game.world]`, `[game.audit]` and `[game.daily]` as world
  resources, `SceneLayouts`, `VisionTable`), `vision_table` from the pack's vision overlay
  (the seed rows, with the seed warning, when it is missing or bad), `scene_layouts` from the pack's
  scene meta scripts (any broken one refuses the start), `require_main_scene` (no scene 3 layout
  refuses it too).
  - [ ] **In-game:** log in and walk from Mondstadt city gate toward Windrise; trees, chests and
    monsters ahead appear as they come in range (the vision table is preset).
  - [ ] **In-game:** start the server on a pack with `Server/VisionLevel.json` removed; it starts
    with the seed vision warning in the log, and walking from Mondstadt city gate toward Windrise
    still shows trees, chests and monsters as they come in range.
  - [ ] **In-game:** swim out from the coast toward the edge of the map until the client stops
    the avatar; it never ends up outside the map, and the server log shows no out-of-bounds drag
    back while it swims inside.
- `src/proto.rs`: Generated `open_shen.game` messages, the lock test and the envelope golden tests.
- `src/runtime/`: World tasks, session routing, dispatch and flush, indexed in
  `src/runtime/INDEX.md`.
- `src/save/`: Leaving, saving, the saver, the save-wait cache, the envelope and offline ops,
  indexed in `src/save/INDEX.md`.
- `src/seam/`: The `game-seam` plugin: event routes, intent executors and the audit callout,
  indexed in `src/seam/INDEX.md`.
