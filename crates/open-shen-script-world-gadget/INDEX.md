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
  `GetNpcConfigId`, `GetGadgetIdByEntityId`, `ResetGadgetStateByConfigId` (restarts the state
  begin time), `CreateGather`, `ChangeGroupGadget`'s gear maxima and last times,
  `SetGadgetTalkByConfigId` (named group only, group id 0 is -1, as official `Scene::findGroup`),
  `CreateGadgetWithGlobalValue` and `CreateGadgetByParamTable` (server global values through
  world-ability's `set_server_global_value`; every table key required, at most 100 values).
  - [ ] **In-game:** walk into sandworm region 293002 of group 133307293 (scene 3, near x -1462,
    y 60, z 5149) and stay until the alert fills; `SandwormToolkit.lua` calls
    `CreateGadgetByParamTable` with `SGV_Ambush_Times` and `SGV_Attack_Times`, and a sandworm
    surfaces next to the avatar and attacks.
  - [ ] **In-game:** with quest 7330510 finished, load group 133307259 (scene 3, near x -1497,
    y 45, z 5614); `GROUP_LOAD_259005` calls `SetGadgetTalkByConfigId` with talk state 1 on 259001
    and 259003, and both offer their changed talk. Waits on 058's host quest state.
  - [ ] **In-game:** activate shrine 328001 of group 133001328 (scene 3, near x 1589, y 280,
    z -1510); its `GADGET_STATE_CHANGE` trigger calls `SetGadgetStateByConfigId` on chest 328003
    and the chest beside it unlocks. Waits on 032's `GadgetInteractReq` handler.
  - [ ] **In-game:** in group 133101085 (scene 3, near x 1246, y 256, z 1197), uncover mole
    hole 85004 so its option 171 shows, then walk away until the group unloads and come back;
    `GROUP_LOAD_85010` sees `HoleHasShowed` at 1 and sets the non-persistent hole to
    `GearAction1` through `SetGadgetStateByConfigId`, so it shows open with option 171 again.
    Waits on the ability invoke path and `Server/GadgetController.json` in the pack, which let
    the hole's controller drive it to `GearAction1`.
  - [ ] **In-game:** solve an elemental torch puzzle in the open world; each lit torch stays lit
    and the chest appears when all are lit.
  - [ ] **In-game:** step on a pressure-plate or worktop puzzle that offers an option on
    interaction; the option shows, choosing it starts the mechanism, and the option disappears
    afterwards.
  - [ ] **In-game:** walk to worktop 246001 of group 133001246 (scene 3, near x 1809, y 195,
    z -1409); its `GADGET_CREATE` trigger calls `SetWorktopOptions(context, {169})` and option 169
    shows; choosing it removes the option and the group refreshes to its chest suite.
- `src/context.rs`: The functions on a controller call's context gadget: `GetContextGadgetConfigId`,
  `GetContextGadgetEntityId`, `GetGadgetState`, `SetGadgetState`, `ResetGadgetState`,
  `GetGadgetStateBeginTime`, `GetGadgetArguments` and the four gear values.
- `src/controller.rs`: `gadget_call` (017's `GadgetController` row), `execute_gadget_lua`
  (`OnClientExecuteReq`), the `ExecuteGadgetLuaReq` handler, the `ExecuteGadgetLua` ability
  action (on the ability's own gadget, the modifier owner as `param3`), the gear `OnTimer` on
  048's `GearTicked`, and `ScriptLib.ExecuteGadgetLua` inside a running call. No in-game check
  for `ScriptLib.ExecuteGadgetLua` or `GadgetLuaNotifyGroup`: their 7.2 callers (groups 133003554
  to 133003557, `Crucible.lua`) aim at crucible 70330024 and group 305001001, which no 7.2 scene
  places; no gadget is known to send `ExecuteGadgetLuaReq` in 7.2.
  - [ ] **In-game:** with `Server/GadgetController.json` in the pack, go to windmill 127001 of
    group 133101127 (scene 3, near x 1425, y 213, z 1061) and hit it with an Anemo attack; it
    turns (`GearStart`), and stops by itself about 10 s later as its `OnTimer` resets it. Waits
    on the ability invoke path for gadget abilities, which runs its `ExecuteGadgetLua` action.
- `src/hp.rs`: `SetGadgetHp`, `SetMonsterHp` (world-combat's `change_hp` by `ByLua`, -1 below
  `FLT_EPSILON`), `GetGadgetHpPercent` (float, -1.0 on a miss), `GetMonsterHpPercent`,
  `GetMonsterHp` (both ceiled), `LockMonsterHp` and `UnlockMonsterHp` (the `Base` slot of
  `HpGuards::invincible`, own group).
  - [ ] **In-game:** walk to group 133008382 (scene 3, near x 1153, y 268, z -541); when its
    monster 382003 appears, `ANY_MONSTER_LIVE_382013` swaps it for ruin machine 382007 and
    `SetMonsterHp` sets that to 20 %, so its HP bar shows a fifth full.
- `src/lib.rs`: `PLUGIN` (`script-world-gadget`), the installer pushed into 046's
  `VmInstallers` after the core's, the request handler, the ability action and the gear tick.
- `src/monster.rs`: `CreateMonster` (delayed spawns on the scene clock, `DelayedMonsters`),
  `CreateMonsterByConfigIdByPos`, `CreateMonsterByConfigIdByPosByBornType` (all three script
  spawns), `GetGroupMonsterCount`, `GetGroupMonsterCountByGroupId`, `GetGroupAliveMonsterList`,
  `GetMonsterAffixListByConfigId`, `GetMonsterConfigId`, `GetMonsterIdByEntityId`,
  `SetMonsterBattleByGroup`, `CreateMonsterWithGlobalValue` (and `CreateMonster`'s
  `server_global_value`, through world-ability's `set_server_global_value`), `AutoMonsterTide` (world-group's `start_tide`; official refuses an
  empty list or a `max_monster_count` above the list's length), `PauseAutoMonsterTide`,
  `ContinueAutoMonster`, `EndMonsterTide` and `KillMonsterTide` (group id 0 is the own group only
  for the kill).
  - [ ] **In-game:** pick option 40 on worktop 247011 of group 133101247 (scene 3, near x 1437,
    y 231, z 1214); challenge 874 starts and its `AutoMonsterTide` sends slimes three at a time.
    When the challenge ends, won or failed, `KillMonsterTide` takes the slimes still alive away
    without death animations and none follows.
  - [ ] **In-game:** in scene 40021, pick option 186 on worktop 9001 of group 240021009; group
    240021019's two `AutoMonsterTide` calls spawn two monsters of tide 17 and one of tide 18, and
    each one killed is replaced by the next of its list.
  - [ ] **In-game:** kill the five hilichurls of group 133001021 (scene 3, near x 1749, y 252,
    z -1157); after the last one its `ANY_MONSTER_DIE` condition sees `GetGroupMonsterCount` at 0
    and the locked chest 21001 unlocks. Waits on 034's kill command or 043's damage.
  - [ ] **In-game:** walk into region 130 of group 133002115 (scene 3, near x 1767, y 249,
    z -687); its delayed `CreateMonster` calls spawn 291 at once (0.5 truncates to 0), 292 and 293
    together after 1 s (1.5 truncates to 1) and 294 after 2 s. Re-read if 053's `delay_time`
    question changes the truncation. Waits on the region class (`GetRegionEntityCount` in its
    condition).
  - [ ] **In-game:** with group 133001073 (scene 3, near x 1950, y 197, z -1163) on suite 2,
    finish quest 2000907; `QUEST_FINISH_465` creates monster 279 and calls
    `SetMonsterBattleByGroup` on 1308, 1309, 1310 and 279, which turn to fight at once
    (`MonsterForceAlertNotify`). Waits on 058's quest finish event.
- `src/platform.rs`: `StartPlatform`, `StopPlatform`, `SetPlatformRouteId`,
  `SetPlatformPointArray`, `GetPlatformArrayInfoByPointId`, `GetPlatformPointArray` and
  `SetPlatformRouteIndexToNext`, on the own group's gadget; `SetPlatformPointArray` on a monster
  sets its route (world-gadget's `set_monster_route`).
  - [ ] **In-game:** ride a moving platform that a group script starts; it follows its route and
    stops at the end.
- `src/testing.rs`: Test harness: a world from the real plugins, a small gadget and monster pack,
  controller scripts with their `Server/GadgetController.json` rows, the `Record` probe, the
  clock advance.
