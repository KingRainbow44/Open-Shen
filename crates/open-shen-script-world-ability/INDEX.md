# Index of `open-shen-script-world-ability/`

The binding crate for world-ability (plan 053): the skill lock, server global value, ability value
and global value update `ScriptLib` functions, bound into the core's `ScriptLib` through
`open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: `PLUGIN` (`script-world-ability`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/lent.rs`: `LendAvatarAbility` and `TakeBackAvatarAbility`, names of ours: one avatar of a player in the
  frame's scene gets an ability until it is taken back or its player changes scene.
- `src/skill.rs`: `SetIsAllowUseSkill` on world-ability's `set_allow_use_skill`, for every player
  of the frame's scene, 0 as official.
- `src/testing.rs`: Test harness: group 7 with a monster, a gadget and an NPC, a second scene
  with no group, the owner's team entity, the `Record` probe and the sent messages.
- `src/update.rs`: `AddEntityGlobalFloatValueByConfigId` and `ByEntityId` (to each creature's
  authority player in the frame's scene), `AddTeamEntityGlobalFloatValue` and
  `SetTeamEntityGlobalFloatValue` (to each named player, on its team entity):
  `ServerUpdateGlobalValueNotify` only, the server keeps nothing. `set_updated_value` does the
  same for a set of a key some `ServerUpdateGlobalValueMixin` of the pack names.
- `src/values.rs`: `SetEntityServerGlobalValueByConfigId` (a monster or gadget of the own group),
  `SetEntityServerGlobalValueByEntityId` (a creature of the scene, or the scene entity),
  `SetTeamServerGlobalValue` and `AddTeamServerGlobalValue` (the named player's team entity). A
  set of a key without `SGV_` goes through `update.rs` when a mixin takes it from the server, else
  it is -1, as is an add. `GetTeamServerGlobalValue` and `GetTeamAbilityFloatValue` read that
  team entity's value, `GetGadgetAbilityFloatValue` and `GetMonsterAbilityFloatValue` a gadget or
  monster of a named group (config id 0: the controller call's gadget), 0 on a miss;
  `GetGadgetAbilityUIntValue` and `GetTeamAbilityUIntValue` cast the same float to a uint.
