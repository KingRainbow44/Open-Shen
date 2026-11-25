# Index of `open-shen-feature-activity/`

Limited-time activities (plan 062): the per-world copy of operator calendar entries, per-player
activity records, open and per-activity conds, activity watchers and score rewards, the
`ActivityKind` hooks a builder registers, the base handlers and the stubbed activity requests.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

In-game checks need an operator `activity` calendar entry, set through admin.

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_activity`.
- `proto/save.proto`: Save messages `ActivitiesCompBin`, `ActivityRecordBin` (its push tips at
  16, its quest contents at 17), `CondStateBin`, `CondOverrideBin`, `ExhibitionsCompBin`,
  `ExhibitionBin`, the expedition's `ExpeditionDetailBin` and `ExpeditionChallengeBin`, the
  fungus fighter's
  `FungusFighterDetailBin` and `FungusBin`, `VintageDetailBin` (presents and camps),
  `LanternRiteDetailBin` (salvage stages),
  `LuminanceDetailBin` (with the best score), `TreasureMapDetailBin`, the winter camp's
  `WinterCampDetailBin`, `WinterCampExploreBin` and `WinterCampBattleBin`, `FindHilichurlDetailBin`, and the char
  amusement's `CharAmusementDetailBin` (best finish time by stage); pinned by
  `proto/schema.lock`.
- `src/calendar.rs`: `RawActivityEntry`, `ActivityEntry`, `ActivityCalendar` and
  `apply_calendar`: entries for unknown activities, types with no client code, empty windows,
  bad payloads or bad conditions are dropped with a warning, overlaps keep the later entry, an
  older revision is ignored, and one wall timer refreshes every player at the next edge;
  `ActivityCalendar::schedule` and `schedule_day_index` for the `ScriptLib` schedule reads, and
  `ActivityCalendar::schedule_ended` for the `ACTIVITY_END` quest cond (a schedule the calendar
  lacks has ended once a calendar arrived).
  - [x] **In-game:** with the events menu open, set the scheduled activity's end one minute ahead;
    after it passes the activity shows as ended without relogging.
- `src/channeller_slab.rs`: The `CHANNELER_SLAB` kind's camp groups and detail (official
  `ChannellerSlabActivity`, reduced): each open stage's active camp of each round registered
  through 058's `RegisterDynamicGroup`, a stage open from its chapter's `openDay` (079), again at
  each login and daily refresh, all unregistered at settle. The camp rotation on 048's
  `GeneralRewardTaken` of the activity's `levelRewardGadgetID`: the taken camp unregistered when
  out of range, the round's next camp registered, the index kept in `ChannellerSlabDetailBin`.
  The detail (official `toClient`): every stage with a chapter row, its rounds' camps (group,
  reward, block position) and active camp index, open from its `openDay` (079); the loop dungeon
  stage and each loop dungeon a difficulty row names, at no score; the play end time; resent on
  each camp take and on a daily refresh when a stage or loop dungeon opened on a day since the
  start, the login or the last refresh (unsaved `SlabDays`), its day counted from the record's
  begin. Buffs and tokens are not built.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2004001 2004
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, log in and open Events Overview; the Energy
    Amplifier Initiation tab lists its three stages, each with its camps, instead of a blank page.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2004001 2004
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, log in, then `tp 1145 212 849 3`; group
    133104674 (stage 1's first camp, scene 3) has loaded its treasure hoarders.
  - [x] **In-game:** with the same entry, `tp 980 240 918 3` to group 133104668, the next camp of
    the same round; none of its monsters load.
  - [x] **In-game:** with the same entry, run `open-shen-cli activity calendar remove activity
    2004001` while standing at group 133104674; its monsters go at once.
  - [ ] **In-game:** with the same entry, open Events Overview, run `open-shen-cli activity
    calendar remove activity 2004001` and reopen it; the Energy Amplifier Initiation tab, if still
    listed, shows the stages that were open as open, not every stage locked.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5053001 5053
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` (only 5053's `levelRewardGadgetID` is the 7.2
    camps' reward gadget), log in, `tp 1145 212 849 3`, clear group 133104674's camp and take
    its reward gadget, walk away, then `tp 980 240 918 3`; group 133104668, the round's next
    camp, has loaded its monsters. After a relog it still loads and 133104674 does not.
  - [ ] **In-game:** set 2004001 to begin so that a stage's `openDay` falls on tomorrow, stay
    logged in and move the clock (admin-set clock) past the next 4 am and then a further day;
    without a relog, Events Overview shows that stage open.
- `src/char_amusement.rs`: The `CHAR_AMUSEMENT` kind (official `CharAmusementActivity`):
  `finish_stage` for a won stage open from its `dayIndex` (079), keeping each stage's best finish
  time, moving `CHAR_AMUSEMENT_FINISH_STAGE_ID` watchers and resending the info; the detail lists
  every stage row with its open flag and record, resent at the daily refresh.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5099001 5099
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon amusement 1` and win
    every level of stage 1; back in the world the event page shows stage 1's finish time.
- `src/cond.rs`: `CondCtx`, `eval_item` (official base cond types, `GROUP_BUNDLE_FINISHED` over
  069's finished set, and the post-3.4 ones matched by
  name), `eval_group` (a cond starts from its server `defaultState`, else the OR stand-in),
  `update_conds` with `ActivityCondStateChangeNotify`, and `set_cond_state`
  for the quest execs; a cond type nobody knows is false and logged once.
  - [x] **In-game:** with `Server/NewActivityCondExcelConfigData.json` in the pack, schedule
    activity 2005 and log in; the `ActivityCondStateChangeNotify` meet list never carries cond
    2005005, whose server default state is inactive, while 2005's other day conds meet.
  - [ ] **In-game:** on a pack whose `Server/NewActivityCondGroupExcelConfigData.json` carries
    group 504901 with cond 50490402, schedule activity 5049, run `grouplink register 50490401 5049`
    and, from its third day, `grouplink finish 50490401`; the gate trace shows
    `ActivityCondStateChangeNotify` with 50490402 among the met conds.
  - [ ] **In-game:** schedule an activity whose `DAYS_LESS` cond expires, play past that day, then
    look at the activity; the expired part shows as ended, matching the client's own countdown.
- `src/delivery.rs`: The `DELIVERY` kind (official `DeliveryActivity`, reduced): its watcher
  table added on start and login and removed at settle; a progress of one raises
  `ActivityTriggerFailed` for each unfinished quest of the current day listing it. The detail
  carries the day index (0 past the last daily row); no finished quests, daily reward or day
  storage. `lists_talk` tells `retired_page.rs` which talks open the retired delivery page.
  The 7.2 stand-in (`ActivityRules`, looser than official) reports today's running
  `startQuestId` steps' `FINISH_PLOT` once they are accepted or at login.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5006001 5006
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, take the first day's delivery 4112102 from its
    talk, then glide; the delivery fails and rolls back to its talk quest 4112101.
  - [x] **In-game:** in activity 5006, on the day whose delivery 4114102 lists watcher 5006005,
    take 4114102 from its talk, then get hit by a Cryo Slime until the Cryo aura shows; watcher
    5006005 progresses and the delivery fails and rolls back to its talk quest 4114101.
  - [ ] **In-game:** with activity 5006 scheduled as above and a pack whose 4112101 accept row
    carries `gainItems` 100646, on its first day talk to Sara (npc 1419) and pick "I'll deliver it
    right now."; 4112101 finishes, Mondstadt Hash Brown (100646) is granted and 4112102 is
    accepted. The delivery page does not open on 7.2; the stand-in reports the plot.
  - [ ] **In-game:** with activity 5006 on its first day, run `quest clear 41121`; hidden start
    step 4112104 is accepted and finished by the stand-in's plot at once, and 4112101 ("Talk to
    Sara") is accepted.
  - [ ] **In-game:** with `[game.activity] retired_page_stand_in = false`, repeat the Sara talk;
    4112101 stays running, as on a 7.2 client with official behaviour.
- `src/dig.rs`: `DigTargets` (official `DigActivity`'s searching targets by group link bundle,
  runtime only), `set_target` and `opening_dig` for 053.
- `src/dungeon_context.rs`: `ActivityDungeon` (official dungeon extra data, on the scene; the
  fungus fighter's is `fungus_fighter.rs`'s),
  `DungeonStart`, `opening_of_type`, the effigy, effigy challenge V2, slab loop and char
  amusement start checks (official's, `ACTIVITY_CLOSE` without the opening activity, else
  `FAIL`; char amusement's dungeon is the one on its first level's gallery scene, and a first
  level with no trial avatars is refused), and the
  reads 053's bindings answer from: time limits, monster level, affixes by pool, V2 difficulty,
  camp reward.
- `src/effigy_v2.rs`: `room_finished`, official
  `EffigyChallengeV2Activity::onGallerySettleEvent`: with the activity open and the dungeon some
  V2 level's, the room's `EFFIGY_CHALLENGE_V2_FINISH_ROOM` watchers for its gallery at its
  difficulty or below move. The `KINDS` entry's detail lists every V2 level row, open from its
  `dayIndex`.
  - [ ] **In-game:** with the entry below, log in and open Events Overview; the Hypostatic
    Symphony: Dissonant Verse page draws its level list instead of staying blank.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5107001 5107
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon effigy2 3 0` and win
    the room; the event page's challenge list ticks that room's finish challenge.
- `src/event.rs`: `ActivityStarted`, `ActivitySettled`, `ActivityCondChanged`,
  `ActivityPlaySettled`, `ActivityTriggerUpdated` and `ActivityTriggerFailed`.
- `src/exhibition.rs`: `Exhibitions` (official `PlayerExhibitionComp`): replaceable and
  accumulable values by id, written only in an active series, the 12 Lua keys and 6 series
  recovered from 7.2 (079), `PendingExhibition` for writes held until a play succeeds (at most
  1000 uids), and the `feature-activity/exhibitions` save part; each landed write goes to
  `watcher.rs`'s triggers.
- `src/expedition.rs`: The `EXPEDITION` kind's daily challenges (official `ExpeditionActivity`):
  every challenge row on start, today's challenge group registered through 058's
  `RegisterDynamicGroup` and kept until the content closes (the 7.2 const's 7 days, or the
  settle, or a new schedule) and unregisters them all, again at each login;
  `opening_expedition`, `enter_region` and `finish_challenge` (paid once on its own reset day,
  refused for an unknown reward) for 053; the detail's challenge list and close time. Paths and
  assists are not built.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5017001 5017 <begin>
    <end>`, with `<begin>` a time after today's 04:00 reset and before now and `<end>` a month
    later (both like `2026-11-22T05:00:00Z`), log in, then `tp -2302 225 -4228 3`; group 133209058 (scene 3)
    loads with its three puzzle gadgets. Turn all three, defeat both monster waves; the reward of
    3007401 arrives and the server log has no `FinishExpeditionChallenge` failure.
  - [ ] **In-game:** with the same entry, after the next 04:00 reset, `tp -2612 200 -4089 3`;
    group 133209052 has loaded, and group 133209058 is still there.
  - [x] **In-game:** with the same entry, run `open-shen-cli activity calendar remove activity
    5017001` while standing at group 133209058; its gadgets go at once.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5017002 5017 <begin>
    <end>`, with `<begin>` eight days before today's 04:00 reset and `<end>` a month after it,
    log in, then `tp -2302 225 -4228 3`; group 133209058 does not load and the expedition page
    shows its challenges closed.
- `src/find_hilichurl.rs`: The `FIND_HILICHURL` kind (official `FindHilichurlActivity`,
  reduced): `finish_level` for the next day's level group (no open day check, as official), its
  `FINISH_FIND_HILICHURL_LEVEL_EQUAL` and `_LESS` conds, its `FINISH_FIND_HILICHURL_LEVEL`
  watcher report (the new day index; 0 or empty for any), settle closes the content;
  `opening_find_hilichurl` for 053. Assignments and the detail info are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5024001 5024
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and log in; Events Overview lists the event, and
    after a relog the server log has no `unreadable detail` warning for activity 5024.
  - [ ] **In-game:** waits on the `V1_5/HilichurlLevel` common module body
    (`079#common-lua-module-bodies`), which calls `FinishFindHilichurlLevel`: with the same
    entry, `tp 1894 200 -1312 3` and clear day 1's level of group 133001603; the event page
    shows watcher 1502401 finished without a relog.
- `src/fleur_fair.rs`: `latest_dungeon_section`, official `getLastestDungeonSectionId` of the
  player's opening `FLEUR_FAIR`: the highest section with a dungeon row that a
  `FLEUR_FAIR_OPEN_DUNGEON_SECTION` day exec opened by the schedule's day, 0 without one. No kind
  is built, so the unlock exec, the dungeon entry gate and the detail are not.
- `src/fungus_fighter.rs`: The `FUNGUS_FIGHTER` kind (official `FungusFighterActivity`, reduced):
  held fungus with their capture order and cultivation in the record's detail, `is_captured` by
  capture monster, `capture` (a camp open by its row's `unlockDay`,
  `079#fungus-fighter-opening-execs`), the GM `capture_by_gm` and `cultivate_by_gm`,
  `start_training` and `start_plot` with official's checks and the `FungusFighterDungeon`
  context, and the detail's fungus and stage lists. Each open camp's `groupLinkId` bundle groups
  register per scene at start, login and each daily refresh (vintage's `unregister` and
  `group_scene`), all unregistered at once at settle; the daily refresh also sends the info.
  Each login counts every finished camp's `taskId` once (official
  `updateFinishedCampQuestProgress`), and the GM's first cultivation of a fungus its cultivate
  row's `taskId`. A newly held fungus moves its `FUNGUS_FIGHTER_CAPTURE_FUNGUS` watchers.
  Cultivation by request, the training runtime and round settle are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2017001 2017 <begin>
    <end>` with `<begin>` today's 04:00 reset and `<end>` a month later (both like
    `2026-11-22T04:00:00Z`), log in, then `tp -858 235 3897 3`; group 133301512 (camp 5, open
    from day 4) does not load. Set `<begin>` four days earlier and relog; it loads with its two
    fungus.
  - [ ] **In-game:** with `<begin>` at the last 04:00 reset, log in and open the event page of
    activity 2017; stay logged in across the next 04:00 reset and reopen the page without a
    relog; training dungeon 8102 and plot stage 1 now show open.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2017001 2017 <begin>
    <end>`, `<begin>` four days before now and `<end>` a month later (both like
    `2026-11-22T05:00:00Z`), log in; in chat `fungus capture 1` and `fungus cultivate 1`; the
    gate trace shows `ActivityInfoNotify` for 2017 listing fungus 1 with `is_cultivate`, and the
    `GetActivityInfoRsp` after a relog still does.
  - [ ] **In-game:** with the same calendar entry and sub quest 4008116 (waiting on
    `ACTIVITY_TRIGGER_UPDATE [2017, 4008120]`) in progress, in chat `fungus capture 1` and
    `fungus cultivate 1`; the step finishes.
  - [x] **In-game:** with the same calendar entry, in chat `fungus capture 1`; the gate trace
    shows `ActivityUpdateWatcherNotify` with watcher 1201701 at 1 of 1 without a relog, and a
    second `fungus capture 1` sends no watcher update.
