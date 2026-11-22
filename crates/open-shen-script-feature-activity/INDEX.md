# Index of `open-shen-script-feature-activity/`

The binding crate for feature-activity (plan 053): the schedule reads, activity push tips, the
treasure seelie day, and the effigy and channeller slab `ScriptLib` functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

In-game checks need an operator `activity` calendar entry, set through admin.

- `src/activity.rs`: `GetActivityOpenAndCloseTimeByScheduleId` and
  `GetActivityDayIndexByScheduleId` over the calendar entry of the schedule (`{0, 0}` and 0
  without one), `TryRecordActivityPushTips` on the scene owner (0 once, -1 after or while the
  activity is not opening) and `GetTreasureSeelieDayByGroupId` (group 0 the frame's, -1 for a group no
  region names).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5020001 5020
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then `tp 1800 202 275 3` to the Oceanid of group
    133102769 (scene 3) and pick option 2901 on one of its boss starter worktops (769062 to
    769065); the Oceanid spawns and the debug log of the group's `PrintContextLog` reads
    `## act_time=[1793491200,1798761600]`. Without the entry the same pick logs
    `## act_time=[0,0]`, and after the kill the fight resets and can be started again.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2014001 2014
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` (`SUMMER_TIME_2_8`), then `tp 320 121 307 9`.
    There run `open-shen-cli player quest <uid> accept 4007010 --force` and `player quest <uid>
    finish 4007010`, whose finish moves group 199001071 to suite 3, the only suite with the
    region. Walk east into region 71021 of that group (7 m around x 333, z 307); push tip
    2014012 is recorded and tutorial 1185 shows. Walking out and in again, also after a relog,
    shows nothing more. If `tp` cannot enter scene 9 yet, this waits on it.
  - [ ] **In-game:** waits on activity-loaded dynamic groups (046's `GroupReason` has no activity
    reason): with schedule 5091001 of activity 5091 (`TREASURE_SEELIE`) open, collect the energy
    orbs of group 133315072 (scene 3, near x 55, z 2790); the trace log's `MarkGroupLuaAction`
    `ActivityTreasureSeelie1` carries `region_order` 1, that region's `openDay`.
- `src/effigy.rs`: The effigy reads (`GetEffigyChallengeLimitTime`,
  `GetEffigyChallengeMonsterLevel`, `IsEffigyChallengeConditionSelected`, true in a dungeon
  without the context) and
  `CreateEffigyChallengeMonster` (a random monster of each pool on the first free group point of
  its tag, its row's affixes and drop id kept, the picked affixes added),
  `GetEffigyChallengeV2DungeonDifficulty`, the slab loop reads and
  `CreateChannellerSlabCampRewardGadget` (the camp gadget with world-gadget's `GeneralReward`
  for the owner), over feature-activity's `ActivityDungeon` on a 050 dungeon scene; -1 or false
  outside one, without the scene owner or the opening activity, as official.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5014001 5014
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon effigy 1 3 22 66`;
    dungeon 4030 (scene 40037) loads. Pick the option on the worktop of group 240037001; the
    challenge timer starts at 3:30 (condition 22) and the boss of pool 15007 spawns on point
    1002 at Lv. 70 (difficulty 3's level 69 as the scene revise, on the pool row's 1) with
    affix 5030 (condition 66).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5107001 5107
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon effigy2 3 2 3`;
    challenge dungeon 4050 (scene 40061) loads. Start its challenge at the worktop of group
    240061001; suite 3 (difficulty 2's) loads. `actdungeon effigy2 3 0` enters normal dungeon
    4054 instead.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2004001 2004
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon slab 5 1 201 315`;
    loop dungeon 7223 (scene 44013) loads. Pick the option on the worktop of group 244013001;
    the challenge timer starts at 10:00 (condition 201) and the lineup replace branch of
    condition 315 runs.
  - [ ] **In-game:** waits on activity-loaded dynamic groups (046's `GroupReason` has no activity
    reason): with schedule 2004001 open, `tp 234 210 1257 3` to the slab camp of group 133103293
    and defeat its five monsters; the reward gadget (config 293007) appears with the owner as
    its qualified taker. Taking it is not built.
- `src/lib.rs`: `PLUGIN` (`script-feature-activity`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: the owner restored, group 7 of scene 3 loaded (three points,
  a camp gadget in no suite), one `SUMMER_TIME_2_8` activity with one push tip, two treasure
  seelie regions (one on group 7), an effigy and a slab activity with their rows, five dungeons
  that can be put on the scene with an `ActivityDungeon`, one monster pool, operator calendar
  entries and the wall clock set by each test, the `Record` probe.
