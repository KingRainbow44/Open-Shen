# Index of `src/`

The crate's modules. Everything is blocking file I/O; async callers use `spawn_blocking`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `archive.rs`: `ZipPack`, a pack inside a `.zip`: entry name, link and duplicate checks, the root
  or one-folder layout, `MAX_ENTRY_BYTES` capped reads and the `MAX_PACK_BYTES` total.
- `area.rs`: `Area` with `reads_path_hashes`, and the per-area tables (`AvatarTables` with
  `trial_template` (official `findTrialAvatarTemplateConfig`) and the five friendship entry files
  merged into `fetters` as official, the optional replace costume, extra prop, rename, misc rename and inappropriate name rows with
  `is_inappropriate_name` (official `isIpValidAvatarName`), the optional server recommendation
  `WatcherTables` (with the world watcher rows), `AchievementTables` (achievements, goals, the codex tables), `TowerTables` with the checked schedule override, `GachaTables` (optional
  rows, `WeaponTables`, `ItemTables`, `SceneTables` with `dungeon_entrances` (official `DungeonJsonConfig::entry_point_id`), the optional `WorldExcelConfigData` (`worlds`), `open_areas`, `first_level_area` (official `findFirstLevelWorldAreaConfig`), `terrain_type` (official `getTerrainType`), `main_scene_of` (official `findWorldExcelConfig`'s main scene), `weather_template` (official `findWeatherTemplate`), `trigger_id` (official `findSceneTriggerId`) and `level_tag_series` (official `getLevelTagSeriesId`) and `level_tag_subgroup` (official `getLevelTagSeriesGroupPair`), the optional 7.2 map layer tables with `map_layer_group` (the layer's floor's group), `map_layer_group_scene` (the 7.2 client's map layer manager: the group's first area, then that level 1 area's scene) and `map_layer_scene` (both),
  `GadgetTables` (with the optional `gather_bundles`, `tree_drops` and `vehicles`, and
  `snezhnaya_trains`), `MonsterTables`, `NpcTables`, `DungeonTables` (with the daily domain, serial, roster, optional element trial and the general and mp play match, match punish, draft and gallery rows, the optional mp play ability group and watcher rows with `mp_play_ability_groups_of` and `mp_play_watchers_of`, the optional strengthen base and point rows and `strengthen_point`), `DropTables` (with the reward, optional reward control, mail and birthday mail rows), `CraftTables`,
  overlays and the optional `GachaRestrictConfigData`; its public `load` reads the area alone), `ExplorationTables` for `Area::Exploration`, `RoleCombatTables` for `Area::RoleCombat`, `WorldSpawnTables` for
  `Area::WorldSpawns`, which `ALL` leaves out) with their loaders, which collect every error of the area;
  `MonsterTables::type_describe` (official `getMonsterTypeId` and its describe row),
  `creature_describe_id` (official `getCreatureDescribeId`) and `capture_tags` (official
  `getMonsterTagsSet`), `ExplorationTables::monster_category` (official
  `getInvestigateionMonsterCategory`, the first handbook enemy row listing the monster).
- `binout/ability.rs`: `AbilityTables` (the ability area: configs, avatar and monster configs by
  pack path, gadget configs by name (`BinOutput/Gadget/**`, the first in path order kept), level
  entity configs by name (`BinOutput/LevelEntity/**`, the same rule), the
  global defaults; each part the pack lacks loads empty), `AbilityConfigs` from every
  `BinOutput/Ability/**` file (`"Default"` entries only; a name defined twice keeps its plain
  copy over 7.2's obfuscated one with a root `$type`, else the first in path order, two names
  sharing a hash fail), `ConfigAbility` with its name-sorted
  `ConfigModifier`s (state, `Actor_HpThresholdRatio`, `duration`, `properties` and
  `isLimitedProperties`, `ModifierElement`), `abilitySpecials` defaults and invoke `Sites`,
  `AbilityState`, `AbilityKey`, `key_hash` and `LocalId` (official `AbilityCommonLocalID`
  packing); `AbilityProps` from `AbilityPropExcelConfigData`, `FeatureTagGroups`, the damage
  recompute's `LevelSuppress`, `AttackAttenuations` and `ElementReactions`, the system value
  actions' `ElementCoeffs`, `state_resistances` and `special_overrides`, when the pack has them.
