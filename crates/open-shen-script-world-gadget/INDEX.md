# Index of `open-shen-script-world-gadget/`

The binding crate for world-gadget (plan 053): the `ScriptLib` gadget class functions, bound into
the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/controller/context.rs`: The functions on a controller call's context gadget:
  `GetContextGadgetConfigId`, `GetContextGadgetEntityId`, `GetGadgetState`, `SetGadgetState`,
  `ResetGadgetState`, `GetGadgetStateBeginTime`, `GetGadgetArguments`, the four gear values and
  `DropSubfield` (world-gadget's `drop_subfield` on the context gadget, else the context monster, -1
  without a `subfield_name`).
- `src/controller/mod.rs`: `gadget_call` (017's `GadgetController` row), `execute_gadget_lua`
  (`OnClientExecuteReq`), the `ExecuteGadgetLuaReq` handler, the `ExecuteGadgetLua` ability
  action (on the ability's own gadget, the modifier owner as `param3`), the gear `OnTimer` on
  048's `GearTicked`, `OnDie(context, 0, 0)` from 048's `GadgetDieHooks` with no group,
  a monster's `OnDie(context, element_type, strike_type)` from 049's `MonsterDieHooks` (the 7.2
  excel's `serverScript`; the killing hit's element and 0, else 0 and 5),
  `OnBeHurt(context, element_type, 0, is_host)` with the attacker's uid on world-combat's
  `CreatureHurt` (every controller that has it, monuments, torches and trees among them), and `ScriptLib.ExecuteGadgetLua` inside a running call. No in-game check
  for `ScriptLib.ExecuteGadgetLua` or `GadgetLuaNotifyGroup`: their 7.2 callers (groups 133003554
  to 133003557, `Crucible.lua`) aim at crucible 70330024 and group 305001001, which the pack
  places in scene 3 block 3003 but the server never loads (071 open question 2); no gadget is
  known to send `ExecuteGadgetLuaReq` in 7.2.
- `src/env_animal.rs`: `SwitchSceneEnvAnimal` (-1 off the big world or past type 2; 2 enables
  world-gadget's scene env animal pass, 1 disables it, 0 disables it and clears the animals).
- `src/gadget/mod.rs`: `SetGadgetStateByConfigId`, `SetGroupGadgetStateByConfigId`,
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
- `src/gadget/platform.rs`: `PlacePlayerTrain` and `SetPlayerTrainState` for a player's own train, and `MoveGadgetOnCurve`,
  `StartPlatform`, `StopPlatform`, `SetPlatformRouteId`,
  `SetPlatformPointArray`, `GetPlatformArrayInfoByPointId`, `GetPlatformPointArray` and
  `SetPlatformRouteIndexToNext`, on the own group's gadget; `SetPlatformPointArray` on a monster
  sets its route (world-gadget's `set_monster_route`).
- `src/gadget/play.rs`: The nine gadget play calls (`StartGadgetPlay` to `GadgetPlayUidOp`) over
  world-gadget's `play` (config id 0 the context gadget), official's -1 for a gadget without
  `GadgetPlay` (0 for `GetGadgetPlayUidValue`), and `on_stage_changed`, the controller's
  `OnPlayStageChange` on `GadgetPlayStageChanged`. No 7.2 group carries a crucible config.
- `src/gadget/vehicle.rs`: `CreateVehicle(context, uid, vehicle_id, pos, rot)`, world-gadget's
  `create_player_vehicle` for a player in the frame's scene: the gadget id, or 0 for any refusal;
  `GetPlayerVehicleType`, the type code of what the player rides, 0 on foot.
- `src/hp.rs`: `SetGadgetHp`, `SetMonsterHp` (world-combat's `change_hp` by `ByLua`, -1 below
  `FLT_EPSILON`; a kill runs world-gadget's `die_by_script`), `GetGadgetHpPercent` (float, -1.0 on a miss), `GetMonsterHpPercent`,
  `GetMonsterHp` (both ceiled), `LockMonsterHp` and `UnlockMonsterHp` (the `Base` slot of
  `HpGuards::invincible`, own group).
- `src/lib.rs`: `PLUGIN` (`script-world-gadget`), the installer pushed into 046's
  `VmInstallers` after the core's, the request handler, the ability action, the gear tick, the
  hurt and the gadget play's stage change.
- `src/monster.rs`: `CreateMonster` (delayed spawns on the scene clock, `DelayedMonsters`),
  `CreateMonsterByConfigIdByPos`, `CreateMonsterByConfigIdByPosByBornType` (all three script
  spawns), `GetGroupMonsterCount`, `GetGroupMonsterCountByGroupId`, `GetGroupAliveMonsterList`,
  `GetMonsterAffixListByConfigId`, `GetMonsterConfigId`, `GetMonsterIdByEntityId`,
  the reference-only `GetMonsterID` (always 0), `SetMonsterBattleByGroup`, `CreateMonsterWithGlobalValue` (and `CreateMonster`'s
  `server_global_value`, seeded before the appear), `AutoMonsterTide` (world-group's
  `start_tide`; official refuses an empty list or a `max_monster_count` above the list's
  length), `PauseAutoMonsterTide`, `ContinueAutoMonster`, `EndMonsterTide` and
  `KillMonsterTide` (group id 0 is the own group only for the kill), and the pool tide calls
  `AutoPoolMonsterTide` (world-group's `start_pool_tide`, the pool picked at random from the
  list; a `fill_time` makes a timer tide, a point array is refused), `PauseAutoPoolMonsterTide`,
  `ResumeAutoPoolMonsterTide`, `EndPoolMonsterTide` and `ClearPoolMonsterTide`, and
  `CreateMonsterFaceAvatar` (each monster placed in front of the entity, -4 and none spawned
  when a spot falls outside the owner's area's ambush zones).
- `src/testing.rs`: Test harness: a world from the real plugins, a small gadget and monster pack
  with one area 4 ambush zone, controller scripts with their `Server/GadgetController.json` rows,
  `MOLE`'s monster controller, the `Record` probe, the
  clock advance.
- `tests/pack.rs`: Every elemental monument's `Server/GadgetController.json` row names its
  element controller, and that script has `OnBeHurt`; every controller the file names has a script
  (needs `OPEN_SHEN_TEST_PACK`).
