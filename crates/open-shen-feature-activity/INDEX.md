# Index of `open-shen-feature-activity/`

Limited-time activities (plan 062): the per-world copy of operator calendar entries, per-player
activity records, open and per-activity conds, activity watchers and score rewards, the
`ActivityKind` hooks a builder registers, the base handlers and the stubbed activity requests.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_activity`.
- `proto/save.proto`: Save messages `ActivitiesCompBin`, `ActivityRecordBin` (its push tips at
  16, its quest contents at 17, its activated sales at 18, its notify mail flag at 19, its score
  limit at 20, its finished watchers at 21, its content closed flag at 22, its view marks at 24), `CondStateBin`, `CondOverrideBin`, `ExhibitionsCompBin`,
  `ExhibitionBin`, the slab's `ChannellerSlabDetailBin` (rounds, loop bests, buffs, tokens, first
  passes, last picks in `SlabLoopPicksBin`, last difficulty), the fleur fair's `FleurFairDetailBin` (unlock, open sections and minigames,
  best scores, music records in `FleurFairMusicBin` and `FleurFairMusicRecordBin`), the Graven Innocence's `GravenInnocenceDetailBin`, `GravenCampStageBin` and `GravenPhotoObjectBin` (each kept photo's param and finish time), the summer time's `SummerTimeDetailBin` and `SprintBoatBin` (each race's
  touch, best score and last marks), the expedition's `ExpeditionDetailBin` (challenges, paths and their finish count), `ExpeditionChallengeBin` and
  `ExpeditionPathBin`, the
  fungus fighter's
  `FungusFighterDetailBin` and `FungusBin`, `VintageDetailBin` (presents, camps and the booth),
  `FungusFighterDetailBin` and `FungusBin`, `VintageDetailBin` (presents, camps, market coins and
  bargains, the booth gadget, the open hunting stages, their records in `VintageHuntingRecordBin`,
  the boss weak times, the market store) and `VintageBargainBin`, the gacha activity's
  `GachaActivityDetailBin` (robots, stages, conversions, the item and sub stage, the guarantees'
  state) and `GachaStageBin`, the gear's
  `GearDetailBin`, `GearLevelBin` and `GearPlayBin`,
  `LanternRiteDetailBin` (salvage stages, tracked marks, content close), the echo shell's `EchoShellDetailBin` and
  `EchoShellDungeonBin`, the spice's `SpiceDetailBin`, the bartender's `BartenderDetailBin` and `BartenderLevelBin`,
  `LuminanceDetailBin` (with the best score), `TreasureMapDetailBin` with its `TreasureMapRegionBin`
  and `TreasureMapBonusBin`, the winter camp's
  `WinterCampDetailBin`, `WinterCampExploreBin`, `WinterCampBattleBin` and `WinterCampRaceBin`, `FindHilichurlDetailBin`, and the char
  amusement's `CharAmusementDetailBin` (best finish time by stage), the effigy's
  `EffigyDetailBin` (best score by challenge day, first pass rewards taken), the effigy V2's
  `EffigyV2DetailBin` (last skill by level), the chess's `ChessDetailBin`
  (with its exp and each day's obtained exp), the treasure seelie's `TreasureSeelieDetailBin` and
  `TreasureSeelieRegionBin` (opened chests, done), the Irodori's
  `IrodoriDetailBin` (satisfied flower themes, poetry themes), the delivery's `DeliveryDetailBin` (today's
  finished quests), the salesman MP's `SalesmanMpDetailBin` (day, status, drawn and obtained
  rewards, delivered days, finished talks, the special reward flag), the rogue diary's
  `RogueDiaryDetailBin`, `RogueDiaryStageBin`,
  `RogueDiaryProgressBin` (rooms, cards, team, run avatars, tiredness, repair drawn, coins, time),
  `RogueDiaryRoomPairBin`, `RogueDiaryAvatarKeyBin` and `RogueDiaryAvatarBin`, the roguelike's
  `RoguelikeDetailBin` with its `RoguelikeStageBin` runs, `RoguelikeRuneCountBin` rune counts,
  `RoguelikeCellBin` rooms, `RoguelikeChallengeCountBin` won challenges and the run's picked
  cards, curses, open card offer, no-heal marks, live dynamic team values, viewed records and
  picks by card type, the trial avatar activity's
  `TrialAvatarDetailBin` (passed and received
  indexes), the Stygian Onslaught's `LeyLineDetailBin` with its `LeyLineClearBin` and
  `LeyLineTeamBin` (best clear per season and difficulty) and the picked artifact domain, the
  crystal link's `CrystalLinkDetailBin` (levels with their teams and best, the difficulty), the
  bounce conjuring's `BounceConjuringDetailBin` (best total by chapter), the Crucible's
  `CrucibleDetailBin` and `CrucibleBattleUidBin` (the best battle and its players), the
  sign-ins' `SignInsCompBin` and `SignInRecordBin`, the bonus activities'
  `BonusActivitiesCompBin` and `BonusActivityRecordBin`, the op activities' `OpActivitiesCompBin`
  and `OpActivityRecordBin`, the web events' `H5ActivitiesCompBin` and `H5ActivityBin`, the arena challenge's
  `ArenaChallengeDetailBin` (`is_finish_any_level`); pinned by `proto/schema.lock`.
- `src/activities/`: One module per activity kind and its helpers; see its index.
- `src/activity_drop.rs`: `find_activity_drops`, official `PlayerActivityComp::findActivityDrops`:
  the resources `ActivityDrops` rows of each opening, not content-closed activity of a player,
  with its met conds, under its type's drop limit type.
- `src/avatar/assist.rs`: `FriendBrief` and `ShownAvatar` (a friend's showcase as an assist reads
  it), `FetchFriendBriefs`, the intent the game answers from multi's briefs (friends only), and
  `on_friend_briefs`, which finishes the waiting slab assist save or expedition start.
- `src/avatar/mod.rs`: Avatar module list: friend assists and avatar card selection.
- `src/avatar/selection.rs`: `select_avatar_card`, official `BaseActivity::selectAvatarCard`:
  the `NewActivityAvatarSelectionExcelConfigData` row's cond, watchers and single pick, its cost
  and the picked reward.
- `src/calendar/lifecycle.rs`: `refresh` and `refresh_all`: open, move, settle and drop records
  against the calendar and the open conds once the first calendar arrived (a settle, or the drop of
  an open record whose schedule ended, expires its met conds first), watchers added on open and
  spawn (a finished or taken one is not, and its saved progress goes), refresh on login, level up,
  daily refresh, quest and quest global var changes (quest changes mark the player with
  `QuestRecheck`, rechecked once per react pass), each refresh re-evaluating the conds of every open
  record (official `processIsOngoingActivity`); settled infos go out ahead of the schedule, a record
  whose schedule left the calendar is dropped only at login after its finished info is held for the
  burst, and one cut short by a removal, or settled by a begin moved past now, reopens afresh; each
  opening record's kind gets its login and daily refresh hook after the refresh, then its banner
  resent (`notify_login_banners` from the burst, as the login hook's sends are dropped, and a login
  hook before the first calendar marks the player `BannersAtBurst` until then), its ability groups
  attached ahead of the login hook (`src/world/ability_group.rs`, also on open; detached on settle
  and on an open record's drop); a login before the world's first calendar runs its login hooks when
  that calendar lands; both replay each opening record's cond dynamic groups first; an opened
  Stygian Onslaught's 5027 follows its `ActivityInfoNotify`; `on_group_bundle_finished` runs each
  opening kind's hook, then the refresh, and `on_region_search_finished` the refresh alone; a quest,
  quest var, bundle or reward recheck ends with each opening kind's conds rechecked hook.
- `src/calendar/mod.rs`: `RawActivityEntry`, `ActivityEntry`, `ActivityCalendar` and
  `apply_calendar`: entries for unknown activities, types with no client code, empty windows,
  bad payloads or bad conditions are dropped with a warning, overlaps keep the later entry, an
  older revision is ignored, each activity type's entry begins go to player-core's
  `ActivityBeginTimes`, and one wall timer refreshes every player at the next edge;
  `ActivityCalendar::schedule` and `schedule_day_index` for the `ScriptLib` schedule reads, and
  `ActivityCalendar::schedule_ended` for the `ACTIVITY_END` quest cond (a schedule the calendar
  lacks has ended once a calendar arrived).
- `src/commands.rs`: The commands the plugin registers, run on the target's world: `activity
  score|setscorelimit`, `chess finishmap|clearmap|level`, `expedition start|recall|reward`,
  `fungus capture|cultivate`, `irodori flowerfinish` and `rankedmatch finish`, each `<subcommand>
  <player> ...`; `refused`, a retcode refusal worded as a sentence; `number`, any `u32`.
- `src/cond/exec.rs`: Cond `meetExec` and `expireExec` (official `execAction` and
  `refreshAction`): `CondAction` parsed from the server cond rows, run once per state change
  (quest accepts and cancels, dynamic groups, points, scene tags, weather, bundles, sales, the
  score limit, the vintage booth opening, the fungus cultivate unlock, the gacha, gear and vintage
  hunting stage opens, the Irodori master level opens, the common content close, the region
  search opens and closes, the mp play opens and closes (`ToggleMpPlay`), the notify mail once
  per schedule with the schedule's end, group suite refreshes, scene point hiding, world scene
  locks, bundle unregisters, givings, cond default edits, scene tag lists, the banner, transfer
  point interaction, mist trial level opens, the sumo stage opens, the photo position opens and
  closes, the music unlocks, and a kind's own execs through its `on_exec`); the
  login replays only the met conds' dynamic groups. Other types are logged once and not run.
- `src/cond/mod.rs`: `CondCtx`, `eval_item` (official base cond types, `GROUP_BUNDLE_FINISHED` over
  069's finished set, `FINISH_REGION_SEARCH` and its `_LOGIC` twin over 069's plays, and the
  post-3.4 ones matched by
  name), `eval_group` (a cond starts from its server `defaultState`, else the OR stand-in),
  `update_conds` with `ActivityCondStateChangeNotify` and each change's execs (a guest holds
  conds reading its own world's bundles and region searches until home), `expire_record_conds`
  for settle, and `set_cond_state` for the quest execs; a cond type nobody knows is false and
  logged once.
- `src/dungeon_context.rs`: `ActivityDungeon` (official dungeon extra data, on the scene; the
  fungus fighter's is `src/activities/fungus_fighter/mod.rs`'s; `RogueDiary` is official
  `RogueDiaryDungeonContext`),
  `DungeonStart` (`CrystalLink` and `InstableSpray` hold their kinds' runs), `opening_of_type`, the effigy, effigy challenge V2, slab loop and char
  amusement start checks (official's, `ACTIVITY_CLOSE` without the opening activity, else
  `FAIL`; char amusement's dungeon is the one on its first level's gallery scene, and a first
  level with no trial avatars is refused), and the
  reads 053's bindings answer from: time limits, monster level, affixes by pool, V2 difficulty,
  camp reward; `check_enter_activity_dungeon` (official `checkEnterActivityDungeon` for 050's
  candidate team); `ChallengeEnd`, `DungeonEnd`, `challenge_settle_detail` and
  `dungeon_settle_detail`, which route an effigy or slab loop context to its settle; `entered`,
  which keeps a slab loop entry's picks.
- `src/event.rs`: `ActivityStarted`, `ActivitySettled`, `ActivityCondChanged`,
  `ActivityPlaySettled`, `ActivityTriggerUpdated`, `ActivityTriggerFailed`,
  `IrodoriFlowerThemeFinished`, `IrodoriPoetryMinReached`, `IrodoriPoetryFilled` and
  `ExhibitionAccumulated`.
- `src/handlers/mod.rs`: The login `ActivityScheduleInfoNotify` (rank 2300) after the finished
  `ActivityInfoNotify` of each record the login settled or removed, `GetActivityInfoReq` (with
  the requested opening records' sales, answered from `on_notify` so 5027 can follow the reply),
  `GetActivityScheduleReq` (the notify's list), `ActivityTakeWatcherRewardReq`, `ActivityTakeWatcherRewardBatchReq`,
  `ActivityTakeScoreRewardReq`, `ActivityBannerClearReq`, `ActivitySelectAvatarCardReq` (the
  pick is `avatar/selection.rs`'s), the client's `ActivityPlayOpenAnimNotify` and its
  `SetActivityViewMarkReq`, which gets no reply;
  `BeyondActivityTakeWatcherRewardReq` and its batch answer `ACTIVITY_CLOSE` (no Beyond activity).
- `src/handlers/stubs.rs`: Every `cmd_activity.proto` request pair with command ids and no handler,
  answered `RET_ACTIVITY_CLOSE`, and the test that keeps the list complete; the lantern card
  favourite, adventurer statue edit and week active pairs of other files too; the activity
  dungeon starts (the Irodori chess one among them), the trial avatar reward and the Graven photo
  are the game seam's; the crystal link entry, coin collect skill, electrohercules difficulty,
  3.4 arena start, buoyant combat start, Aster mid difficulty and the fleur fair music start and
  minigame replay are stubbed too for builds without world-play; so are tower defense's enter
  and operation requests.
- `src/ids.rs`: `ActivityId`, `ActivityScheduleId` (re-exported from types), `ActivityCondId`,
  `ExhibitionId` (its series is its row's) and `ExhibitionSeriesId`.
- `src/index.rs`: `ActivityIndex`, the reverse lookups of watcher (a bounce conjuring's chapter,
  a fleur fair's section and a card game PvE kind's reward table watchers included), dungeon, cond and score reward ids to their activity, and each activity's conds (`activity_conds`, which `update_conds`
  evaluates): its `condGroupId` resolved through the cond group table (official
  `activity_cond_set_map`; a group the table lacks reads as a cond id), then, only for an
  activity none of whose groups the table holds, the conds a blossom refresh row pairs with it.
- `src/info/coin.rs`: Player-core's `ActivityCoins` by owning activity (official
  `addVirtualItem`'s typed coins, else the row's `activityCoinIdList`): `owned_coins` for each
  info's `activity_coin_map`, and `ActivityCoinInfoNotify` to each opening owner on a grant or
  payment of one.
- `src/info/mod.rs`: `ActivityInfo` (a finished one never ends after now; recorded push tips listed;
  the owned `ActivityCoins` under the kind's activity coins; the content closed flag) and the schedule list built from a record; `send_info` for a kind's
  detail change, `send_coin_info` (`ActivityCoinInfoNotify`) for a coin change.
- `src/info/push_tips.rs`: `record`, official `tryRecordActivityPushTips`: an opening activity's tip
  recorded once, then its `ActivityInfoNotify` listing every recorded tip as `START`.
- `src/kind.rs`: `ActivityKind` (hooks, the pre-start before a new record's conds, the login, content close, daily refresh, conds rechecked, group bundle
  finish, kind exec, watcher finish, coin and listed watcher ones included, `base`), `ActivityKinds` from the
  builder, `KINDS` (bounce conjuring, channeller slab, char amusement, chess, delivery, effigy, effigy v2, expedition, find
  hilichurl, fungus fighter, gacha activity, GCG PvE, hide and seek, Irodori, Lantern Rite, ley line, luminance,
  mist trial, summer time, treasure seelie, treasure map, trial avatar, vintage, winter camp)
  and the type code lookup; a type with no 3.4 code runs on the base.
- `src/lib.rs`: `PLUGIN` (`feature-activity`), its registrations and commands, the burst rank pin,
  `MAIN_WORLD_SCENE` (the big world, 3) and `ActivityRules` (`[game.activity]`: the retired-page stand-in switch, on by default).
- `src/play/level.rs`: `PlayLevelFinish` and `play_level_finished`, the six post-3.4 activity
  play level watcher kinds on assumed readings (play, level, then the kind's check or the
  `FINISH_ACTIVITY_PLAY_LEVEL` cond expression); `ranked_match_settled`, the ranked match level a
  settled gallery names reporting that play and level.
- `src/play/mod.rs`: `PlaySettle`, `PlaySource`, `PlayOutcome`, `StartGallery` and
  `on_play_settled`, which hands a dungeon settle to its open activity's kind.
- `src/play/mp.rs`: `ToggleMpPlay` and `MpPlayChange`, the `OPEN_MP_PLAY` and `CLOSE_MP_PLAY`
  intent, and `ToggleScenePlay` and `ScenePlayChange`, the three scene mp play execs' intent, which
  the seam runs on 071's play records, answering an open that went through with `ScenePlayOpened`;
  `ScenePlayReads` and `MpPlayReads` (an mp play's target), the seam's reads of those records.
- `src/progress/exhibition.rs`: `Exhibitions` (official `PlayerExhibitionComp`): replaceable and
  accumulable values by id over official 3.4's exhibition tables, written only in an active
  series, the Lua write check, series refresh on an activity start and a dungeon entry,
  `ExhibitionReads`, `PendingExhibition` for writes held until a play succeeds (at most
  1000 uids), the server key writes by param and trigger (official `*WithParam`: set, set max,
  accumulable add and the unwatched reaction sum), and the `feature-activity/exhibitions` save
  part; each landed write but the reaction sum goes to `watcher.rs`'s triggers, and each
  accumulable one is announced as `ExhibitionAccumulated` with the value after it.
- `src/progress/mod.rs`: Progress module list: activity watchers, scores and exhibitions.
- `src/progress/score.rs`: `add_score` (official `addScoreWithLimit`: up to the record's limit, then
  the `ACTIVITY_SCORE_EXCEED_VALUE` report and the info), `set_score_limit` (the `SET_SCORE_LIMIT`
  exec's row), `add_score_by_gm` and `set_score_limit_by_gm` (the `activity score` command and
  official GM `SETSCORELIMIT`, on an opening record), `take_score_reward` and
  `take_all_score_rewards` (paid under the activity type's reward item limit type, official
  `getRewardItemLimitType`).
- `src/progress/watcher.rs`: Activity watcher progress to the client (each watcher finishes once
  into the record's finished set and is deleted there, as official, shown at its total from then on,
  an auto-grant one claimed before its one notify; `restore_finished` fills the set from a save made
  before it) and `take_watcher_reward`; `record_watchers`, the row's watchers or a card game PvE
  record's own schedule's reward watchers, which the record adds, lists and removes; the
  `EXHIBITION_ACCUMULABLE_VALUE` (with its refresh on add) and
  `EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM` reports of each exhibition write, and the
  `ACTIVITY_SCORE_EXCEED_VALUE` report of each score add (with its refresh on add).
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/quest/content.rs`: `update_quest_content` (official `updateQuestContent`: one more on the
  key, then `ActivityTriggerUpdated`) and `quest_content` (the count while opening).