- `binout/ability/action.rs`: `ActionKind` and `MixinKind` (the kinds the server runs, `Other`
  for the rest), `ConfigTypeName`, `ConfigAction` (with `target`) and `ConfigMixin`, both with
  `predicates`, and their typed params (`HealHpParams` with 7.2's heal tag, `ReviveDeadParams`,
  `ElemBallParams` with `DropElemBallType` for
  `GenerateElemBall`, `SubfieldParams` for `DropSubfield`, the Stage 1 shield, energy, steer and HP debt mixin params, the attack and
  damage mixin params of `attack.rs`, `ServerBuffParams`, `ShareCdSkillStartParams`, `ClearShareCdParams`,
  `ModifySkillCdParams`, `ModifySkillCdByModifierCountParams`, the Snezhnaya frigid
  `ChangeFrigidParams` with `FrigidCostType` and `FrigidPriority`, `ResistFrigidParams`,
  `ChangePhlogistonParams` with `PhlogistonTarget`, `PickPhlogistonBallParams` (the ball gadget),
  `ChangeTagParams`, `LuaCallParams` with `LuaCallType`, `CreateGadgetParams` with
  `CampTargetType`, `SummonParams`, `KillServerGadgetParams`, `DropEquipPartsParams`,
  `EquipPartParams`, `UseItemParams`, `StateResistanceParams`, `RegionalPlayVarParams`,
  `CaptureTagsParams` (7.2's `CaptureAnimalByAvatar`), `CreateGadgetOnKillParams` and
  `FinishWatcherParams`).
- `binout/ability/attack.rs`: `AttackInfo` and `AttackProperty` (the attack a
  `DamageByAttackValue` or `TriggerAttackEvent` site deals, `ModifiedBy`), `BulletWane` and
  `DamageWane` (official `getDamagePercentageWaneRatio`), the `TriggerAttackTargetMapEvent` map
  by official `TargetType` code, `ModifyDamageParams`
  (`unread` on an unnamed key other than `BHKOMONNCEE`, read as 3.4's `elementTypeModifier`, or
  an `actor*` delta), `ClampDamageParams` with `DamageClampType`,
  `is_unnamed`.
- `binout/ability/dynamic.rs`: `DynamicFloat` (constant, override key or postfix expression of
  `Token`s and `Op`s) and its `eval`; a `%` string is the key after it, a numeric string a
  constant, as official `createNodeFromStr`.
- `binout/ability/non_action.rs`: `NON_ACTION_TYPES`, plan 045's 7.2 predicate and config family
  names without a `By` prefix, which `site.rs` never numbers.
- `binout/ability/predicate.rs`: `ConfigPredicate` with `PredicateKind` and `PredicateParams`
  (the 16 Stage 1 `By*` predicates, the four hit ones and 7.2's heal tag check, nested ones parsed), `ActionTarget`, `RelationalOperator`,
  `RelationType` and `HasShieldType`.
- `binout/ability/site.rs`: `Sites` by local id, 3.4 member order (`OBFUSCATED_MEMBERS` renames),
  then 7.2 keys; `AttackReviveEnergyMixin`'s `fireEffectActions` map is one list in key order.
- `binout/ability_group.rs`: `AbilityGroupTable`, every `BinOutput/AbilityGroup/**` group by
  name (a name in two files keeps the first in path order), `AbilityGroup` (target type and
  `targetAbilities`); a list file or a stray entry without `abilityGroupTargetType` is skipped,
  one with it that fails to parse is a `PackError::Entry`, read into
  `AvatarTables.ability_groups`.
- `binout/coop.rs`: `MainCoopConfig` and `CoopTempVar`, what official keeps of each listed main
  coop's `BinOutput/Coop/Coop<id>.json` (default and max confidence, the save points' end flags,
  the temp values); an absent file is a warning, read into `CoopTables.configs`.
- `binout/entity.rs`: `ConfigEntity` and `EntityAbility`, the `abilities` list of an avatar,
  monster or gadget config (with `lightWeightRemove`; 7.2's level entity `abilityName` by alias),
  its `combat.property` HP guards, its `combat.animEvents` attacks, a gadget pattern's
  `ConfigGadgetDamageByAttackValue` trigger actions (`damage_actions`),
  (`CombatProperty`), a monster's `combat.summon.summonTags` (`ConfigSummon`, `SummonTag`), its
  `move` type (`ConfigMove`), its `entityTags.initTags` (`ConfigEntityTags`) and a monster's
  `aibeta.friendliness` (`ConfigAiBeta`).
- `binout/gadget.rs`: `GadgetConfigs`, the `combat.property` block (`GadgetCombatProperty`: hp,
  attack, defense, lock HP, invincible, creator property, `level` and `LevelOption`) and the
  `equipment.attachTo` point (`attach_point`, a monster weapon's part), the `vehicle` block
  (`VehicleConfig`: `vehicleType` as `VehicleType` with its code, 3.4's or 7.2's for `Sorush`,
  `Natsaurus` and `ParamMove`, none for another name,
  `defaultLevel`, `serverBuffId`, the `stamina` block as `VehicleStamina`, whether it lists `seats`; none when `vehicleType` is `None`), the `misc.customGadgetNode.slotMap` slots (`custom_slots`), the `fishingZone` (`FishingZone`: `bornRadius`, `fleeRadius`) and
  `canRemoveByClient` (`can_remove_by_client`) of each
  `BinOutput/Gadget` config by name; an absent folder loads none, a name in two files keeps the
  first.
- `binout/global_combat.rs`: `DefaultAbilities`, `ConfigGlobalCombat.defaultAbilities` by the
  names the pack gives them (`monterEliteAbilityName` as spelt; `nonHumanoidMoveAbilities` `None`
  while the pack lacks it; `evaluateGlobalValueAbilities` also by its 7.2 key) and official's
  level element check; `ElementReactions`, its attack tag reaction and amplify tables;
  `EliteShieldTable`, the shield cost ratios per shield type and hit element.
- `binout/level_entity.rs`: `LevelEntity`, a level entity config's `avatarAbilities`,
  `abilities` and `teamAbilities` (7.2's obfuscated keys by alias).
- `binout/level_layout.rs`: `LevelLayout`, official `ConfigLevelLayout` from
  `BinOutput/Scene/LevelLayout/scene<N>_levelLayout.json` (`SceneTables::level_layouts`), and
  `area_level`, official `findLevelAreaConfig`'s level at a position.
- `binout/mod.rs`: `scene_of_file`, the scene of a `scene<N><suffix>` binout file name.
- `binout/quest.rs`: `SubQuestRow` (finish and fail conds and execs, rewind, mp block,
  `QuestShowType`, `subIdSet`) from
  `BinOutput/Quest/<main id>.json`, whose main fields are left to the excel, and its gain items
  (`gainItems`, zero id or count lines dropped), which the accept overlay fills only while the
  binout carries none.
- `binout/scene_npc_born.rs`: `NpcBornGroups`, the suites each group's born NPC entries list
  (`_groupId`, `suiteIdList`; entries without a group skipped) and every entry as an `NpcBorn`
  (NPC, room, position) from
  `BinOutput/Scene/SceneNpcBorn/scene<N>_npcborn.json`, read into `SceneTables::npc_born` when
  present.
- `binout/scene_point.rs`: `ScenePoints`, `ScenePoint` (area, `exploreRatio`, gadget, `unlocked`,
  `forbidSimpleUnlock`, a statue's `maxSpringVolume`, `isForbidAvatarRevive` and
  `isForbidAvatarAutoUseSpring`, an entrance's `dungeonIds`, `dungeonRandomList` and `dungeonRosterList`, an exit's `entryPointId`, a dungeon way or slip revive point's `groupIds`), `dungeon_entrances` (each dungeon of the entry an exit names, at that entry), `ScenePointKind` (`$type` with dungeon way and slip revive points,
  `Other` for the rest, `is_trans_point` for the official `SceneTransPoint` classes) and `TransPointType` (`type`) from
  `BinOutput/Scene/Point/scene<N>_point.json`, whose `ConfigFishpondScenePoint` local entities
  (`entities`) split off as `FishpondPoint`s into `SceneTables::fishpond_points`.
- `binout/scene_point_array.rs`: `ScenePointArrays`, `PointArray` and `PlatformPoint` (the
  fields official `initByPointArray` reads) from
  `BinOutput/Scene/PointArray/scene<N>_point_array.json`, read into `SceneTables` when present.
- `binout/scene_route.rs`: `SceneRoutes`, `SceneRoute`, `SceneRouteType`, `RotType`,
  `RotAngleType` and `RouteWaypoint` (the `ConfigRoute` fields official `PlatformRoute::init`
  reads, the `rotType` turns included) from every block file of
  `BinOutput/LevelDesign/Routes`, by the file's `sceneId` and `localId`; a route id twice in one
  scene fails, and the folder is read into `SceneTables` when present.
- `binout/talent.rs`: `OpenConfigTable`, the `BinOutput/Talent/**` open configs by name (a name in
  two files keeps the first in path order), `TalentMixin` (`AddAbility`, `ModifyAbility` with
  7.2's unnamed `Hexenzirkel` condition, `UnlockTalentParam`, `AddTalentExtraLevel`, `ModifySkillPoint`, `ModifySkillCD`, `Other` for the rest),
  `TalentArg` (`%n` params resolved as official `evaluateParam`) and `TalentType`, read into
  `AvatarTables.open_configs`.
- `binout/widget.rs`: `WidgetTables` for `Area::Widget`: `ConfigWidgetNew.json`'s `WidgetRow`s by
  material (`$type`, the legacy `ConfigWidget.json` `$type` of the same material, `cdGroup`,
  `WidgetOccupyTag`s, the kind fields, the detector and `cameraID` fields (the treasure map
  detector's `gadgetDuration` too), `captureTagArray`,
  `isEnterCodex`, the bonfire's and miracle ring's `combatDestroyDistance`, the ring's
  `createGadgetId`, the quick hit tree's `hitRadius`,
  `hitRadiusTolerance` and `hitNumLimit`, the light stone's level arrays, open levels and
  optional `quickUseCostEnergy`, the crystal toy's `energyCost` and raw `meterType`),
  `CdGroupRow`s and the `gadgetConfigMap`'s `WidgetGadgetRow`s by gadget, the lunch box revive
  and heal sets, `camera_scans` from `WidgetCameraScanExcelConfigData`, the fireworks rows by
  material and the launch rows, `WidgetBusinessType` and the `WidgetActiveExcelConfigData` rows as
  `WidgetActive` (`WidgetTables::active`, official `rewriteConfig`'s gallery, region pair, scene
  and city sets); any file absent loads empty.
- `binout/world_area.rs`: `WorldAreaShapes` (level 1 polygons by `areaID1`, a duplicate fails)
  and `AreaPolygon::contains` (official `isInSimplePolygon` on x and z, not the 0.001-tolerant
  strip test of official's area check) and `distance_xz` (to the nearest edge) from
  `BinOutput/Scene/WorldArea/scene<N>_worldArea.json`,
  read into `SceneTables` when present.
- `climate_area.rs`: `ClimateAreaTypes` from `Scripts/Scene/<N>/scene<N>_climate_areas.json`:
  each area's official `JsonClimateType` code by `area_id` and its `ClimateAreaShape` (polygon,
  heights and `transPoints` in file order), `json_climate_type_code`; an unknown name or an id
  twice fails.
- `climate_config.rs`: `ClimateConfig` from the optional `Server/ConfigClimate.json` (the 7.2
  client's `ConfigClimate`): meter length, threshold, damping, fade, per-type speeds, debuffs and
  area buffs by `JsonClimateType` code, read into `SceneTables::climate`; absent loads empty.
- `common_polygon.rs`: `CommonPolygons` from `Scripts/Scene/<N>/scene<N>_common_polygons.json`
  (official `ConfigCommonPolygon`: `CommonPolygon` with `PolygonKind` and its height border, and
  `contains`), read into `SceneTables::common_polygons`; `SceneOpenArea` from
  `scene<N>_open_area.json` (official `isInSceneOpenArea`), read into `SceneTables::open_areas`.
- `config.rs`: `ResourcesConfig`, the `[resources]` section with `path`, a directory or `.zip`.
- `environment_zone.rs`: `EnvironmentZones` from `Scripts/Scene/<N>/scene<N>_environment.json`
  (`EnvironmentZone` with `zone_bits`, the OR of `eventTypeList`, the animal zone's
  `env_type`, `animal_max_num` and `refresh_time_s`, and the random task zone's `level`,
  `task_type`, `task_ids` and possible points, and `random_quest_entrance_ids`), `find` (official
  `findConfigEnvironmentZone`), `position` (its file index), `retag_animal_areas` (an animal
  zone takes the 7.2 level-1 polygon around it, run by `area.rs` at load), `ZONE_AMBUSH_MONSTER`,
  `ZONE_ANIMAL`.
- `error.rs`: `PackError` (paths relative to the pack root, JSON line and column, `Zip`, `Entry`
  for a bad entry of a keyed file) and `LoadError`.
- `excel/ability.rs`: `StateResistanceRow` (`AbilityStateResistanceByIDExcelConfigData`, `None`
  padding dropped) and `SpecialOverrides` from `AbilityOverrideExcelConfigData` rows.
- `excel/ability_prop.rs`: `AbilityPropRow` and `AbilityProps` by `propName`, the
  `overallMin`/`overallMax` clamps of limited modifier properties (a repeated name fails the load,
  as official).
- `excel/abyss_war.rs`: `AbyssWarLevelRow` (`QuestAbyssWarLevelExcelConfigData`): the level id
  and its limit region (the 7.2 column `BCHJNHHBKMN`); the other 7.2 columns are not read.
- `excel/achievement.rs`: `AchievementRow`, `AchievementGoalRow` (goal 0 kept), `AnimalCodexRow`
  with `AnimalCodexCountType` and its official codes, and the weapon, material, quest, view, push
  tip, books and reliquary (set and rank) codex rows.
- `excel/activity.rs`: `NewActivityType` (3.4 codes, then `GcgPve`, `GcgPveInfinite`,
  `GcgPvePuzzle`, `GcgAutoBattleCard` and `LeyLineChallenge` at their 7.2 codes) and
  `NewActivityCondType` with their 3.4 codes,
  `NewActivityRow`, `ActivityCondRow` (the 7.2 scrambled `param` key read as an alias, the
  server columns written on from `server/activity_cond_server.rs`),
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
  `arena_challenges` and the `arena_challenge_previews`), every file optional.
- `excel/activity_sale.rs`: `ActivitySaleRow` (`NewActivitySaleExcelConfigData`),
  `NewActivitySaleType` and `WeaponUpgradeSale` (official `ActivityWeaponUpgradeSaleConfig`:
  the weapon and its upgrade exp ratio); a weapon upgrade row without both fails the load.
- `excel/activity_time_group.rs`: `ActivityTimeGroupRow` (`NewActivityTimeGroupExcelConfigData`:
  game hour window and groups); a window not of two hours in the day or a group in two rows fails
  the load.
- `excel/anecdote.rs`: `AnecdoteRow` (`AnecdoteExcelConfigData`, the id from the 7.2 column
  `EPKOBMEGGPJ`) and `AnecdoteAreaRow` (`AnecdoteAreaExcelConfigData`, `areaId`).
- `excel/aranara.rs`: 069's `AranaraCollectionRow` and `AranaraCollectionType` (its 3.4 code),
  reading `type` under the dump's scrambled key too.
- `excel/aster.rs`: 062's `AsterTables` (little stages and missions, mid refreshes and their
  camps, each camp's group and battle groups, the preview's stay time, special reward and its
  watchers, the stages as phases), `camp_of_group`, `phase_open_day`, the little stage chain,
  the stage and phase watchers, and `activity_watchers` (the missions of an activity's phases).
- `excel/avatar.rs`: Avatar, skill depot (`skill_slots`, official `initSkillDepot`'s slots), skill
  (with its cooldown columns, 7.2's scrambled `shareCDID` and `needStore`), curve, level exp, promote (with its cost and
  level caps), costume, glider (`AvatarFlycloakRow`, its id under a scrambled key), proud skill (with its life effect type and params, and `is_team_talent` from `proudSkillType` and `effectiveForTeam`), talent (with `addProps`), 7.2 trace
  level caps), costume, replace costume (`AvatarReplaceCostumeRow` by avatar), extra prop
  (`AvatarExtraPropRow` with `ExtraProp`, under its scrambled keys), glider (`AvatarFlycloakRow`, its id under a scrambled key), proud skill (with its life effect type and params), talent (with `addProps`), 7.2 trace
  effect and 7.2 weapon skin (`AvatarWeaponSkinRow` by `weaponSkinId`, its scrambled key read too) and 7.2 extra level (`AvatarExtraLevelRow` by `fromLevel`) rows; the trial avatar (client columns, then the seeded server loadout columns with `weapon`), trial template and trial reliquary rows;
  the friendship level, card and entry rows (`FetterLevelRow`, `FetterCardRow`, `FetterRow` with
  its `FetterCond` open and finish conds) and `ExpeditionRow` (open conds, rewards by hours);
  `QualityType`, `AvatarIdentityType`, `InherentProudSkillOpen`, `AddProp`, `CurveInfo`, `PropGrowCurve`.
- `excel/avatar_selection.rs`: `AvatarSelectionRow` (`NewActivityAvatarSelectionExcelConfigData`
  by schedule: cond, watchers, rewards, cost) and `is_free`, the 7.2 stand-in for
  `isNotConsumeItem`.
- `excel/bargain.rs`: `BargainRow`, the fields official `Bargain` reads; its deduction is read from
  one of 7.2's two scrambled keys, equal on every row.
- `excel/bartender.rs`: 062's `BartenderTables` (basic material counts and the official 3.4
  `sceneId`, affixes, formulas,
  orders with their scores, story tasks and their quest orders, the material ids, the challenge
  levels) and official's rewritten maps,
  built on first use: `formula_of` a mix, `default_fail_formula`, `meet_order`.
- `excel/beyond.rs`: `BeyondHandbookWatcherRow`, the Beyond handbook's watcher rows (073's owner),
  loaded as `ActivityTables::beyond_handbook_watchers`.
- `excel/bounce_conjuring.rs`: 062's `BounceConjuringTables` (chapter rows with their gallery,
  `openDay` and watchers; preview rows with the content stay), `chapter_of_gallery`, `stay_days`.
- `excel/buoyant_combat.rs`: 062's `BuoyantCombatTables` (activity rows with their level list,
  level rows with day and gallery), `levels_of` by day and `level_of_gallery`.
- `excel/char_amusement.rs`: 062's and 051's `CharAmusementTables` (level, stage and overall
  rows, the overall's dungeon and level pool server-only) and `level_of_gallery`.
- `excel/chess.rs`: 062's `ChessTables` (map with `buildGearLimit`, level with `expToNext` and
  the card columns, schedule with `expUpLimit`, preview with `punishTime`, 051's card rows with
  their effects and gear rows with their costs, bans, rotation, limit and level),
  `map_of_dungeon`, `max_level`, `max_day` and each level's `card_pools`, `curse_weights` and
  `quality_weights`.
- `excel/combat.rs`: `LevelSuppress` (`LevelSuppressExcelConfigData` by level difference),
  `AttackAttenuations` (`AttackAttenuationExcelConfigData` damage sequences by group) and
  `ElementCoeffs` (`ElementCoeffExcelConfigData` by level, `ElementCoeffRow::system_value`).
- `excel/coop.rs`: `MainCoopRow` (`mainQuestSeries`), `CoopChapterRow` (begin time, unlock
  cost, `CoopCond`s without padding), `CoopPointRow` (with its accept quest, post points and the
  server-only end quests and end coop, written on from `server/coop_point_end.rs`), `CoopRewardRow`, `CoopCondType`, `CoopPointType` and
  `CoopTables` with the main coop configs, the quests' coop points, `end_count`, `main_of_series`
  and the graph lookups (`chapter_points`, `start_point`, `is_edge`, `point_of_end_quest`,
  `point_of_accept_quest`, `quests_of_point`, `end_point`); `CoopCgRow` with `CoopCgType` and
  `chapter_cgs`, `point_cgs`.
- `excel/craft.rs`: The craft area's cook recipe, cook bonus, compound, compound boost, forge,
  forge update and combine rows; `CookFoodType`, `CookMethodType`, `CookBonusType`,
  `CompoundType`, `RecipeType`, and the pack's 3.4-seeded `ForgeUnlockMethod` and
  `CombineUnlockMethod` (`None` on a pack without the column); `ReliquaryDecomposeRow`, the
  strongbox recipe with the pack's 3.4-seeded `dropId` (0 on newer recipes).
- `excel/crystal_link.rs`: 062's `CrystalLinkTables` (level, difficulty by schedule and id, cond
  and effect buff rows with their group and ability names), `schedule_levels` and `difficulty`.
- `excel/daily_task.rs`: `DailyTaskRow` (quest tasks finish on one notify), `DailyTaskType`,
  `DailyFinishType`, `DailyTaskLevelRow`, `DailyTaskRewardRow`, `CityTaskOpenRow` (its scrambled
  backup list) and `DailyTaskTables` with official `findTaskReward` (and `reward_drop`, its band
  walk over one reward row), `findScoreConfig` and `findGroupReviseLevel`, plus the encounter
  point `attendance` config and the common pool's `pool` rows.
- `excel/delivery.rs`: 062's `DeliveryTables` (`ActivityDeliveryExcelConfigData`, the daily rows
  with each delivery quest's parent quest, failing watchers, talk step and start step, the delivery watcher
  rows), `day` and `days_of`, and `quests_failed_by` (official
  `daily_delivery_watcher_quest_map` over the day's quests).
- `excel/dungeon.rs`: `DungeonChallengeRow`, its type and record type names and the 3.4 settle
  (seeded by the pack) and hide flags; `DungeonRow` (type, involve, pass cond, revive, countdowns, statue,
  `isDynamicLevel`, day enter count, enter cost, first pass reward, serial, the scrambled
  `forbid_mp_type`, the `levelConfigMap` weights, `is_story` for the
  plot, quest and big world mirror types), `DungeonEntryRow`
  (the entrance point, its type, a trial entry's weekly boss dungeons, the handbook flag and the
  explore conditions, `DungeonEntryCond`, with their `condComb`, and the unlock `rewardDataId`),
  `DungeonLevelEntityRow` (`DungeonLevelEntityConfigData`, a level config id's config names),
  `DungeonPassRow` with its padded `DungeonPassCond`s, `DungeonSerialRow` (boss chest claims and
  resin), `DailyDungeonRow` (a daily domain's dungeons by weekday, 7.2's Saturday read from
  `CHGDPBMNDEF`), `DungeonRosterRow` (rotating pools from `openTimeStr` every `cycleTime`
  minutes) and `DungeonElementChallengeRow` (an element trial dungeon, its id alone).
- `excel/echo_shell.rs`: 062's `EchoShellTables` (`EchoShellExcelConfigData` with its related
  dungeon, `EchoShellType` and reminders, the rewards by shell count, the summer time dungeons with their scrambled chest and
  shell totals) and `is_related_dungeon`.
- `excel/effigy.rs`: 062's `EffigyTables` (challenge with its first pass reward, difficulty, limiting condition, V2 level
  (with its normal galleries' skills), V2 difficulty (key 0 kept, the scrambled T use limit), V2
  skill and V2 overall (the scrambled T skill value key) rows, the highest V2 difficulty the
  largest row id, a V2 level by either dungeon) and `SlabTables` (loop
  dungeon, loop difficulty, loop condition, camp (with its stage and round), one-off dungeon,
  chapter, preview (reward gadget, stay time), loop dungeon preview, buff (quality, ability
  group name), buff energy band, buff cost and loop dungeon score reward rows; `buff_energy` and
  `buff_cost`),
  with official's difficulty, level and camp lookups; `ChallengeDifficulty` (3.4 codes from either prefix),
  `EffigyConditionType`, `SlabConditionType`.
- `excel/electrohercules.rs`: 062's `ElectroherculesTables` (stage rows with their levels, level
  rows with gallery and difficulty) and `level_of` a stage and difficulty.
- `excel/exploration.rs`: 069's rows: `BlossomRefreshRow` (`refreshTime` as seconds,
  `BlossomRefreshCond`s without padding, `BlossomRefreshType` with its 3.4 code and table name,
  `BlossomRewardType`), `BlossomCampRow`, `BlossomOpenRow`, `BlossomSectionOrderRow`,
  `BlossomChestRow` (resin under `FLMNDHDGGPC`, its refresh type, and a chest gadget left 0
  until 7.2's key is verified), `ReviseLevelGrowRow`,
  `CityLevelupRow` (`WorldAreaAction`s without padding),
  `OfferingLevelRow` (`OfferingActionType`), `OfferingVersionRow`, `OfferingOpenStateRow`
  (`OfferingMaxLevelLimit`), `OfferingPariRow` (the radius under its `hintRedius` key, read as the
  optional `ExplorationTables::offering_paris`), `MichiaeAntiErosionRow` and
  `MichiaeErosionAreaRow` (level 0 kept, with their `b1` to `b3` and `a1` to `a3` terms),
  `ExploreAreaTotalRow` (with `reputationRatio`),
  `ExploreMaterialRow` (an item's domain explore exp), `DungeonMapAreaRow`,
  `ReputationCityRow`, `ReputationLevelRow` (request counts under their scrambled keys too),
  `ReputationRequestRow`, `ReputationExploreRow`, `ReputationQuestRow`,
  `ReputationEntranceRow` (`ReputationEntrance`, `EntranceCond` without padding),
  `InvestigationRow`, `InvestigationTargetRow` (a watcher `TriggerConfig`) and
  `InvestigationMonsterRow` (`MapMarkCreateType`, `MapMarkCreateCondition`, `MonsterCategory`
  with its 3.4 code), `DeathRegionLevelRow` (level 0 kept, the scrambled 7.2 keys).
- `excel/feature_tag.rs`: `FeatureTagGroupRow` and `FeatureTagGroups`, tag ids by
  `featureTagGroupID` with the zero padding dropped.
- `excel/fireworks.rs`: `FireworksRow` (`reformParamList` as `FireworksReformRow`s, `params`
  without the `None` padding) and `FireworksLaunchRow` (`adjustRange`; the dump spells the
  interval kinds `INTEVAL`), read into `WidgetTables`.
- `excel/fish.rs`: 048's and 069's fishing rows, read into `GadgetTables` (`fish_pools`,
  `fish`, `fish_stocks`, `fish_baits`, every file optional): `FishPoolRow` with `FishStockLimit`,
  `FishRow` (`is_furniture`), `FishStockRow`, `FishStockType` (`code`, official 3.4's values) and
  `FishBaitRow` with `feature_for` (official `findFishBaitFeature`); the optional
  `Server/FishDrop.json` loads beside them as `fish_drops` (`server/fish_drop.rs`).
- `excel/fleur_fair.rs`: `FleurFairDungeonRow`, the sections of a fleur fair activity (dungeon,
  open day, watchers, initial energy and its limit), with official's two server columns when a pack carries them
  (`galleryWeights` per room, `abilityGroups` per energy grade); pools that do not match the
  grades fail the load. `FleurFairChapterRow`, `FleurFairMiniGameRow` (a balloon or fall
  minigame's `configId` is its gallery, a music one's its music), `FleurFairPreviewRow` (the stay
  in days), `MusicGameBasicRow` (a music level and its score levels) and `MusicInfoRow` (a
  music's levels in order and their watchers).
- `excel/fungus_fighter.rs`: 062's `FungusTables` (fungus with its names, camp with its quest task, cultivate
  with its min step and quest task, base, training dungeon (with its final score terms) and plot dungeon
  rows, every file optional) and
  `by_capture_monster`.
- `excel/gacha.rs`: 063's `Server/Gacha*` overlay rows in the official 3.4 config shape:
  `GachaBannerRow` (`GachaScheduleConfig` with no window, the beginner's `GachaNewbieCost`, an
  optional permanent schedule id), `GachaPoolRow` (with `flashCardProb`), `GachaProbRuleRow` of
  per item type `GachaProbRow`s with the optional Capturing Radiance `GachaRadianceRow`,
  `GachaRuleRow` (`GuaranteeKind`, `GuaranteeReset`, `GachaRuleWeight`), `GachaWishRow`,
  `GachaTokenDropRow`, the excel's `GachaRestrictRow` (the general limit by type code), and the
  3.4 `GachaType`, `GachaItemParentType`, `GachaItemType` codes.
- `excel/gacha_activity.rs`: 062's `GachaActivityTables` (the base row, 7.2's scrambled names
  placed by value, robots, stages and the optional server-only `Server/ActivityGachaTarget.json`
  targets) and `target_info`, official `getTargetInfo`.
- `excel/gadget.rs`: `GadgetRow` (type name, vision level, `jsonName`, `hasMove`, `chainId`),
  `GatherRow` keyed by `pointType` (point location, area, `GatherSaveType`), `GadgetInteractRow`
  with `InteractAction` and `InteractCond`, padding dropped, `GadgetPropRow` (base hp, attack,
  defense and their curves), `GadgetCurveRow` by level with `GadgetCurveInfo`, `GadgetChainRow` by
  chain id (with its `buffList`), and `GatherBundleRow` with its `GatherBundlePoint`s (a home tree's
  base gadget and point offsets, padding points kept so indexes match official), `TreeDropRow`
  keyed by the tree type code `TREE_TYPES` gives each 7.2 `TreeType` name, and `VehicleRow` (a
  vehicle gadget's feature tag group).
- `excel/gallery.rs`: `GalleryRow` (`GalleryExcelConfigData`: type name, scene, control group,
  its groups and their revise level flag, client interrupt, duration, single prepare, revive point, `param`, the four ability group
  lists, the co-op prepare flag and `mpPrepareTime`); named fields only.
- `excel/gcg.rs`: `GcgTables`, `Area::Gcg` in `ResourcePack` (its `load` also runs alone): the
  card game's character, card, skill, deck, rule, reaction, game and cost rows and the optional
  target choice rows (`GcgChooseRow`, `GCGChooseExcelConfigData`, padding dropped) (076) and the deck
  cosmetic, storage, reward, challenge, level family, level, level lock, proficiency and match
  rows (074; a match row's optional `aiGameId` and `aiProfilePictrueList`, an id-only row for
  each festival match the table lacks, agent), the optional arena schedule and value rows
  (`GcgArenaScheduleRow` with its wall clock times, `GcgArenaValueRow` with the run limits
  through their scrambled 7.2 keys, a row without them failing the load), the optional PvE
  activity challenge rows
  (`GcgPveChallengeRow`, `ActivityGCGPVEExcelConfigData`: schedule, level game ids with their
  base scores and the scrambled affix lists) and affixes (`GcgPveAffixRow`: type, param and score,
  `ActivityGCGPVEAffixExcelConfigData`), the optional Endless Swarm and puzzle stages
  (`GcgPveStageRow`, schedule and game through its scrambled 7.2 key) and Endless Swarm monster
  scores (`GcgPveInfiniteScoreRow`), the optional reward watchers of the three PvE kinds
  (`GcgPveRewardRow`: challenge or stage and watcher), the optional Heated Battle Mode rows (`GcgFestivalRow`,
  `ActivityGCGFestivalExcelConfigData`, by schedule id; `GcgFestivalMode` also on game rows with
  `is_ignore_dice_phase` and `GcgInitHand`, the first turn, unknown values random), the
  optional tutorial level groups (`GcgGameGroupRow`, `GCGGameGroupExcelConfigData`, levels in
  play order), the optional pick groups (`GcgPickGroupRow`,
  `GCGPickGroupExcelConfigData`: character, action cards and weight through their scrambled 7.2
  keys), the optional deck cards (`GcgDeckCardRow`, `GCGDeckCardExcelConfigData`: a talent's
  character) and journey pick stages (`GcgPickStageRow`,
  `ActivityJourneyGCGPickStageExcelConfigData`: levels and the eight-group list through its
  scrambled 7.2 key), padding
  dropped, the rule's hand sizes through their scrambled 7.2 keys; the weekly
  guest, week refresh (`week_refresh`, official `getWeekRefreshExcelConfig`), tavern seating,
  scene point and tavern regular rows, the refresh and seating keys through their scrambled 7.2
  keys, and
  `GcgWeekLevelRow::level_at` (official `getWeekNpcLevelId`); `GcgLimits` from the
  `CONST_VALUE_GCG_*` limits; the optional card copy limits (`card_limits`) and AI rows (`deck_ais`,
  `card_ais`, `rule_ais`); `level_ids`; the raw `Server/Gcg/Skill/*.json` scripts and
  `Server/Gcg/Ai/*.xml` trees (`ai_trees`) and the
  `Gcg_DeclaredValueSet` files as `GcgDeclaredValue`, the scrambled 7.2 numeric kinds by alias
  (none without their folder).
- `excel/gear.rs`: 062's `GearTables` (gear levels with their gears and open day, the jigsaw
  picture's quest state trigger and the gear ids, every file optional; 7.2's scrambled names
  placed by value), `gear_count` and `quest_state_trigger_id`.
- `excel/giving.rs`: `GivingRow` (`GivingMethod`, `GivingType`, exact items without padding,
  groups, the scrambled `isReset`), `GivingGroupRow`, and `GivingTables` holding both.
- `excel/graven_innocence.rs`: 062's Graven Innocence rows: `GravenInnocenceCampStageRow` (its
  levels in play order), `GravenInnocenceCampLevelRow` (challenge index, bundle),
  `GravenInnocenceRaceLevelRow`, `GravenInnocencePhotoStageRow`, `GravenInnocenceCarveStageRow`,
  `GravenInnocenceRow` (with official 3.4's `photoGroupVarName`) and
  `GravenInnocencePhotoObjectRow` (a photo object's bundle).
- `excel/group_link.rs`: 069's `GroupLinksBundleRow` (`GroupLinkRewardType`, the server-only
  `isDefaultActivate` false unless `server/group_link_default.rs` sets it) and
  `GroupLinksBundleRewardRow` (`dropID`).
- `excel/h5_activity.rs`: 062's `H5ActivityTables` (`ActivityTables::h5`): `H5ActivityRow` with
  its watcher ids, `H5ActivityWatcherRow`, `H5ActivityCond`, and `H5ActivityScheduleRow` from the
  optional `Server/H5ActivitySchedule.json`, and `RedPointConfigRow` from the optional
  `Server/RedPointConfig.json`, all checked as official 3.4 loads them.
- `excel/hide_and_seek.rs`: 062's and 051's `HideAndSeekTables` (map, skill and basic rows,
  the 7.2 v4 skill rows, `HideAndSeekCamp`, `HideAndSeekSlot`, the server-only gallery index, a
  map's `MatchCond`s of `MatchLimit` and an activity's map list),
  `basic_of_activity`, `default_skill` (official `getDefaultSkillConfigId`) and
  `v4_default_skill`.
- `excel/holy_soil.rs`: `HolySoilRegionRow` (`HolySoilMapRegionExcelConfigData`): a region and its
  scrambled starts-enabled flag.
- `excel/home.rs`: `HomeTables` for `Area::Home`: module, level, area comfort, furniture (surface
  and special furniture type, room scene, arrange limit), companion, animal, plant (padding dropped, each gather's `bundle_id`), farm field, limited
  shop and least shop rows, and the `BinOutput/HomeworldDefaultSave` arrangements by scene; the
  level row's reward, store caps and craft slot count, comfort levels, furniture types, furniture
  make, event (`HomeEventType`), wood (`WoodMaterial` triples, the exchange limit from
  `server/home_wood.rs`) and blueprint slot rows for 075; furniture gadget
  ids, `CustomSlotRow` (the 7.2 part list names swapped back) and `CustomConfigRow` for custom
  furniture; the furniture `jsonName`, `groupRecordType`, `furniture_groups`
  (`server/home_group.rs`) and `block_centers` (`server/home_auto_gen.rs`);
  `RaiseFishRow` (the 7.2 pond types and the fish types each takes, obfuscated keys) and
  `FishpondConfig`, each pond's `maxFishCount` and `fishBornPosList` (`HomeCommonPos`, the 7.2
  position named `eulerAngles`) from the optional `BinOutput/HomeFurniture/Fishpond/Fishpond.json`
  (pack format 2.11); `FishtankConfig`, each tank's `maxFishCount`, `waterHeight`, `fishScale`,
  `initialPose` and `fishBornPosMap` (born points by level) from the optional
  `BinOutput/HomeFurniture/Fishtank/Fishtank.json`; `transfer_offsets`, each `TeleportPoint`
  piece's `TransferOffset` (offset and yaw) from `HomeWorldExtraFurnitureExcelConfigData`
  (official `rewriteExtraExcelConfig`);
  `HomeBgmRow`, the realm music ids, their default unlock and their room and exterior flags;
  `HomeServerGadgetRow` (scrambled 7.2 keys) and `FurnitureSuiteRow`.
- `excel/hunting.rs`: 069's bounty rows: `HuntingRefreshRow`, `HuntingMonsterRow` (with its `routeId`,
  `HuntingRefreshCond`, `HuntingRefreshCondType` and `HuntingFinishType`), `HuntingRegionRow`,
  `HuntingGroupRow`, the clue spawns' `HuntingClueMonsterRow` and `HuntingClueGatherRow`, and
  their `HuntingDifficulty` (with its 3.4 code), `HuntingPointType` and `HuntingPosType`.
- `excel/inference.rs`: `InferencePageRow`, `InferenceWordRow` (with its `InferenceAction`s and
  the 7.2 associate list), `InferenceConclusionRow`, and `InferenceTables` with official's page,
  word, conclusion and parent lookups.
- `excel/irodori.rs`: 062's `IrodoriPoetryTables` (poetry theme rows with their scan configs,
  line rows with the quest var a filled line writes), `lists_index` and `inspiration` (official
  3.4's values where the 7.2 pack lacks the columns).
- `excel/irodori_chess.rs`: 051's `IrodoriChessTables` (map rows with their dungeon, initial
  building points, entrance and exit points, card pool and card point cap, level rows with the
  normal and hard map, the hard map's unlock score and `open_day` (the level id where 7.2 strips
  `openDays`, as official 3.4), the maps' gear limits and gear rows with their level and rotation
  (7.2 strips `allGearLimits` and the gears' costs, left unset), card rows with their cost and
  the effects on the towers),
  `map_of_dungeon`,
  `map_of_level` and `is_tower_gadget`.
