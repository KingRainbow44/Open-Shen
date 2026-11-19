# Index of `challenge/`

Group challenges (plan 047): official `ChallengeComp` and its conditions, the begin, data,
finish and record notifies, the success, fail and pause events, father and child challenges.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cond.rs`: `Cond`, one official `ChallengeCondition` class per `CondKind` as pure state,
  `Effect`, `CondState`, `RelaxKind`, `FatherProperty`, `Window`.
- `father.rs`: `create_father`, `attach_child`, `start_father`, `modify_father`, `ChildPoints`
  and the child settle into the father's points.
  - [ ] **In-game:** start a father challenge with timed children (a Mondstadt multi-stage
    puzzle that calls `CreateFatherChallenge`); each child's banner shows under the father's,
    and the father's banner turns to success once enough children succeed.
- `kind.rs`: `ChallengeType` (official names and codes), `CondKind`, `CondSpec`, `compose` with
  official `buildConditionAndParams`' padding, param indices and `param_list`.
- `mod.rs`: `ChallengeSlots`, `Challenge`, `begin`, `stop`, `pause`, the progress and duration
  calls, `finish`, the 200 ms scene-clock timer, the monster death, monster damage, trigger,
  avatar, frozen and gadget HP inputs, view enters and exits, `ChallengeStarted`,
  `ChallengeFinished`, `ChallengeError`.
  - [ ] **In-game:** start an open-world "defeat all opponents within the time limit" challenge
    in Mondstadt; the timer banner appears, the kill counter rises with each kill and the
    success banner shows after the last one.
  - [ ] **In-game:** start the same challenge and let the timer run out; the fail banner shows and
    the group's challenge gadget resets.
  - [ ] **In-game:** start a challenge and teleport away; the challenge fails and its banner goes.
  - [ ] **In-game:** in co-op, start a challenge with both players near it, then the guest walks out
    of range; the guest's banner goes while the host's challenge keeps counting.
  - [ ] **In-game:** in co-op, the host starts a challenge, then the guest walks into the group;
    the guest's banner appears with the current kill count and time, and goes again on leaving.
  - [ ] **In-game:** fight the lone monster of group 133003926 (scene 3, near x 2615, z -426),
    which starts its challenge; killing it shows the success banner, not the fail banner.
  - [ ] **In-game:** start a challenge that guards a gadget's HP (`CHALLENGE_GUARD_HP`) and let
    the monsters hit it below the limit; the challenge fails.
  - [ ] **In-game:** start a `CHALLENGE_MONSTER_DAMAGE_COUNT` challenge from its group's script
    and hit the group's monsters; the banner's damage total rises with each hit by the active
    avatar, not with hits between monsters, and the success banner shows once it reaches the
    target.
  - [ ] **In-game:** at the sandworm worktop of group 133314102 (scene 3, near x -1287,
    z 5241), pick its option and stay alive; its `CHALLENGE_SURVIVE_IN_TIME` child ends at 30
    seconds, the father with it, and the group's chest appears.
  - [ ] **In-game:** start the same sandworm challenge and let the whole team die inside the 30
    seconds; the survive child fails as soon as the last avatar falls, before its deadline.
  - [ ] **In-game:** in the scene 40021 dungeon, start group 240021019's `CHALLENGE_SURVIVE`
    (challenge 3, 300 s); losing one avatar keeps it running, losing the whole team fails it.
  - [ ] **In-game:** start group 133001576's father challenge (scene 3, near x 1560, z -1651),
    whose `CHALLENGE_DIE_LESS_IN_TIME` child allows one death; the first avatar death raises its
    counter to 1 and the second fails the child.
  - [ ] **In-game:** at group 133004441 (scene 3, near x 2566, z -265), pick the option on gadget
    441004 to start its `CHALLENGE_KILL_COUNT_FROZEN_LESS`; each freeze of the active avatar
    raises the frozen counter and the third one fails the challenge.
- `record.rs`: `ChallengeRecords`, `CHALLENGE_RECORDS` (`world-group/challenge-records`), the
  best-time record of a finish and `ChallengeRecordNotify` (the owner on a new record, every
  record to a player's first sight of the group).
  - [ ] **In-game:** finish a timed challenge twice, faster the second time; the second finish
    shows a new record.
