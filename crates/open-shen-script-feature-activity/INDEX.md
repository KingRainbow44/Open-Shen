# Index of `open-shen-script-feature-activity/`

The binding crate for feature-activity (plan 053): the schedule reads, activity push tips and the
treasure seelie day `ScriptLib` functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

In-game checks need an operator `activity` calendar entry, set through admin.

- `src/activity.rs`: `GetActivityOpenAndCloseTimeByScheduleId` and
  `GetActivityDayIndexByScheduleId` over the calendar entry of the schedule (`{}` and 0 without
  one), `TryRecordActivityPushTips` on the scene owner (0 once, -1 after or while the activity is
  not opening) and `GetTreasureSeelieDayByGroupId` (group 0 the frame's, -1 for a group no
  region names).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5020001 5020
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then `tp 1800 202 275 3` to the Oceanid of group
    133102769 (scene 3) and pick option 2901 on one of its boss starter worktops (769062 to
    769065); the Oceanid spawns and the debug log of the group's `PrintContextLog` reads
    `## act_time=[1793491200,1798761600]`. Without the entry the same pick logs the binding's
    "no calendar entry for schedule 5020001" warning and the Lua error of that line, as official
    would without the schedule row.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2014001 2014
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` (`SUMMER_TIME_2_8`), then `tp 320 121 307 9` and
    walk east into region 71021 of group 199001071 (scene 9, 7 m around x 333, z 307); push tip
    2014012 is recorded and tutorial 1185 shows. Walking out and in again, also after a relog,
    shows nothing more. If `tp` cannot enter scene 9 yet, this waits on it.
  - [ ] **In-game:** waits on activity-loaded dynamic groups (046's `GroupReason` has no activity
    reason): with schedule 5091001 of activity 5091 (`TREASURE_SEELIE`) open, collect the energy
    orbs of group 133315072 (scene 3, near x 55, z 2790); the trace log's `MarkGroupLuaAction`
    `ActivityTreasureSeelie1` carries `region_order` 1, that region's `openDay`.
- `src/lib.rs`: `PLUGIN` (`script-feature-activity`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: the owner restored, group 7 of scene 3 loaded, one
  `SUMMER_TIME_2_8` activity with one push tip, two treasure seelie regions (one on group 7),
  operator calendar entries and the wall clock set by each test, the `Record` probe.
