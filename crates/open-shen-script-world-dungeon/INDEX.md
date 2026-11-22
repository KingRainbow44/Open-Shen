# Index of `open-shen-script-world-dungeon/`

The binding crate for world-dungeon (plan 053): the dungeon and tower `ScriptLib` functions, bound
into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/dungeon.rs`: `CauseDungeonSuccess`, `CauseDungeonFail` (world-dungeon's `settle`; -1 off
  a dungeon scene, else 0; a `Created` instance stays unsettled, an agent pick) and `GetDungeonId`;
  `ActivateDungeonCheckPoint`, `GetDungeonTransaction`, `GetDungeonTeamPlayerNum`,
  `TowerCountTimeStatus` and `TowerMirrorTeamSetUp` on world-dungeon's instance and tower run,
  `EnterPersistentDungeon` (player-core's entry check, then world-dungeon's `enter` with the
  arrival) and `GetOpeningDungeonListByRosterId` (player-core's `roster_dungeons`).
  - [ ] **In-game:** at AR 35 enter dungeon 103 from scene 3 point 218 (`tp -904 250 255 3`);
    once the first phase ends and group 220034001 moves the party down to the lower arena, it
    activates way point 3. Let the whole party fall and choose revive; the party stands on the
    lower arena (around `-0.1 -56.3 18.2`), not at the dungeon start.
  - [ ] **In-game:** in a week whose roster pool is the first (from 2026-11-30 04:00 for seven
    days, server zone), `tp 596 228 1763 3` so group 133103655 loads, then run
    `quest accept 1112310 --force`, `quest finish 1112310` (its `Gate_Change` goes to 1),
    `quest accept 1112311 --force` and `quest finish 1112311` (its `Quest_Finish` goes to 1 and
    suite 2 adds region 655002 and gadget 655001). Walk more than 30 m from the gate and back
    in; entrance gadget 655001 goes to `GearAction1`. In the current week, pool 6 of 7, the
    gadget stays as it is.
  - [ ] **In-game:** from the Abyss entrance (scene 3 point 45, `tp 1639 197 -2660 3`) pick two
    teams for floor 5 and enter chamber 1 (dungeon 3341, scene 33401); finish the first half's
    challenge. Group 233401003's `TowerMirrorTeamSetUp(2)` brings the half change: the second
    team stands at the chamber start and the first team is gone from the field.
  - [ ] **In-game:** enter dungeon 1336 (scene 20368, door at scene 3 point 2105,
    `tp 8543 213 7798 3`) and defeat The Unyielding (monster 1001 of group 220368001); its
    `CauseDungeonSuccess` settles the dungeon as a success with no result screen (the row's
    `SETTLE_UI_NEVER_SHOW`), and when its 999 s settle countdown ends the player stands at the
    door.
  - [ ] **In-game:** in plot dungeon 1111 (scene 20035), reach group 220035005's second suite;
    five seconds after gadget 5001 appears its `CauseDungeonFail` brings up the fail screen.
- `src/lib.rs`: `PLUGIN` (`script-world-dungeon`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY`, one dungeon row
  whose instance a test puts on the group's scene, a persistent dungeon past any level and one
  open to any level, a way and a slip point, a three-pool roster, the scene clock, the owner's
  presence, fielded current avatar and tower run, a `DungeonSettled` counter, the `Record` probe.
