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
- `src/config.rs`: `GameConfig` (`[game]` as `GameSections` plus `[resources]`), the
  `[game.*]` section structs with their owners' defaults, `load_config`.
- `src/lib.rs`: `GameServer` (`run`: pack load, tunnel listener, accept loop, world drain) and
  `GameError`.
- `src/main.rs`: The stock binary through the bootstrap's `main`, `/metrics` included; an empty
  plugin registry.
- `src/proto.rs`: Generated `open_shen.game` messages, the lock test and the envelope golden tests.
- `src/runtime/`: World tasks, session routing, dispatch and flush, indexed in
  `src/runtime/INDEX.md`.
- `src/save/offline.rs`: Offline op runner: `pending`, `run`, `OpOutcome`, `RunStop`.
  - [ ] **In-game:** with the player logged out, grant 100 Mora through the admin CLI, log in; the
    Mora counter shows 100 more than before, and a relog does not add it again.
  - [ ] **In-game:** with the player logged in, grant 10 Fragile Resin through the admin CLI; the
    item appears in the bag without a relog.
  - [ ] **In-game:** with the player logged out, grant an item id the pack does not have through the
    admin CLI, log in; the login succeeds, and the admin dead-letter list shows the op with its
    reason. Discard it; the list is empty and a relog adds nothing.
