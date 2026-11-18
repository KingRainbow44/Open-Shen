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
- `src/config.rs`: `GameConfig` (`[game]` as `GameSections` plus `[resources]` and the presence
  heartbeat), the `[game.*]` section structs with their owners' defaults, `LoginSaveConfig`,
  `load_config`.
- `src/lib.rs`: `GameServer` (`run`: pack load, saver, tunnel listener, presence, accept loop,
  then the shutdown order: logins, worlds, save flush, readers) and `GameError`.
- `src/login/`: Player login, online directory, node bookkeeping, ping, indexed in
  `src/login/INDEX.md`.
- `src/main.rs`: The stock binary through the bootstrap's `main`, `/metrics` included; a registry
  with the game's own login plugin.
- `src/proto.rs`: Generated `open_shen.game` messages, the lock test and the envelope golden tests.
- `src/runtime/`: World tasks, session routing, dispatch and flush, indexed in
  `src/runtime/INDEX.md`.
- `src/save/`: Leaving, saving, the saver, the save-wait cache, the envelope and offline ops,
  indexed in `src/save/INDEX.md`.
