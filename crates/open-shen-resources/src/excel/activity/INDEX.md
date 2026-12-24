# Index of `activity/`

`ActivityTables`, the activity area's excel loader, and one module per activity's tables.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `aster.rs`: 062's `AsterTables` (little stages and missions, mid refreshes and their
  camps, each camp's group and battle groups, the preview's stay time, special reward and its
  watchers, the stages as phases), `camp_of_group`, `phase_open_day`, the little stage chain,
  the stage and phase watchers, and `activity_watchers` (the missions of an activity's phases).
- `avatar_selection.rs`: `AvatarSelectionRow` (`NewActivityAvatarSelectionExcelConfigData`
  by schedule: cond, watchers, rewards, cost) and `is_free`, the 7.2 stand-in for
  `isNotConsumeItem`.
- `bartender.rs`: 062's `BartenderTables` (basic material counts and the official 3.4
  `sceneId`, affixes, formulas,
  orders with their scores, story tasks and their quest orders, the material ids, the challenge
  levels) and official's rewritten maps,
  built on first use: `formula_of` a mix, `default_fail_formula`, `meet_order`.
- `beyond.rs`: `BeyondHandbookWatcherRow`, the Beyond handbook's watcher rows (073's owner),
  loaded as `ActivityTables::beyond_handbook_watchers`.
- `bounce_conjuring.rs`: 062's `BounceConjuringTables` (chapter rows with their gallery,
  `openDay` and watchers; preview rows with the content stay), `chapter_of_gallery`, `stay_days`.
- `buoyant_combat.rs`: 062's `BuoyantCombatTables` (activity rows with their level list,
  level rows with day and gallery), `levels_of` by day and `level_of_gallery`.
- `char_amusement.rs`: 062's and 051's `CharAmusementTables` (level, stage and overall
  rows, the overall's dungeon and level pool server-only) and `level_of_gallery`.
- `chess.rs`: 062's `ChessTables` (map with `buildGearLimit`, level with `expToNext` and
  the card columns, schedule with `expUpLimit`, preview with `punishTime`, 051's card rows with
  their effects and gear rows with their costs, bans, rotation, limit and level),
  `map_of_dungeon`, `max_level`, `max_day` and each level's `card_pools`, `curse_weights` and
  `quality_weights`.
- `crystal_link.rs`: 062's `CrystalLinkTables` (level, difficulty by schedule and id, cond
  and effect buff rows with their group and ability names), `schedule_levels` and `difficulty`.
- `delivery.rs`: 062's `DeliveryTables` (`ActivityDeliveryExcelConfigData`, the daily rows
  with each delivery quest's parent quest, failing watchers, talk step and start step, the delivery watcher
  rows), `day` and `days_of`, and `quests_failed_by` (official
  `daily_delivery_watcher_quest_map` over the day's quests).
- `echo_shell.rs`: 062's `EchoShellTables` (`EchoShellExcelConfigData` with its related
  dungeon, `EchoShellType` and reminders, the rewards by shell count, the summer time dungeons with their scrambled chest and
  shell totals) and `is_related_dungeon`.
- `effigy.rs`: 062's `EffigyTables` (challenge with its first pass reward, difficulty, limiting condition, V2 level
  (with its normal galleries' skills), V2 difficulty (key 0 kept, the scrambled T use limit), V2
  skill and V2 overall (the scrambled T skill value key) rows, the highest V2 difficulty the
  largest row id, a V2 level by either dungeon) and `SlabTables` (loop
  dungeon, loop difficulty, loop condition, camp (with its stage and round), one-off dungeon,
  chapter, preview (reward gadget, stay time), loop dungeon preview, buff (quality, ability
  group name), buff energy band, buff cost and loop dungeon score reward rows; `buff_energy` and
  `buff_cost`),
  with official's difficulty, level and camp lookups; `ChallengeDifficulty` (3.4 codes from either prefix),
  `EffigyConditionType`, `SlabConditionType`.