- `excel/item.rs`: `ConstValues` (`ConstValueExcelConfigData` by name, slot parsing),
  `SpeedLimits`, `MaterialRow` (item type, stack limit, `globalItemLimit`, use on gain, drop gadget, `isSplitDrop`,
  `MaterialType` with its 3.4 or 7.2 client code, `rankLevel`, `autoEnterBag` (`None` on a pack without the column), `ItemUse` with `ItemUseOp` (`GainFlycloak`, `MakeGadget`, `AddDungeonCondTime` and `AddAvatarExtraProperty` among them), padding uses dropped, max use
  count, `ItemUseTarget`, use level, cooldown group and time, satiation params, `DestroyRule`
  and return lists),
  `ReliquaryRow` (main and append depots, `appendPropNum`, drop gadget, equip type, rank, set,
  max level, food exp, sub stat levels, `DestroyRule` and return lists),
  `ReliquaryLevelRow` keyed by rank and level, `ReliquarySetRow` (with the 3.4-seeded
  `guaranteeDepotId`), `EquipAffixRow` keyed by
  `affixId`, `FurnitureRow` (stack limit, `SpecialFurnitureType`), `ReliquaryMainPropRow`,
  `ReliquaryAffixRow` and `ReliquaryPowerupRow` with the overlay weights, `BuffRow`
  (`BuffExcelConfigData`: `ServerBuffType`, time, group, persistent, leave scene,
  `BuffStackType`), `ShareCdRow` (`ShareCDExcelConfigData`: `CoolDown` list, `maxChargeNum`,
  `isUseRealTime` under its 7.2 key).