- `src/quest/mod.rs`: Quest-facing module list: quest contents and the retired plot page stand-in.
- `src/quest/retired_page.rs`: The 7.2 stand-in (`ActivityRules`, looser than official): a finished
  talk that opens a page the 7.2 client's UI dispatcher lacks gets the `FINISH_PLOT` the client
  drops, through player-quest's plot path. Delivery's talks come from its daily table; the other
  pages and their plot talks are a static list.
- `src/record.rs`: `Activities`, `ActivityRecord` with `is_opening` (the claim paths' window
  check), `is_watcher_finished` (official `isWatcherFinished`, finished or taken), and its phase, cond, anim, banner and override states, recorded push tips and quest
  contents, activated sales, the notify mail flag, the content closed flag and the page view marks;
  `read_detail` and `write_detail` for a kind's detail message.
- `src/sale.rs`: Activity sales (official `activated_activity_sale_set_`): `change` with its
  `ActivitySaleChangeNotify`, `activated_in` for the cond notify and `GetActivityInfoRsp`, and
  `weapon_upgrade_ratio` (official `getActivitySaleWeaponUpgradeRatio`), installed as
  player-core's `WeaponSaleRatio`.
- `src/save.rs`: The `feature-activity/activities` save part; a record of an activity missing
  from the pack is kept as written.