- `electrohercules.rs`: 062's `ElectroherculesTables` (stage rows with their levels, level
  rows with gallery and difficulty) and `level_of` a stage and difficulty.
- `fleur_fair.rs`: `FleurFairDungeonRow`, the sections of a fleur fair activity (dungeon,
  open day, watchers, initial energy and its limit), with official's two server columns when a pack carries them
  (`galleryWeights` per room, `abilityGroups` per energy grade); pools that do not match the
  grades fail the load. `FleurFairChapterRow`, `FleurFairMiniGameRow` (a balloon or fall
  minigame's `configId` is its gallery, a music one's its music), `FleurFairPreviewRow` (the stay
  in days), `MusicGameBasicRow` (a music level and its score levels) and `MusicInfoRow` (a
  music's levels in order and their watchers).
- `fungus_fighter.rs`: 062's `FungusTables` (fungus with its names, camp with its quest task, cultivate
  with its min step and quest task, base, training dungeon (with its final score terms) and plot dungeon
  rows, every file optional) and
  `by_capture_monster`.
- `gacha.rs`: 062's `GachaActivityTables` (the base row, 7.2's scrambled names
  placed by value, robots, stages and the optional server-only `Server/ActivityGachaTarget.json`
  targets) and `target_info`, official `getTargetInfo`.
- `gear.rs`: 062's `GearTables` (gear levels with their gears and open day, the jigsaw
  picture's quest state trigger and the gear ids, every file optional; 7.2's scrambled names
  placed by value), `gear_count` and `quest_state_trigger_id`.
