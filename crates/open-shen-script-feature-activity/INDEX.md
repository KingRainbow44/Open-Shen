# Index of `open-shen-script-feature-activity/`

The binding crate for feature-activity (plan 053): the schedule reads, activity push tips, the
treasure seelie day, the effigy and channeller slab, the exhibition, the Graven Innocence photo
mark and the mist trial `ScriptLib` functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

The `activity.rs` checks need an operator `activity` calendar entry, set through admin.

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
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5014001 5014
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
- `src/exhibition.rs`: The eleven exhibition functions over feature-activity's `exhibition`:
  key writes and clears on a scene player (-1 for an unknown key), id writes on the id's player
  (-1 without a recovered series), `ClearPermanentSeriesExhibitionData` (-1 for any series but
  a permanent one), reads by uid (0 without the player), and the `AfterSuccess` writes held per
  challenge or gallery run in `ExhibitionPlays` (-1 past 1000 uids). A run's `ChallengeFinished`
  lands its writes on success for its players standing in the play's scene; each successful
  `GallerySettled` lands the settled player's alone; a run's start drops what earlier runs left.
  - [ ] **In-game:** `tp -1232 226 3796 3` into the init region of the Sumeru nursery puzzle,
    group 133301110 (scene 3); its enter action picks a level and the debug log reads
    `## TD_SOLD : LF_Exhibition_GetLevelData |levelDataDec = 0`. Run `quest accept 7310607
    --force` and `quest finish 7310607`; the log reads `LF_Exhibition_SetLevelData` with a
    non-zero `levelDataDec` and `curDataDec = 0`. The group's `CurPlayStep` is now `Over`, a
    `no_refresh` variable, so it never reads the value again and loads its finished suite 13.
    Relog and `tp -918 196 3628 3` into the init region of group 133301105, another puzzle on
    the same exhibition id; its `LF_Exhibition_GetLevelData` reads that same non-zero value.
- `src/graven.rs`: `InvaildGravenPhotoBundleMark` on official's no-activity path (nil, nothing
  changed): the Graven Innocence kind and its photo records are not built (053).
- `src/lib.rs`: `PLUGIN` (`script-feature-activity`), the installer pushed into 046's
  `VmInstallers` after the core's, `ExhibitionPlays` and the challenge and gallery start and end
  subscribers.
- `src/mist_trial.rs`: `FailMistTrialDungeonChallenge` (`MistTrialDunegonFailNotify` to each
  player in the dungeon with an opening `MISTTRIAL`, 0 even with none) and
  `SetMistTrialServerGlobalValue` (the owner's level row key on the owner's team entity, then
  `MistTrialFloorLevelNotify`), -1 off a dungeon and, for the second, without the activity, the
  row or the team entity.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5114001 5114
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then enter mist trial dungeon 8301 (scene
    47201); when group 247201001 raises the floor level, the gate trace shows a
    `ServerGlobalValueChangeNotify` for `SGV_ABILITY_Mist_Level` on the team entity, and when the
    whole party falls the client gets `MistTrialDunegonFailNotify` for 8301, with no "is not
    bound" line for either call. `MistTrialFloorLevelNotify` has no 7.2 mapping, so the gate
    drops it. Waits on 062's `MistTrialSelectAvatarAndEnterDungeonReq`, a stub.
- `src/testing.rs`: Test harness: the owner restored (stood in or taken out of scene 3 on
  demand, or entered with a team entity), group 7 of scene 3 loaded (reloadable, its
  `action_call` also run on a challenge fail; three points, a camp gadget in no suite), group 8
  left unloaded, one `SUMMER_TIME_2_8` activity with one push tip, two treasure seelie regions
  (one on group 7), an effigy, a slab and a `MISTTRIAL` activity with their rows, a general
  gallery and a kill count challenge, seven dungeons that can be put on the scene with an
  `ActivityDungeon`, one monster pool, operator calendar entries and the wall clock set by each
  test, the `Record` probe.
