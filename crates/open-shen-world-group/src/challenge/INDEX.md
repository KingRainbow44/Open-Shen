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
  - [ ] **In-game:** at group 133301278 (scene 3, Sumeru, `tp -1067 342 3991 3`) step into the
    device's 5 m region; `CreateFatherChallenge` starts father 457 with key child 1457, whose
    success (break the three keys, gadget 70330245) attaches child 1458 under the same father.
    Option 770 on worktop 278021 starts father 458 with its 180 s child 1270; the child shows
    under the father's banner, and father 458's success banner shows when the child succeeds
    (457 and every child carry `noSuccessHint`).
- `kind.rs`: `ChallengeType` (official names and codes), `CondKind`, `CondSpec`, `compose` with
  official `buildConditionAndParams`' padding, param indices and `param_list`.
- `mod.rs`: `ChallengeSlots`, `Challenge`, `begin`, `stop`, `pause`, the progress and duration
  calls, `finish`, the 200 ms scene-clock timer, the monster death, monster damage, trigger,
  avatar, frozen and gadget HP inputs, a father's end (a still running child flagged
  `isSuccessWhenNotSettled` settles as a success, a best guess), view enters and exits (an
  effigy or amusement dungeon's `SceneDungeonType` keeps its challenges unless the last viewer
  leaves the scene),
  `ChallengeStarted`, `ChallengeFinished`, `ChallengeError`.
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
  - [ ] **In-game:** at scene 3 x -3822, z -3096 (`tp -3822 335 -3096 3`), run
    `quest accept 7215906 --force` and `quest finish 7215906`, which refresh group 133213151 to
    suite 2 with its lone Kairagi: Dancing Thunder; attacking it starts challenge 180 (one kill
    in 120 s), and killing it shows the success banner, not the fail banner.
  - [ ] **In-game:** start a challenge that guards a gadget's HP (`CHALLENGE_GUARD_HP`) and let
    the monsters hit it below the limit; the challenge fails.
  - [ ] **In-game:** start a `CHALLENGE_MONSTER_DAMAGE_COUNT` challenge from its group's script
    and hit the group's monsters; the banner's damage total rises with each hit by the active
    avatar, not with hits between monsters, and the success banner shows once it reaches the
    target.
  - [ ] **In-game:** at the sandworm worktop of group 133314102 (scene 3, near x -1287,
    z 5241), pick option 177 and let the whole team die inside the 30 seconds with fewer than
    5 sandworm hits (lower HP first with `prop`). Run this before the next item: a finished run
    spends the worktop. Father 2012004 fails through `fail_on_wipe` as the last avatar falls,
    its children go without their own fail (both carry `isSuccessWhenNotSettled`, so each sends
    a success finish with no banner, `noSuccessHint`), no chest appears and the worktop shows no
    option until the group reloads.
  - [ ] **In-game:** after leaving until group 133314102 unloads and coming back (the wipe leaves
    the worktop without option 177), start the same sandworm challenge with option 177, stay
    alive and take fewer than 5 sandworm hits; at 30 seconds the `CHALLENGE_SURVIVE_IN_TIME`
    child 2012003 ends without a banner (`noFailHint`), father 2012004 shows its fail banner,
    and the group's chest still appears. The still running dodge child 2012002 ends with a
    success finish (no banner, `noSuccessHint`; the server log shows challenge 668 finished
    `Success`), the `isSuccessWhenNotSettled` best guess.
  - [ ] **In-game:** in scene 40021 (`tp 0 1 0 40021`), pick option 186 on worktop 9001 of
    group 240021009; group 240021019's `CHALLENGE_SURVIVE` (challenge 3, 300 s) starts as the
    first wave monster appears. Losing one avatar keeps it running, losing the whole team fails
    it.
  - [ ] **In-game:** at group 133001575's difficulty selector (gadget 575010, scene 3, near
    x 1564, z -1642) pick difficulty 2, which adds group 133001576 suite 3 and father index 506
    (challenge 110151); its `CHALLENGE_DIE_LESS_IN_TIME` child 110154 (index 110254) allows one
    death, so the first avatar death raises its counter to 1 and the second fails it. Blocked:
    groups 133001575 and 133001576 are `dynamic_load` with nothing in 7.2 registering them, and
    the server does not raise `EVENT_SELECT_DIFFICULTY`.
  - [ ] **In-game:** at group 133004441 (scene 3, near x 2566, z -265), add suite 1 by hand
    (its chest 441011 is in no suite, so normal play never adds it), then pick the option on
    gadget 441004 to start its `CHALLENGE_KILL_COUNT_FROZEN_LESS`; each freeze of the active
    avatar raises the frozen counter and the third one fails the challenge. Blocked until a
    suite can be added (no command adds one).
  - [ ] **In-game:** at the same worktop (group 133314102 freshly loaded), pick option 177 and
    take 5 sandworm hits inside the 30 seconds; the dodge child 2012002 fails and the script
    stops father 2012004 as a fail, the still running child 2012003 ends with a success finish
    (no banner, `noSuccessHint`; the server log shows challenge 667 finished `Success`) and no
    chest appears. Checks the `isSuccessWhenNotSettled` best guess, not official behaviour.
- `record.rs`: `ChallengeRecords`, `CHALLENGE_RECORDS` (`world-group/challenge-records`), the
  best-time record of a finish and `ChallengeRecordNotify` (the owner on a new record, every
  record to a player's first sight of the group).
  - [ ] **In-game:** finish a timed challenge twice, faster the second time; the second finish
    shows a new record.