- `graven_innocence.rs`: 062's Graven Innocence rows: `GravenInnocenceCampStageRow` (its
  levels in play order), `GravenInnocenceCampLevelRow` (challenge index, bundle),
  `GravenInnocenceRaceLevelRow`, `GravenInnocencePhotoStageRow`, `GravenInnocenceCarveStageRow`,
  `GravenInnocenceRow` (with official 3.4's `photoGroupVarName`) and
  `GravenInnocencePhotoObjectRow` (a photo object's bundle).
- `h5.rs`: 062's `H5ActivityTables` (`ActivityTables::h5`): `H5ActivityRow` with
  its watcher ids, `H5ActivityWatcherRow`, `H5ActivityCond`, and `H5ActivityScheduleRow` from the
  optional `Server/H5ActivitySchedule.json`, and `RedPointConfigRow` from the optional
  `Server/RedPointConfig.json`, all checked as official 3.4 loads them.
- `hide_and_seek.rs`: 062's and 051's `HideAndSeekTables` (map, skill and basic rows,
  the 7.2 v4 skill rows, `HideAndSeekCamp`, `HideAndSeekSlot`, the server-only gallery index, a
  map's `MatchCond`s of `MatchLimit` and an activity's map list),
  `basic_of_activity`, `default_skill` (official `getDefaultSkillConfigId`) and
  `v4_default_skill`.
- `irodori.rs`: 062's `IrodoriPoetryTables` (poetry theme rows with their scan configs,
  line rows with the quest var a filled line writes), `lists_index` and `inspiration` (official
  3.4's values where the 7.2 pack lacks the columns).
- `irodori_chess.rs`: 051's `IrodoriChessTables` (map rows with their dungeon, initial
  building points, entrance and exit points, card pool and card point cap, level rows with the
  normal and hard map, the hard map's unlock score and `open_day` (the level id where 7.2 strips
  `openDays`, as official 3.4), the maps' gear limits and gear rows with their level and rotation
  (7.2 strips `allGearLimits` and the gears' costs, left unset), card rows with their cost and
  the effects on the towers),
  `map_of_dungeon`,
  `map_of_level` and `is_tower_gadget`.
- `ley_line.rs`: 083's `LeyLineTables`: `LeyLineScheduleRow` (the obfuscated window,
  dungeon list and outbreak days), `LeyLineLevelRow` (the obfuscated difficulty, bosses
  and medal time, `reviseLevel`), `LeyLineDungeonRow`, `LeyLineDifficultyRow` (the obfuscated dungeon of
  difficulties 1 to 3, the unlock threshold and the exclusive-character and artifact-claim
  flags), `LeyLineReliquaryRow` (an artifact domain's id and dungeon), `LeyLineConstRow` (the
  artifact claim's level), and the three
  `Server/LeyLine*` overlays of `server/challenge/ley_line.rs`.
- `mod.rs`: `NewActivityType` (3.4 codes, then `GcgPve`, `GcgPveInfinite`,
  `GcgPvePuzzle`, `GcgAutoBattleCard` and `LeyLineChallenge` at their 7.2 codes) and
  `NewActivityCondType` with their 3.4 codes,
  `NewActivityRow`, `ActivityCondRow` (the 7.2 scrambled `param` key read as an alias, the
  server columns written on from `server/activity/cond_server.rs`),
  `ActivityWatcherRow`, `ScoreRewardRow`, `ScoreLimitRow` (the scrambled `limitValue` read as an
  alias), `ActivityPushTipsRow`, `TreasureHuntV4RegionRow` (7.2's scrambled group and chest keys read
  as aliases), `TreasureSeelieRegionRow` (the
  scrambled `chestGroupId` and `chestConfigIdList` read as aliases), `CoinCollectLevelRow`, `CoinCollectSkillRow` (7.2's scrambled
  `rechargeSpeedFaster` unread, false), `InstableSprayBuffRow`, `InstableSprayStageRow`,
  `InstableSprayDifficultyRow`, `ExpeditionChallengeRow`,
  `ExpeditionPathRow` (`superElement` as element codes), `ExpeditionDifficultyRow` (the scrambled
  refresh count), `ExpeditionBonusRow`, `ExpeditionMarkRow`,
  `ActivityMistTrialLevelRow` (with `openDay`, `trialAvatarIdList` and `statisticsIdList`),
  `ActivityMistTrialAvatarRow`, `ActivityMistTrialStatRow` and its `MistTrialStatType`,
  `VintagePresentRow`, `VintageCampRow`, `VintageHuntingRow`, `VintageBargainRow` (the scrambled bargain id, quest
  item and fail coin), `VintageDealRow` and its `VintageTraderDemand` (empty slots dropped, coin A price),
  `ArenaChallengeRow` (with `isExtraLevel`), `ArenaChallengePreviewRow` (`center` from
  `centerPosList`), `LuminanceStageRow`, `LuminanceOverallRow` (activity
  and final gallery), `SummerTimeFloatSignalRow` (with official 3.4's `relativeOrder`), `SummerTimeRaceRow` (medal watchers, gold and time factors),
  `SummerTimePreviewRow` (the content close day),
  `FindHilichurlRow` (with its assignments and end quest),
  `FindHilichurlLevelRow`, `FindHilichurlAssignmentRow`, `AsterMidDifficultyRow` (with its monster
  level and world levels for the pick),
  `OpActivityBonusRow` (`dungeons` and `blossom_refreshes`, official's `dungeon_id_bonus_map`
  and `refresh_id_bonus_map` entries of a row)
  `ActivityAbilityGroupRow` (keyed by `index`, the server column `abilityGroup` its name, its
  `avatarId` 0 on a row drawn by index),
  `IrodoriFlowerThemeRow` (keyed by `themeId`; its shelf gadget, unlock day and `group_id`, the
  theme id where 7.2 strips `flowerGroupId`), `IrodoriFlowerGroupRow` (keyed by `groupId`, its
  `flowerList` of `IrodoriFlowerSlot`s; 7.2 strips the list), `IrodoriMasterLevelRow` (keyed by
  `id`, the master level; its scene, group, point, gallery and trial avatars), `OpActivityBonusRow` (`dungeons`, official's `dungeon_id_bonus_map` entries of a row)
  and `ActivityTables` (with `effigy`, `slab`, `fungus`, `treasure_map`, `winter_camp`, `ley_line`, `reunion` and `exhibition`, the
  `Server/NewActivityExec.json` `day_execs`, the `Server/NewActivityCondGroupExcelConfigData.json`
  `cond_groups`, the `Server/ActivitySchedule.json` `schedules`, the `Server/NewActivityItemLimit.json` `item_limits`, the `Server/NewActivityDrop.json` `drops`, the `fleur_fair_dungeons`, `fleur_fair_chapters`, `fleur_fair_minigames`, `fleur_fair_previews`, `music_game_basics` and `music_infos`, the `graven_*` stage and level tables, the `summer_time_races` and `summer_time_previews`, the `irodori_flower_themes`, `irodori_flower_groups` and `irodori_master_levels`, the `instable_spray_levels`, `instable_spray_stages`, `instable_spray_difficulties` and `Server/InstableSprayGacha.json` `instable_spray_gacha`, the `mechanicus` rows (`teach_difficult_level`), the `mechanicus_difficulties` (`mechanicus_difficult_level` by dungeon) and `mechanicus_map_points`, the `irodori_chess`, the `ability_groups`, the `sales`, the `time_groups`, the
  `avatar_selections`, the
  `arena_challenges` and the `arena_challenge_previews`; `expiring_points`, the points a cond
  locks again on expiry), every file optional.
- `op.rs`: `OpActivityTables` (`ActivityTables::op`): sign-in cond and day rows,
  `OpActivityRow`, `BonusActivityRow` (conds, watcher and rewards), and the sign-in, op activity and bonus activity schedule
  overlays checked as official `rewriteDb*Config` and `checkDb*Config`, rows ended at load
  dropped (062); a bonus window ending at its begin loads, one naming an unknown id only warns.
- `photo.rs`: 062's `PhotoTables` (`ActivityPhotographPosExcelConfigData`: each photo
  position's bundle, open day and watcher).
- `ranked_match.rs`: 062's `RankedMatchTables` (`RankedMatchLevelRow`, each level's gallery,
  from the four `ActivityRankedMatch*LevelExcelConfigData` tables) and `level_of_gallery`, the play
  key and level the watcher rows name.
- `reunion.rs`: 084's `ReunionTables`: the official 3.4 Stellar Reunion tables the 7.2
  client ships (`ReunionScheduleRow`, `ReunionSignInRow` keyed by group and day,
  `ReunionMissionRow`, `ReunionWatcherRow`, `ReunionPrivilegeRow` with its obfuscated daily
  count) and the V2 schedule and watcher tables (`ReunionV2ScheduleRow`, `ReunionV2WatcherRow`,
  both with the scrambled watcher group, the schedule also with the gift groups and locales),
  the Reunion Gifts tasks and breakpoints (`ReunionV2GiftWatcherRow`, `ReunionV2GiftRewardRow`)
  and the V2 page's area, quest and Beyond rows (`ReunionV2PageRow`) and roles
  (`ReunionV2RoleRow`), every file optional.
- `rogue_diary.rs`: 062's `RogueDiaryTables` (dungeons with their groups and rounds, round
  rooms and room pools on their 7.2 obfuscated keys, rooms with their tides and challenge, card
  weights, coin costs, buff rows with the server-only `abilityGroup`, preview scenes, the optional
  server-only `Server/RogueDiaryCardPool.json`) and official's navigation: `next_round_and_room`,
  `is_dungeon_final_room`, `is_round_final_room`, `pre_round_count`, `depot_cards`,
  `sr_count_weights`, `resource_cost` and `hp_correction`.
- `roguelike.rs`: 062's `RoguelikeTables` (rogue stage with its run columns, roguelike rune
  with its use count, activity entry, shikigami with `ShikigamiUnlockCond`, rogue diary stage
  rows with their card counts, `RogueDiaryTiredType`, trials and server `cardDepotId`, the
  optional server-only `Server/RoguelikeDungeonWeight.json`, and the rooms' dungeon cell,
  sequence, cell weight, monster pool and token rows with `RogueCellType` and
  `RogueMonsterDifficulty`), `default_runes`, `content_days`, `level_weights`,
  `shikigami_max_level`, `shikigami_level`, `RogueDiaryStageRow`'s `first_dungeon` and
  `dungeons`, the room lookups `dungeon_cells`, `cell`, `cell_of_group`, `dungeon_sequences`,
  `monster_pools` and `token`; the card, curse and curse pool rows with `RoguelikeEffect`, the
  optional server-only `Server/RoguelikeCardPool.json`, and the card lookups `card_depot_id`,
  `depot_cards`, `card_type_odds`, `curse_pool`, `curse_weights`, `refresh_cost`, `card_of_sgv`
  and `max_free_refreshes`; the room gadget and gadget rotation rows (`RogueGadgetType`,
  `RogueGadgetState`, `RogueGadgetDir`), the cells' centre, door and map columns, and `gadget`,
  `gadget_rot` and `neighbour`.