- `src/group_bundle.rs`: `RegisterGroupBundle` (069's `register`, run by the seam),
  `GroupBundleReads` (069's held and finished answers) and the kinds' `register`, which skips a
  bundle held or finished under the activity.
- `src/handlers.rs`: The login `ActivityScheduleInfoNotify` (rank 2300) after the finished
  `ActivityInfoNotify` of each record the login settled or removed, `GetActivityInfoReq`,
  `ActivityTakeWatcherRewardReq`, `ActivityTakeWatcherRewardBatchReq`,
  `ActivityTakeScoreRewardReq`, `ActivityBannerClearReq`, `ActivitySelectAvatarCardReq` and the
  client's `ActivityPlayOpenAnimNotify`.
  - [x] **In-game:** schedule one `GENERAL_BANNER` activity open now and log in; the events menu
    lists it with its begin and end dates and opens without hanging.
  - [ ] **In-game:** finish two watchers of one scheduled activity and claim them with the page's
    claim-all button, where it has one; both rewards arrive together and both turn claimed.
  - [ ] **In-game:** finish one watcher of a scheduled activity and claim it alone (7.2
    `ActivityTakeWatcherRewardReq`, 1504); its reward arrives and only it turns claimed.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5357001 5357
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, log in and open the Events menu; it lists
    Wavebinder with its dates and its page opens, and the gate trace shows `GetActivityInfoReq`
    on 22947 with 5357 answered by `GetActivityInfoRsp` on 26746 holding 5357's info, retcode 0.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity <id>001 <id>
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` for each of 2004, 2010, 2016, 2017, 5014, 5099,
    5107 and 5357, log in and open Events Overview; a Wavebinder tab is listed and opens its
    page.
- `src/hide_and_seek.rs`: The `HIDEANDSEEK` kind (official `HideAndSeekActivity`, reduced):
  the runtime play counter and in-play state (`next_play_index`, `set_in_play`, `end_play`,
  cleared on a new schedule) and the personal skill gallery indexes, none without 079's data.
- `src/ids.rs`: `ActivityId`, `ActivityScheduleId`, `ActivityCondId`, `ExhibitionId` (its
  series is `id / 1000`) and `ExhibitionSeriesId`.
- `src/index.rs`: `ActivityIndex`, the reverse lookups of watcher, dungeon, cond and score reward
  ids to their activity, and each activity's conds (`activity_conds`, which `update_conds`
  evaluates): its `condGroupId` resolved through the cond group table (official
  `activity_cond_set_map`; a group the table lacks reads as a cond id), then, only for an
  activity none of whose groups the table holds, the conds a blossom refresh row pairs with it.
  - [x] **In-game:** with activity 2005 open between its days 10 and 20, `quest accept 4001309`
    then `quest finish 4001309`; the gate trace shows `ActivityCondStateChangeNotify` for 2005
    with 2005041 among the met conds.
- `src/info.rs`: `ActivityInfo` (a finished one never ends after now; recorded push tips listed)
  and the schedule list built from a record; `send_info` for a kind's detail change.
- `src/kind.rs`: `ActivityKind` (hooks, the login, daily refresh, conds rechecked and group
  bundle finish ones included, `base`), `ActivityKinds` from the builder, `KINDS` (channeller
  slab, expedition, find hilichurl, fungus fighter, hide and seek, Lantern Rite, luminance,
  summer time, treasure map, treasure seelie, vintage, winter camp) and the type code lookup; a
  type with no 3.4 code runs on the base.
  - [ ] **In-game:** for each activity type code recovered from the 7.2 client, schedule one
    activity of that type; the events menu shows it with its own page.
- `src/lantern_rite.rs`: The `SEA_LAMP_2_4` kind (official `LanternRiteActivity`): its Lua-use
  value, runtime only, 0 after a relog or a new schedule (`opening_lantern_rite`,
  `lua_use_value` and `set_lua_use_value` for 053); the salvage stages in `LanternRiteDetailBin`,
  each opened once its `unlockCondId` cond holds (079) with its land and sea bundles registered,
  finished by them, then its carriage and escort registered, the boss from the open; the
  `FINISH_SALVAGE_STAGE` cond and the detail's stage list. Tracking marks and the challenge
  galleries are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2010001 2010 <begin>
    <end>`, with `<begin>` a time earlier today and `<end>` a month later (both like
    `2026-11-22T05:00:00Z`), log in, then `quest accept 4003912 --force` and `quest finish
    4003912`; the gate trace shows `GroupLinkChangeNotify` for bundles 20104101 to 20104103 and
    20104201 to 20104205, and none for 20104301.
- `src/lib.rs`: `PLUGIN` (`feature-activity`), its registrations, the burst rank pin and
  `ActivityRules` (`[game.activity]`: the retired-page stand-in switch, on by default).
- `src/lifecycle.rs`: `refresh` and `refresh_all`: open, move, settle and drop records against
  the calendar and the open conds once the first calendar arrived, watchers added on open and spawn,
  refresh on login, level up, daily refresh, quest and quest global var changes; settled infos go
  out ahead of the schedule, a record whose schedule left the calendar is dropped only at login
  after its finished info is held for the burst, and one cut short by a removal, or settled by
  a begin moved past now, reopens afresh;
  each opening record's kind gets its login and daily refresh hook after the refresh; a login
  before the world's first calendar runs its login hooks when that calendar lands;
  `on_group_bundle_finished` runs each opening kind's hook, then the refresh; a quest, quest
  var, bundle or reward recheck ends with each opening kind's conds rechecked hook.
  - [x] **In-game:** with the player in the world, run `open-shen-cli activity calendar set
    activity 5357001 5357 2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`; Events Overview lists
    Wavebinder. Close the menu, run `open-shen-cli activity calendar remove activity 5357001`,
    reopen Events Overview; Wavebinder is gone without relogging, and stays gone after a relog.
  - [ ] **In-game:** with the player in the world and an activity open (say 5006, schedule
    5006001), run `open-shen-cli activity calendar set activity 5006001 5006 <begin> <end>` with
    `<begin>` about a minute from now and `<end>` a month later; Events Overview drops it. Once
    `<begin>` passes, without relogging, Events Overview lists it again from its first day.
  - [ ] **In-game:** run the same `set` command, see Wavebinder in Events Overview, then close
    the game window without logging out (the gate drops the session after 30 s and the server
    holds the player for two minutes more); run the same `remove` command, relaunch and log in
    within those two and a half minutes; Events Overview does not list Wavebinder.
  - [x] **In-game:** run the same `set` command, see Wavebinder, log out to the title screen from
    the in-game menu (a logout saves and drops the player, no hold), run the same `remove`
    command, then log back in; Events Overview does not list Wavebinder.
  - [x] **In-game:** run the same `set` and `remove` commands with the player in the world, then
    the same `set` again; Events Overview lists Wavebinder again without relogging.
  - [x] **In-game:** schedule an activity with an open condition of player level 30 on an account
    below it; the events menu does not list it; level the account past 30 and it appears without
    relogging.
- `src/luminance.rs`: The `LUMINANCE_STONE_CHALLENGE` kind's stage track (official
  `LuminanceStoneChallengeActivity`): the lowest stage on start (and at login or the daily
  refresh for a record still at stage 0), `finish_stage` by the stage's
  bundle (the next stage, or the final gallery once at the highest), the three stage conds, the
  content closed on settle; `opening_luminance` for 053. The current stage's bundle registers
  from its `dayIndex` (079) on start, login, the daily refresh and each stage finish.
  `final_gallery_settled` (official `onLuminanceStoneChallengeGallerySettleEvent`): a valid final
  gallery settle keeps the best score, reports `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` on a new
  best and resends the record; the detail shows `best_score`.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5079001 5079 <begin>
    <end>` with `<begin>` before today's 04:00 reset and `<end>` a month later, and log in; the
    map marks stage 1's bundle 50790101 (group 166001606, scene 6).
- `src/mist_trial.rs`: Official `MistTrialActivity`: the `MISTTRIAL` kind (the detail of every
  level of the schedule, open from its `openDay` (079), resent at the daily refresh; lends
  `MIST_TRIAL_ACTIVITY` mirrors), `start_mist_trial` and `check_picks` (official
  `onMistTrialSelectAvatarAndEnterDungeonReq`'s checks, the picks as `MistTrialLend`s),
  `gallery_settled` (the level's first pass, success count, fastest success and its team,
  strongest blow and its avatar, then `MistTrialSettleNotify`), `dungeon_settled` (an open
  level's try count, a win's stats to `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`), `report_stat` (to
  `DUNGEON_MIST_TRIAL_STAT`), and for 053 `opening_schedule` (official
  `findOpenningActivity<MistTrialActivity>`, the first opening `MISTTRIAL` record by activity id)
  and `level` (the `ActivityMistTrialLevelDataExcelConfigData` row of a schedule and dungeon).
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5114001 5114 <begin>
    <end>` with `<begin>` before today's 04:00 reset and `<end>` a month later, log in and open
    the event page; levels 14 and 15 are open and 16 shows as opening two days later.
- `src/op.rs`: The sign-in and bonus requests with a command id, answered as not open or empty.
  - [ ] **In-game:** open the bonus page from the menu; it shows nothing to claim and the client
    does not hang.
  - [ ] **In-game:** waits on 062's `OpActivityStateNotify` task: with a sign-in schedule open,
    log in; right after `OpActivityStateNotify` (20380) the gate trace shows `SignInInfoReq` on
    28108 answered by `SignInInfoRsp` on 27018 with an empty body (retcode 0, empty list), and no
    sign-in page hangs.
- `src/play.rs`: `PlaySettle`, `PlaySource`, `PlayOutcome`, `StartGallery` and
  `on_play_settled`, which hands a dungeon settle to its open activity's kind.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/push_tips.rs`: `record`, official `tryRecordActivityPushTips`: an opening activity's tip
  recorded once, then its `ActivityInfoNotify` listing every recorded tip as `START`.
- `src/quest_content.rs`: `update_quest_content` (official `updateQuestContent`: one more on the
  key, then `ActivityTriggerUpdated`) and `quest_content` (the count while opening).
- `src/record.rs`: `Activities`, `ActivityRecord` with `is_opening` (the claim paths' window
  check), and its phase, cond, anim, banner and override states, recorded push tips and quest
  contents;
  `read_detail` and `write_detail` for a kind's detail message.
- `src/retired_page.rs`: The 7.2 stand-in (`ActivityRules`, looser than official): a finished
  talk that opens a page the 7.2 client's UI dispatcher lacks gets the `FINISH_PLOT` the client
  drops, through player-quest's plot path. Delivery's talks come from its daily table; the other
  pages and their plot talks are a static list.
  - [ ] **In-game:** with activity 2012 scheduled, take quest 72685 and talk to npc 30064 for
    talk 7268501; the chess page does not open on 7.2, and step 7268501 finishes.
  - [ ] **In-game:** with activity 2016 scheduled, take quest 73682 and play talk 7368201; the
    camp challenge page does not open on 7.2, and step 7368201 finishes.
- `src/save.rs`: The `feature-activity/activities` save part; a record of an activity missing
  from the pack is kept as written.
- `src/score.rs`: `add_score` (no limit applied), `take_score_reward` and
  `take_all_score_rewards`.
- `src/stubs.rs`: Every `cmd_activity.proto` request pair with command ids and no handler,
  answered `RET_ACTIVITY_CLOSE`, and the test that keeps the list complete; the three activity
  dungeon starts are the game seam's.
  - [ ] **In-game:** open an undesigned activity's menu and press its buttons; it loads empty, the
    buttons answer with the activity-closed message, and nothing hangs.
- `src/summer_time.rs`: The `SUMMER_TIME` kind's groups (official `SummerTimeActivity`,
  reduced): every float signal's group registered through 058's `RegisterDynamicGroup` while the
  activity is open, standing in for official's server-only group execs (079), again at each
  login, all unregistered at settle. Signals, races and stages are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2005001 2005
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, log in, then `tp -264 202 -641 4`; group
    144004071 (scene 4) has loaded its float signal gadget (config 71001) beside you.
