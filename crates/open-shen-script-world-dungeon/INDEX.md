# Index of `open-shen-script-world-dungeon/`

The binding crate for world-dungeon (plan 053): the dungeon and tower `ScriptLib` functions, bound
into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/dungeon.rs`: `CauseDungeonSuccess`, `CauseDungeonFail` (world-dungeon's `settle`; -1 off
  a dungeon scene, else 0; a `Created` instance settles too, as official) and `GetDungeonId`;
  `ActivateDungeonCheckPoint`, `GetDungeonTransaction`, `GetDungeonTeamPlayerNum`,
  `TowerCountTimeStatus` and `TowerMirrorTeamSetUp` on world-dungeon's instance and tower run,
  `EnterPersistentDungeon` (player-core's entry check, then world-dungeon's `enter` with the
  arrival) and `GetOpeningDungeonListByRosterId` (player-core's `roster_dungeons`).
- `src/lib.rs`: `PLUGIN` (`script-world-dungeon`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY`, one dungeon row
  whose instance a test puts on the group's scene, a persistent dungeon past any level and one
  open to any level, a way and a slip point, a three-pool roster, the scene clock, the owner's
  presence, fielded current avatar and tower run, a `DungeonSettled` counter, the `Record` probe.
