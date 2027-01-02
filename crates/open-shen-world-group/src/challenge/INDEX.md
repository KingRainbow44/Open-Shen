# Index of `challenge/`

Group challenges (plan 047): official `ChallengeComp` and its conditions, the begin, data,
finish and record notifies, the success, fail and pause events, father and child challenges.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cond.rs`: `Cond`, one official `ChallengeCondition` class per `CondKind` as pure state
  (`UnnaturalCount`, `DownLess` and `BeatenLess` built though no type composes them; the reaction
  counters, the freeze window and the shield absorb count), `Effect`, `CondState`, `RelaxKind`,
  `FatherProperty`, `Window`.
- `count.rs`: The pack's `ChallengeCount` rows (079): `raised_by`, before a group handles a
  monster or gadget death or a gadget state change, takes each already running challenge whose
  row names that member (in its own group, or the `otherGroup` it names) and the condition at
  the row's `paramIndex`; `feed`, after, counts those its group's triggers and Lua left unmoved.
  A condition a group trigger counts on another event is left to that trigger.
- `father.rs`: `create_father`, `attach_child`, `start_father`, `modify_father`, `ChildPoints`
  and the child settle into the father's points.
- `interrupt.rs`: The `DungeonInterruptChallengeReq` handler (official
  `onDungeonInterruptChallengeReq` and `finishChallengeByClient`): the row's interrupt button, a
  fail with its event, the trans back to the group (`isTransBackWhenInterrupt`).
- `kind.rs`: `ChallengeType` (official names and codes), `CondKind`, `CondSpec`, `compose` with
  official `buildConditionAndParams`' padding, param indices and `param_list`.
- `mark.rs`: `EventMark`, `ChallengeMarked` (official `LuaMarkedChallengeEvent`: the seconds left
  or the gather trigger's count, to the world owner's activities).
- `mod.rs`: `ChallengeSlots`, `Challenge`, `begin`, `stop`, `pause`, the progress and duration
  calls, `finish`, the 200 ms scene-clock timer, the monster death, monster damage, shield absorb
  (the attacking monster's own group; `counts_absorbs` tells world-combat which hits to work out
  for it),
  element reaction (the reacting monster's own group), trigger, avatar, frozen and gadget HP
  inputs, a father's end (a still running child flagged `isSuccessWhenNotSettled` settles as a
  success, a best guess), view enters and exits (an effigy or amusement dungeon's
  `SceneDungeonType` keeps its challenges unless the last viewer leaves the scene),
  `finish_players_challenges` (official `finishAllPlayersChallengesInGroup`), `groups_seen_by`
  (official `foreachChallenge`, the scene's groups with a challenge a player views), `ChallengeStarted`,
  `ChallengeFinished` (neither raised from a retired scene), `ChallengeError`,
  `ChallengeSettleHook` (official `challenge_settle_callback_`: each viewer gets its own finish
  notify once the hook fills one, else one notify goes to all), `StrengthenAdviceHook` and
  `strengthen_advice` (the seam's strengthen map, on the finish notify of a challenge not won
  for the world owner, and on world-dungeon's all-dead prompt).
- `record.rs`: `ChallengeRecords`, `CHALLENGE_RECORDS` (`world-group/challenge-records`), the
  best-time record of a finish and `ChallengeRecordNotify` (the owner on a new record, every
  record to a player's first sight of the group).
- `team_ability.rs`: A row's `teamAbilityGroupList` on and off the players it is shown to
  (official `operatePlayerAbilityGroup`), a grant marked with the challenge's group as source.
