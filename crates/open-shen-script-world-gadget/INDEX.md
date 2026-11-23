# Index of `open-shen-script-world-gadget/`

The binding crate for world-gadget (plan 053): the `ScriptLib` gadget class functions, bound into
the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/context.rs`: The functions on a controller call's context gadget: `GetContextGadgetConfigId`,
  `GetContextGadgetEntityId`, `GetGadgetState`, `SetGadgetState`, `ResetGadgetState`,
  `GetGadgetStateBeginTime`, `GetGadgetArguments`, the four gear values and `DropSubfield`
  (world-gadget's `drop_subfield` on the context gadget, -1 without a `subfield_name`).
- `src/controller.rs`: `gadget_call` (017's `GadgetController` row), `execute_gadget_lua`
  (`OnClientExecuteReq`), the `ExecuteGadgetLuaReq` handler, the `ExecuteGadgetLua` ability
  action (on the ability's own gadget, the modifier owner as `param3`), the gear `OnTimer` on
  048's `GearTicked`, `OnDie(context, 0, 0)` from 048's `GadgetDieHooks` with no group,
  `OnBeHurt(context, element_type, 0, is_host)` with the attacker's uid on world-combat's
  `CreatureHurt` (every controller that has it, monuments, torches and trees among them), and `ScriptLib.ExecuteGadgetLua` inside a running call. No in-game check
  for `ScriptLib.ExecuteGadgetLua` or `GadgetLuaNotifyGroup`: their 7.2 callers (groups 133003554
  to 133003557, `Crucible.lua`) aim at crucible 70330024 and group 305001001, which no 7.2 scene
  places; no gadget is known to send `ExecuteGadgetLuaReq` in 7.2.
  - [ ] **In-game:** with `Server/GadgetController.json` in the pack, go to windmill 127001 of
    group 133101127 (scene 3, near x 1425, y 213, z 1061) and hit it with an Anemo attack; it
    turns (`GearStart`), and stops by itself about 10 s later as its `OnTimer` resets it. Waits
    on the ability invoke path for gadget abilities, which runs its `ExecuteGadgetLua` action.
  - [x] **In-game:** teleport to group 133001146 in Galesong Hill (scene 3, near x 1860, y 202,
    z -1240); hit Pyro monument 146001 with a Pyro attack, Electro monument 146002 with Electro
    and Cryo monument 146003 with Cryo. Each lights up (`GearStart`) on its own element only,
    and once all three are lit chest 146004 appears.
  - [ ] **In-game:** go to group 133001360 (scene 3, near x 1418, y 236, z -1472) and hit the
    unlit torch 360001 (`ImmortalFire`, not a monument) with a Hydro attack, then a Pyro one;
    Hydro does nothing, Pyro lights it (`GearStart`) and chest 360004 appears.
- `src/env_animal.rs`: `SwitchSceneEnvAnimal` (-1 off the big world or past type 2; 2 enables
  world-gadget's scene env animal pass, 1 disables it, 0 disables it and clears the animals).
  - [ ] **In-game:** `tp 1627 274 -1483 3` (worktop 80092 of parkour group 133001080) and wait
    until a scene env animal appears nearby, then pick option 175 on the worktop to start the
    run; the animal vanishes at once and none appears until the run ends, after which they come
    back. Needs the run's gallery 24001 to start.
- `src/gadget.rs`: `SetGadgetStateByConfigId`, `SetGroupGadgetStateByConfigId`,
  `GetGadgetStateByConfigId`, `ChangeGroupGadget`, `CreateGadget`, `SetGadgetEnableInteract`,
  `SetWorktopOptionsByGroupId`, `DelWorktopOptionByGroupId`, `CheckRemainGadgetCountByGroupId`,
  `CreateGadgetByConfigIdByPos`, `CreateGadgetWave` (kills the suite's live gadgets, then creates
  them on world-gadget's `wave_layout` round the config's gadget, with its rotation, skipping one
  still in the group or a dead one-off; no 7.2 group calls it, so no in-game check), `SetWorktopOptions`, `DelWorktopOption`, `GetGadgetConfigId`,
  `GetNpcConfigId`, `GetGadgetIdByEntityId`, `ResetGadgetStateByConfigId` (restarts the state
  begin time), `CreateGather`, `ChangeGroupGadget`'s gear maxima and last times,
  `SetGadgetTalkByConfigId` (named group only, group id 0 is -1, as official `Scene::findGroup`),
  `CreateGadgetWithGlobalValue` and `CreateGadgetByParamTable` (server global values seeded
  before the appear through world-group's `spawn_member_with_values`; every table key required,
  at most 100 values), `NotifyQuestWorktopSelection` (the context player and a worktop gadget,
  then player-quest's `WORKTOP_SELECT` trigger).
  - [ ] **In-game:** walk into sandworm region 293002 of group 133307293 (scene 3, near x -1462,
    y 60, z 5149), outside region 293003, and stay until the alert fills; `SandwormToolkit.lua`
    calls `CreateGadgetByParamTable` with `SGV_Attack_Times`, and move sandworm 293001 surfaces
    at a point of point array 330700006 and roams. Step into 293003 and it attacks the avatar
    (`SGV_Shoot_Sandworm`, also passed to the create when the sandworm is gone).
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
- `src/hp.rs`: `SetGadgetHp`, `SetMonsterHp` (world-combat's `change_hp` by `ByLua`, -1 below
  `FLT_EPSILON`), `GetGadgetHpPercent` (float, -1.0 on a miss), `GetMonsterHpPercent`,
  `GetMonsterHp` (both ceiled), `LockMonsterHp` and `UnlockMonsterHp` (the `Base` slot of
  `HpGuards::invincible`, own group).
  - [ ] **In-game:** walk to group 133303431 (scene 3, near x -1400, y 182, z 3472); when its
    monster 431003 appears, `ANY_MONSTER_LIVE_431004` calls `SetMonsterHp` at 51 %, so its HP
    bar shows just over half before it is hit.
  - [ ] **In-game:** with suite 4 of group 133003504 up (scene 3, near x 2758, y 195, z -1734),
    start the fight; `MONSTER_BATTLE_504010` locks 504004 and 504005, which take no damage
    until 504006 dies (`UnlockMonsterHp` on 504005), and 504004 none until 504005 dies. Waits on
    058's quest state, whose quest adds suite 4.
- `src/lib.rs`: `PLUGIN` (`script-world-gadget`), the installer pushed into 046's
  `VmInstallers` after the core's, the request handler, the ability action, the gear tick and
  the hurt.
- `src/monster.rs`: `CreateMonster` (delayed spawns on the scene clock, `DelayedMonsters`),
  `CreateMonsterByConfigIdByPos`, `CreateMonsterByConfigIdByPosByBornType` (all three script
  spawns), `GetGroupMonsterCount`, `GetGroupMonsterCountByGroupId`, `GetGroupAliveMonsterList`,
  `GetMonsterAffixListByConfigId`, `GetMonsterConfigId`, `GetMonsterIdByEntityId`,
  `SetMonsterBattleByGroup`, `CreateMonsterWithGlobalValue` (and `CreateMonster`'s
  `server_global_value`, seeded before the appear), `AutoMonsterTide` (world-group's
  `start_tide`; official refuses an empty list or a `max_monster_count` above the list's
  length), `PauseAutoMonsterTide`, `ContinueAutoMonster`, `EndMonsterTide` and
  `KillMonsterTide` (group id 0 is the own group only for the kill), and the pool tide calls
  `AutoPoolMonsterTide` (world-group's `start_pool_tide`, the pool picked at random from the
  list; a `fill_time` makes a timer tide, a point array is refused), `PauseAutoPoolMonsterTide`,
  `ResumeAutoPoolMonsterTide`, `EndPoolMonsterTide` and `ClearPoolMonsterTide`, and
  `CreateMonsterFaceAvatar` (each monster placed in front of the entity, -4 and none spawned
  when a spot falls outside the owner's area's ambush zones).
  - [ ] **In-game:** pick option 40 on worktop 247011 of group 133101247 (scene 3, near x 1437,
    y 231, z 1214); challenge 874 starts and its `AutoMonsterTide` sends slimes three at a time.
    When the challenge ends, won or failed, `KillMonsterTide` takes the slimes still alive away
    without death animations and none follows.
  - [ ] **In-game:** in scene 40021, pick option 186 on worktop 9001 of group 240021009; group
    240021019's two `AutoMonsterTide` calls spawn two monsters of tide 17 and one of tide 18, and
    each one killed is replaced by the next of its list.
  - [ ] **In-game:** in dungeon 3033 (scene 35813), step into region 2116 and pick option 30110
    on worktop 2021 of group 235813002 (`FightingStage_ByTime.lua`); tide 1 keeps five alive.
    15 s in an elite spawns and pauses it (`PauseAutoMonsterTide`), killing the elite resumes it
    (`ContinueAutoMonster`) and the next elite comes 15 s later; at 60 s `EndMonsterTide` stops
    tide 1 refilling. Waits on 050's dungeon entry, 062's sumo activity and the gallery calls.
  - [ ] **In-game:** with group 133220388's hunting suite 4 up (scene 3, near x -2869, y 200,
    z -4275), walk into region 388050; its four 50-monster tides start. Kill the hunted boss;
    `HUNTING_FINISH_FINAL_388056` sets `IS_BOSS_DEAD`, `VARIABLE_CHANGE_388057` calls
    `EndMonsterTide` on tides 1 to 4, and no more monsters come. Waits on the hunting calls
    (`RefreshHuntingClueGroup`, M8).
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
  - [ ] **In-game:** walk into region 145004 of group 133001145 (scene 3, near x 1729, y 214,
    z -1356); `CreateMonsterFaceAvatar` spawns slimes 145001, 145002 and 145003 5 to 10 m in
    front of the avatar, within 7.5 degrees of its facing, turned towards it.
- `src/platform.rs`: `StartPlatform`, `StopPlatform`, `SetPlatformRouteId`,
  `SetPlatformPointArray`, `GetPlatformArrayInfoByPointId`, `GetPlatformPointArray` and
  `SetPlatformRouteIndexToNext`, on the own group's gadget; `SetPlatformPointArray` on a monster
  sets its route (world-gadget's `set_monster_route`).
  - [ ] **In-game:** ride a moving platform that a group script starts; it follows its route and
    stops at the end.
- `src/play.rs`: The nine gadget play calls (`StartGadgetPlay` to `GadgetPlayUidOp`), each
  official's answer for a gadget without `GadgetPlayComp`: -1, 0 for `GetGadgetPlayUidValue`.
  Official adds the component only from a group script crucible config no 7.2 group carries.
  - [ ] **In-game:** blocked until something loads group 133001413 (scene 3, `dynamic_load`,
    Aster 2001; no bundle or console command loads it). Once loaded, `tp 1883 197 -1553 3` and
    submit Aster energy at BigAster 413001 (gadget 70900361); the server log shows
    `ScriptLib.GadgetPlayUidOp` answering "the calling gadget has no gadget play", and no "is
    not bound" line for `GetGadgetPlayUidValue` or `GadgetPlayUidOp`.
- `src/testing.rs`: Test harness: a world from the real plugins, a small gadget and monster pack
  with one area 4 ambush zone, controller scripts with their `Server/GadgetController.json` rows, the `Record` probe, the
  clock advance.
- `src/vehicle.rs`: `CreateVehicle(context, uid, vehicle_id, pos, rot)`, world-gadget's
  `create_player_vehicle` for a player in the frame's scene: the gadget id, or 0 for any refusal.
  - [ ] **In-game:** start the sailing challenge of gallery 21201 at worktop 100038 (group
    199001100 in scene 9, `SocialActivity_SailChallenge.lua`, 7.2's only `CreateVehicle`
    caller); a boat appears for the player and the challenge runs. Waits on the activity being
    open and its scene being enterable.
- `tests/pack.rs`: Every elemental monument's `Server/GadgetController.json` row names its
  element controller, and that script has `OnBeHurt` (needs `OPEN_SHEN_TEST_PACK`).
