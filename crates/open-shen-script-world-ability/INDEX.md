# Index of `open-shen-script-world-ability/`

The binding crate for world-ability (plan 053): the skill lock, server global value, ability value
and global value update `ScriptLib` functions, bound into the core's `ScriptLib` through
`open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: `PLUGIN` (`script-world-ability`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/skill.rs`: `SetIsAllowUseSkill` on world-ability's `set_allow_use_skill`, for every player
  of the frame's scene, 0 as official.
  - [ ] **In-game:** finish the challenge of domain scene 33401 (group 233401003); its
    `CHALLENGE_SUCCESS` action calls `SetIsAllowUseSkill(context, 0)` and the elemental skill and
    burst buttons grey out and do nothing. Waits on 050's dungeon entry.
- `src/testing.rs`: Test harness: group 7 with a monster, a gadget and an NPC, a second scene
  with no group, the owner's team entity, the `Record` probe and the sent messages.
- `src/update.rs`: `AddEntityGlobalFloatValueByConfigId` and `ByEntityId` (to each creature's
  authority player in the frame's scene), `AddTeamEntityGlobalFloatValue` and
  `SetTeamEntityGlobalFloatValue` (to each named player, on its team entity):
  `ServerUpdateGlobalValueNotify` only, the server keeps nothing.
  - [ ] **In-game:** in group 133212135 (scene 3, near x -3856, z -2181), turn a reflector of the
    light puzzle; the dragon-head shooter 135008 fires again (`_CHECK_FIRE_BULLET` added on it).
- `src/values.rs`: `SetEntityServerGlobalValueByConfigId` (a monster or gadget of the own group),
  `SetEntityServerGlobalValueByEntityId` (a creature of the scene, or the scene entity),
  `SetTeamServerGlobalValue` and `AddTeamServerGlobalValue` (the named player's team entity); -1
  for a key without `SGV_`. `GetTeamServerGlobalValue` and `GetTeamAbilityFloatValue` read that
  team entity's value, `GetGadgetAbilityFloatValue` and `GetMonsterAbilityFloatValue` a gadget or
  monster of a named group (config id 0: the controller call's gadget), 0 on a miss;
  `GetGadgetAbilityUIntValue` and `GetTeamAbilityUIntValue` cast the same float to a uint.
  - [ ] **In-game:** walk to group 133106491 (scene 3, near x -495, y 198, z 1839); its
    `GROUP_LOAD` trigger sets `SGV_GeoBombCannon_Active` to 1 on cannon 491001, which shows as
    active and fires when used.
  - [ ] **In-game:** in group 133108199 (scene 3, near x -505, y 200, z -876), choose option 68
    on gadget 199008 with its quest running, then ride a waverider; it shows the first box count
    effect, the `Eff_Count_1` modifier `SGV_Box_Count` 1 attaches through the team entity, and
    `SetTeamEntityGlobalFloatValue`'s `GV_Mark_Skiff` starts the skiff's effect controller.
    Waits on 058's quest progress.
