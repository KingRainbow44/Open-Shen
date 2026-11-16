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
- `src/lib.rs`: Module declarations only.
- `src/main.rs`: Empty entry point.
- `src/proto.rs`: Generated `open_shen.game` messages, the lock test and the envelope golden tests.