- `excel/ley_line.rs`: 083's `LeyLineTables`: `LeyLineScheduleRow` (the obfuscated window,
  dungeon list and outbreak days), `LeyLineLevelRow` (the obfuscated difficulty and bosses,
  `reviseLevel`), `LeyLineDungeonRow`, `LeyLineDifficultyRow` (the obfuscated dungeon of
  difficulties 1 to 3, the unlock threshold and the exclusive-character and artifact-claim
  flags), `LeyLineReliquaryRow` (an artifact domain's id and dungeon), `LeyLineConstRow` (the
  artifact claim's level), and the three
  `Server/LeyLine*` overlays of `server/ley_line.rs`.
- `excel/mail.rs`: `MailRow` (`MailExcelConfigData`: a template's `rewardId`, `expireDays` and `isStar`),
  `BirthdayMailRow` (`BirthdayMailExcelConfigData`, optional) and `effective_birthday_mail`.
- `excel/matching.rs`: `MatchRow` (`MatchExcelConfigData`: the general team's player counts by
  their 3.4 names, the 7.2 scrambled keys as aliases, `confirmTime` and `matchSubType`),
  `MpPlayMatchRow` (`minPlayers`, `maxPlayers`, `isMatchNecessary` under its guessed 7.2 key,
  `playType` as official's `MpPlayType` code), `MpPlayGroupRow` (a scene play entry: activate and
  open groups, the born, reborn, safe and reward points under their 7.2 keys in 3.4's column
  order, the area, the Crucible page's target, prepare times, costs and one `MpPlayReward` per
  world level; `holds_group`, `notify_groups`, `reward_for`, `target`; `abilityGroupList`),
  `MpPlayAbilityGroupRow` (an ability group row's index, its server-only `abilityGroupName` and
  avatar, 0 for all), `MpPlayWatcherRow`
  (`MpPlayWatcherConfigData`: the play, trigger, target, `priority` and `isDisuse`),
  `MpPlayScoreRow` keyed by play type code,
  `MatchPunishRow` keyed by force quit count,
  `MatchNewRuleRow` (a dungeon sub type's new player rule, the 3.4 names with the 7.2 keys as
  aliases), and `DraftRow`
  with `execSubType`, the twice confirm flag under its guessed 7.2 key and its `DraftPosition`s
  (padding dropped).
- `excel/miracle_ring.rs`: `MiracleRingRow` (`MiracleRingExcelConfigData`: an item's
  `miracleValue` and its real `MiracleTag`s), `MiracleRingDropRow` (a tag's drop, slot 0) and
  `MiracleTag` with its 3.4 code, read into `ItemTables` when present.
- `excel/mod.rs`: `warn_unknown`, one warning per file and enum field holding `Unknown` values;
  `item_counts`, an `[{id, count}]` column without its padding.
- `excel/monster.rs`: `MonsterRow` with `HpDrop` (padding dropped), `controller` (the trimmed
  `serverScript`), `mp_prop_id`, `security_level` and
  `flat_props` (official base prop map order), `MonsterCurveRow`,
  `MonsterDescribeRow`, `MonsterSpecialNameRow` keyed by lab, `AnimalDescribeRow`, `MonsterAffixRow` (with `preAdd`), `EntityMultiPlayerRow` (`EntityMultiPlayerExcelConfigData`, every `mpPropID`) with `MultiPlayerProp`,
  `EnvAnimalGatherRow` keyed by `AnimalEntity` and id, `EnvAnimalWeightRow` with
  `EnvAnimalWeight`; the monster and gather rows keep `exclude_weathers` raw; `CaptureRow` with
  `CaptureTag` (the obfuscated 7.2 spelling read as aliases; each tag's `dropID` and trifle
  `itemID`); `CaptureTagsRow` (`MonsterTables::capture_tag_configs`, keyed by the obfuscated tag
  id: the limit type a tag's drop and trifle land under, by its 3.4 name);
  `MonsterRelationshipRow` and `MonsterDropTagLimits` (official
  `drop_tag_item_limit_type_map_`: a monster drop tag's limit type by its rarity, the overload
  tags' too); `MonsterRelOverloadRow`, `PolyMonsterDrop` and `MonsterPolyDrops` (the poly drop
  types' tag by a listened ability value, official `getOverloadMonsterDropTag`).
- `excel/multistage.rs`: `MultistageRow`, a multistage play type (scrambled 7.2 key) and whether
  its main group may unload.
- `excel/npc.rs`: `NpcRow` with its `firstMetId` and `isDaily`, `NpcFirstMetRow` and
  `check_first_mets`.
- `excel/op_activity.rs`: `OpActivityTables` (`ActivityTables::op`): sign-in cond and day rows,
  `OpActivityRow`, `BonusActivityRow` (conds, watcher and rewards), and the sign-in, op activity and bonus activity schedule
  overlays checked as official `rewriteDb*Config` and `checkDb*Config`, rows ended at load
  dropped (062); a bonus window ending at its begin loads, one naming an unknown id only warns.
- `excel/personal_line.rs`: `PersonalLineRow`, the chapter, pre quests, start quest and start time.
- `excel/photo.rs`: 062's `PhotoTables` (`ActivityPhotographPosExcelConfigData`: each photo
  position's bundle, open day and watcher).
- `excel/player.rs`: `PlayerLevelRow`, `OpenStateRow` with `OpenStateCond` and `OpenStateCondType`,
  `LevelLockRow`, `ProfilePictureRow` with `ProfilePictureUnlockType` (the 7.2 obfuscated
  `FBFBNKHLFAO` read through an alias), `OverflowTransformRow`, `AvatarHeroEntityRow`.
- `excel/quest.rs`: `MainQuestRow` (from `MainQuestExcelConfigData`, which carries the single
  `activeMode` the 7.2 binout omits, `res_id`, and the server-only `video_key` and `aes_key`),
  `ChapterRow` (with the pre-open `activity_id` and `in_activity_need_player_level`),
  `QuestResCollectionRow` (`QuestResCollectionExcelConfigData`, its id), `TribalChapterRow` (a Tribal Chronicles row
  and its quest chapter), `QuestGlobalVarRow` (`groups`, the scrambled 7.2 `HHPODGKCNCF`), `QuestCond` (at least five params, a blank one 0,
  as official's loader),
  `QuestContent` (`target`, the scrambled 7.2 `param_str`), `QuestExec`, `MainQuestType`,
  `PlayMode`, and `LogicType` with `eval`, official `evaluateLogicComb`.
- `excel/quest_check.rs`: `QuestCheckRow` and `QuestCheckBonusRow` (the 7.2 quest checks and
  their bonuses, scrambled columns read as target, faces and points), `QuestCheckBonusCond` and
  `CheckBonusCondType` (the 7.2 client's global var bonus conds; typeless padding dropped).
- `excel/quest_place.rs`: `QuestPlaceRow` (`QuestPlaceConfigData`): a place and the steps it
  lists, through their scrambled 7.2 keys; a row without the list lists none.
- `excel/quest_type.rs`: `QuestCondType`, `QuestContentType` and `QuestExecType`, every 7.2 name
  with its client code, plus official 3.4's `OPEN_BORED`; `TypeName`, a known variant or the raw
  string.
- `excel/rand_task.rs`: `RandTaskRow`, `RandTaskRewardRow`, `RandTaskLevelRow` and
  `RandTaskTables` with official `findDropId`, `findGroupReviseLevel` (`revise_level`) and
  `genRandTaskIdByContentType` (`task_of_content`).
- `excel/random_quest.rs`: 058's `RandomEntranceRow` (`RandomQuestEntranceExcelConfigData`, one
  row per template of an entrance) with `RandomQuestFilter` and `RandomQuestFilterType`, and the
  template rows: `RandomQuestRow` (`RandomQuestExcelConfigData`, params kept as text, with
  `RandomQuestCond` and `RandomQuestContent`, `exclusive_npc_priority`, and the
  `exclusive_npc_list` and `shared_npc_list` text, read from text or an id list), `RandomTemplateRow` with `RandomQuestElem`, and
  `RandomElemRow` with `QuestElemSample` (`RandomQuestElemPoolExcelConfigData`).
- `excel/ranked_match.rs`: 062's `RankedMatchTables` (`RankedMatchLevelRow`, each level's gallery,
  from the four `ActivityRankedMatch*LevelExcelConfigData` tables) and `level_of_gallery`, the play
  key and level the watcher rows name.
- `excel/region_search.rs`: 069's `RegionSearchRow` (search group, revise level, ability group),
  `RegionSearchCondRow` (regions, conds and their logic, reward, total progress) and
  `RegionSearchRegionRow` (oneoff and recycle groups, the recycle rule, center and radius), all
  three files optional.
- `excel/rename.rs`: 056's `AvatarRenameRow` (rename id, avatar, quest, item, pre-quest, and the
  server-only audit fail, reset and IP reset mails when the pack seeds them) and
  `AvatarInappropriateNameRow` (the renames a name is refused for), under their 7.2 scrambled keys.
- `excel/reunion.rs`: 084's `ReunionTables`: the official 3.4 Stellar Reunion tables the 7.2
  client ships (`ReunionScheduleRow`, `ReunionSignInRow` keyed by group and day,
  `ReunionMissionRow`, `ReunionWatcherRow`, `ReunionPrivilegeRow` with its obfuscated daily
  count) and the V2 schedule and watcher tables (`ReunionV2ScheduleRow`, `ReunionV2WatcherRow`,
  both with the scrambled watcher group, the schedule also with the gift groups and locales),
  the Reunion Gifts tasks and breakpoints (`ReunionV2GiftWatcherRow`, `ReunionV2GiftRewardRow`)
  and the V2 page's area, quest and Beyond rows (`ReunionV2PageRow`) and roles
  (`ReunionV2RoleRow`), every file optional.
- `excel/reward.rs`: `RewardRow`, `RewardExcelConfigData`'s item list without its padding, with
  the exp and currency columns (`playerExp`, `scoin`, `hcoin` and the rest) folded in as items.
- `excel/rogue_diary.rs`: 062's `RogueDiaryTables` (dungeons with their groups and rounds, round
  rooms and room pools on their 7.2 obfuscated keys, rooms with their tides and challenge, card
  weights, coin costs, buff rows with the server-only `abilityGroup`, preview scenes, the optional
  server-only `Server/RogueDiaryCardPool.json`) and official's navigation: `next_round_and_room`,
  `is_dungeon_final_room`, `is_round_final_room`, `pre_round_count`, `depot_cards`,
  `sr_count_weights`, `resource_cost` and `hp_correction`.
- `excel/roguelike.rs`: 062's `RoguelikeTables` (rogue stage with its run columns, roguelike rune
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
- `excel/role_combat.rs`: 082's `RoleCombatScheduleRow` (begin, the obfuscated end time and
  difficulty ids, cast config), `RoleCombatAvatarConfigRow` (the guests' trial ids),
  `RoleCombatLevelRow` (an act level's three obfuscated target id lists) and
  `RoleCombatExtraLevelTargetRow` (a target's type, text params and own coin).
- `excel/routine.rs`: 069's `RoutineTypeRow` (its two counts under scrambled keys too),
  `RoutineType` with its 3.4 code, `RoutineDetailRow` and its finish content.
- `excel/salesman.rs`: 062's `SalesmanTables` (`ActivitySalesmanExcelConfigData` by schedule
  with its daily ids, normal rewards and special reward with `day_count`, the daily costs) and
  `daily`.
- `excel/salvage.rs`: 062's `SalvageTables`: Lantern Rite salvage stage rows (the scrambled
  challenge list read as an alias) and challenge rows, `SalvagePlayType` with its 3.4 code.
- `excel/scene.rs`: `SceneRow` with type, subtype, `isAllowMapMarkPoint`, `isDeleteMapMarkPoint`,
  `levelEntityConfig`, `safePoint`,
  `specifiedAvatarList`, `maxSpecifiedAvatarNum`, `mpType` (`SceneMpType`) and
  `is_transient_dungeon`, `WorldAreaRow` (with the 7.2 team and avatar ability group lists,
  `towerPointId` and `terrainType`), `WorldAreaType`, `AreaTerrainType`, `WorldRow`
  (`WorldExcelConfigData`), `CityRow` (`CityConfigData`), `TransPointRewardRow`
  (`TransPointRewardConfigData`, keyed by scene and point, with its groups and unlock areas),
  `MapAreaRow` and `MapAreaState`, the 7.2 `MapLayerRow` (its floor), `MapLayerFloorRow` (its group)
  and `MapLayerGroupRow` (its area list),
  `TeamResonanceRow` with `min_counts` and `TeamResonanceCond`, `HexenzirkelTopicRow` keyed by
  avatar id,
  `SceneTagRow` with `isSkipLoading` and `SceneTagCond`, `LevelTagRow`, `LevelTagGroupsRow` and
  `LevelTagGroup` (7.2's obfuscated keys through serde aliases), `TriggerRow`, `WeatherRow` keyed by `areaID` (with
  `maxHeightStr` as `max_height` and its `templateName`), `WeatherTemplateRow` with `probs`, `WorldLevelRow` keyed by world level, `RefreshPolicyRow`
  and `RefreshType` with `next_refresh` (official `getNextRefreshTimeAndRefreshInterval`).
- `excel/scenery.rs`: `SubSceneryRow` (`QuestSubSceneryExcelConfigData`): the scrambled id and
  primary scenery columns; the group and suite column is not read.
- `excel/server_message.rs`: `ServerMessageRow` with the seeded 3.4 `luaKeys`, `ServerMessages`
  (official `key_to_message_map`, a key on two rows fails), read into
  `SceneTables::server_messages`; absent loads empty.
- `excel/shop.rs`: `ShopTables` (`Area::Shop`): `ShopRow` keyed by shop type code (official
  `ShopType` and shop open state names to codes, unknown names dropped; the city reputation
  discount), `ShopGoodsRow` with its optional window, the trust rank precondition, the pick-one
  group and its `LimitStrategy` list (scrambled `limit_num` by alias), `ShopSpecialKeysRow` (the
  scrambled single buy limit by alias), `ShopmallEntranceRow` (the mall tabs),
  `ShopmallRecommendRow` with its `RecommendCond`s (the recommend tab, scrambled param by alias),
  `ShopRotateRow` with
  `rotate_list`, the battle pass schedule (its scrambled cycle point cap and extra product
  points by alias, the extra reward, the server-only `reward_plan` from
  `server/reward_plan.rs`), level (level 0 kept, the scrambled reward plan band), mission and
  3.4-named reward rows, the product id (`product_id`, and `config_id` back from a product id),
  mcoin rows (their scrambled base and first-purchase amounts by alias), card rows, and the
  battle pass play rows (`ProductPlayType` with official's request codes and 7.2's two discount
  types, `battle_pass_products`, `play_product`), and the activity shop rows:
  `ActivityShopOverallRow` (a schedule's shop type code and sheets) and `ActivityShopSheetRow`
  with `open_day` (official `rewriteSheetConfig`) and `is_ahead_preview`.
- `excel/snezhnaya_train.rs`: 045's `SnezhnayaTrainTables` (`GadgetTables::snezhnaya_trains`,
  each optional): the overall row's player train gadget (`player_train`), the station train
  tracks (`track_of` by scene and gadget), the track curves' route ids (`route_lines`) and the
  7.2 client's train curves (`BinOutput/LevelDesign/SnezhnayaTrainCurves.json`, `path_in`; a
  repeated id warns and keeps the first row).
- `excel/spice.rs`: 062's `SpiceTables` (`ActivitySpiceExcelConfigData` with `spice_of`, the
  stage rows' materials, fetter limit and open day).
- `excel/sumo.rs`: 062's `SumoTables` (`ActivitySumoStageExcelConfigData`: each stage's schedule
  and open day, `stages_of` a schedule).
- `excel/talk.rs`: `TalkRow` (owning main quest, `extraLoadMarkId`, finish execs without padding,
  the client's begin conds as `TalkCond` with trailing blank params dropped, and their comb),
  `TalkExec`, `TalkExecType` (3.4's names and the 7.2 ones the data uses) and `TalkTables` with `talks_of`.
- `excel/tower.rs`: `LocalTime` (zone-less excel times, `in_zone`), `TowerScheduleRow` with its
  `TowerScheduleDetail`s (padding dropped, a bad time fails the load) and
  `monthlyLevelConfigId`, `commemorativeReward` and `floor_skip` (7.2 `CACGKJMEHFE`),
  `TowerFloorRow` with `floorLevelConfigId`,
  `TowerLevelRow` with `TowerCond`s, `TowerRewardRow` (by reward group and floor index),
  `TowerBuffRow`, `TowerSkipFloorRow` (last period's full star floor index to the last one skipped,
  the 7.2 keys aliased).
- `excel/treasure_map.rs`: 062's `TreasureMapTables`: `TreasureMapRow` (by activity, days, worktop
  and challenge index), `TreasureMapRegionRow` (spot and token tiers, misc drop, unlock day,
  goal, centre, radius, revise level, fragment bonus), `TreasureMapBonusRegionRow` (the
  scrambled unlock region key read as an alias) and
  `BonusTreasureSolutionRow` (the scrambled `solution` key read as an alias); every file optional.
- `excel/trial_avatar_activity.rs`: 062's `TrialAvatarActivityTables`: `TrialAvatarActivityRow`
  (by schedule, its PascalCase 7.2 keys), `TrialAvatarActivityDataRow` (by index, its dungeon,
  trial avatar and `battle_avatars` list), `reward` (official `schedule_trial_reward_map`) and
  `index_of_dungeon` (official `dungeon_to_trial_map`); both files optional.
- `excel/tribal.rs`: 069's recovered Natlan tribe rows: `TribeRow`, `TribeLevelRow` (levels 0 to
  4), `TribeExploreRow`, `TribeQuestRow` (keyed by parent quest), `TribeEntranceRow` (keyed by
  tribe and page), `NatlanBountyRegionRow` (`HuntingV2Region`, its bundles read from the
  obfuscated key), `NatlanBountyMonsterRow` (`HuntingV2Monster`), `NatlanBountyBundleRow`
  (`HuntingV2MonsterBundle`), `DonationRow` (`ReputationDonation`) and `CityTotalRewardRow`
  (`ReputationCityTotalReward`, `finish_num` read from the obfuscated key); `TribeRow` reads the
  bounty and donation reward ids from obfuscated keys (agent).
- `excel/vintage_market.rs`: 062's `VintageMarketTables`, the market store rows (stores, rounds,
  attr upgrades, random templates, attr factors, events, env and npc events, strategies, help
  skills, const) with official's cumulative attr cost, attr factor, round event and talk lookups
  (agent).
