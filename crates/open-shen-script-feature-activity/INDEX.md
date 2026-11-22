# Index of `open-shen-script-feature-activity/`

The binding crate for feature-activity (plan 053): the schedule reads, activity push tips, the
treasure seelie, float signal and expedition challenge `ScriptLib` functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

In-game checks need an operator `activity` calendar entry, set through admin.

- `src/activity.rs`: `GetActivityOpenAndCloseTimeByScheduleId` and
  `GetActivityDayIndexByScheduleId` over the calendar entry of the schedule (`{0, 0}` and 0
  without one), `TryRecordActivityPushTips` on the scene owner (0 once, -1 after or while the
  activity is not opening) and `GetTreasureSeelieDayByGroupId` (group 0 the frame's, -1 for a group no
  region names); `UnlockFloatSignal` always -1 (its signal order is server-only, 079) and
  `TreasureSeelieCollectOrbsNotify`, which finds the scene owner and sends nothing (the base schema
  gives the notify no command).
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
  - [ ] **In-game:** waits on a `NEW_ACTIVITY_SUMMER_TIME` kind registering its `dynamic_load`
    groups: with activity 2005 scheduled, `tp -264 202 -641 4` into region 71003 of group
    144004071 (scene 4); the server log shows `ScriptLib.UnlockFloatSignal in group 144004071:
    bad argument group_id: the float signal order is server-only data`.
  - [ ] **In-game:** waits on the same dynamic group loading as the seelie day check above:
    collect an energy orb of group 133315072; the debug log reads `treasure seelie orbs <n> of 3
    for <uid>, not sent: no command`.
- `src/expedition.rs`: `ExpeditionChallengeEnterRegion` and `FinishExpeditionChallenge` over 062's
  expedition kind for the frame's group and the scene owner: 0, else -1 without the group, the
  owner or an opening expedition, and for a refused finish.
  - [ ] **In-game:** with schedule 5017001 of activity 5017 open since today's reset (the
    `expedition.rs` check in feature-activity's index), `tp -2302 225 -4228 3` into group
    133209058's region 58011 (scene 3); the server log has no
    `ScriptLib.ExpeditionChallengeEnterRegion` failure and the gate log drops
    `ExpeditionChallengeEnterRegionNotify` for the 7.2 client.
    Finish the challenge, then walk out and in again; nothing more is dropped for it.
- `src/lib.rs`: `PLUGIN` (`script-feature-activity`), the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: the owner restored, group 7 of scene 3 loaded, one
  `SUMMER_TIME_2_8` activity with one push tip, an `EXPEDITION` whose challenge 1 is on group 7,
  two treasure seelie regions (one on group 7), operator calendar entries and the wall clock set
  by each test, the `Record` probe.
