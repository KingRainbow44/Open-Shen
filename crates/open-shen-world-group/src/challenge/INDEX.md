# Index of `challenge/`

Group challenges (plan 047): official `ChallengeComp` and its conditions, the begin, data,
finish and record notifies, the success, fail and pause events, father and child challenges.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cond.rs`: `Cond`, one official `ChallengeCondition` class per `CondKind` as pure state
  (`UnnaturalCount` built though no type composes it), `Effect`, `CondState`, `RelaxKind`,
  `FatherProperty`, `Window`.
- `father.rs`: `create_father`, `attach_child`, `start_father`, `modify_father`, `ChildPoints`
  and the child settle into the father's points.
- `kind.rs`: `ChallengeType` (official names and codes), `CondKind`, `CondSpec`, `compose` with
  official `buildConditionAndParams`' padding, param indices and `param_list`.
- `mod.rs`: `ChallengeSlots`, `Challenge`, `begin`, `stop`, `pause`, the progress and duration
  calls, `finish`, the 200 ms scene-clock timer, the monster death, monster damage, trigger,
  avatar, frozen and gadget HP inputs, a father's end (a still running child flagged
  `isSuccessWhenNotSettled` settles as a success, a best guess), view enters and exits (an
  effigy or amusement dungeon's `SceneDungeonType` keeps its challenges unless the last viewer
  leaves the scene),
  `ChallengeStarted`, `ChallengeFinished`, `ChallengeError`.
- `record.rs`: `ChallengeRecords`, `CHALLENGE_RECORDS` (`world-group/challenge-records`), the
  best-time record of a finish and `ChallengeRecordNotify` (the owner on a new record, every
  record to a player's first sight of the group).