- `excel/watcher.rs`: `TriggerConfig` (the shared `triggerConfig`, params padded to five),
  `WatcherPredicate` and `WatcherPredicateType`, `GlobalWatcherRow`, `PushTipsRow` (with its
  `groupId`), `CatalogRow`
  with `CatalogType` (its 3.4 code), `WorldWatcherRow` (7.2's `WorldWatcherConfigData`).
- `excel/watcher_type.rs`: `WatcherTriggerType`, every 7.1 client and 7.2 data `TRIGGER_*` name,
  with the 3.4 enum's code where it has one.
- `excel/weapon.rs`: Weapon (with its weapon type, `enhanceRule`, `DestroyRule` and `globalItemLimit`), weapon
  curve, weapon promote (cost, cap, player level) and weapon level rows.
- `excel/winter_camp.rs`: 062's `WinterCampTables`: `WinterCampExploreRow` (group, bundle,
  open day, priority, `WinterCampDropGroup`s), `WinterCampBattleRow` (with its challenge index),
  `WinterCampRaceRow` (gallery, bundle, open day) and `WinterCampSnowmanRow` (by schedule, the
  snowman groups and part items); every file optional.
- `formula/accept_cycle.rs`: `accept_cycle::cycles` and `StepEvent`, the step accepts and
  finishes the accept data orders in a loop (official progress only reaches accepted steps).
