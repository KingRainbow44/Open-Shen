# Index of `open-shen-script-world-gadget/`

The binding crate for world-gadget (plan 053): the `ScriptLib` gadget class functions, bound into
the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/gadget.rs`: `SetGadgetStateByConfigId`, `SetGroupGadgetStateByConfigId`,
  `GetGadgetStateByConfigId`, `ChangeGroupGadget`, `CreateGadget`, `SetGadgetEnableInteract`,
  `SetWorktopOptionsByGroupId`, `DelWorktopOptionByGroupId`, `CheckRemainGadgetCountByGroupId`,
  `CreateGadgetByConfigIdByPos`, `SetWorktopOptions`, `DelWorktopOption`, `GetGadgetConfigId`,
  `GetNpcConfigId`, `GetGadgetIdByEntityId`, `ResetGadgetStateByConfigId`.
  - [ ] **In-game:** activate shrine 328001 of group 133001328 (scene 3, near x 1589, y 280,
    z -1510); its `GADGET_STATE_CHANGE` trigger calls `SetGadgetStateByConfigId` on chest 328003
    and the chest beside it unlocks. Waits on 032's `GadgetInteractReq` handler.
  - [ ] **In-game:** in group 133101085 (scene 3, near x 1246, y 256, z 1197), uncover mole
    hole 85004 so its option 171 shows, then walk away until the group unloads and come back;
    `GROUP_LOAD_85010` sees `HoleHasShowed` at 1 and sets the non-persistent hole to
    `GearAction1` through `SetGadgetStateByConfigId`, so it shows open with option 171 again.
    Waits on the ability invoke path and 053's `GadgetLuaCall` executor, which drive the hole to
    `GearAction1`.
  - [ ] **In-game:** solve an elemental torch puzzle in the open world; each lit torch stays lit
    and the chest appears when all are lit.
  - [ ] **In-game:** step on a pressure-plate or worktop puzzle that offers an option on
    interaction; the option shows, choosing it starts the mechanism, and the option disappears
    afterwards.
  - [ ] **In-game:** walk to worktop 246001 of group 133001246 (scene 3, near x 1809, y 195,
    z -1409); its `GADGET_CREATE` trigger calls `SetWorktopOptions(context, {169})` and option 169
    shows; choosing it removes the option and the group refreshes to its chest suite.
- `src/lib.rs`: `PLUGIN` (`script-world-gadget`) and the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/monster.rs`: `CreateMonster` (delayed spawns on the scene clock, `DelayedMonsters`),
  `CreateMonsterByConfigIdByPos`, `GetGroupMonsterCount`, `GetGroupMonsterCountByGroupId`,
  `GetGroupAliveMonsterList`, `GetMonsterAffixListByConfigId`, `GetMonsterConfigId`,
  `GetMonsterIdByEntityId`, `SetMonsterBattleByGroup`.
  - [ ] **In-game:** kill the five hilichurls of group 133001021 (scene 3, near x 1749, y 252,
    z -1157; a command kill until 043's damage lands); after the last one its `ANY_MONSTER_DIE`
    condition sees `GetGroupMonsterCount` at 0 and the locked chest 21001 unlocks.
  - [ ] **In-game:** walk into region 130 of group 133002115 (scene 3, near x 1767, y 249,
    z -687); its four monsters appear one after another over two seconds through delayed
    `CreateMonster` calls. Waits on the region class (`GetRegionEntityCount` in its condition).
  - [ ] **In-game:** approach a camp whose script calls `SetMonsterBattleByGroup`; its monsters
    turn to fight at once (`MonsterForceAlertNotify`).
- `src/testing.rs`: Test harness: a world from the real plugins, a small gadget and monster pack,
  the `Record` probe, the clock advance.
