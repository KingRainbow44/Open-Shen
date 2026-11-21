# Index of `open-shen-script-world-dungeon/`

The binding crate for world-dungeon (plan 053): `CauseDungeonSuccess`, `CauseDungeonFail` and
`GetDungeonId`, bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/dungeon.rs`: `CauseDungeonSuccess` and `CauseDungeonFail` (world-dungeon's `settle`, a
  script fail for the latter; -1 outside a dungeon scene, else 0, a settled instance included)
  and `GetDungeonId` (the scene's instance, 0 elsewhere).
  - [ ] **In-game:** enter dungeon 1336 (scene 20368) and defeat monster 1001 of group
    220368001; its `CauseDungeonSuccess` brings up the result screen. Waits on the game
    registering this crate's `PLUGIN`.
  - [ ] **In-game:** in plot dungeon 1111 (scene 20035), reach group 220035005's second suite;
    five seconds after gadget 5001 appears its `CauseDungeonFail` brings up the fail screen.
    Waits on the same registration.
- `src/lib.rs`: `PLUGIN` (`script-world-dungeon`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY`, one dungeon row
  whose instance a test puts on the group's scene, a `DungeonSettled` counter, the `Record`
  probe.