- `src/testing.rs`: The test harness and its fixture pack (a `MISTTRIAL` activity and three mist
  trial levels, a `FUNGUS_FIGHTER` activity with its fungus, camps and dungeons, the
  `SUMMER_TIME_2_8` activity's three exhibition watchers, `TREASURE_SEELIE` and `SUMMER_TIME`
  activities with their regions and float signals, a `TREASURE_MAP`, a `WINTER_CAMP` and a
  `FIND_HILICHURL` with their rows, and a `FLEUR_FAIR` with its day execs and two sections among
  its rows, and a `DIG` whose `condGroupId` names a cond group); `Caught` stands in for 069's bundles, and
  `finish_bundle` for its `finish`.
- `src/treasure_map.rs`: The `TREASURE_MAP` kind (official `TreasureMapActivity`, reduced): at
  start each region's spot groups drawn with their tier's tokens and one bonus solution per bonus
  spot; `bonus_solution`, `spot_reward` (tokens and the tier's misc drop roll) and
  `opening_treasure_map` for 053. Regions, the detector, fragments, mp groups, the bonus
  challenge and the detail info are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5011001 5011
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and log in; Events Overview lists the event, and
    after a relog the server log has no `unreadable detail` warning for activity 5011.
- `src/treasure_seelie.rs`: The `TREASURE_SEELIE` kind's region groups (official
  `TreasureSeelieActivity`, reduced): each region of the record's schedule registers its chest
  group through 058's `RegisterDynamicGroup` from its `openDay` (079), again at each login and
  daily refresh, all unregistered at settle. Coins, chests, orbs and the detail are not built.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5091001 5091 <begin>
    <end>`, with `<begin>` a time after today's 04:00 reset and before now and `<end>` a month
    later (both like `2026-11-22T05:00:00Z`), log in, then `tp 55 252 2790 3`; group 133315072
    (region 1, scene 3) has loaded its energy orbs.
  - [ ] **In-game:** with the same entry, `tp -305 240 3785 3` to region 2's group 133301019;
    nothing of it loads until the next 04:00 reset, then it does without relogging.
- `src/vintage.rs`: The `VINTAGE` kind's present stages (official `VintageActivity`): a stage
  opens on its rows' first `openDay` (079), sent as its open time, and registers its untaken
  presents' groups each in its own scene (scene 3 when unknown), again at each login;
  `finish_present` pays a present once and unloads its groups out of range; the seek present
  cond over every stage it names; settle closes the content and unloads the rest at once;
  `opening_vintage` for 053. The camp challenges are `vintage_camp.rs`; hunting and the market
  are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016 <begin>
    <end>`, with `<begin>` two 04:00 resets before now and `<end>` a month later (both like
    `2026-11-20T05:00:00Z`), log in, then `tp 2006 208 -831 3`; group 133002168 (scene 3) has
    loaded its present chest beside you. Once that present is taken, `tp 1953 215 -907 3` shows
    present 2's chest (group 133002167) instead.