- `formula/drop.rs`: `drop::roll`, official `processDropNode` over the drop overlays with the
  randomness passed in, so tests script each draw; `DropError` for official's failed rolls,
  `is_item`, `reachable_items`, every item a drop can give, `max_items` (official `checkGrantDropItems`'
  lines: an item once, else `max_drop_item_map`, the most of each item one roll gives), and
  `cycles`, the ids that close a loop, walked through chest materials like official.
- `formula/gcg_pick.rs`: Card game pick drafts shared by feature-gcg and multi: `find_rule`
  (`Server/GCGPickDraft.json` by `DraftKey`, a match without a row taking the Fandom wiki's
  Heated Battle Mode draft, a journey its stage's list, only the playable groups),
  `draw_candidates` (one group per character, by weight), `picked_deck`, `add_random_cards`
  (the wiki's six per character from every shown group's cards, a talent only for a character
  in the deck), and `PickDraft` (two
  seats' rounds, select, confirm, the AI seat's and expiry's picks, a `PickRound` update per
  round), the randomness passed in as `Below`.
- `formula/prop.rs`: `BaseProps`, `avatar_base_props` and `weapon_base_props` from curves and
  promote rows, `monster_base_props` from the monster curves (a base without a grow curve stays
  flat, as official: story Dvalin 29010101 and 29010103).
- `formula/reward.rs`: `reward::items`, official `getItemParamsByRewardIds` for one reward (equal
  items merged, item id order), and `RewardError` for an unknown id or a count overflow.
- `index.rs`: `PathHash`, `PathHashRow` and `PathHashIndex`, the hash to pack path lookup of
  `Index/PathHash.json`, with a public `from_rows`.
- `json.rs`: `read_json`, `read_rows` with `Presence`, and `read_dir` for overlay directories.
- `lib.rs`: Re-exports only.
- `load.rs`: `ResourcePack`: `load` and `load_from` with one thread per requested area, the path
  index slot read when a requested area needs it, accessors (`try_activity` and `try_gcg` for a
  pack without them), `for_tests` and setters, the fish drop item check once its areas load, the
  dangling references by field and the drop cycle count.
- `manifest.rs`: `PackManifest` and `PACK_FORMAT`, the `pack.toml` format major pin; parse
  errors carry line and column.
- `names.rs`: `NameIndex` over `Index/Names/<LANG>.json`: `NameKind`, `Lang`, `NameMatch`, exact
  then prefix lookup, `name` (an id's least name in one language); rows of an unknown kind are
  dropped.
- `pack.rs`: `PackDir` over `PackSource` (directory or zip): opens and validates the pack, `exists`,
  `read_scripts`, `read_scene_meta_scripts` (only `Scene/<id>/scene<id>.lua`, as
  `SceneMetaScript`; both read a missing folder as none), file reads and listings that refuse
  paths leaving the pack root.
- `quest.rs`: `QuestTables` and its loader: `subs_of`, `accept_candidates`,
  `accept_candidates_of`, `post_quests` (official `findPostQuestSet`), `entrances_of` (official
  `findParentQuestEntrance`), `chapter_begun_by`, `chapter_ended_by`, `locks_point` (a step's
  `LOCK_POINT` exec), `enters_dungeon` (a step's `ENTER_DUNGEON` goal) and `content_candidates`
  (official `event_quest_map_`: steps by content kind and first param), the inference tables, and
  the talk, giving, bargain, daily task, rand task, coop, personal line and tribal chapter tables
  and `random_entrances` (official `findEntranceConfigVec`), `random_mains`, `random_subs`,
  `random_templates`, `random_elems`, `random_subs_of` and `elem_pool` (official `findElemPoolVec`),
  `group_var_writers`, the sub scenery, holy soil region, quest place, Abyss war level and quest
  resource collection tables and the anecdote and anecdote area tables (the last five optional,
  absent reads empty), the optional quest check and check bonus tables, and
  `mains_of_res_collection` (official `findParentQuestIdSetByResCollection`).
- `server/activity_cond_group.rs`: `ActivityCondGroupRow` (`condGroupId`, `condIds`: official
  `NewActivityCondGroupExcelConfig`), by group; an unknown field fails the load.
- `server/activity_cond_server.rs`: `ActivityCondDefaultState`, `ActivityCondExec` and
  `apply_cond_server_rows`, the optional `Server/NewActivityCondExcelConfigData.json`
  (`condId`, `defaultState`, `isOnlyMeetOnce`, `meetExec`, `expireExec`: 3.4's server-only cond
  columns) written onto the excel conds; a cond the excel lacks, a repeated cond or an unknown
  field fails the load.
- `server/activity_drop.rs`: `ActivityDrops`, `ActivityDropRow` and `ActivityDropSubject`, official
  `NewActivityDropExcelConfig` from the optional `Server/NewActivityDrop.json` (`activityId`,
  `condId`, `activityDropSubject` of `subjectType` and `dropParam`, `minLevel`, `dropId`) by
  activity and subject set, a later row replacing one; `find` is official `findActivityDrop`.
- `server/activity_exec.rs`: `ActivityDayExec` and `NewActivityActionType`, the optional
  `Server/NewActivityExec.json` (`activityId`, `openDay`, `type`, `param`: official
  `NewActivityExec` with the activity day it ran on) by activity; an activity the excel lacks, a
  day 0 or a repeated row fails the load, and an action no reader runs keeps its name; the
  enum also names the cond exec types feature-activity's `cond_exec.rs` runs, the sale, mail,
  score limit, vintage booth and region search ones included, and the winter camp and find hilichurl ones their kinds run.
- `server/activity_item_limit.rs`: `ActivityItemLimits`, official `NewActivityItemLimitExcelConfig`'s
  reward, drop and avatar limit types by activity type (`reward` and `drop_limit`, official
  `getRewardItemLimitType` and `getDropItemLimitType`, `NONE` for a type without a row, and
  `activity_type`, official `checkAndFindActivityTypeByItemLimitType`) from the
  optional `Server/NewActivityItemLimit.json` (`activityType`, `rewardItemLimitType`,
  `dropItemLimitType`, `avatarLimitType`); a type or a limit type listed twice fails the load.
- `server/activity_schedule.rs`: `ActivityScheduleRow`, a row of the optional
  `Server/ActivitySchedule.json` (`scheduleId`, `activityId`, `beginTime`, `endTime` in UTC:
  official schedule windows), by schedule, read by multi as pack calendar entries; also the
  row of `Server/OpActivitySchedule.json`, whose `activityId` is an `opActivityId`.
- `server/avatar_card_change.rs`: `AvatarCardChangeRow` and `AvatarCardRepeat`, the optional
  `Server/AvatarCardChange.json` (official `AvatarCardChangeExcelConfig`: per avatar, the transfer
  items of each repeat range), read as `AvatarTables::card_changes`; `repeat_award` is official
  `findAvatarRepeatAward`.
- `server/bonus_activity_schedule.rs`: `BonusActivityScheduleRow`, a row of the optional
  `Server/BonusActivitySchedule.json` (`bonusActivityId`, `beginTime`, `endTime` in UTC).
- `server/challenge_count.rs`: `ChallengeCountRow`, `ChallengeCount` and `ChallengeCountEvent`,
  the optional `Server/ChallengeCount.json` (`challengeId`, `counts` of `event` `MONSTER_DIE`,
  `GADGET_DIE` or `GADGET_STATE`, `param` the monster or gadget id, `state`, `paramIndex` the
  counted condition, `otherGroup` the member's group id: what raises a challenge's count) read as `DungeonTables::challenge_counts`; an empty `counts`, a
  `state` off `GADGET_STATE` or missing on it, a repeated id or an unknown field fails the load.
- `server/chest_drop.rs`: `ChestDropRow` and `ChestDrops`, a drop tag overlay by tag and `minLevel`
  (`Server/ChestDrop.json` for chests, `Server/MonsterDropTag.json` for monsters), with `find` at
  the highest `minLevel` not above a level; optional, and a repeated tag and level or a tag not
  starting at level 1 fails the load.
- `server/chest_drop_fix.rs`: `ChestDropFixRow` and `ChestDropFixes`, the optional
  `Server/ChestDropFix.json` community chest drops by scene, group and config id; a chest listed
  twice, or a row with neither `chestDropId` nor `dropTag`, fails the load.
- `server/coop_point_end.rs`: `apply_point_ends`, the optional `Server/CoopPointEnd.json`
  (`id`, `endQuestList`, `endMainCoop`: 3.4's server-only coop point columns) written onto the
  excel points a column at a time, the excel's own winning; an unknown or repeated point fails.
- `server/daily_attendance.rs`: `DailyAttendanceConfig`, the optional
  `Server/DailyAttendanceConfig.json`: one object of encounter point amounts, each absent key a
  built-in default, an unknown key failing the load; read as `DailyTaskTables::attendance`.
- `server/daily_task_finish_exec.rs`: `DailyTaskFinishExecRow` (`cycleCount`, `finishExec` of
  `DailyTaskAction` with `DailyTaskCondType` and `DailyTaskActionType`), the optional
  `Server/DailyTaskFinishExec.json` keyed by daily task id: 3.4's server-only finish actions and
  quest cycle count, an absent file an empty table, an unknown field or type failing the load;
  read as `DailyTaskTables::finish_execs`.
- `server/daily_task_pool.rs`: `DailyTaskPoolRow` (`weight`, `tagVec` of `DailyTaskTag`,
  `relatedTag`, `statisfiedCondComb`, `statisfiedCond` of `DailyTaskSatisfiedCond` with
  `DailyTaskConditionType`), the optional `Server/DailyTaskPool.json` keyed by daily task id:
  3.4's server-only `DailyTaskExcelConfigData` columns, an absent file an empty table, an
  unknown field failing the load; read as `DailyTaskTables::pool`.
- `server/death_zone.rs`: `DeathZoneConfig`, the optional `Server/ConfigDeathZone.json` (official
  `death_zone/ConfigDeathZone.json` rows: `id`, `isDefaultOpen`, optional `level`, `groupList`,
  `polygonList`), read as `ExplorationTables::death_zones`; a zone listed twice, or a group two
  zones list, fails the load.
- `server/drop.rs`: `DropRow`, `DropEntry`, `CountRange` and `DropCountLimits` (the row's
  `everydayLimit`, `historyLimit` and `activityLimit`, 0 as none; its `sourceType`), the `Server/DropTable.json` and
  `Server/DropSubTable.json` overlays in one table, both optional; a malformed `countRange`, or
  one whose roll would overflow, fails the load naming file and row.
- `server/drop_material.rs`: The optional `Server/DropMaterial.json` overlay, whose `autoPick`
  fills `auto_enter_bag` only on a pack whose material excel has no `autoEnterBag` column; an
  item the material excel lacks, or one listed twice, fails the load.
- `server/exclusive_rule.rs`: `ExclusiveRuleRow` (`id`, `exclusivePlatform`, `ruleType`,
  `objectId`), a row of the optional `Server/ExclusiveRule.json` (official
  `ExclusiveRuleExcelConfig`), `ExclusiveRuleType` and `ExclusivePlatform` with `admits` (official
  `isPsnPlatform`, PS4 and PS5); `AvatarTables::exclusive_object_can_use` reads it.
- `server/exhibition.rs`: `ExhibitionTables` (`PlayerExhibitionRow`, `ExhibitionSeriesRow`,
  `ExhibitionLuaStorageRow`, `ExhibitionDisplayRow` and their enums), the optional
  `Server/PlayerExhibition.json`, `Server/ExhibitionSeries.json`,
  `Server/ExhibitionLuaStorage.json` and `Server/ExhibitionDisplay.json` (official 3.4
  `ExhibitionExcelConfig`), with the Lua key, series and storage key lookups, the
  `checkLuaWriteExhibition` writer check and the mist trial server keys
  (`ExhibitionServerTrigger`: ids by dungeon and trigger, a reaction count id's reactions; a row
  without its dungeon or reactions fails the load); read as `ActivityTables::exhibition`.
- `server/fish_drop.rs`: `FishDropRow` and `FishDropItem`, the optional `Server/FishDrop.json`
  (a fish's drops past its reward row, its `dropIdList` stand-in); an unknown, repeated or 3.4
  fish, or a line outside its row's catches or with a bad count range, fails the load, and
  `check_fish_drop_items`, run once the drop and item areas load, fails an unknown item or one a
  pool stocking the fish can drop.
- `server/gadget_controller.rs`: `GadgetControllerRow`, the optional fan-made
  `Server/GadgetController.json` overlay naming each gadget's controller script (official
  `server_script`, which 7.2 lacks); a gadget listed twice fails the load.
- `server/gcg_ai.rs`: `GcgDeckAiRow`, `GcgCardAiRow`, `GcgRuleAiRow`, `GcgSkillAiRow`, the
  optional `Server/Gcg/DeckAi.json`, `CardAi.json`, `RuleAi.json` and `SkillAi.json` (official
  3.4's AI columns, the rule's optional `monsterThinkMs`); an unknown field fails the load.
- `server/gcg_card_limit.rs`: `GcgCardLimitRow`, the optional `Server/Gcg/CardLimit.json`
  (`{"cardId", "limit"}`, 3.4's server-only deck card copy limit) read as
  `GcgTables::card_limits`; a repeated card or unknown field fails the load.
- `server/gcg_card_preview.rs`: `GcgCardPreviewRow`, the optional `Server/Gcg/CardPreview.json`
  (`{"cardId"}`, a card 3.4's server-only `is_need_preview` sets) read as
  `GcgTables::card_previews`; a repeated card or unknown field fails the load.
- `server/gcg_match_name.rs`: `GcgMatchNameRow`, the optional `Server/Gcg/MatchName.json`
  (`{"isInternalServer", "name"}`, official 3.4's card game AI seat names) read as
  `GcgTables::match_names`; an unknown field fails the load.
- `server/gcg_pick_draft.rs`: `GcgPickDraftRow`, the optional `Server/GCGPickDraft.json` (card
  game pick draft rules by business type, game id and match id: rounds with picker, pick number
  and optional duration, the candidate source and count) read as `GcgTables::pick_drafts`; a
  repeated key, an unknown field or rounds that cannot finish (`check`: in order, each seat 1
  to `PICK_SEAT_CHARACTERS_MAX` picks, no more than `count`) fail the load.
- `server/gcg_pve_intention.rs`: `GcgPveIntentionRow`, the optional `Server/Gcg/PveIntention.json`
  (server-only PvE intentions by game, round and character slot) read as
  `GcgTables::pve_intentions`; a repeated game, round and slot or an unknown field fails the load.
- `server/group_link_default.rs`: The optional `Server/GroupLinksBundleDefault.json` overlay
  (`bundleId`, `isDefaultActivate`), written onto the group link bundle rows; a bundle the excel
  lacks, or one listed twice, fails the load.
- `server/group_var_writer.rs`: `GroupVarWriterRow`, `GroupVarEvent` and `GroupVarOp`, the
  optional `Server/GroupQuestVarWriter.json` (a server resource holding group var writes) read as
  `QuestTables::group_var_writers` by group; a stray `param` or `configId` fails the load.
- `server/home_auto_gen.rs`: `HomeBlockCenter`, official `ConfigHomeBlockAutoGen` (`centerPos`,
  `centerRot`) by scene and block, from the optional `Server/HomeworldSceneAutoGen/<scene>.json`;
  an unknown key fails the load.
- `server/home_group.rs`: `HomeGroupConfig`, official `ConfigHomeworldGroup` read from the
  optional `Server/HomeworldGroup/<jsonName>.json` of each `GroupFurnitrue` piece (`radius` and
  `height` optional, `sceneGroupMap`, `groupUnits`); a size of 0 or below, a unit that is not
  `VirtualFurnitrue` or listed twice, or a group two pieces name fails the load.
- `server/home_wood.rs`: The optional `Server/HomeWorldWood.json` overlay (`{"woodId",
  "exchangeLimit", "refreshType", "materialList"}`, 3.4's server-only wood exchange columns,
  source label `Extracted`) written onto the wood rows; a wood without a row takes the seed 50, the
  excel's `materialList` wins over the overlay's; an unknown or repeated wood, a limit of 0 or a
  refresh type other than weekly fails the load.
- `server/item_limit.rs`: `ItemLimits`, `OutputLimit`, `ItemLimitKey` (official `ItemIndexKey`)
  and `ItemLimitRefresh`, official `ItemLimitExcelConfigMgr`'s output caps from the optional
  `Server/ItemLimit.json` (`itemLimitType`, `itemType`, `indexValue`, `outputLimit`,
  `isForbidOutput`, `isForbidAlert`, `isAllowUnspecifiedItemLimit`) and
  `Server/OutputControlLimit.json` (`itemLimitType`, `refreshType`, `everydayLimit`,
  `historyLimit`, `activityLimit`) overlays, read into `ItemTables::item_limits`; a key capped
  twice under one type, a key whose rows disagree on other sources, or a type given two refresh
  rows, fails the load.
- `server/ley_line.rs`: Stygian Onslaught's optional overlays: `LeyLineFightRow` (with
  `LeyLineFightMonster` and `LeyLineFightChallenge`) of `Server/LeyLineFight.json`, one boss of a
  season and difficulty; `LeyLinePopularAvatarRow` of `Server/LeyLinePopularAvatar.json`, a
  season's popular characters; `LeyLineReliquaryDropRow` (with `LeyLineDropItem`) of
  `Server/LeyLineReliquaryDrop.json`, an artifact claim's items per domain and resin cost type.
- `server/main_prop_guarantee.rs`: `MainPropGuaranteeRow`, the optional
  `Server/ReliquaryMainPropGuarantee.json` (official 3.4 `ReliquaryMainPropGuaranteeExcelConfig`:
  each row's main prop depot, its count range `ceil(range * base)`), read into
  `ItemTables::main_prop_guarantees`; an unknown main prop or a range without two ends fails the
  load.
- `server/material_delete.rs`: `MaterialDeleteRow`, `ExpireRule` and `RoundType`, the optional
  `Server/MaterialDelete.json` overlay of expiring materials (official 3.4
  `MaterialDeleteExcelConfig`: `id`, `expireType`, `expireTimeParam`, `returnItemMap`,
  `roundType`), read into `ItemTables::material_deletes`; a non-material, a zero count down, a
  delay outside 1 to 54 weeks, a bad date, a seed with returns or a bad return fails the load.
- `server/quest_accept.rs`: `AcceptData` and `OverlaySource` (`Curated` seen in game or
  maintainer-confirmed, `Inferred` hand-written and unchecked, `Extracted` server-only overlay
  rows), the optional
  `Server/QuestAccept.json` overlay of accept conds, begin execs, finish execs (appended after
  the binout's own), gain items (`{"itemId",
  "count"}`), the exclusive and shared NPC, exclusive place lists and priority (written only
  onto a sub quest listing none) and the finish and fail combs the 7.2 binout leaves
  `LOGIC_NONE`; `seededFrom` is
  accepted and ignored; a repeated `subId` or an unknown key fails the load.
- `server/quest_coop_point.rs`: `index_quest_points`, the optional `Server/QuestCoopPoint.json`
  (`subId`, `coopPointList`: the quest excel's server-only coop points) read as
  `CoopTables::quest_points`; a point the excel lacks, a repeated quest or an unknown key fails,
  and `keep_whole_hangouts` keeps only the rows of the coop series' mains (`hangout_mains`)
  whose every step has one.
- `server/recommendation.rs`: `GameplayRecommendationRow` (`avatarId`, `skills`, `reliquaries`,
  `elementReliquaries`, the 7.2 `weapons`) with `RecommendedSkills`, `RecommendedMainProps`,
  `MainPropShare` and `RecommendedWeapon`, a row of the optional
  `Server/GameplayRecommendation.json` (official 3.4 `GameplayRecommendationAvatarConfig`).
- `server/regional_play.rs`: `RegionalPlayConfigs`, the optional `Server/ConfigRegionalPlay.json`
  (official `regional_play/ConfigRegionalPlay.json`, plays by name: `playType`, `bindScene`,
  `abilityGroupNameList`, `isTeam`, `varList`, `offeringID`, the subclasses' SGV names as
  `PlaySgvNames`), read as
  `ExplorationTables::regional_plays`; `RegionalPlayVarType` with its id and name, lookups by
  scene and by var; a scene two plays bind, or a var type two plays list, fails the load.
- `server/reliquary_weight.rs`: The optional `Server/ReliquaryMainStatWeight.json`,
  `Server/ReliquarySubStatWeight.json` and `Server/ReliquaryPowerupWeight.json` overlays, written
  onto the main prop, affix and power up rows; a weight for an id the excel lacks, or one id
  weighted twice, fails the load.
- `server/reward_control.rs`: `RewardControlRow`, a row of the optional
  `Server/RewardOutputControl.json` (`rewardId`, `sourceType`, `everydayLimit`, `historyLimit`,
  `activityLimit`, 0 as none): official 3.4 `RewardExcelConfig`'s server-only limit type and grant
  counts, read into `DropTables::reward_controls`.
- `server/reward_plan.rs`: `RewardPlan` and `RewardPlanOption`, the optional
  `Server/BattlePassRewardPlan.json` (`scheduleId`, `plan`, `options` of `optionValue`,
  `optionFlag` and `battlePassPlan`), written onto `BattlePassScheduleRow::reward_plan`; a schedule
  the excel lacks, one listed twice, a row without options, or an option value that is no level
  band fails the load.
- `server/role_combat_act.rs`: `RoleCombatActRow` (with `RoleCombatActWave`, `RoleCombatActMonster`
  and `RoleCombatActEntry`), a row of the optional `Server/RoleCombatAct.json`: one Imaginarium
  Theater act of a season and difficulty, its scene, optional dungeon, and optional monster waves
  and coin. `RoleCombatActRollRow` (with `RoleCombatRollLevel`), a row of the optional
  `Server/RoleCombatActRoll.json`: the levels one act rolls from, weighted.
- `server/sign_in_schedule.rs`: `SignInScheduleRow`, a row of the optional
  `Server/SignInSchedule.json` (official sign-in windows in UTC), read by the game.
- `server/strengthen.rs`: `StrengthenBasePointRow` and `StrengthenPointRow`, rows of the optional
  `Server/StrengthenBasePoint.json` and `Server/StrengthenPoint.json` (official 3.4's), and
  `StrengthenPointType`.
- `server/subfield.rs`: `SubfieldDrops` over the optional `Server/DropSubfield.json` (official
  `DropSubfieldExcelConfig`, `drop_id` the lowest `maxLevel` band holding a level, with its
  `sourceType` item limit type) and
  `Server/EntityDropSubfield.json` (official `EntityDropSubfieldExcelConfig`, `entity` by
  `SubfieldEntityType` and id, `subfield` by name); an entity listed twice fails the load.
- `server/team_ability_zone.rs`: `TeamAbilityZones` over the optional
  `Server/TeamAbilityZone.json` (`TeamAbilityZoneRow`: ability name, scene, `bottom`, `top` and an
  outline of `ZonePoint`s), read as `SceneTables::team_ability_zones`; `abilities_at` lists the
  names whose outline and height band hold a position; a blank name or a `bottom` above `top`
  fails the load.
- `server/tower_override.rs`: `TowerScheduleOverride`, a row of the optional
  `Server/TowerScheduleOverride.json` pinning one schedule to a UTC window.
- `server/video_key.rs`: The optional `Server/QuestVideoKey.json` overlay (`parentQuestId`, the
  `videoKey` u64 as a decimal string, an optional `aesKey` string), written onto
  `MainQuestRow::video_key` and `aes_key`; a main the excel lacks, or one keyed twice, fails
  the load.
- `server/viewpoint_oneoff.rs`: `ViewpointOneoffRow` and `ViewpointOneoffs`, the optional
  `Server/ViewpointOneoff.json` overlay (048: viewpoints one-off against their script) by group
  and config id, read into `SceneTables::viewpoint_oneoffs`; one listed twice fails the load.
- `server/vision.rs`: `VisionRow` and `VisionRows`, the `Server/VisionLevel.json` overlay (040) by
  level name with `iter` over every row, read into `SceneTables::vision`; empty when the pack has
  none.
- `server/world_spawn.rs`: `WorldSpawnRow` and `WorldSpawn`, the fan-made `Server/WorldSpawns.json`
  overlay (Grasscutter's `Spawns.json` shape, plus an optional `refreshId`) keyed by scene and
  group, required once asked for.
- `table.rs`: `Row`, `Table` (sorted, binary search, duplicate and key-0 rules) and `MultiTable`.
- `weather_area.rs`: `WeatherAreaShapes` and `WeatherAreaShape` (polygon, accurate border, height
  border) from `Scripts/Scene/<N>/scene<N>_weather_areas.json`, read into `SceneTables` when
  present; `touches_cell`, official `isGridIntersectLineSegment` over the edges.
