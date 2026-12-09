# Index of `open-shen-script-player-quest/`

The binding crate for player-quest (plan 053): the quest state reads, `AddQuestProgress`,
`FinishRandTask` and the gadget givings, bound into the core's `ScriptLib` through
`open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/giving.rs`: `ActiveGadgetItemGiving` (player-quest's `activate_gadget` for the scene
  owner; -1 unless a block group script lists that gadget config, or when the giving is
  refused) and `GetGivingItemList` (the owner's gadget giving materials, `{}` on any miss), and
  `on_gadget_giving_changed`, which raises `EVENT_GADGET_GIVING_FINISHED` (config id, giving id,
  uid) or `EVENT_GADGET_GIVING_TAKEBACK` (no uid) on that group in the player's scene.
- `src/lib.rs`: `PLUGIN` (`script-player-quest`), the installer pushed into 046's `VmInstallers`
  after the core's, the gadget giving event hook and the group var writer in `GroupEventHooks`,
  and world-scene's `QuestTalkHook` set to `runs_quest_talk`.
- `src/quest.rs`: `GetQuestState` (the avatar's player, 0 on any miss), `GetQuestStateByUid` (a
  player in the frame's scene), `GetHostQuestState` (the scene owner, in the big world, rooms
  and `INVOLVE_ONLY_SINGLE` dungeons) and `AddQuestProgress` (player-quest's `lua_notify` for the
  scene owner only, -1 for an empty key), `FinishRandTask` (-1 without a group or outside the
  big world, else player-quest's `RandTaskHooks` finish for a group a rand task created, 0 for
  any other), `runs_quest_talk` (`SceneChangeTagReq`'s check: the quest unfinished, the talk 0
  or one of its parent's).
- `src/testing.rs`: Test harness: group 7 running a call on `EVENT_LUA_NOTIFY` and recording
  both gadget giving events, gadgets 5 and 701 in its script, one quest finished by the Lua
  notify key `Q90101`, a talk of its parent, gadget giving 9304, group 7's group var writer rows, a guest, owned scene
  entities, the `Record` probe.
- `src/var_writer.rs`: `on_group_event`, the `Server/GroupQuestVarWriter.json` runtime: each row
  a group event matches (gadget state, monster or gadget die, monster live, gadget create, group
  load) sets or adds to the world owner's quest global var through player-quest's
  `set_global_var`.