- `src/vintage_booth.rs`: The `VINTAGE` kind's booth decorations, cut to the count: booth
  furniture obtained while the schedule is open adds to `collected_item_num` and moves the
  `VINTAGE_COLLECT_DECORATION_NUM` watchers. Decorating the booth is not built.
  - [ ] **In-game:** with the camp entry below, run `give 374702 9`; the gate trace shows
    `ActivityUpdateWatcherNotify` with watcher 12016016 at 1 of 1 without a relog.
- `src/vintage_camp.rs`: The `VINTAGE` kind's camp challenges, cut to their group link bundles:
  a stage opens on its camps' `openDay` (079) with its first camp registered, a camp's
  `GroupBundleFinished` in turn finishes it, moves its `VINTAGE_FINISH_CAMP` watchers (again on
  a repeat, as official) and opens and registers the next of its stage, and the detail's
  `camp_stage_map`. Camp rewards and the camp notifies are not built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016 <begin>
    <end>` with `<begin>` four 04:00 resets before now and `<end>` a month later, and log in;
    the map marks the camps of bundles 20160107 and 20160112. Clear camp 20160107; the next
    camp of its stage is marked instead.
  - [x] **In-game:** with the same entry, clear camp 20160107 (camp 1); the gate trace shows
    `ActivityUpdateWatcherNotify` with watcher 12016018 at 1 of 1 without a relog.
- `src/watcher.rs`: Activity watcher progress to the client, auto-granted watchers and
  `take_watcher_reward`; the `EXHIBITION_ACCUMULABLE_VALUE` (with its refresh on add) and
  `EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM` reports of each exhibition write.
  - [ ] **In-game:** schedule an activity with watchers, complete one watcher's goal and claim it
    in the events menu; the reward items appear in the bag and the claim button turns to claimed.
  - [ ] **In-game:** waits on `079#exhibition-keys-series-and-displays` recovering the key of a
    watched id: run `open-shen-cli activity calendar set activity 2014001 2014 <begin> <end>`
    (a month around now, like `2026-11-22T05:00:00Z`), log in and play the 2.8 summer group
    that writes exhibition 11401101; watcher 12014001 (`EXHIBITION_ACCUMULABLE_VALUE`) shows
    finished on the event page without a relog.
- `src/winter_camp.rs`: The `WINTER_CAMP` kind (official `WinterCampActivity`, reduced): the
  explore and battle stages started by priority on their open day (at start, login and each
  daily refresh), `explore_bundle`, `battle_bundle`, `snow_drift` (a drop picked among the
  stage group's unused ones, granted, the stage finished at its last drift),
  `opening_winter_camp` for 053, and each started stage's group link bundle registered with 069
  (official `registerGroupBundle`). Battles, races, snowmen, gifts and the detail info are not
  built.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2009001 2009
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and log in; Events Overview lists the event, and
    after a relog the server log has no `unreadable detail` warning for activity 2009.
- `tests/pack.rs`: Real-pack test of the 7.2 activity tables, run with `OPEN_SHEN_TEST_PACK`.