- `sale.rs`: `ActivitySaleRow` (`NewActivitySaleExcelConfigData`),
  `NewActivitySaleType` and `WeaponUpgradeSale` (official `ActivityWeaponUpgradeSaleConfig`:
  the weapon and its upgrade exp ratio); a weapon upgrade row without both fails the load.
- `salesman.rs`: 062's `SalesmanTables` (`ActivitySalesmanExcelConfigData` by schedule
  with its daily ids, normal rewards and special reward with `day_count`, the daily costs) and
  `daily`.
- `salvage.rs`: 062's `SalvageTables`: Lantern Rite salvage stage rows (the scrambled
  challenge list read as an alias) and challenge rows, `SalvagePlayType` with its 3.4 code.
- `spice.rs`: 062's `SpiceTables` (`ActivitySpiceExcelConfigData` with `spice_of`, the
  stage rows' materials, fetter limit and open day).
- `sumo.rs`: 062's `SumoTables` (`ActivitySumoStageExcelConfigData`: each stage's schedule
  and open day, `stages_of` a schedule).
- `time_group.rs`: `ActivityTimeGroupRow` (`NewActivityTimeGroupExcelConfigData`:
  game hour window and groups); a window not of two hours in the day or a group in two rows fails
  the load.
- `treasure_map.rs`: 062's `TreasureMapTables`: `TreasureMapRow` (by activity, days, worktop
  and challenge index), `TreasureMapRegionRow` (spot and token tiers, misc drop, unlock day,
  goal, centre, radius, revise level, fragment bonus), `TreasureMapBonusRegionRow` (the
  scrambled unlock region key read as an alias) and
  `BonusTreasureSolutionRow` (the scrambled `solution` key read as an alias); every file optional.
- `trial_avatar.rs`: 062's `TrialAvatarActivityTables`: `TrialAvatarActivityRow`
  (by schedule, its PascalCase 7.2 keys), `TrialAvatarActivityDataRow` (by index, its dungeon,
  trial avatar and `battle_avatars` list), `reward` (official `schedule_trial_reward_map`) and
  `index_of_dungeon` (official `dungeon_to_trial_map`); both files optional.
- `vintage_market.rs`: 062's `VintageMarketTables`, the market store rows (stores, rounds,
  attr upgrades, random templates, attr factors, events, env and npc events, strategies, help
  skills, const) with official's cumulative attr cost, attr factor, round event and talk lookups
  (agent).
- `winter_camp.rs`: 062's `WinterCampTables`: `WinterCampExploreRow` (group, bundle,
  open day, priority, `WinterCampDropGroup`s), `WinterCampBattleRow` (with its challenge index),
  `WinterCampRaceRow` (gallery, bundle, open day) and `WinterCampSnowmanRow` (by schedule, the
  snowman groups and part items); every file optional.