- `src/testing.rs`: The test harness and its fixture pack (a `MISTTRIAL` activity and three mist
  trial levels, a `FUNGUS_FIGHTER` activity with its fungus, camps and dungeons (an attack
  training dungeon of three rounds and a defend one), the
  `SUMMER_TIME_2_8` activity's three exhibition watchers and the exhibition rows (with the mist
  trial's server keys on its dungeon), `TREASURE_SEELIE` and `SUMMER_TIME`
  activities with their regions and float signals, a `TREASURE_MAP`, a `WINTER_CAMP` and a
  `FIND_HILICHURL` with their rows, and a `FLEUR_FAIR` with its day execs, three sections in two
  `DUNGEON_FLEUR_FAIR` dungeons, two chapters, four minigames and its preview among its rows, the
  `SUMMER_TIME` races on two groups with their medal watchers and day conds, a
  `GRAVEN_INNOCENCE` with two camp stages over three single-group bundles, and a `DIG` whose `condGroupId` names a cond group, three weapon upgrade sales and Irodori chess
  level 1 on dungeons 7500 and 7504);
  `Caught` stands in for 069's bundles and catches mails, `finish_bundle` stands in for its
  `finish`, `relog_with` puts back what no plugin here saves, `request` takes the reply an
  `on_notify` handler placed itself, and `deliver` runs an `on_notify` that places none.
