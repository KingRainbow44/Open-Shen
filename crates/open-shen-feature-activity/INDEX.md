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
  limit at 20, its finished watchers at 21, its content closed flag at 22), `CondStateBin`, `CondOverrideBin`, `ExhibitionsCompBin`,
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
- `src/ability_group.rs`: Official `AsterActivity::initAbilityGroup` and `clearAbilityGroup` for
  every kind: an activity's `ActivityAbilityGroupExcelConfigData` rows naming both an avatar and a
  group go out as `ChangeActivityAbilityGroups` (`AbilityGroupChange::Attach` on start and on
  each login of an opening record, `Detach` on settle and on the drop of an open record), for
  the seam's avatar filter call.
- `src/activity_coin.rs`: Player-core's `ActivityCoins` by owning activity (official
  `addVirtualItem`'s typed coins, else the row's `activityCoinIdList`): `owned_coins` for each
  info's `activity_coin_map`, and `ActivityCoinInfoNotify` to each opening owner on a grant or
  payment of one.
- `src/activity_drop.rs`: `find_activity_drops`, official `PlayerActivityComp::findActivityDrops`:
  the resources `ActivityDrops` rows of each opening, not content-closed activity of a player,
  with its met conds, under its type's drop limit type.
- `src/arena_challenge.rs`: The `ARENA_CHALLENGE` kind's detail (official `toClient`: normal levels,
  each arena's open time, start world level, `is_finish_any_level` set by `level_won`); `ArenaLevel`, `opening_arena` and `level_gallery` (official
  `startArenaChallengeLevel`'s row and gallery, open day by arena id and extra level watcher
  checks) for the game seam's 7.2 arena requests; `ArenaChallengeKey`, `level_of_challenge`
  (official `findLevelByChallengeIndex` over the level watchers' `TRIGGER_FINISH_CHALLENGE`),
  `ends_opening_level` and `is_arena`, for the seam's arena gallery drop; `report_level_won`
  (`FINISH_ALL_ARENA_CHALLENGE_WATCHER_IN_SCHEDULE`, called by the seam after its feed). Both
  level checks read official `isWatcherFinished` over the record, a live finished level counting
  while its own progress event is queued.
- `src/assist.rs`: `FriendBrief` and `ShownAvatar` (a friend's showcase as an assist reads it),
  `FetchFriendBriefs`, the intent the game answers from multi's briefs (friends only), and
  `on_friend_briefs`, which finishes the waiting slab assist save or expedition start.
- `src/aster.rs`: The `ASTER` kind (official `AsterActivity` without its ability groups):
  `OPEN_ASTER_PHASE` and `CLOSE_ASTER_CONTENT` with their login catch-up, `AsterDetailBin`, the
  little stages and their timer, the phase watchers, credit and token (`check_currency`,
  `check_spend`, `spend`), `take_special_reward`, the mid NPC talk's camp refresh and its groups,
  `ASTER_MID_CAMP_REFRESHABLE`, the collect count, `holds_schedule`, `is_mid_open`,
  `select_mid_difficulty`, `mid_battle_ended`, `mid_reward_destroyed`, `mid_camps` and
  `AsterMidCampsChanged` for the game seam, the settle's content close, the detail.
- `src/avatar_selection.rs`: `select_avatar_card`, official `BaseActivity::selectAvatarCard`:
  the `NewActivityAvatarSelectionExcelConfigData` row's cond, watchers and single pick, its cost
  and the picked reward.
- `src/bartender.rs`: The `BARTENDER` kind (official `BartenderActivity`): the material, story,
  level and develop module unlock execs in `BartenderDetailBin`, the story tasks a parent quest
  finishes, the default and quest formula unlocks,
  `FINISH_BARTENDER_LEVEL`, the level runtime in memory (`start_level`, `cancel_level`,
  `finish_level`, its orders, timer and settle), `CLOSE_BARTENDER_CONTENT`, `LockRoomScene` (the
  bar's room unlocked at the start and locked at the content close), the detail, and the
  `BartenderGetFormulaReq`, `BartenderCompleteOrderReq` and `BartenderCancelOrderReq` answers.
- `src/blessing.rs`: `BlessingAcceptGivePicReq` (official `BlessingActivity`): no base command
  gives a picture, so the accept finds none and answers -1, echoing the sender and index.
- `src/bonus.rs`: Bonus activities (official `BonusActivityRecord`): `BonusActivities`, the saved
  `feature-activity/bonus-activities` part of each row's `BonusState`, opened while its conds
  hold (and with `bonus_activity_windows` an open `Server/BonusActivitySchedule` window) with its
  row as a `BonusActivity` watcher, unrewarded on the watcher's finish with
  `BonusActivityUpdateNotify`, their `OpActivityStateNotify` tags and finished list, and the
  `BonusActivityInfoReq` and `GetBonusActivityRewardReq` answers.
- `src/bounce_conjuring.rs`: The `BOUNCE_CONJURING` kind (official `BounceConjuringActivity`
  without coins or cards): chapter watchers added by `openDay` and listed while open, each
  chapter's best in `BounceConjuringDetailBin`, `gallery_settled` (`BounceConjuringSettleNotify`),
  `report_score` and the refresh of the `BOUNCE_CONJURING_SCORE` leaf, the detail, `check_match`
  (official `checkGeneralMatch`'s case: one param, an open chapter).
- `src/buoyant_combat.rs`: The `BUOYANT_COMBAT` kind (official `BuoyantCombatActivity`):
  `check_gallery`, `difficulty_levels` and `level_galleries` for the seam's
  `StartBuoyantCombatGalleryReq` and settle stop, `gallery_settled` (the reach score watcher,
  each day's best in `BuoyantCombatDetailBin`, the new score level watcher,
  `BuoyantCombatSettleNotify`), the detail of each
  day's level, start and best.
- `src/calendar.rs`: `RawActivityEntry`, `ActivityEntry`, `ActivityCalendar` and
  `apply_calendar`: entries for unknown activities, types with no client code, empty windows,
  bad payloads or bad conditions are dropped with a warning, overlaps keep the later entry, an
  older revision is ignored, each activity type's entry begins go to player-core's
  `ActivityBeginTimes`, and one wall timer refreshes every player at the next edge;
  `ActivityCalendar::schedule` and `schedule_day_index` for the `ScriptLib` schedule reads, and
  `ActivityCalendar::schedule_ended` for the `ACTIVITY_END` quest cond (a schedule the calendar
  lacks has ended once a calendar arrived).
- `src/channeller_slab.rs`: The `CHANNELER_SLAB` kind's camp groups and detail (official
  `ChannellerSlabActivity`, reduced): each open stage's active camp of each round registered
  through 058's `RegisterDynamicGroup`, a stage open from its chapter's `openDay` (079), again at
  each login and daily refresh, all unregistered at settle. The camp rotation on 048's
  `GeneralRewardTaken` of the activity's `levelRewardGadgetID`: the taken camp unregistered when
  out of range, the round's next camp registered, the index kept in `ChannellerSlabDetailBin`
  (with each loop dungeon's best), the activity's conds rechecked, and the `ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP` watchers set
  to whether every camp is done.
  The detail (official `toClient`): every stage with a chapter row, its rounds' camps (group,
  reward, block position) and active camp index, open from its `openDay` (079); the loop dungeon
  stage and each loop dungeon a difficulty row names, with its best score; the play end time;
  resent on each camp take and on a daily refresh when a stage or loop dungeon opened on a day since the
  start, the login or the last refresh (unsaved `SlabDays`), its day counted from the record's
  begin; the held buffs, each loop dungeon's last picks and first pass flag, the last difficulty
  (`slab_loop.rs` keeps them); the tokens as the coin at 122; the buff schemes, energy and
  assists (`slab_buff.rs`) and the taken score rewards.
- `src/char_amusement.rs`: The `CHAR_AMUSEMENT` kind (official `CharAmusementActivity`):
  `finish_stage` for a won stage open from its `dayIndex` (079), keeping each stage's best finish
  time, moving `CHAR_AMUSEMENT_FINISH_STAGE_ID` watchers and resending the info; the detail lists
  every stage row with its open flag and record, resent at the daily refresh; `check_match`
  (official `checkGeneralMatch`'s activity checks: one param, a stage open by its day).
- `src/chess.rs`: The `CHESS` kind (official `ChessActivity` without its play): level, exp,
  finished maps and teach flag in `ChessDetailBin`, the detail, the content close exec,
  `check_enter_dungeon` for the candidate team, `start_chess` for the console's and
  `EnterChessDungeonReq`'s entry, the GM map and level calls, `opening_level` for 051's chess play
  and `on_dungeon_settle` (a won map finished, and a won map past the teach one moving the
  `CHESS_DUNGEON_SUCC_WITH_TOWER_COUNT_LESS_OR_EQUAL` watchers by its towers); chess exp (item
  129) obtained while open, capped by the days' `expUpLimit` so far, levels it up and moves the
  `CHESS_REACH_LEVEL` watchers; chess coins (item 130) kept as the activity coin, `deal_punish`
  (the preview's `punishTime`) and `check_match_dungeon` (9187 inside the punish window).
- `src/coin_collect.rs`: The `COIN_COLLECT` kind (official `CoinCollectActivity`): each level's
  open flag and skill choice in `CoinCollectDetailBin`, the level open exec and its login catch-up,
  `check_choose` and `choose_skill` for the seam's `CoinCollectChooseSkillReq`, `chosen_skill` and
  the detail.
- `src/cond.rs`: `CondCtx`, `eval_item` (official base cond types, `GROUP_BUNDLE_FINISHED` over
  069's finished set, `FINISH_REGION_SEARCH` and its `_LOGIC` twin over 069's plays, and the
  post-3.4 ones matched by
  name), `eval_group` (a cond starts from its server `defaultState`, else the OR stand-in),
  `update_conds` with `ActivityCondStateChangeNotify` and each change's execs (a guest holds
  conds reading its own world's bundles and region searches until home), `expire_record_conds`
  for settle, and `set_cond_state` for the quest execs; a cond type nobody knows is false and
  logged once.
- `src/cond_exec.rs`: Cond `meetExec` and `expireExec` (official `execAction` and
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
- `src/crucible.rs`: The `CRUCIBLE` kind (official `CrucibleActivity`): `CrucibleSettle` and
  `battle_settled` (the best won battle by world level, then cost time, with its players' names
  and head images in `CrucibleDetailBin`), the detail with the Crucible play's target.
  `met_actions` reads the met conds' execs for a kind catching up at login on execs it skipped;
  `resend_banner` (official `checkAndTryNotifyBanner`) the banner of a met or expired cond, held
  back while the player is `BannersAtBurst`; `any_meet` whether a cond of the activity meets with
  an exec of a kind.
- `src/crystal_link.rs`: The `CRYSTAL_LINK` kind (official `CrystalLinkActivity`): the
  schedule's level records in `CrystalLinkDetailBin`, opened by `OPEN_CRYSTAL_LINK_LEVEL` day
  execs or else the row's `openDay` (079) at start, login and daily refresh, the login's recall of
  left copies, the detail; `start_crystal_link` (official `enterCrystalLinkDungeon` and
  `verifyClientTeamInfo`), `CrystalLinkRun` (the context with the teams, kills and scores),
  `remember_entry`, `team_buffs` (the pack's groups, else each row's ability), `kill_score` and
  `kill` for the gallery, `settle_dungeon` (best, watchers 1138 and 1139, info), `dungeon_info`,
  `alive_guids`, `team_set_up_check` (a live copy needed) and the `SetUpCrystalLinkTeam` intent.
- `src/delivery.rs`: The `DELIVERY` kind (official `DeliveryActivity`, reduced): its watcher
  table added on start and login and removed at settle; a progress of one raises
  `ActivityTriggerFailed` for each unfinished quest of the current day listing it. The detail
  carries the day index (0 past the last daily row) and today's finished quests: a day's parent
  quest finished records its position once (cleared on a new day) and steps
  `TRIGGER_FINISH_DAILY_DELIVERY_NUM` watchers. No daily reward. `lists_talk` tells `retired_page.rs` which talks open the retired delivery page.
  The 7.2 stand-in (`ActivityRules`, looser than official) reports today's running
  `startQuestId` steps' `FINISH_PLOT` once they are accepted or at login.
- `src/dig.rs`: `DigTargets` (official `DigActivity`'s searching targets by group link bundle,
  runtime only), `set_target` and `opening_dig` for 053.
- `src/dungeon_context.rs`: `ActivityDungeon` (official dungeon extra data, on the scene; the
  fungus fighter's is `fungus_fighter.rs`'s; `RogueDiary` is official `RogueDiaryDungeonContext`),
  `DungeonStart` (`CrystalLink` and `InstableSpray` hold their kinds' runs), `opening_of_type`, the effigy, effigy challenge V2, slab loop and char
  amusement start checks (official's, `ACTIVITY_CLOSE` without the opening activity, else
  `FAIL`; char amusement's dungeon is the one on its first level's gallery scene, and a first
  level with no trial avatars is refused), and the
  reads 053's bindings answer from: time limits, monster level, affixes by pool, V2 difficulty,
  camp reward; `check_enter_activity_dungeon` (official `checkEnterActivityDungeon` for 050's
  candidate team); `ChallengeEnd`, `DungeonEnd`, `challenge_settle_detail` and
  `dungeon_settle_detail`, which route an effigy or slab loop context to its settle; `entered`,
  which keeps a slab loop entry's picks.
- `src/echo_shell.rs`: The `ECHO_SHELL` kind (official `EchoShellActivity`): `EchoShellDetailBin`'s
  taken rewards and shells, summer time dungeon chests and shells and passed dungeons;
  `take_reward` (`EchoShellTakeRewardReq`), `take_shell` with `EchoShellUpdateNotify`,
  the shell gadget's `check_shell_interact` and `interact_shell` (`ShellInteract`),
  `on_chest_opened`, `on_dungeon_finished` and the detail.
- `src/effigy.rs`: The `EFFIGY` kind (official `EffigyActivity`'s daily records): the challenge
  score, the finish challenge's settle keeping each challenge day's best and setting
  `EFFIGY_CHALLENGE_SCORE` to their sum, a cancel's result, the detail listing each day, and the
  `SelectEffigyChallengeConditionReq` and `TakeEffigyFirstPassRewardReq` answers.
- `src/effigy_v2.rs`: `room_finished`, official
  `EffigyChallengeV2Activity::onGallerySettleEvent`: with the activity open and the dungeon some
  V2 level's, the room's `EFFIGY_CHALLENGE_V2_FINISH_ROOM` watchers for its gallery at its
  difficulty or below move. The `KINDS` entry's detail lists every V2 level row, open from its
  `dayIndex`, with its last skill, which `EffigyChallengeV2ChooseSkillReq` keeps.
- `src/electrohercules.rs`: The `ELECTROHERCULES_BATTLE` kind (official
  `ElectroherculesBattleActivity`): open stages and each level's fastest finish in
  `ElectroherculesDetailBin`, the stage open exec and its login catch-up, `check_stage` and
  `level_of` for the seam's difficulty pick, `gallery_settled` (the finish level watcher, the
  record, `ElectroherculesBattleSettleNotify`), the detail.
- `src/event.rs`: `ActivityStarted`, `ActivitySettled`, `ActivityCondChanged`,
  `ActivityPlaySettled`, `ActivityTriggerUpdated`, `ActivityTriggerFailed`,
  `IrodoriFlowerThemeFinished`, `IrodoriPoetryMinReached`, `IrodoriPoetryFilled` and
  `ExhibitionAccumulated`.
- `src/exhibition.rs`: `Exhibitions` (official `PlayerExhibitionComp`): replaceable and
  accumulable values by id over official 3.4's exhibition tables, written only in an active
  series, the Lua write check, series refresh on an activity start and a dungeon entry,
  `ExhibitionReads`, `PendingExhibition` for writes held until a play succeeds (at most
  1000 uids), the server key writes by param and trigger (official `*WithParam`: set, set max,
  accumulable add and the unwatched reaction sum), and the `feature-activity/exhibitions` save
  part; each landed write but the reaction sum goes to `watcher.rs`'s triggers, and each
  accumulable one is announced as `ExhibitionAccumulated` with the value after it.
- `src/expedition.rs`: The `EXPEDITION` kind's daily challenges (official `ExpeditionActivity`):
  every challenge row on start, today's challenge group registered through 058's
  `RegisterDynamicGroup` and kept until the content closes (the 7.2 const's 7 days, or the
  settle, or a new schedule) and unregisters them all, again at each login;
  `opening_expedition`, `enter_region` and `finish_challenge` (paid once on its own reset day,
  refused for an unknown reward) for 053; the detail's challenge list and close time; runs
  `expedition_path.rs` from its start, login and daily refresh.
- `src/expedition_path.rs`: The expedition's paths (official `ExpeditionActivity`'s path half):
  the daily draw onto free map marks (difficulty 1 never twice, locked until the day's challenge
  is finished), a 3 second timer finishing started paths (stopped at the settle), counting them
  for `ACTIVITY_EXPEDITION_FINISH`, `start` (`ExpeditionStartReq` on the base schema), `recall`
  and `take_reward` (the bonus probability's reward level) for 034's `expedition` command and
  the base schema's recall and reward requests, `holds_avatar` for player-core's avatar
  expedition check, and the detail's path list. An assist checks the friend's brief and showcase
  level and joins the bonus, and only a checked one is kept (official keeps any uid sent); a
  finished assisted path sends `SendExpeditionAssist` for the
  friend's record, which `add_assist_record` keeps (at most 100) for
  `GetExpeditionAssistInfoListReq`.
- `src/find_hilichurl.rs`: The `FIND_HILICHURL` kind (official `FindHilichurlActivity`):
  `finish_level` for the next day's level group (no open day check, as official), its
  `FINISH_FIND_HILICHURL_LEVEL_EQUAL` and `_LESS` conds, its `FINISH_FIND_HILICHURL_LEVEL`
  watcher report (the new day index; 0 or empty for any); the close exec, or the settle when it
  has not run, closes the content and cancels every assignment's quest by day and index; the
  info resent each daily refresh; the detail (level day starts, player day, content close time,
  end quest, minimum level); `opening_find_hilichurl` for 053.
- `src/fleur_fair.rs`: The `FLEUR_FAIR` kind (official `FleurFairActivity` without coins and
  GM): `FleurFairExec` and `run_exec` for the unlock, section and minigame open cond execs
  (kept in `FleurFairDetailBin`), `latest_dungeon_section` (official `getLastestDungeonSectionId`:
  the highest section a saved cond exec opened), `check_enter_dungeon` (the unlock, then the
  latest section's dungeon), `MinigameSettle` and `minigame_settled` (a balloon or fall
  minigame's settle by its `configId` gallery once its open day is reached, co-op runs too: the
  settle notify to every settled player in the world, the single owner's best score, the
  owner's info), the detail (chapters, minigames, sections, open times, unlock and content
  close), each open section's watchers (added at the open exec and at login, listed in the
  info), the dungeon mission count a finished section watcher raises, `DungeonFinish` and
  `dungeon_finished` (the four `TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` section watcher kinds on a
  won play), `dungeon_won` (the section's success reward with the fleur fair open) and its
  tokens (item 119 obtained, cut to the latest section's `obtainCoinLimit`, shown as the coin).
  The music records `FleurFairMusicGameSettleReq` keeps, and `replay_point` (the replay's checks
  up to its gallery's revive point, for the seam).
- `src/fungus_fighter.rs`: The `FUNGUS_FIGHTER` kind (official `FungusFighterActivity`, reduced):
  held fungus with their capture order and cultivation in the record's detail, `is_captured` by
  capture monster, `capture` (a camp open by its row's `unlockDay`,
  `079#fungus-fighter-opening-execs`), the GM `capture_by_gm` and `cultivate_by_gm` (a
  cultivate row and step),
  `start_training` and `start_plot` with official's checks and the `FungusFighterDungeon`
  context, `settle_training` (official `calAndRecordFinalScore` over a `TrainingRun`, a new
  best stepping the `FUNGUS_FIGHTER_TRAINING_REACH_SCORE` watchers), and the detail's fungus,
  stage lists and training best scores. Each open camp's `groupLinkId` bundle groups
  register per scene at start, login and each daily refresh (vintage's `unregister` and
  `group_scene`), all unregistered at once at settle; the daily refresh also sends the info.
  Each login counts every finished camp's `taskId` once (official
  `updateFinishedCampQuestProgress`), and the GM's first cultivation of a fungus its cultivate
  row's `taskId`. A newly held fungus moves its `FUNGUS_FIGHTER_CAPTURE_FUNGUS` watchers, every
  GM cultivation the `FUNGUS_FIGHTER_CULTIVATE_FUNGUS` ones its row and step match.
  `FungusCultivateReq` and `FungusRenameReq` (official `fungusCultivate`, `fungusRename`), with
  `unlock_cultivate` for the cultivate exec, the least step and name kept per fungus (the GM's
  too); both requests answer 10410 once the record's content is closed. `start_training`
  resumes a dungeon's snapshot, and the detail lists each snapshot as progress.
- `src/fungus_training.rs`: The fungus training runtime (official `FungusFighterRuntimeMgr`):
  the `TrainingRuntime` component from the snapshot or fresh, `select_fungus` and `use_backup`
  (the fungus spawned on the dungeon's points by the caller's spawner),
  `FungusFighterRuntimeDataNotify`, `fungus_died` naming the gallery to stop once all are dead,
  `training_gallery_settled` (each round's snapshot and transfer point, the last round's score,
  `FungusFighterTrainingGallerySettleNotify` for the seam to send after the dungeon's settle),
  `valid_backup_fungus` for Lua, `clear_snapshot` and the content close's `content_closed`.
- `src/gacha_activity.rs`: The `GACHA` kind (official `GachaActivity`): every robot and stage
  saved at pre-start (or at login for a record opened without a detail, with its met conds'
  stage opens), the `OPEN_GACHA_STAGE` exec, `update_target` (a gather, element or monster
  target counted with the base row's widget slotted, its tech group's task content), the stage
  change at 100 percent with `GACHA_FINISH_STAGE_ID`, `create_robot` (the guarantees and the
  weighted pick, the first robot counting the base row's task content, a later one leaving the
  stage full until it moves or the next login in the unsaved `KeptFull`), `take_reward` and
  `GachaActivityTakeRewardReq` (robots to furniture up to the convert limit), `reset_stage`,
  `next_stage`, the robot watchers, `GACHA_CAN_CREATE_ROBOT`, the percent notify and the
  detail. The create, reset, next stage and element requests have no 7.2 message, so they are
  functions only.
- `src/gcg_festival.rs`: The `GCG_FESTIVAL` kind's detail (Heated Battle Mode,
  `GCGFestivalDetailInfo`): the mode open while the schedule names a festival row from its
  `openDay` whose mode is built and whose match has a row; `open_mode_schedules` for the game
  seam, the open `GCG_FESTIVAL` then `GCG_AUTO_BATTLE_CARD` (Automatic Artistry) schedules;
  the `GCG_AUTO_BATTLE_CARD` kind, whose detail sends `GCGAutoBattleCardDetailInfo` empty.
- `src/gcg_pve.rs`: The `GCG_PVE` kind's detail (`GCGPVEDetailInfo`): each challenge's best of
  the record's schedule from `GcgPveReads` (feature-gcg's bests, installed by the game seam);
  `best_kept` resends the opening record after a win kept a new best; `reward_watchers`, the
  `GCG_PVE`, `GCG_PVE_INFINITE` and `GCG_PVE_PUZZLE` reward table watchers with their schedules.
- `src/gear.rs`: The `GEAR` kind (official `GearActivity`): levels opened by the
  `OPEN_GEAR_STAGE` exec on their open day after the one before is finished, the level and
  jigsaw picture plays with official's checks, best and last times, the
  `GEAR_FINISH_LEVEL_ID` and `GEAR_FINISH_JIGSAW_PICTURE` watchers, the picture's first finish
  counting its quest state trigger, `GearActivityFinishPlayPictureReq`,
  `GearActivityFinishPlayGearReq` (an `on_notify`, its reply has no command id) and the detail.
  The level and picture start requests have no command id, so they are functions only.
- `src/graven_innocence.rs`: The `GRAVEN_INNOCENCE` kind (official `GravenInnocenceActivity`,
  reduced): the four stage open execs (a camp stage or race level registers its bundle), the
  world owner's won camp challenges finishing a level (its `GRAVEN_INNOCENCE_CAMP_FINISH_LEVEL`
  watchers) and opening the next, `finish_photo` (`GravenInnocencePhotoFinishReq`: kept photo
  objects and their `GRAVEN_INNOCENCE_PHOTO_COMPLETE_NUM` watchers), the photo tracking marks
  (`MarkPhotoStage` after a stage opens, after each photo and from `invalid_photo_bundle`;
  `RefreshPhotoGroups` when no bundle is left to mark), and the detail. Race scores, carve edits
  and coins are not built.
- `src/group_bundle.rs`: `RegisterGroupBundle` and `UnregisterGroupBundle` (069's `register`
  and `unregister`, run by the seam; `force` for the Vintage hunting stop and login and the
  `UNLOAD_` exec), `UnregisterActivityBundles` (069's `unregister_by_activity`), `BundleTold`
  (the notify the seam sends once a register succeeds), `ShowGroupBundleMark` (069's
  `set_mark_shown`), `ActivateGroupBundle` (069's `activate` and `deactivate`),
  `GroupBundleReads` (069's held and finished answers, the relogin read, the hint group and
  player positions, the hint group's variable), the kinds' `register` and `register_telling`,
  which skip a bundle held or finished under the activity, `unregister`, `show_mark` and
  `activate`.
- `src/h5_activity.rs`: Official `PlayerH5ActivityComp`: `H5Activities` (a record per open web
  event schedule, its watchers added at their kept progress, finished and refreshed daily,
  dropped at the content close), `H5ActivityIdsNotify` (login burst rank 5500), `GetAllH5ActivityInfoReq` and
  `H5RedDot`, stored by `SetH5ActivityRedDotTimestampReq` with no reply; the
  `feature-activity/h5-activities` save part.
- `src/handlers.rs`: The login `ActivityScheduleInfoNotify` (rank 2300) after the finished
  `ActivityInfoNotify` of each record the login settled or removed, `GetActivityInfoReq` (with
  the requested opening records' sales, answered from `on_notify` so 5027 can follow the reply),
  `GetActivityScheduleReq` (the notify's list), `ActivityTakeWatcherRewardReq`, `ActivityTakeWatcherRewardBatchReq`,
  `ActivityTakeScoreRewardReq`, `ActivityBannerClearReq`, `ActivitySelectAvatarCardReq` (the
  pick is `avatar_selection.rs`'s) and the client's `ActivityPlayOpenAnimNotify`.
- `src/hide_and_seek.rs`: The `HIDEANDSEEK` kind (official `HideAndSeekActivity`, reduced):
  the runtime play counter and in-play state (`next_play_index`, `set_in_play`, `end_play`,
  cleared on a new schedule), the saved hider count and hunter pick (`hider_count`,
  `count_identity`, `choose_hunter`), the personal skill gallery indexes, none without 079's
  data, and official `doPlayerDisappearPunish`'s count (`disappear_rule` from the official 3.4
  rows, `count_away` banning per threshold passed and saving the rest in `disappear_time`).
- `src/instable_spray.rs`: The `INSTABLE_SPRAY` kind (official `InstableSprayActivity`): stage
  records in `InstableSprayDetailBin`, opened by `OPEN_INSTABLE_SPRAY_STAGE` day or cond execs or
  else the row's `openDay` (079), the finish cond, the detail; `start_instable_spray` (official
  entry checks), `InstableSprayRun`, `remember_entry`, the gallery's `InstableSprayLevel` (kill
  score, buff times), `team_groups`, `finish_round`, `entry_notify` and `settle_dungeon`
  (best, `INSTABLE_SPRAY_REACH_SCORE`, conds, info).
- `src/ids.rs`: `ActivityId`, `ActivityScheduleId` (re-exported from types), `ActivityCondId`,
  `ExhibitionId` (its series is its row's) and `ExhibitionSeriesId`.
- `src/index.rs`: `ActivityIndex`, the reverse lookups of watcher (a bounce conjuring's chapter,
  a fleur fair's section and a card game PvE kind's reward table watchers included), dungeon, cond and score reward ids to their activity, and each activity's conds (`activity_conds`, which `update_conds`
  evaluates): its `condGroupId` resolved through the cond group table (official
  `activity_cond_set_map`; a group the table lacks reads as a cond id), then, only for an
  activity none of whose groups the table holds, the conds a blossom refresh row pairs with it.
- `src/info.rs`: `ActivityInfo` (a finished one never ends after now; recorded push tips listed;
  the owned `ActivityCoins` under the kind's activity coins; the content closed flag) and the schedule list built from a record; `send_info` for a kind's
  detail change, `send_coin_info` (`ActivityCoinInfoNotify`) for a coin change.
- `src/irodori.rs`: The `IRODORI` kind (official `IrodoriActivity`, its flower themes, poetry,
  chess cards and entry, and master levels): the chess open exec through `on_exec`, the chess
  and master opens of conds met before their execs through `on_login`, `open_master_levels` (the
  master open exec, difficulties 1 to 3 of a level with its row), `equip_card`,
  `unequip_card` and `enter_irodori_chess` (official `checkLevelMapOpen`, the card pool and
  point cap), `edit_flower_combination` (the flower edit past its scene and tree checks: the
  held flowers of every shelf, the group's slot answer, `FlowerArrangement` and `FlowerEdit`),
  `start_irodori_chess` (the console's stand-in for `enterChessDungeon`, the level's
  normal or hard map and the given cards, no level open or card points check),
  `finish_flower_theme_by_gm` (official GM `IRODORI FLOWER_FINISH`, publishing
  `IrodoriFlowerThemeFinished` and stepping its `TRIGGER_IRODORI_FINISH_FLOWER_THEME` watchers
  once per theme), `scan_entity` and `fill_poetry` (official `onScanEntityReq` and
  `onFillPoetryReq` past the scene checks, raising the two poetry events and a fill stepping its
  `TRIGGER_IRODORI_FINISH_POETRY_THEME` watchers), `chess_dungeon_settled` (official
  `onChessDungeonSettle`: each chess level's normal and hard best score, `None` with the Irodori
  closed, a new best stepping the map's `TRIGGER_IRODORI_CHESS_STAGE_REACH_SCORE` watchers, which
  also count the best held when added) and the detail's flower, poetry, chess and master halves; the flower, poetry and card
  requests have no 7.2 command id.
- `src/irodori_master.rs`: The Irodori master galleries' activity half (official
  `IrodoriActivity`): `start_master` (the level, difficulty and running gallery checks,
  `MasterStart`), `master_gallery_started` (`CurrentMasterGallery`, the tried flag),
  `is_current_master`, `mark_master_cg_viewed` and `master_settled` (`MasterSettled`: the least
  finish time and the `TRIGGER_IRODORI_FINISH_MASTER_STAGE` watchers).
- `src/kind.rs`: `ActivityKind` (hooks, the pre-start before a new record's conds, the login, content close, daily refresh, conds rechecked, group bundle
  finish, kind exec, watcher finish, coin and listed watcher ones included, `base`), `ActivityKinds` from the
  builder, `KINDS` (bounce conjuring, channeller slab, char amusement, chess, delivery, effigy, effigy v2, expedition, find
  hilichurl, fungus fighter, gacha activity, GCG PvE, hide and seek, Irodori, Lantern Rite, ley line, luminance,
  mist trial, summer time, treasure seelie, treasure map, trial avatar, vintage, winter camp)
  and the type code lookup; a type with no 3.4 code runs on the base.
- `src/lantern_rite.rs`: The `SEA_LAMP_2_4` kind (official `LanternRiteActivity`): its Lua-use
  value, runtime only, 0 after a relog or a new schedule (`opening_lantern_rite`,
  `lua_use_value` and `set_lua_use_value` for 053); the salvage stages in `LanternRiteDetailBin`,
  each opened once its `unlockCondId` cond holds (079) with its land and sea bundles registered,
  finished by them, then its carriage and escort registered, the boss from the open; the
  `FINISH_SALVAGE_STAGE` cond and the detail's stage list; the tracking marks (official
  `updateSalveBundleTrackingMark`, `UpdateSalvageBundleMarkReq`), the
  `CLOSE_LANTERN_RITE_CONTENT` exec (the held salvage bundles unregistered) and the
  `LanternRiteDoFireworksReformReq` answer. The challenge galleries are not built.
- `src/ley_line.rs`: The `LEY_LINE_CHALLENGE` kind (plan 083, Stygian Onslaught):
  `current_schedule`, `level_for`, `validate_teams`, `popular_is_stale`, `dungeon_for` and
  `start_ley_line` (20391's checks, then the lowest boss with a server-only dungeon in
  `Server/LeyLineFight.json`, else the difficulty's dungeon, else the season's first, at the
  level's revise level, `LeyLineFight` on the scene), `record_clear`, `kept_clears` (per player
  in the `feature-activity/ley-line-clears` save part, so a new season's schedule keeps them),
  `migrate_clears` (the spawn moves a save's older detail clears in), `fight_won` (the best
  clear, a new one resent in the detail, then 26544) and `fight_lost` (26544 unsuccessful);
  `on_set_reliquary` (7624: the artifact domain pick, any `LeyLineReliquary` row, saved and
  resent, answered on 2624);
  `reliquary_claim` (during the season's outbreak, at the const level, once per won fight from
  Hard up, `ReliquaryBlossom`, ended by `end_reliquary_claim`) and `roll_reliquary_items` (the
  claim's row of `Server/LeyLineReliquaryDrop.json`; without one the seam rolls the domain
  statue's drop); the
  detail at 90 with its resident info, always sent (the picked domain), and `season_records`
  (the current season's best clear per difficulty at 12, the hardest at 2; resent at the daily
  refresh);
  the activity's watchers: a won fight moves `TRIGGER_LEY_LINE_CHALLENGE_FINISH_DIFFICULTY` (its
  difficulty or a harder one, within the time limit), `claim_paid` the resin one;
  `unlock_value` (resident info 14, the hardest clear of a past season) and the confirm's
  lock below a difficulty's threshold; `SeasonWatch` and `next_season_edge` (a timer at each
  season edge, re-checked on `WallClockShifted`, cancelled on leaving, resending 8055 and the
  detail);
  the season's popular list from `Server/LeyLinePopularAvatar.json` (8055) in the login burst
  (`notify_page_lists`), on opening, on a calendar landing after the login and at the daily
  refresh, and every domain as open (5027) the same but for the daily refresh; past the burst
  it follows an info carrying the detail, which the client's auto-pick needs: a
  `GetActivityInfoRsp` carrying the record (`notify_reliquaries_after_info`), the opening's
  `ActivityInfoNotify`, and on a calendar landing after the login a resent detail.
- `src/lib.rs`: `PLUGIN` (`feature-activity`), its registrations, the burst rank pin,
  `MAIN_WORLD_SCENE` (the big world, 3) and `ActivityRules` (`[game.activity]`: the retired-page stand-in switch, on by default).
- `src/lifecycle.rs`: `refresh` and `refresh_all`: open, move, settle and drop records against
  the calendar and the open conds once the first calendar arrived (a settle, or the drop of an
  open record whose schedule ended, expires its met conds first), watchers added on open and spawn
  (a finished or taken one is not, and its saved progress goes),
  refresh on login, level up, daily refresh, quest and quest global var changes (quest changes
  mark the player with `QuestRecheck`, rechecked once per react pass), each refresh
  re-evaluating the conds of every open record (official `processIsOngoingActivity`); settled infos go
  out ahead of the schedule, a record whose schedule left the calendar is dropped only at login
  after its finished info is held for the burst, and one cut short by a removal, or settled by
  a begin moved past now, reopens afresh;
  each opening record's kind gets its login and daily refresh hook after the refresh, then its
  banner resent (`notify_login_banners` from the burst, as the login hook's sends are dropped, and
  a login hook before the first calendar marks the player `BannersAtBurst` until then), its
  ability groups attached ahead of the login hook (`ability_group.rs`, also on open; detached on
  settle and on an open record's drop); a login
  before the world's first calendar runs its login hooks when that calendar lands; both replay
  each opening record's cond dynamic groups first; an opened Stygian Onslaught's 5027 follows
  its `ActivityInfoNotify`;
  `on_group_bundle_finished` runs each opening kind's hook, then the refresh, and
  `on_region_search_finished` the refresh alone; a quest, quest
  var, bundle or reward recheck ends with each opening kind's conds rechecked hook.
- `src/luminance.rs`: The `LUMINANCE_STONE_CHALLENGE` kind's stage track (official
  `LuminanceStoneChallengeActivity`): the lowest stage on start (and at login or the daily
  refresh for a record still at stage 0), `finish_stage` by the stage's
  bundle (the next stage, or the final gallery once at the highest), the three stage conds, the
  content closed on settle; `opening_luminance` for 053. The current stage's bundle registers
  from its `dayIndex` (079) on start, login, the daily refresh and each stage finish.
  `final_gallery_settled` (official `onLuminanceStoneChallengeGallerySettleEvent`): a valid final
  gallery settle keeps the best score, reports `LUMINANCE_STONE_CHALLENGE_SCORE_REACH` on a new
  best and resends the record; the detail shows `best_score`.
- `src/mechanicus.rs`: Official `MechanicusDungeonSettleEvent`'s watchers: `dungeon_settled`
  (the game seam's, from 051's mechanicus settle) reports `MECHANICUS_KILL_MONSTER` (the play's
  kills) and, on a win, `MECHANICUS_DIFFICULT_EQ` (the dungeon's difficulty level), neither on
  the teach level (`MechanicusExcelConfigData`'s, else 1000 and up).
- `src/mist_trial.rs`: Official `MistTrialActivity`: the `MISTTRIAL` kind (the detail of every
  level of the schedule, open by its cond exec (`open_levels`) or else from its `openDay` (079),
  resent at the daily refresh; lends
  `MIST_TRIAL_ACTIVITY` mirrors), `start_mist_trial` and `check_picks` (official
  `onMistTrialSelectAvatarAndEnterDungeonReq`'s checks, the picks as `MistTrialLend`s),
  `gallery_settled` (the level's first pass, success count, fastest success and its team,
  strongest blow and its avatar, the dungeon's server key exhibitions as official
  `settleExhibitonData`, then `MistTrialSettleNotify`), `dungeon_settled` (an open
  level's try count, a win's stats to `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`), `report_stat` (to
  `DUNGEON_MIST_TRIAL_STAT`), and for 053 `opening_schedule` (official
  `findOpenningActivity<MistTrialActivity>`, the first opening `MISTTRIAL` record by activity id)
  and `level` (the `ActivityMistTrialLevelDataExcelConfigData` row of a schedule and dungeon).
- `src/mp_play.rs`: `ToggleMpPlay` and `MpPlayChange`, the `OPEN_MP_PLAY` and `CLOSE_MP_PLAY`
  intent, and `ToggleScenePlay` and `ScenePlayChange`, the three scene mp play execs' intent, which
  the seam runs on 071's play records, answering an open that went through with `ScenePlayOpened`;
  `ScenePlayReads` and `MpPlayReads` (an mp play's target), the seam's reads of those records.
- `src/music_game.rs`: The `MUSIC_GAME` kind (official `MusicGameActivity` without its plays and
  UGC): `unlock_music` for the `UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY` exec (each level of the
  song unlocked), a finished watcher stepping its song's easier one, the
  `FINISH_MUSIC_GAME_ALL_LEVEL` cond once every listed song's first watcher finished (never with
  none listed), a record opened before the kind unlocking its met conds' songs at login, and the
  detail's records.
- `src/op.rs`: Op activity schedules from the pack and `OpActivities` (official
  `OpActivityRecord`s, the `feature-activity/op-activities` save part): a record per open
  schedule, its bonus count reset each reset day, `OpActivityDataNotify`, the 60 s refresh timer
  re-sending it and the sign-in tags when a window moves, and for the game seam's
  reward statues and blossom chests `pick_op_bonus` (official `tryGetMaxDropCountIn*`),
  `over_double_limit` (official `checkDropBonus`'s 698) and `use_op_bonus` (the extra rolls
  counted, `OpActivityUpdateNotify`); `GetOpActivityInfoReq` answers the data notify's list.
- `src/photo.rs`: The `PHOTO` kind (official `PhotoActivity` without its view and finish
  requests): positions laid out at start (those whose watchers the row lists), opened and their
  held bundles unloaded by `change_positions` (`PhotoChange`), the `FINISH_PHOTO_POS_ID` cond,
  the content close at settle and the detail with each position's open time and center; a record
  opened before the kind laid out at login with its met opens; an activity none of whose conds
  opens a position (5350) runs as the base.
- `src/play.rs`: `PlaySettle`, `PlaySource`, `PlayOutcome`, `StartGallery` and
  `on_play_settled`, which hands a dungeon settle to its open activity's kind.
- `src/play_level.rs`: `PlayLevelFinish` and `play_level_finished`, the six post-3.4 activity
  play level watcher kinds on assumed readings (play, level, then the kind's check or the
  `FINISH_ACTIVITY_PLAY_LEVEL` cond expression); `ranked_match_settled`, the ranked match level a
  settled gallery names reporting that play and level.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/push_tips.rs`: `record`, official `tryRecordActivityPushTips`: an opening activity's tip
  recorded once, then its `ActivityInfoNotify` listing every recorded tip as `START`.
- `src/quest_content.rs`: `update_quest_content` (official `updateQuestContent`: one more on the
  key, then `ActivityTriggerUpdated`) and `quest_content` (the count while opening).
- `src/record.rs`: `Activities`, `ActivityRecord` with `is_opening` (the claim paths' window
  check), `is_watcher_finished` (official `isWatcherFinished`, finished or taken), and its phase, cond, anim, banner and override states, recorded push tips and quest
  contents, activated sales, the notify mail flag and the content closed flag;
  `read_detail` and `write_detail` for a kind's detail message.
- `src/red_point.rs`: Official `PlayerH5ActivityComp`'s red points: from login, the ops table's
  trigger, expire and daily refresh edges and level ups send `UpdateRedPointNotify`, on a wall
  timer armed only for a change less than a day away.
- `src/region_search.rs`: `OpenRegionSearch` (with the activity, its schedule and the play it
  replaces) and `CloseRegionSearch`, asked by the cond execs, which the seam runs as 069's
  `change`; `RegionSearchFinishReads`, 069's finished plays and searches for the conds.
- `src/retired_page.rs`: The 7.2 stand-in (`ActivityRules`, looser than official): a finished
  talk that opens a page the 7.2 client's UI dispatcher lacks gets the `FINISH_PLOT` the client
  drops, through player-quest's plot path. Delivery's talks come from its daily table; the other
  pages and their plot talks are a static list.
- `src/rogue_diary.rs`: The `ROGUE_DIARY` kind (official `RogueDiaryActivity` up to a play's
  progress): opened stages with their records, its own content close flag and the progress in
  `RogueDiaryDetailBin`, the stage open and content close execs with their login catch-up and
  the closed content dropping the progress at login, `StartRogueDiaryPlayReq` (`start_play`,
  the difficulty's first dungeon with its first draw and `RogueDiaryRepairInfoNotify`),
  `progress_stage` and the detail.
- `src/rogue_diary_run.rs`: Official `RogueDiaryRuntimeMgr` past the start, as `pub fn`s with no
  handler (no command ids): the card draws and round rooms, `enter_dungeon`, `on_dungeon_loaded`
  and `on_dungeon_left` for a seam, `start_room` and `finish_room`, the round end, `repair_info`,
  `reserve_avatars` and `finish_repair` with tiredness, the settle with its records and watchers,
  `reset_play`, `round_and_room`, and the unsaved `RogueDiaryRuntime` component. The scene side:
  the entry's preview scene check and `DungeonStart`, the load's dungeon check, the room group
  events as `RaiseRogueDiaryEvent` intents, the card buffs as `ChangeRogueDiaryBuffs` intents,
  and the room monster lists over the `PoolMonsters` resource the game's world preset builds.
- `src/roguelike.rs`: The `ROGUELIKE_DUNGEON` kind (official `RoguelikeDungeonActivity`): open
  stages, unlocked and equipped runes, shikigami levels, coins A, B and C and its own content
  close flag in `RoguelikeDetailBin`, the default runes at start and login, the stage open and
  content close execs and their login catch-up, `EquipRoguelikeRuneReq` (refused inside a level),
  `UpgradeRoguelikeShikigamiReq` (`upgrade_shikigami`, its unlock conds, its cost through `pay`),
  the coins and the detail (each stage's records, revise level and, in combat, team, level and
  rune counts), `take_first_pass_reward`, `check_coin` and `spend_coin`, which back
  player-core's `RoguelikeCoinSpend`, and `held_coin` and `add_coin`, which back its
  `RoguelikeCoinGrant`, for coins A, B and C (132 to 134).
- `src/roguelike_card.rs`: Official `RoguelikeMiscMgr`'s cards and curses: `draw_cards`
  (`doRoguelikeDungeonCardByLua`, the room's depot, the SSR guarantee), `refresh_cards` (coin A
  cost, free refreshes), `select_card` and `give_up_cards` (`CardRoomDone`: the room's `FINISH`),
  `trigger_curse`, `entered_level` and `notify_entered_level`, `team_value_changed` (the saved
  live dynamic values), `view_effects`, the effect sums (`RoguelikeValues` with `TeamValue` sets
  and adds for the caller's server global values), the pick and curse watchers and the level
  clear.
- `src/roguelike_cell.rs`: Official `RogueLikeDungeonRuntimeMgr`'s rooms: `construct` (each
  level's room kinds and monster pools), the construct and state change events
  (`CellConstructed`, `CellStateEvent`), the room states, `enter_cell`,
  `boss_prev_cells_finished`, the coins of a won room challenge (raised by the run's resource
  bonus), `switch_avatar` in a spring room, `heal_spring` (`SpringHeal`: the copies to heal, the
  share and the room's `FINISH`, with the spring ban's refusal), `enter_notify` and
  `all_fights_finished` (official `isAllChallengeCellFinish`).
- `src/roguelike_gadget.rs`: Official `buildCellEntities`' doors and operators: `room_gadgets`
  (`RoomGadget` with its gadget state and `RoomOperator` room) for the seam to spawn and keep in
  line, and the `RoguelikeRoomsChanged` event a room state change or a pick or curse raises.
- `src/roguelike_run.rs`: Official `RogueLikeDungeonRuntimeMgr` reduced to its levels:
  `start_stage` (`selectAvatarAndEnterInitDungeon`'s checks and the weighted level 1 dungeon, or
  the left run's resume), `RoguelikeRun` (the `ActivityDungeon` context), `InRoguelikeLevel`
  (the seam's inside-a-level mark), `remember_entry`, `settle_level` (`LevelEnd`:
  official's success, failure and temporary leave), `next_level_start` with the
  `EnterRoguelikeNextLevel` intent, `give_up` (`GiveUp`), `resume_stage`, `trigger_rune`,
  `rune_left`, the run's mirror `SNAPSHOT`, `monster_died` and `avatar_died` (the run's kill
  count and death mark), and the rogue settle and kill watcher reports at the run's end.
- `src/sale.rs`: Activity sales (official `activated_activity_sale_set_`): `change` with its
  `ActivitySaleChangeNotify`, `activated_in` for the cond notify and `GetActivityInfoRsp`, and
  `weapon_upgrade_ratio` (official `getActivitySaleWeaponUpgradeRatio`), installed as
  player-core's `WeaponSaleRatio`.
- `src/salesman.rs`: Official `onSalesmanTakeRewardReq`: answers 0 with nothing done.
- `src/salesman_mp.rs`: The `SALESMAN_MP` kind (official `SalesmanMpActivity`): the day and its
  drawn reward, `deliver_item` (`SalesmanDeliverItemReq`), `take_special_reward`
  (`SalesmanTakeSpecialRewardReq`), `auth_reward` (`GetAuthSalesmanInfoReq`, the world owner's
  reward), the talk record, the salesman conds and the detail.
- `src/save.rs`: The `feature-activity/activities` save part; a record of an activity missing
  from the pack is kept as written.
- `src/score.rs`: `add_score` (official `addScoreWithLimit`: up to the record's limit, then the
  `ACTIVITY_SCORE_EXCEED_VALUE` report and the info), `set_score_limit` (the `SET_SCORE_LIMIT`
  exec's row), `add_score_by_gm` and `set_score_limit_by_gm` (the console's `activity score`
  and official GM `SETSCORELIMIT`, on an opening record), `take_score_reward` and
  `take_all_score_rewards` (paid under the activity type's reward item limit type, official
  `getRewardItemLimitType`).
- `src/sign_in.rs`: Sign-in schedules from the pack and `SignIns` (official `SignInRecord`s,
  the `feature-activity/sign-ins` save part): a record per open schedule, the once-a-reset-day
  auto sign-in at login, the daily refresh, the refresh timer and official
  `checkIsAnyOpActivityCanOpenAndNotify`'s events (level up, quest and parent quest finish, avatar
  level up, new avatar), which also re-check the bonus activities,
  `GetSignInRewardReq` claims, `OpActivityStateNotify` with `has_reward` (and `bonus.rs`'s tags)
  and `SignInInfoReq`.
- `src/slab_buff.rs`: The slab's buff schemes (official `ChannellerSlabActivity`): the energy
  bands, wearing and taking off buffs (the base schema's `ChannellerSlab*` wear and takeoff
  requests), the assist save over the friends' briefs (four friends at most, a cap official
  lacks) refitting both schemes, the detail's buff
  info, and `SlabLoopScheme`, `loop_scheme` and `on_loop_scene_entered` for the game's loop
  dungeon ability groups.
- `src/slab_loop.rs`: The slab loop dungeon settle (official `ChannellerSlabActivity`): the loop
  score, the finish challenge's settle keeping each loop dungeon's best and setting
  `ACTIVITY_CHANNELLER_SLAB_LOOP_DUNGEON_TOTAL_SCORE` to their sum, and a cancel's result; an
  entry's last difficulty and picks, the base schema's `ChannellerSlabLoopDungeonSelectConditionReq`
  (the world's challenge info notify with the co-op scheme's buffs),
  `ChannellerSlabLoopDungeonTakeFirstPassRewardReq` and `..TakeScoreRewardReq`, buffs from their
  `useOnGain` materials and tokens from item 122, which `check_tokens` refuses up front for
  player-core's `check_grant`; `check_spend` and `spend_tokens` back player-core's
  `SlabTokenSpend`.
- `src/spice.rs`: The `SPICE` kind (official `SpiceActivity`): stages opened by the
  `OPEN_SPICE_STAGE` exec, else on the row's open day (079), and `finish_make_spice`
  (`SpiceActivityFinishMakeSpiceReq`: materials for a spice, the two make watchers); the detail.
- `src/stubs.rs`: Every `cmd_activity.proto` request pair with command ids and no handler,
  answered `RET_ACTIVITY_CLOSE`, and the test that keeps the list complete; the activity
  dungeon starts (the Irodori chess one among them), the trial avatar reward and the Graven photo
  are the game seam's; the crystal link entry, coin collect skill, electrohercules difficulty,
  3.4 arena start, buoyant combat start, Aster mid difficulty and the fleur fair music start and
  minigame replay are stubbed too for builds without world-play.
- `src/summer_time.rs`: The `SUMMER_TIME` kind's groups (official `SummerTimeActivity`,
  reduced): every float signal's group registered through 058's `RegisterDynamicGroup` while the
  activity is open, standing in for official's server-only group execs (079), again at each
  login, all unregistered at settle. The sprint boat races (official `onMarkedChallengeEvent`):
  `sprint_boat_marked` keeps a race's gather count, scores a won race, raises its
  `GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS` watchers and keeps the best; the detail lists every
  race with the content closed flag and close time. `unlock_float_signal` (official
  `unlockFloatSignal`): disables the earlier signals of the zone by `relative_order` (an anchor
  its whole zone), keeps the last and next signal in the save; the notifies and stages are not
  built.
- `src/sumo.rs`: The `SUMO` kind (official `SumoActivity` without its teams, dungeons and
  galleries): the schedule's stages laid out closed at start, `open_stage` for the
  `OPEN_SUMO_STAGE` exec, a record opened before the kind laid out at login with its met opens,
  and the detail with each stage's open time.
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
- `src/transfer_point.rs`: Official `disable_transfer_point_interaction_set_`: `change` (the
  `DISABLE_`/`ENABLE_TRANSFER_POINT_INTERACTION` execs and their notify) and `disabled_in` (the
  pairs the cond notify and `GetActivityInfoRsp` list).
- `src/treasure_hunt_v4.rs`: The `TREASURE_HUNT_V4` kind (activity 5174, on official
  `TreasureSeelieActivity`'s twin): region groups registered from their `openDay`,
  `on_chest_opened` finishing the active region, and `region_done`, the
  `CondKind::TreasureHuntV4RegionDone` read the shop's pick-one goods sell behind.
- `src/treasure_map.rs`: The `TREASURE_MAP` kind (official `TreasureMapActivity`): at start each
  region's spot groups drawn with their tier's tokens, one bonus solution per bonus spot and the
  fragment shares; the active region's groups registered at its revise level, tokens (item 114
  obtained, `add_tokens`) filling it and the currency, the region finish with its fragments and
  watcher, bonus unlock, challenge (`on_challenge_finished`) and reward, the fragment cond, the
  detector (`detect`, `Probe`, `TreasureReads` from the game seam) and the detail;
  `bonus_solution`, `spot_reward` and `opening_treasure_map` for 053. The mp groups and the token
  spend are not built.
- `src/treasure_seelie.rs`: The `TREASURE_SEELIE` kind's region groups (official
  `TreasureSeelieActivity`, reduced): each region of the record's schedule registers its chest
  group through 058's `RegisterDynamicGroup` from its `openDay` (079), again at each login and
  daily refresh, all unregistered at settle. `on_chest_opened` (official `onChestOpenEvent`, from
  the game seam): a listed chest of the earliest open region not yet done is recorded, and its
  last one finishes the region, moves `TREASURE_SEELIE_DONE_REGION` and rechecks the conds.
  Coins, orbs and the detail are not built.
- `src/trial_avatar.rs`: The `TRIAL_AVATAR` kind (official `TrialAvatarActivity`): the detail
  lists each index of the schedule row with its reward and passed and received flags;
  `start_trial_avatar` (the enter request's checks, for the game seam: a `TRIAL_AVATAR`
  activity, a readable lent team and no lent avatar held by another trial), `first_pass` (a
  won trial dungeon marks its index once, for the settle notify), `receive_reward` (a passed
  index's reward once), `lent_trials` (the index's battle trial ids, its `trialAvatarId` first) and
  `is_trial_dungeon` (official `isTrialAvatarActivityDungeon`).
- `src/vintage.rs`: The `VINTAGE` kind's present stages (official `VintageActivity`): a stage
  opens on its rows' first `openDay` (079), sent as its open time, and registers its untaken
  presents' groups each in its own scene (scene 3 when unknown), again at each login;
  `finish_present` pays a present once and unloads its groups out of range; the seek present
  cond over every stage it names; settle closes the content and unloads the rest at once;
- `src/vintage_booth.rs`: The `VINTAGE` kind's booth: `open_booth` for the
  `OPEN_VINTAGE_OPEN_BOOTH` cond exec (`booth_open`, the info resent), the detail's `booth_data`,
  and the decoration count: booth furniture obtained while the schedule is open adds to
  `collected_item_num` and moves the `VINTAGE_COLLECT_DECORATION_NUM` watchers;
  `decorate_booth`, the booth edit's activity half (`BoothDecoration`: the kept gadget and the
  `VINTAGE_DECORATION_COMPLETE` watchers), its world half not built.
  `opening_vintage` for 053; the market's coin A cond. The camp challenges are
  `vintage_camp.rs`, the market `vintage_market.rs`, hunting `vintage_hunting.rs`.
- `src/vintage_camp.rs`: The `VINTAGE` kind's camp challenges, cut to their group link bundles:
  a stage opens on its camps' `openDay` (079) with its first camp registered, a camp's
  `GroupBundleFinished` in turn finishes it, moves its `VINTAGE_FINISH_CAMP` watchers (again on
  a repeat, as official) and opens and registers the next of its stage, and the detail's
  `camp_stage_map`; the next camp's register asks the seam for
  `VintageCampGroupBundleRegisterNotify` once it succeeds.
  The stage finish notify has no base command id.
- `src/vintage_hunting.rs`: The `VINTAGE` kind's hunting stages, their activity half (official
  `VintageActivity`): `open_stages` for the `OPEN_VINTAGE_HUNTING_STAGE` cond exec, the detail's
  `hunting_stage_map`, `start_hunting` (official's activity checks, then the gallery and the group
  point `HuntingStart` names), `hunting_gallery_started`, which counts the stage's
  `questTriggerId`, and `hunting_settled` (`HuntingSettled`, official's three stage settle
  events: the hunting watchers, `SceneGalleryVintageHuntingSettleNotify`, the stage's record),
  and `unregister_held_bundles`, the login's forced drop of every still-held hunting bundle.
  The transfer and the galleries are world-play's and the game seam's.
- `src/vintage_market.rs`: The `VINTAGE` kind's market (official `VintageActivity`): a
  finished market bargain records its price, its parent quest's finish pays it once as coin A
  (148, kept on the activity) with the coin notify, the `VINTAGE_MARKET_COIN_A` watchers and a
  cond update; coin items 148 to 150 landing on the activity, trader deliveries, npc event
  talks, the dividend intent `SendVintageDividend` and `receive_dividend`; the coin A cond and
  the detail's full `market_info`.
- `src/vintage_store.rs`: The `VINTAGE` kind's market store (062 "Vintage market store"): the
  market cond execs, rounds and their aim draws, the store play start and finish, slots,
  strategies, env and npc event opening and the store round conds, on the base schema.
- `src/vintage_store_effect.rs`: The store settle's effect math: attrs, aims, returned coin B
  and income.
- `src/watcher.rs`: Activity watcher progress to the client (each watcher finishes once into
  the record's finished set and is deleted there, as official, shown at its total from then on,
  an auto-grant one claimed before its one notify; `restore_finished` fills the set from a save
  made before it) and `take_watcher_reward`; `record_watchers`, the row's watchers or a card game
  PvE record's own schedule's reward watchers, which the record adds, lists and removes; the `EXHIBITION_ACCUMULABLE_VALUE` (with its refresh on add) and
  `EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM` reports of each exhibition write, and the
  `ACTIVITY_SCORE_EXCEED_VALUE` report of each score add (with its refresh on add).
- `src/water_spirit.rs`: The `WATER_SPIRIT_CHALLENGE` kind (official `WaterSpiritActivity`) cut
  to its region search and scene plays: the play of each it holds (`WaterSpiritDetailBin`),
  replaced by a later open (a scene play only on the seam's `ScenePlayOpened`) and closed at settle.
- `src/winter_camp.rs`: The `WINTER_CAMP` kind (official `WinterCampActivity`): the open and
  close execs; explore, battle and race stages started by priority or day once opened (again at
  login and each daily refresh), each started stage's group link bundle registered with 069 and
  a finished one unregistered; `explore_bundle`, `battle_bundle`, `snow_drift` (a drop picked
  among the stage group's unused ones, granted, the stage finished at its last drift),
  `battle_challenge_succeeded`, `race_settled` (a race's best score), `WinterCampReads` (a
  group's gadgets, the explore's total), `check_snowman_group`, `edit_snowman` (official
  `onEditSnowmanCombinationReq` past the seam's checks: every snowman's parts held, the parts
  saved, the info sent) and `report_snowman_edit` (the `TRIGGER_WINTER_CAMP_SNOWMAN_COMPLEIET`
  watchers, run after the seam's tree update, refreshed on add), the detail
  with the snowmen's used items, and `opening_winter_camp` for 053. Gifts, wishes and rewards
  are not built.
- `tests/pack.rs`: Real-pack tests of the 7.2 activity tables, 5049's cond group and the 7.2
  sign-in and op activity rows, run with `OPEN_SHEN_TEST_PACK`.
