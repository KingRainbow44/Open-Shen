# Index of `open-shen-script-world-dungeon/`

The binding crate for world-dungeon (plan 053): `CauseDungeonSuccess`, `CauseDungeonFail` and
`GetDungeonId`, bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/dungeon.rs`: `CauseDungeonSuccess`, `CauseDungeonFail` (world-dungeon's `settle`; -1 off
  a dungeon scene, else 0; a `Created` instance stays unsettled, an agent pick) and `GetDungeonId`.
  - [ ] **In-game:** enter dungeon 1336 (scene 20368) and defeat monster 1001 of group
    220368001; its `CauseDungeonSuccess` brings up the result screen.
  - [ ] **In-game:** in plot dungeon 1111 (scene 20035), reach group 220035005's second suite;
    five seconds after gadget 5001 appears its `CauseDungeonFail` brings up the fail screen.
- `src/lib.rs`: `PLUGIN` (`script-world-dungeon`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY`, one dungeon row
  whose instance a test puts on the group's scene, a `DungeonSettled` counter, the `Record`
  probe.