- `src/world/ability_group.rs`: Official `AsterActivity::initAbilityGroup` and `clearAbilityGroup`
  for every kind: an activity's `ActivityAbilityGroupExcelConfigData` rows naming both an avatar and
  a group go out as `ChangeActivityAbilityGroups` (`AbilityGroupChange::Attach` on start and on
  each login of an opening record, `Detach` on settle and on the drop of an open record), for
  the seam's avatar filter call.
- `src/world/group_bundle.rs`: `RegisterGroupBundle` and `UnregisterGroupBundle` (069's `register`
  and `unregister`, run by the seam; `force` for the Vintage hunting stop and login and the
  `UNLOAD_` exec), `UnregisterActivityBundles` (069's `unregister_by_activity`), `BundleTold`
  (the notify the seam sends once a register succeeds), `ShowGroupBundleMark` (069's
  `set_mark_shown`), `ActivateGroupBundle` (069's `activate` and `deactivate`),
  `GroupBundleReads` (069's held and finished answers, the relogin read, the hint group and
  player positions, the hint group's variable), the kinds' `register` and `register_telling`,
  which skip a bundle held or finished under the activity, `unregister`, `show_mark` and
  `activate`.
- `src/world/mod.rs`: World-side module list: ability groups, group bundles, transfer points,
  region searches.
- `src/world/region_search.rs`: `OpenRegionSearch` (with the activity, its schedule and the play it
  replaces) and `CloseRegionSearch`, asked by the cond execs, which the seam runs as 069's
  `change`; `RegionSearchFinishReads`, 069's finished plays and searches for the conds.
- `src/world/transfer_point.rs`: Official `disable_transfer_point_interaction_set_`: `change` (the
  `DISABLE_`/`ENABLE_TRANSFER_POINT_INTERACTION` execs and their notify) and `disabled_in` (the
  pairs the cond notify and `GetActivityInfoRsp` list).
- `tests/pack.rs`: Real-pack tests of the 7.2 activity tables, 5049's cond group and the 7.2
  sign-in and op activity rows, run with `OPEN_SHEN_TEST_PACK`.
