# Index of `src/`

The crate's modules. Everything is blocking file I/O; async callers use `spawn_blocking`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `area/climate_area.rs`: `ClimateAreaTypes` from `Scripts/Scene/<N>/scene<N>_climate_areas.json`:
  each area's official `JsonClimateType` code by `area_id` and its `ClimateAreaShape` (polygon,
  heights and `transPoints` in file order), `json_climate_type_code`; an unknown name or an id
  twice fails.
- `area/climate_config.rs`: `ClimateConfig` from the optional `Server/ConfigClimate.json` (the 7.2
  client's `ConfigClimate`): meter length, threshold, damping, fade, per-type speeds, debuffs and
  area buffs by `JsonClimateType` code, read into `SceneTables::climate`; absent loads empty.
- `area/common_polygon.rs`: `CommonPolygons` from `Scripts/Scene/<N>/scene<N>_common_polygons.json`
  (official `ConfigCommonPolygon`: `CommonPolygon` with `PolygonKind` and its height border, and
  `contains`), read into `SceneTables::common_polygons`; `SceneOpenArea` from
  `scene<N>_open_area.json` (official `isInSceneOpenArea`), read into `SceneTables::open_areas`.
- `area/environment_zone.rs`: `EnvironmentZones` from `Scripts/Scene/<N>/scene<N>_environment.json`
  (`EnvironmentZone` with `zone_bits`, the OR of `eventTypeList`, the animal zone's
  `env_type`, `animal_max_num` and `refresh_time_s`, and the random task zone's `level`,
  `task_type`, `task_ids` and possible points, and `random_quest_entrance_ids`), `find` (official
  `findConfigEnvironmentZone`), `position` (its file index), `retag_animal_areas` (an animal
  zone takes the 7.2 level-1 polygon around it, run by `area/mod.rs` at load),
  `ZONE_AMBUSH_MONSTER`, `ZONE_ANIMAL`.
- `area/mod.rs`: `Area` with `reads_path_hashes`, and the per-area tables (`AvatarTables` with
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
- `area/weather_area.rs`: `WeatherAreaShapes` and `WeatherAreaShape` (polygon, accurate border,
  height border) from `Scripts/Scene/<N>/scene<N>_weather_areas.json`, read into `SceneTables` when
  present; `touches_cell`, official `isGridIntersectLineSegment` over the edges.
- `binout/ability/action.rs`: `ActionKind` and `MixinKind` (the kinds the server runs, `Other`
  for the rest), `ConfigTypeName`, `ConfigAction` (with `target`) and `ConfigMixin`, both with
  `predicates`, and their typed params (`HealHpParams` with 7.2's heal tag, `ReviveDeadParams`,
  `ElemBallParams` with `DropElemBallType` for
  `GenerateElemBall`, `SubfieldParams` for `DropSubfield`, the Stage 1 shield, energy, steer and HP debt mixin params, the attack and
  damage mixin params of `attack.rs`, `ServerBuffParams`, `ShareCdSkillStartParams`, `ClearShareCdParams`,
  `ModifySkillCdParams`, `ModifySkillCdByModifierCountParams`, the Snezhnaya frigid
  `ChangeFrigidParams` with `FrigidCostType` and `FrigidPriority`, `ResistFrigidParams`,
  `ChangePhlogistonParams` with `PhlogistonTarget`, `PickPhlogistonBallParams` (the ball gadget),
  `UpdatedValueParams` (the key `ServerUpdateGlobalValueMixin` takes from the server, all of them in
  `AbilityTables::updated_value_keys`), Nod-Krai's `HoldSlotParams`, `CarryParams`, `MagnetPowerParams` and `LunarisLevelParams`,
  `ChangeTagParams`, `LuaCallParams` with `LuaCallType`, `CreateGadgetParams` with
  `CampTargetType`, `SummonParams`, `KillServerGadgetParams`, `DropEquipPartsParams`,
  `GadgetStateParams` with `StateListMode`,
  `EquipPartParams`, `UseItemParams`, `StateResistanceParams`, `RegionalPlayVarParams`,
  `CaptureTagsParams` (7.2's `CaptureAnimalByAvatar`), `AvatarByQuestParams`, `DiveStaminaParams`, `TrialElementParams`, `CreateGadgetOnKillParams` and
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
- `binout/ability/global_combat.rs`: `DefaultAbilities`, `ConfigGlobalCombat.defaultAbilities` by
  the names the pack gives them (`monterEliteAbilityName` as spelt; `nonHumanoidMoveAbilities`
  `None` while the pack lacks it; `evaluateGlobalValueAbilities` also by its 7.2 key) and official's
  level element check; `ElementReactions`, its attack tag reaction and amplify tables;
  `EliteShieldTable`, the shield cost ratios per shield type and hit element.
- `binout/ability/group.rs`: `AbilityGroupTable`, every `BinOutput/AbilityGroup/**` group by
  name (a name in two files keeps the first in path order), `AbilityGroup` (target type and
  `targetAbilities`); a list file or a stray entry without `abilityGroupTargetType` is skipped,
  one with it that fails to parse is a `PackError::Entry`, read into
  `AvatarTables.ability_groups`.
- `binout/ability/mod.rs`: `AbilityTables` (the ability area: configs, avatar and monster configs by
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
- `binout/ability/non_action.rs`: `NON_ACTION_TYPES`, plan 045's 7.2 predicate and config family
  names without a `By` prefix, which `site.rs` never numbers.
- `binout/ability/predicate.rs`: `ConfigPredicate` with `PredicateKind` and `PredicateParams`
  (the 16 Stage 1 `By*` predicates, the four hit ones and 7.2's heal tag check, nested ones parsed), `ActionTarget`, `RelationalOperator`,
  `RelationType` and `HasShieldType`.
- `binout/ability/site.rs`: `Sites` by local id, 3.4 member order (`OBFUSCATED_MEMBERS` renames),
  then 7.2 keys; `AttackReviveEnergyMixin`'s `fireEffectActions` map is one list in key order.
- `binout/coop.rs`: `MainCoopConfig` and `CoopTempVar`, what official keeps of each listed main
  coop's `BinOutput/Coop/Coop<id>.json` (default and max confidence, the save points' end flags,
  the temp values); an absent file is a warning, read into `CoopTables.configs`.
- `binout/entity/gadget.rs`: `GadgetConfigs`, the `combat.property` block (`GadgetCombatProperty`:
  hp, attack, defense, lock HP, invincible, creator property, `level` and `LevelOption`) and the
  `equipment.attachTo` point (`attach_point`, a monster weapon's part), the `vehicle` block
  (`VehicleConfig`: `vehicleType` as `VehicleType` with its code, 3.4's or 7.2's for `Sorush`,
  `Natsaurus` and `ParamMove`, none for another name,
  `defaultLevel`, `serverBuffId`, the `stamina` block as `VehicleStamina`, whether it lists `seats`; none when `vehicleType` is `None`), the `misc.customGadgetNode.slotMap` slots (`custom_slots`), the `fishingZone` (`FishingZone`: `bornRadius`, `fleeRadius`) and
  `canRemoveByClient` (`can_remove_by_client`) of each
  `BinOutput/Gadget` config by name; an absent folder loads none, a name in two files keeps the
  first.
- `binout/entity/level.rs`: `LevelEntity`, a level entity config's `avatarAbilities`,
  `abilities` and `teamAbilities` (7.2's obfuscated keys by alias).
- `binout/entity/mod.rs`: `ConfigEntity` and `EntityAbility`, the `abilities` list of an avatar,
  monster or gadget config (with `lightWeightRemove`; 7.2's level entity `abilityName` by alias),
  its `combat.property` HP guards, its `combat.animEvents` attacks, a gadget pattern's
  `ConfigGadgetDamageByAttackValue` trigger actions (`damage_actions`),
  (`CombatProperty`), a monster's `combat.summon.summonTags` (`ConfigSummon`, `SummonTag`), its
  `move` type (`ConfigMove`), its `entityTags.initTags` (`ConfigEntityTags`) and a monster's
  `aibeta.friendliness` (`ConfigAiBeta`).
- `binout/mod.rs`: `scene_of_file`, the scene of a `scene<N><suffix>` binout file name.
- `binout/quest.rs`: `SubQuestRow` (finish and fail conds and execs, rewind, mp block,
  `QuestShowType`, `subIdSet`, description text hashes) from
  `BinOutput/Quest/<main id>.json`, whose main fields are left to the excel, and its gain items
  (`gainItems`, zero id or count lines dropped), which the accept overlay fills only while the
  binout carries none.
- `binout/scene/level_layout.rs`: `LevelLayout`, official `ConfigLevelLayout` from
  `BinOutput/Scene/LevelLayout/scene<N>_levelLayout.json` (`SceneTables::level_layouts`), and
  `area_level`, official `findLevelAreaConfig`'s level at a position.
- `binout/scene/mod.rs`: Scene binout module list.
- `binout/scene/npc_born.rs`: `NpcBornGroups`, the suites each group's born NPC entries list
  (`_groupId`, `suiteIdList`; entries without a group skipped) and every entry as an `NpcBorn`
  (NPC, room, position) from
  `BinOutput/Scene/SceneNpcBorn/scene<N>_npcborn.json`, read into `SceneTables::npc_born` when
  present.
- `binout/scene/point.rs`: `ScenePoints`, `ScenePoint` (area, `exploreRatio`, gadget, `unlocked`,
  `forbidSimpleUnlock`, a statue's `maxSpringVolume`, `isForbidAvatarRevive` and
  `isForbidAvatarAutoUseSpring`, an entrance's `dungeonIds`, `dungeonRandomList` and `dungeonRosterList`, an exit's `entryPointId`, a dungeon way or slip revive point's `groupIds`, the vehicle a summon point `summons`), `dungeon_entrances` (each dungeon of the entry an exit names, at that entry), `ScenePointKind` (`$type` with dungeon way and slip revive points,
  `Other` for the rest, `is_trans_point` for the official `SceneTransPoint` classes) and `TransPointType` (`type`) from
  `BinOutput/Scene/Point/scene<N>_point.json`, whose `ConfigFishpondScenePoint` local entities
  (`entities`) split off as `FishpondPoint`s into `SceneTables::fishpond_points`.
- `binout/scene/point_array.rs`: `ScenePointArrays`, `PointArray` and `PlatformPoint` (the
  fields official `initByPointArray` reads) from
  `BinOutput/Scene/PointArray/scene<N>_point_array.json`, read into `SceneTables` when present.
- `binout/scene/route.rs`: `SceneRoutes`, `SceneRoute`, `SceneRouteType`, `RotType`,
  `RotAngleType` and `RouteWaypoint` (the `ConfigRoute` fields official `PlatformRoute::init`
  reads, the `rotType` turns included) from every block file of
  `BinOutput/LevelDesign/Routes`, by the file's `sceneId` and `localId`; a route id twice in one
  scene fails, and the folder is read into `SceneTables` when present.
- `binout/scene/world_area.rs`: `WorldAreaShapes` (level 1 polygons by `areaID1`, a duplicate fails)
  and `AreaPolygon::contains` (official `isInSimplePolygon` on x and z, not the 0.001-tolerant
  strip test of official's area check) and `distance_xz` (to the nearest edge) from
  `BinOutput/Scene/WorldArea/scene<N>_worldArea.json`,
  read into `SceneTables` when present.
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
  and city sets); any file absent loads empty. The treasure compasses' `SeekerLevelRow`s and reaches, with `seeker_gadgets` and
  `sought_gadgets` over the seeker rows.
- `config.rs`: `ResourcesConfig`, the `[resources]` section with `path`, a directory or `.zip`.
- `error.rs`: `PackError` (paths relative to the pack root, JSON line and column, `Zip`, `Entry`
  for a bad entry of a keyed file) and `LoadError`.
- `excel/ability/combat.rs`: `LevelSuppress` (`LevelSuppressExcelConfigData` by level difference),
  `AttackAttenuations` (`AttackAttenuationExcelConfigData` damage sequences by group) and
  `ElementCoeffs` (`ElementCoeffExcelConfigData` by level, `ElementCoeffRow::system_value`).
- `excel/ability/feature_tag.rs`: `FeatureTagGroupRow` and `FeatureTagGroups`, tag ids by
  `featureTagGroupID` with the zero padding dropped.
- `excel/ability/mod.rs`: `StateResistanceRow` (`AbilityStateResistanceByIDExcelConfigData`, `None`
  padding dropped) and `SpecialOverrides` from `AbilityOverrideExcelConfigData` rows.
- `excel/ability/prop.rs`: `AbilityPropRow` and `AbilityProps` by `propName`, the
  `overallMin`/`overallMax` clamps of limited modifier properties (a repeated name fails the load,
  as official).
- `excel/achievement.rs`: `AchievementRow`, `AchievementGoalRow` (goal 0 kept), `AnimalCodexRow`
  with `AnimalCodexCountType` and its official codes, and the weapon, material, quest, view, push
  tip, books and reliquary (set and rank) codex rows.
- `excel/activity/`: `ActivityTables` and the per-activity excel tables it loads; see its index.
- `excel/avatar/mod.rs`: Avatar, skill depot (`skill_slots`, official `initSkillDepot`'s slots, and
  the `special_proud_skill_opens` quests open),
  skill
  (with its cooldown columns, 7.2's scrambled `shareCDID` and `needStore`), curve, level exp, promote (with its cost and
  level caps), costume, glider (`AvatarFlycloakRow`, its id under a scrambled key), proud skill (with its life effect type and params, and `is_team_talent` from `proudSkillType` and `effectiveForTeam`), talent (with `addProps`), 7.2 trace
  level caps), costume, replace costume (`AvatarReplaceCostumeRow` by avatar), extra prop
  (`AvatarExtraPropRow` with `ExtraProp`, under its scrambled keys), glider (`AvatarFlycloakRow`, its id under a scrambled key), proud skill (with its life effect type and params), talent (with `addProps`), 7.2 trace
  effect and 7.2 weapon skin (`AvatarWeaponSkinRow` by `weaponSkinId`, its scrambled key read too) and 7.2 extra level (`AvatarExtraLevelRow` by `fromLevel`) rows; the trial avatar (client columns, then the seeded server loadout columns with `weapon`), trial template and trial reliquary rows;
  the friendship level, card and entry rows (`FetterLevelRow`, `FetterCardRow`, `FetterRow` with
  its `FetterCond` open and finish conds) and `ExpeditionRow` (open conds, rewards by hours);
  `QualityType`, `AvatarIdentityType`, `InherentProudSkillOpen`, `AddProp`, `CurveInfo`, `PropGrowCurve`.
- `excel/avatar/rename.rs`: 056's `AvatarRenameRow` (rename id, avatar, quest, item, pre-quest, and
  the server-only audit fail, reset and IP reset mails when the pack seeds them) and
  `AvatarInappropriateNameRow` (the renames a name is refused for), under their 7.2 scrambled keys.
- `excel/avatar/training.rs`: `TrainingGuideGlobalRow`: how many characters a level-up plan holds.
- `excel/char_master.rs`: Envisaged Echoes: `CharMasterLevelRow`, `CharMasterKeyRow` and
  `CharMasterOverallRow`.
- `excel/craft.rs`: The craft area's cook recipe, cook bonus, compound, compound boost, forge,
  forge update and combine rows; `CookFoodType`, `CookMethodType`, `CookBonusType`,
  `CompoundType`, `RecipeType`, and the pack's 3.4-seeded `ForgeUnlockMethod` and
  `CombineUnlockMethod` (`None` on a pack without the column); `ReliquaryDecomposeRow`, the
  strongbox recipe with the pack's 3.4-seeded `dropId` (0 on newer recipes).
- `excel/dungeon/gallery.rs`: `GalleryRow` (`GalleryExcelConfigData`: type name, scene, control
  group,
  its groups and their revise level flag, client interrupt, duration, single prepare, revive point, `param`, the four ability group
  lists, the co-op prepare flag and `mpPrepareTime`); named fields only.
- `excel/dungeon/matching.rs`: `MatchRow` (`MatchExcelConfigData`: the general team's player counts
  by their 3.4 names, the 7.2 scrambled keys as aliases, `confirmTime` and `matchSubType`),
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
- `excel/dungeon/mod.rs`: `DungeonChallengeRow`, its type and record type names and the 3.4 settle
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
  minutes) and `DungeonElementChallengeRow` (an element trial dungeon and its lent trial avatars).
- `excel/dungeon/multistage.rs`: `MultistageRow`, a multistage play type (scrambled 7.2 key) and
  whether its main group may unload.
- `excel/dungeon/pinball.rs`: `PinballLevelRow`, a level of the bird pinball and its dungeon.
- `excel/exploration/aranara.rs`: 069's `AranaraCollectionRow` and `AranaraCollectionType` (its 3.4
  code), reading `type` under the dump's scrambled key too.
- `excel/exploration/group_link.rs`: 069's `GroupLinksBundleRow` (`GroupLinkRewardType`, the
  server-only `isDefaultActivate` false unless `server/group_link_default.rs` sets it) and
  `GroupLinksBundleRewardRow` (`dropID`).
- `excel/exploration/hunting.rs`: 069's bounty rows: `HuntingRefreshRow`, `HuntingMonsterRow` (with its `routeId`,
  `HuntingRefreshCond`, `HuntingRefreshCondType` and `HuntingFinishType`), `HuntingRegionRow`,
  `HuntingGroupRow`, the clue spawns' `HuntingClueMonsterRow` and `HuntingClueGatherRow`, and
  their `HuntingDifficulty` (with its 3.4 code), `HuntingPointType` and `HuntingPosType`.
- `excel/exploration/intelligence.rs`: 069's intelligence rows, each file optional:
  `NpcIntelligenceRow` (an NPC's scan reward), `IntelligenceGoodsRow` (cost and
  `IntelligenceGoodsCond`s under their scrambled keys) and `IntelligenceRules` (scans per week,
  the item, who may scan) from the const rows.
- `excel/exploration/mod.rs`: 069's rows: `BlossomRefreshRow` (`refreshTime` as seconds,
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
- `excel/exploration/region_search.rs`: 069's `RegionSearchRow` (search group, revise level, ability
  group), `RegionSearchCondRow` (regions, conds and their logic, reward, total progress) and
  `RegionSearchRegionRow` (oneoff and recycle groups, the recycle rule, center and radius), all
  three files optional.
- `excel/exploration/routine.rs`: 069's `RoutineTypeRow` (its two counts under scrambled keys too),
  `RoutineType` with its 3.4 code, `RoutineDetailRow` and its finish content.
- `excel/exploration/tribal.rs`: 069's recovered Natlan tribe rows: `TribeRow`, `TribeLevelRow`
  (levels 0 to 4), `TribeExploreRow`, `TribeQuestRow` (keyed by parent quest), `TribeEntranceRow`
  (keyed by tribe and page), `NatlanBountyRegionRow` (`HuntingV2Region`, its bundles read from the
  obfuscated key), `NatlanBountyMonsterRow` (`HuntingV2Monster`), `NatlanBountyBundleRow`
  (`HuntingV2MonsterBundle`), `DonationRow` (`ReputationDonation`) and `CityTotalRewardRow`
  (`ReputationCityTotalReward`, `finish_num` read from the obfuscated key); `TribeRow` reads the
  bounty and donation reward ids from obfuscated keys (agent).
- `excel/fireworks.rs`: `FireworksRow` (`reformParamList` as `FireworksReformRow`s, `params`
  without the `None` padding) and `FireworksLaunchRow` (`adjustRange`; the dump spells the
  interval kinds `INTEVAL`), read into `WidgetTables`.
- `excel/gacha.rs`: 063's `Server/Gacha*` overlay rows in the official 3.4 config shape:
  `GachaBannerRow` (`GachaScheduleConfig` with no window, the beginner's `GachaNewbieCost`, an
  optional permanent schedule id), `GachaPoolRow` (with `flashCardProb`), `GachaProbRuleRow` of
  per item type `GachaProbRow`s with the optional Capturing Radiance `GachaRadianceRow`,
  `GachaRuleRow` (`GuaranteeKind`, `GuaranteeReset`, `GachaRuleWeight`), `GachaWishRow`,
  `GachaTokenDropRow`, the excel's `GachaRestrictRow` (the general limit by type code), and the
  3.4 `GachaType`, `GachaItemParentType`, `GachaItemType` codes.
- `excel/gadget/fish.rs`: 048's and 069's fishing rows, read into `GadgetTables` (`fish_pools`,
  `fish`, `fish_stocks`, `fish_baits`, every file optional): `FishPoolRow` with `FishStockLimit`,
  `FishRow` (`is_furniture`), `FishStockRow`, `FishStockType` (`code`, official 3.4's values) and
  `FishBaitRow` with `feature_for` (official `findFishBaitFeature`); the optional
  `Server/FishDrop.json` loads beside them as `fish_drops` (`server/drop/fish.rs`).
- `excel/gadget/mod.rs`: `GadgetRow` (type name, vision level, `jsonName`, `hasMove`, `chainId`),
  `GatherRow` keyed by `pointType` (point location, area, `GatherSaveType`), `GadgetInteractRow`
  with `InteractAction` and `InteractCond`, padding dropped, `GadgetPropRow` (base hp, attack,
  defense and their curves), `GadgetCurveRow` by level with `GadgetCurveInfo`, `GadgetChainRow` by
  chain id (with its `buffList`), and `GatherBundleRow` with its `GatherBundlePoint`s (a home tree's
  base gadget and point offsets, padding points kept so indexes match official), `TreeDropRow`
  keyed by the tree type code `TREE_TYPES` gives each 7.2 `TreeType` name, `VehicleRow` (a
  vehicle gadget's feature tag group), and `DeshretObeliskRow` (the groups and gadgets of the
  chests an obelisk marks).
- `excel/gadget/snezhnaya_train.rs`: 045's `SnezhnayaTrainTables` (`GadgetTables::snezhnaya_trains`,
  each optional): the overall row's player train gadget (`player_train`), the station train
  tracks (`track_of` by scene and gadget), the track curves' route ids (`route_lines`) and the
  7.2 client's train curves (`BinOutput/LevelDesign/SnezhnayaTrainCurves.json`, `path_in`; a
  repeated id warns and keeps the first row), and `Server/SnezhnayaTrainRide.json`, the legs a
  group's train runs (`rides`, `legs`; `through` gives a station's route its full speed twin), and
  the train map's stations (`station_on` by the curve that ends there, its siding); `train_figure_key`,
  the server global value a quest's figure number stands for.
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
- `excel/home.rs`: `HomeTables` for `Area::Home`: module, level, area comfort, furniture (surface
  and special furniture type, room scene, arrange limit), companion, animal, plant (padding dropped, each gather's `bundle_id`), farm field, limited
  shop and least shop rows, and the `BinOutput/HomeworldDefaultSave` arrangements by scene; the
  level row's reward, store caps and craft slot count, comfort levels, furniture types, furniture
  make, event (`HomeEventType`), wood (`WoodMaterial` triples, the exchange limit from
  `server/home/wood.rs`) and blueprint slot rows for 075; furniture gadget
  ids, `CustomSlotRow` (the 7.2 part list names swapped back) and `CustomConfigRow` for custom
  furniture; the furniture `jsonName`, `groupRecordType`, `furniture_groups`
  (`server/home/group.rs`) and `block_centers` (`server/home/auto_gen.rs`);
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
- `excel/item/miracle_ring.rs`: `MiracleRingRow` (`MiracleRingExcelConfigData`: an item's
  `miracleValue` and its real `MiracleTag`s), `MiracleRingDropRow` (a tag's drop, slot 0) and
  `MiracleTag` with its 3.4 code, read into `ItemTables` when present.
- `excel/item/reliquary_dust.rs`: `ReliquaryDustRules`, the reshape constants
  (`CONST_VALUE_RELIQUARY_DUST_PARAM_1` and `_2`): costs and progress per slot, the thresholds
  and the enhancements each reshape guarantees.
- `excel/item/reliquary_lock.rs`: `ReliquaryLockOptionRow`, the general options of the lock
  assistance (`ItemTables::reliquary_lock_options`).
- `excel/item/reliquary_offer.rs`: `ReliquaryOfferPurchaseRow` (the two pieces of each slot a set
  is defined as, with their weights) and `ReliquaryOfferRules`, the Artifact Transmuter's constants.
- `excel/item/mod.rs`: `ConstValues` (`ConstValueExcelConfigData` by name, slot parsing),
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
- `excel/item/weapon.rs`: Weapon (with its weapon type, `enhanceRule`, `DestroyRule` and `globalItemLimit`), weapon
  curve, weapon promote (cost, cap, player level) and weapon level rows; the shooter's guns
  (`TpsWeaponRow`), their accessories (`TpsAccessoryRow`) and ammunition (`TpsAmmunitionRow`);
  the forms of the Exaiphanes Blade by count of enhancements (`SnezhnayaEnhanceRow`).
- `excel/item/wisp_cage.rs`: `WispCageRules`, the Crystalfly Trap: the energy of each ore, what it
  needs, how long it collects and the fixed counts of its reward preview.
- `excel/mail.rs`: `MailRow` (`MailExcelConfigData`: a template's `rewardId`, `expireDays` and `isStar`),
  `BirthdayMailRow` (`BirthdayMailExcelConfigData`, optional) and `effective_birthday_mail`.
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
- `excel/npc.rs`: `NpcRow` with its `firstMetId` and `isDaily`, `NpcFirstMetRow` and
  `check_first_mets`.
- `excel/player.rs`: `PlayerLevelRow`, `OpenStateRow` with `OpenStateCond` and `OpenStateCondType`,
  `LevelLockRow`, `ProfilePictureRow` with `ProfilePictureUnlockType` (the 7.2 obfuscated
  `FBFBNKHLFAO` read through an alias), `OverflowTransformRow`, `AvatarHeroEntityRow`.
- `excel/quest/abyss_war.rs`: `AbyssWarLevelRow` (`QuestAbyssWarLevelExcelConfigData`): the level id
  and its limit region (the 7.2 column `BCHJNHHBKMN`); the other 7.2 columns are not read.
- `excel/quest/anecdote.rs`: `AnecdoteRow` (`AnecdoteExcelConfigData`, the id from the 7.2 column
  `EPKOBMEGGPJ`), `AnecdoteAreaRow` (`AnecdoteAreaExcelConfigData`, `areaId`) and `AnecdoteRules` (the
  wish cooldown, stamp count and reward of `AnecdoteConstExcelConfigData`).
- `excel/quest/assignment.rs`: `AssignmentTables`, the three `ReputationSnez*ExcelConfigData` tables of the
  Secret Tsarist Assignments: the quests, their parts, and `AssignmentRules` (two story vars, the refresh policy).
- `excel/quest/bargain.rs`: `BargainRow`, the fields official `Bargain` reads; its deduction is read
  from one of 7.2's two scrambled keys, equal on every row.
- `excel/quest/check.rs`: `QuestCheckRow` and `QuestCheckBonusRow` (the 7.2 quest checks and
  their bonuses, scrambled columns read as target, faces and points), `QuestCheckBonusCond` and
  `CheckBonusCondType` (the 7.2 client's global var bonus conds; typeless padding dropped).
- `excel/quest/coop.rs`: `MainCoopRow` (`mainQuestSeries`), `CoopChapterRow` (begin time, unlock
  cost, `CoopCond`s without padding), `CoopPointRow` (with its accept quest, post points and the
  server-only end quests and end coop, written on from `server/quest/coop_point_end.rs`), `CoopRewardRow`, `CoopCondType`, `CoopPointType` and
  `CoopTables` with the main coop configs, the quests' coop points, `end_count`, `main_of_series`
  and the graph lookups (`chapter_points`, `start_point`, `is_edge`, `point_of_end_quest`,
  `point_of_accept_quest`, `quests_of_point`, `end_point`); `CoopCgRow` with `CoopCgType` and
  `chapter_cgs`, `point_cgs`.
- `excel/quest/daily_task.rs`: `DailyTaskRow` (quest tasks finish on one notify), `DailyTaskType`,
  `DailyFinishType`, `DailyTaskLevelRow`, `DailyTaskRewardRow`, `CityTaskOpenRow` (its scrambled
  backup list) and `DailyTaskTables` with official `findTaskReward` (and `reward_drop`, its band
  walk over one reward row), `findScoreConfig` and `findGroupReviseLevel`, plus the encounter
  point `attendance` config and the common pool's `pool` rows.
- `excel/quest/giving.rs`: `GivingRow` (`GivingMethod`, `GivingType`, exact items without padding,
  groups, the scrambled `isReset`), `GivingGroupRow`, and `GivingTables` holding both.
- `excel/quest/glasses_chat.rs`: `GlassesChatTables`, the messages and answers of the glasses' chat topics
  (`TpsGlassesChatMessage` and `TpsGlassesChatOptionExcelConfigData`), and a topic's last step.
- `excel/quest/holy_soil.rs`: `HolySoilRegionRow` (`HolySoilMapRegionExcelConfigData`): a region and
  its scrambled starts-enabled flag.
- `excel/quest/inference.rs`: `InferencePageRow`, `InferenceWordRow` (with its `InferenceAction`s
  and the 7.2 associate list), `InferenceConclusionRow`, and `InferenceTables` with official's page,
  word, conclusion and parent lookups.
- `excel/quest/mod.rs`: `MainQuestRow` (from `MainQuestExcelConfigData`, which carries the single
  `activeMode` the 7.2 binout omits, `res_id`, title and description text hashes, and the
  server-only `video_key` and `aes_key`), `ChapterRow` (with the pre-open `activity_id` and
  `in_activity_need_player_level`, its text hashes, icons and city),
  `QuestResCollectionRow` (`QuestResCollectionExcelConfigData`, its id), `TribalChapterRow` (a Tribal Chronicles row
  and its quest chapter), `QuickLaunchRow` (`QuestQuickLaunchExcelConfigData`: the step, its main,
  the open state name, the accept cond skip flag, the scrambled 7.2 `NONGFANODMO`, and the scene
  and point, the scrambled 7.2 `KBKANJBFLHG`), `AvatarTopicRow` (`AvatarEnhanceTopicExcelConfigData`: a character's
  quest and level, the scrambled `OJCKEJLDJPP` or `JJMAPNCNMLH`), `QuestGlobalVarRow` (`groups`, the scrambled 7.2 `HHPODGKCNCF`), `QuestCond` (at least five params, a blank one 0,
  as official's loader),
  `QuestContent` (`target`, the scrambled 7.2 `param_str`), `QuestExec`, `MainQuestType`,
  `PlayMode`, and `LogicType` with `eval`, official `evaluateLogicComb`, and `excel_name`.
- `excel/quest/personal_line.rs`: `PersonalLineRow`, the chapter, pre quests, start quest and start
  time.
- `excel/quest/place.rs`: `QuestPlaceRow` (`QuestPlaceConfigData`): a place and the steps it
  lists, through their scrambled 7.2 keys; a row without the list lists none.
- `excel/quest/rand_task.rs`: `RandTaskRow`, `RandTaskRewardRow`, `RandTaskLevelRow` and
  `RandTaskTables` with official `findDropId`, `findGroupReviseLevel` (`revise_level`) and
  `genRandTaskIdByContentType` (`task_of_content`).
- `excel/quest/random.rs`: 058's `RandomEntranceRow` (`RandomQuestEntranceExcelConfigData`, one
  row per template of an entrance) with `RandomQuestFilter` and `RandomQuestFilterType`, and the
  template rows: `RandomQuestRow` (`RandomQuestExcelConfigData`, params kept as text, with
  `RandomQuestCond` and `RandomQuestContent`, `exclusive_npc_priority`, and the
  `exclusive_npc_list` and `shared_npc_list` text, read from text or an id list), `RandomTemplateRow` with `RandomQuestElem`, and
  `RandomElemRow` with `QuestElemSample` (`RandomQuestElemPoolExcelConfigData`).
- `excel/quest/scenery.rs`: `SubSceneryRow` (`QuestSubSceneryExcelConfigData`): the scrambled id and
  primary scenery columns; the group and suite column is not read.
- `excel/quest/schedule.rs`: `ScheduleTables`, the nine `QuestSchedule*ExcelConfigData` tables of Odette's
  schedule page: days, schedules, buffs, events, stories and endings.
- `excel/quest/snezhnaya_journal.rs`: `SnezhnayaJournalTables`, the Shadow Realm page of the Snezhnaya Adventure
  Journal: its places (`SnezBookTheGreyExcelConfigData`) and the Shadow Wingdrop gadgets.
- `excel/quest/talk.rs`: `TalkRow` (owning main quest, `extraLoadMarkId`, finish execs without
  padding, the client's begin conds as `TalkCond` with trailing blank params dropped, and their
  comb),
  `TalkExec`, `TalkExecType` (3.4's names and the 7.2 ones the data uses) and `TalkTables` with `talks_of`.
- `excel/quest_type.rs`: `QuestCondType`, `QuestContentType` and `QuestExecType`, every 7.2 name
  with its client code, plus official 3.4's `OPEN_BORED`; `TypeName`, a known variant or the raw
  string.
- `excel/reward.rs`: `RewardRow`, `RewardExcelConfigData`'s item list without its padding, with
  the exp and currency columns (`playerExp`, `scoin`, `hcoin` and the rest) folded in as items.
- `excel/role_combat.rs`: 082's client rows: `RoleCombatScheduleRow`, `RoleCombatAvatarConfigRow`
  (guests and opening characters), `RoleCombatDifficultyRow`, `RoleCombatFightRuleRow` with its
  weighted `RoleCombatFightEntry`, `RoleCombatLevelRow`, `RoleCombatExtraLevelTargetRow`,
  `RoleCombatRewardRow`, `RoleCombatMedalRewardRow` and the two one-off reward rows,
  `RoleCombatBuildTagRow` and `RoleCombatBuildRow` (a blessing's steps and
  their builds), `RoleCombatChanceRow` and `RoleCombatChanceEffectRow` (the caches between
  acts).
- `excel/scene.rs`: `SceneRow` with type, subtype, `isAllowMapMarkPoint`, `isDeleteMapMarkPoint`,
  `levelEntityConfig`, `safePoint`,
  `specifiedAvatarList`, `maxSpecifiedAvatarNum`, `mpType` (`SceneMpType`) and
  `is_transient_dungeon`, `WorldAreaRow` (with the 7.2 team and avatar ability group lists,
  `towerPointId` and `terrainType`), `WorldAreaType`, `AreaTerrainType`, `WorldRow`
  (`WorldExcelConfigData`), `CityRow` (`CityConfigData`, its name hash under the scrambled 7.2
  key), `TransPointRewardRow`
  (`TransPointRewardConfigData`, keyed by scene and point, with its groups and unlock areas),
  `MapAreaRow` and `MapAreaState`, the 7.2 `MapLayerRow` (its floor), `MapLayerFloorRow` (its group)
  and `MapLayerGroupRow` (its area list and default floor), `MapTagRow` (`MapTagDataConfigData`, a region switcher
  entry and its city),
  `TeamResonanceRow` with `min_counts` and `TeamResonanceCond`, `HexenzirkelTopicRow` keyed by
  avatar id,
  `SceneTagRow` with `isSkipLoading` and `SceneTagCond`, `LevelTagRow`, `LevelTagGroupsRow` and
  `LevelTagGroup` (7.2's obfuscated keys through serde aliases), `TriggerRow`, `WeatherRow` keyed by `areaID` (with
  `maxHeightStr` as `max_height` and its `templateName`), `WeatherTemplateRow` with `probs`, `WorldLevelRow` keyed by world level, `RefreshPolicyRow`
  and `RefreshType` with `next_refresh` (official `getNextRefreshTimeAndRefreshInterval`; a
  `DayFourInterval` turns at four in the morning), `RefreshCycleRow` (an animal's cooldown and daily
  limit).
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
- `excel/tower.rs`: `LocalTime` (zone-less excel times, `in_zone`), `TowerScheduleRow` with its
  `TowerScheduleDetail`s (padding dropped, a bad time fails the load) and
  `monthlyLevelConfigId`, `commemorativeReward` and `floor_skip` (7.2 `CACGKJMEHFE`),
  `TowerFloorRow` with `floorLevelConfigId`,
  `TowerLevelRow` with `TowerCond`s, `TowerRewardRow` (by reward group and floor index),
  `TowerBuffRow`, `TowerSkipFloorRow` (last period's full star floor index to the last one skipped,
  the 7.2 keys aliased).
- `excel/watcher/mod.rs`: `TriggerConfig` (the shared `triggerConfig`, params padded to five),
  `WatcherPredicate` and `WatcherPredicateType`, `GlobalWatcherRow`, `PushTipsRow` (with its
  `groupId`), `CatalogRow`
  with `CatalogType` (its 3.4 code), `WorldWatcherRow` (7.2's `WorldWatcherConfigData`),
  `LocalLegendRow` and `LocalLegendRewardRow` (the Valiant Chronicles' legends and group rewards).
- `excel/watcher/trigger.rs`: `WatcherTriggerType`, every 7.1 client and 7.2 data `TRIGGER_*` name,
  with the 3.4 enum's code where it has one.
- `excel/widget_seeker.rs`: `WidgetSeekerRow` (`WidgetNewSeekerExcelConfigData`), a kind of target a
  treasure compass marks, with the gadget states that drop its mark.
- `formula/accept_cycle.rs`: `accept_cycle::cycles` and `StepEvent`, the step accepts and
  finishes the accept data orders in a loop (official progress only reaches accepted steps).
- `formula/drop.rs`: `drop::roll`, official `processDropNode` over the drop overlays with the
  randomness passed in, so tests script each draw; `DropError` for official's failed rolls,
  `is_item` (a gun of the shooter too), `reachable_items`, every item a drop can give, `max_items` (official `checkGrantDropItems`'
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
- `index/mod.rs`: `PathHash`, `PathHashRow` and `PathHashIndex`, the hash to pack path lookup of
  `Index/PathHash.json`, with a public `from_rows`.
- `index/names.rs`: `NameIndex` over `Index/Names/<LANG>.json`: `NameKind`, `Lang`, `NameMatch`,
  exact then prefix lookup listing each fitting id once, `name` (an id's least display name in one
  language, else its least alias), `prefixed` (every name of a kind by prefix, for completion);
  rows of an unknown kind are dropped, and a pack before `format_minor` 25 logs a warning;
  `Lang` to and from the i18n `Locale`.
- `json.rs`: `read_json`, `read_rows` with `Presence`, `read_each` for many files side by side, and
  `read_dir` for overlay directories.
- `lib.rs`: Re-exports only.
- `mode.rs`: `mode_or_closed`, which closes an optional mode with one warning when its tables do not
  fit the server, so an older pack still loads.
- `load.rs`: `ResourcePack`: `load` and `load_from` with one thread per requested area, the path
  index slot read when a requested area needs it, the client codec checked at load, accessors
  (`try_activity` and `try_gcg` for a pack without them), `for_tests` and setters, the fish drop
  item check once its areas load, the dangling references by field and the drop cycle count.
- `pack/archive.rs`: `ZipPack`, a pack inside a `.zip`: entry name, link and duplicate checks, the
  root or one-folder layout, `MAX_ENTRY_BYTES` capped reads and the `MAX_PACK_BYTES` total.
- `pack/layers.rs`: Plugin overlays under `Server/`: `install_plugin_overlays` (once per process),
  the rows merged by the pack tool's keys under the pack's own, a key twice in one overlay failing.
- `pack/manifest.rs`: `PackManifest` and `PACK_FORMAT`, the `pack.toml` format major pin; parse
  errors carry line and column. `ClientCodec`, a `client_version`'s protocol codec name (`v72`).
- `pack/mod.rs`: `PackDir` over `PackSource` (directory or zip): opens and validates the pack,
  `exists`, `side_by_side` (many files on many threads, in order; one thread for a zip),
  `read_scripts` through it (a missing folder reads as none) and
  `scene_meta_scripts` (only `Scene/<id>/scene<id>.lua` of those, as `SceneMetaScript`), file reads and listings that refuse
  paths leaving the pack root and read the plugin overlays under `Server/`.
- `quest.rs`: `QuestTables` and its loader: `subs_of`, `accept_candidates`,
  `accept_candidates_of`, `post_quests` (official `findPostQuestSet`), `entrances_of` (official
  `findParentQuestEntrance`), `chapter_begun_by`, `chapter_ended_by`, `locks_point` (a step's
  `LOCK_POINT` exec), `enters_dungeon` (a step's `ENTER_DUNGEON` goal), `lasting_open_states` (each
  step's finish exec writes to the states every quest exec gives one non-zero value),
  `first_end_order` (a main's first `finishParent` step that doesn't roll back), `progress_var` (the
  global var a main's steps count its progress in) and `content_candidates`
  (official `event_quest_map_`: steps by content kind and first param), the inference tables, and
  the talk, giving, bargain, daily task, rand task, coop, personal line and tribal chapter tables
  and `random_entrances` (official `findEntranceConfigVec`), `random_mains`, `random_subs`,
  `random_templates`, `random_elems`, `random_subs_of` and `elem_pool` (official `findElemPoolVec`),
  `group_var_writers`, the sub scenery, holy soil region, quest place, Abyss war level and quest
  resource collection tables and the anecdote and anecdote area tables (the last five optional,
  absent reads empty), the optional quest check, check bonus, quick launch and character topic tables, and
  `mains_of_res_collection` (official `findParentQuestIdSetByResCollection`).
- `server/activity/bonus_schedule.rs`: `BonusActivityScheduleRow`, a row of the optional
  `Server/BonusActivitySchedule.json` (`bonusActivityId`, `beginTime`, `endTime` in UTC).
- `server/activity/cond_group.rs`: `ActivityCondGroupRow` (`condGroupId`, `condIds`: official
  `NewActivityCondGroupExcelConfig`), by group; an unknown field fails the load.
- `server/activity/cond_server.rs`: `ActivityCondDefaultState`, `ActivityCondExec` and
  `apply_cond_server_rows`, the optional `Server/NewActivityCondExcelConfigData.json`
  (`condId`, `defaultState`, `isOnlyMeetOnce`, `meetExec`, `expireExec`: 3.4's server-only cond
  columns) written onto the excel conds; a cond the excel lacks, a repeated cond or an unknown
  field fails the load.
- `server/activity/drop.rs`: `ActivityDrops`, `ActivityDropRow` and `ActivityDropSubject`, official
  `NewActivityDropExcelConfig` from the optional `Server/NewActivityDrop.json` (`activityId`,
  `condId`, `activityDropSubject` of `subjectType` and `dropParam`, `minLevel`, `dropId`) by
  activity and subject set, a later row replacing one; `find` is official `findActivityDrop`.
- `server/activity/exec.rs`: `ActivityDayExec` and `NewActivityActionType`, the optional
  `Server/NewActivityExec.json` (`activityId`, `openDay`, `type`, `param`: official
  `NewActivityExec` with the activity day it ran on) by activity; an activity the excel lacks, a
  day 0 or a repeated row fails the load, and an action no reader runs keeps its name; the
  enum also names the cond exec types feature-activity's `cond/exec.rs` runs, the sale, mail,
  score limit, vintage booth and region search ones included, and the winter camp and find hilichurl ones their kinds run.
- `server/activity/exhibition.rs`: `ExhibitionTables` (`PlayerExhibitionRow`, `ExhibitionSeriesRow`,
  `ExhibitionLuaStorageRow`, `ExhibitionDisplayRow` and their enums), the optional
  `Server/PlayerExhibition.json`, `Server/ExhibitionSeries.json`,
  `Server/ExhibitionLuaStorage.json` and `Server/ExhibitionDisplay.json` (official 3.4
  `ExhibitionExcelConfig`), with the Lua key, series and storage key lookups, the
  `checkLuaWriteExhibition` writer check and the mist trial server keys
  (`ExhibitionServerTrigger`: ids by dungeon and trigger, a reaction count id's reactions; a row
  without its dungeon or reactions fails the load) and `gained_item`, the item an `ITEM_GAIN`
  row counts the gains of; read as `ActivityTables::exhibition`.
- `server/activity/item_limit.rs`: `ActivityItemLimits`, official `NewActivityItemLimitExcelConfig`'s
  reward, drop and avatar limit types by activity type (`reward` and `drop_limit`, official
  `getRewardItemLimitType` and `getDropItemLimitType`, `NONE` for a type without a row, and
  `activity_type`, official `checkAndFindActivityTypeByItemLimitType`) from the
  optional `Server/NewActivityItemLimit.json` (`activityType`, `rewardItemLimitType`,
  `dropItemLimitType`, `avatarLimitType`); a type or a limit type listed twice fails the load.
- `server/activity/mod.rs`: Activity overlay module list.
- `server/activity/schedule.rs`: `ActivityScheduleRow`, a row of the optional
  `Server/ActivitySchedule.json` (`scheduleId`, `activityId`, `beginTime`, `endTime` in UTC:
  official schedule windows), by schedule, read by multi as pack calendar entries; also the
  row of `Server/OpActivitySchedule.json`, whose `activityId` is an `opActivityId`.
- `server/activity/sign_in_schedule.rs`: `SignInScheduleRow`, a row of the optional
  `Server/SignInSchedule.json` (official sign-in windows in UTC), read by the game.
- `server/avatar/card_change.rs`: `AvatarCardChangeRow` and `AvatarCardRepeat`, the optional
  `Server/AvatarCardChange.json` (official `AvatarCardChangeExcelConfig`: per avatar, the transfer
  items of each repeat range), read as `AvatarTables::card_changes`; `repeat_award` is official
  `findAvatarRepeatAward`.
- `server/avatar/exclusive_rule.rs`: `ExclusiveRuleRow` (`id`, `exclusivePlatform`, `ruleType`,
  `objectId`), a row of the optional `Server/ExclusiveRule.json` (official
  `ExclusiveRuleExcelConfig`), `ExclusiveRuleType` and `ExclusivePlatform` with `admits` (official
  `isPsnPlatform`, PS4 and PS5); `AvatarTables::exclusive_object_can_use` reads it.
- `server/avatar/mod.rs`: Avatar overlay module list.
- `server/avatar/recommendation.rs`: `GameplayRecommendationRow` (`avatarId`, `skills`,
  `reliquaries`, `elementReliquaries`, the 7.2 `weapons`) with `RecommendedSkills`,
  `RecommendedMainProps`, `MainPropShare` and `RecommendedWeapon`, a row of the optional
  `Server/GameplayRecommendation.json` (official 3.4 `GameplayRecommendationAvatarConfig`).
- `server/challenge/char_master.rs`: `CharMasterPhaseRow` of the optional `Server/CharMasterPhase.json`:
  the monster waves of one Envisaged Echoes stage phase.
- `server/challenge/ley_line.rs`: Stygian Onslaught's optional overlays: `LeyLineFightRow` (with
  `LeyLineFightMonster` and `LeyLineFightChallenge`) of `Server/LeyLineFight.json`, one boss of a
  season and difficulty; `LeyLinePopularAvatarRow` of `Server/LeyLinePopularAvatar.json`, a
  season's popular characters; `LeyLineReliquaryDropRow` (with `LeyLineDropItem`) of
  `Server/LeyLineReliquaryDrop.json`, an artifact claim's items per domain and resin cost type.
- `server/challenge/mod.rs`: Tower, Theater and Stygian Onslaught overlay module list.
- `server/challenge/role_combat.rs`: `RoleCombatLevelFightRow` (with `RoleCombatFightMonster`), a
  row of the optional `Server/RoleCombatLevelFight.json`: the opponents and countdown of a Theater
  level by its preview and type. `RoleCombatRoundRow`, a row of the optional
  `Server/RoleCombatRound.json`: the dungeon, group and strength affixes of a difficulty's round.
- `server/challenge/tower.rs`: `TowerScheduleOverride`, a row of the optional
  `Server/TowerScheduleOverride.json` pinning one schedule to a UTC window.
- `server/daily_task/attendance.rs`: `DailyAttendanceConfig`, the optional
  `Server/DailyAttendanceConfig.json`: one object of encounter point amounts, each absent key a
  built-in default, an unknown key failing the load; read as `DailyTaskTables::attendance`.
- `server/daily_task/finish_exec.rs`: `DailyTaskFinishExecRow` (`cycleCount`, `finishExec` of
  `DailyTaskAction` with `DailyTaskCondType` and `DailyTaskActionType`), the optional
  `Server/DailyTaskFinishExec.json` keyed by daily task id: 3.4's server-only finish actions and
  quest cycle count, an absent file an empty table, an unknown field or type failing the load;
  read as `DailyTaskTables::finish_execs`.
- `server/daily_task/mod.rs`: Daily task and attendance overlay module list.
- `server/daily_task/pool.rs`: `DailyTaskPoolRow` (`weight`, `tagVec` of `DailyTaskTag`,
  `relatedTag`, `statisfiedCondComb`, `statisfiedCond` of `DailyTaskSatisfiedCond` with
  `DailyTaskConditionType`), the optional `Server/DailyTaskPool.json` keyed by daily task id:
  3.4's server-only `DailyTaskExcelConfigData` columns, an absent file an empty table, an
  unknown field failing the load; read as `DailyTaskTables::pool`.
- `server/drop/chest.rs`: `ChestDropRow` and `ChestDrops`, a drop tag overlay by tag and `minLevel`
  (`Server/ChestDrop.json` for chests, `Server/MonsterDropTag.json` for monsters), with `find` at
  the highest `minLevel` not above a level and `tags`; optional, and a repeated tag and level or a
  tag not starting at level 1 fails the load.
- `server/drop/chest_fix.rs`: `ChestDropFixRow` and `ChestDropFixes`, the optional
  `Server/ChestDropFix.json` community chest drops by scene, group and config id; a chest listed
  twice, or a row with neither `chestDropId` nor `dropTag`, fails the load.
- `server/drop/fish.rs`: `FishDropRow` and `FishDropItem`, the optional `Server/FishDrop.json`
  (a fish's drops past its reward row, its `dropIdList` stand-in); an unknown, repeated or 3.4
  fish, or a line outside its row's catches or with a bad count range, fails the load, and
  `check_fish_drop_items`, run once the drop and item areas load, fails an unknown item or one a
  pool stocking the fish can drop.
- `server/drop/material.rs`: The optional `Server/DropMaterial.json` overlay, whose `autoPick`
  fills `auto_enter_bag` only on a pack whose material excel has no `autoEnterBag` column; an
  item the material excel lacks, or one listed twice, fails the load.
- `server/drop/mod.rs`: `DropRow`, `DropEntry`, `CountRange` and `DropCountLimits` (the row's
  `everydayLimit`, `historyLimit` and `activityLimit`, 0 as none; its `sourceType`), the `Server/DropTable.json` and
  `Server/DropSubTable.json` overlays in one table, both optional; a malformed `countRange`, or
  one whose roll would overflow, fails the load naming file and row.
- `server/drop/reward_control.rs`: `RewardControlRow`, a row of the optional
  `Server/RewardOutputControl.json` (`rewardId`, `sourceType`, `everydayLimit`, `historyLimit`,
  `activityLimit`, 0 as none): official 3.4 `RewardExcelConfig`'s server-only limit type and grant
  counts, read into `DropTables::reward_controls`.
- `server/drop/subfield.rs`: `SubfieldDrops` over the optional `Server/DropSubfield.json` (official
  `DropSubfieldExcelConfig`, `drop_id` the lowest `maxLevel` band holding a level, with its
  `sourceType` item limit type) and
  `Server/EntityDropSubfield.json` (official `EntityDropSubfieldExcelConfig`, `entity` by
  `SubfieldEntityType` and id, `subfield` by name); an entity listed twice fails the load.
- `server/dungeon/challenge_count.rs`: `ChallengeCountRow`, `ChallengeCount` and
  `ChallengeCountEvent`, the optional `Server/ChallengeCount.json` (`challengeId`, `counts` of
  `event` `MONSTER_DIE`, `GADGET_DIE` or `GADGET_STATE`, `param` the monster or gadget id, `state`,
  `paramIndex` the
  counted condition, `otherGroup` the member's group id: what raises a challenge's count) read as `DungeonTables::challenge_counts`; an empty `counts`, a
  `state` off `GADGET_STATE` or missing on it, a repeated id or an unknown field fails the load.
- `server/dungeon/mod.rs`: Dungeon overlay module list.
- `server/dungeon/strengthen.rs`: `StrengthenBasePointRow` and `StrengthenPointRow`, rows of the
  optional `Server/StrengthenBasePoint.json` and `Server/StrengthenPoint.json` (official 3.4's), and
  `StrengthenPointType`.
- `server/gcg/ai.rs`: `GcgDeckAiRow`, `GcgCardAiRow`, `GcgRuleAiRow`, `GcgSkillAiRow`,
  `GcgCharacterAiRow` and `GcgPveRuleRow` (with its `GcgDiceCurve`), the optional
  `Server/Gcg/DeckAi.json`, `CardAi.json`, `RuleAi.json`, `SkillAi.json`, `CharacterAi.json` (skills
  a monster may plan per round) and `PveRule.json` (what an enemy deck plans its rounds with), with
  the rule's optional `monsterThinkMs`; an unknown field fails the load.
- `server/gcg/card_limit.rs`: `GcgCardLimitRow`, the optional `Server/Gcg/CardLimit.json`
  (`{"cardId", "limit"}`, 3.4's server-only deck card copy limit) read as
  `GcgTables::card_limits`; a repeated card or unknown field fails the load.
- `server/gcg/card_preview.rs`: `GcgCardPreviewRow`, the optional `Server/Gcg/CardPreview.json`
  (`{"cardId"}`, a card 3.4's server-only `is_need_preview` sets) read as
  `GcgTables::card_previews`; a repeated card or unknown field fails the load.
- `server/gcg/match_name.rs`: `GcgMatchNameRow`, the optional `Server/Gcg/MatchName.json`
  (`{"isInternalServer", "name"}`, official 3.4's card game AI seat names) read as
  `GcgTables::match_names`; an unknown field fails the load.
- `server/gcg/mod.rs`: Card game overlay module list.
- `server/gcg/pick_draft.rs`: `GcgPickDraftRow`, the optional `Server/GCGPickDraft.json` (card
  game pick draft rules by business type, game id and match id: rounds with picker, pick number
  and optional duration, the candidate source and count) read as `GcgTables::pick_drafts`; a
  repeated key, an unknown field or rounds that cannot finish (`check`: in order, each seat 1
  to `PICK_SEAT_CHARACTERS_MAX` picks, no more than `count`) fail the load.
- `server/group_link_default.rs`: The optional `Server/GroupLinksBundleDefault.json` overlay
  (`bundleId`, `isDefaultActivate`), written onto the group link bundle rows; a bundle the excel
  lacks, or one listed twice, fails the load.
- `server/home/auto_gen.rs`: `HomeBlockCenter`, official `ConfigHomeBlockAutoGen` (`centerPos`,
  `centerRot`) by scene and block, from the optional `Server/HomeworldSceneAutoGen/<scene>.json`;
  an unknown key fails the load.
- `server/home/group.rs`: `HomeGroupConfig`, official `ConfigHomeworldGroup` read from the
  optional `Server/HomeworldGroup/<jsonName>.json` of each `GroupFurnitrue` piece (`radius` and
  `height` optional, `sceneGroupMap`, `groupUnits`); a size of 0 or below, a unit that is not
  `VirtualFurnitrue` or listed twice, or a group two pieces name fails the load.
- `server/home/mod.rs`: Serenitea Pot overlay module list.
- `server/home/wood.rs`: The optional `Server/HomeWorldWood.json` overlay (`{"woodId",
  "exchangeLimit", "refreshType", "materialList"}`, 3.4's server-only wood exchange columns,
  source label `Extracted`) written onto the wood rows; a wood without a row takes the seed 50, the
  excel's `materialList` wins over the overlay's; an unknown or repeated wood, a limit of 0 or a
  refresh type other than weekly fails the load.
- `server/item/limit.rs`: `ItemLimits`, `OutputLimit`, `ItemLimitKey` (official `ItemIndexKey`)
  and `ItemLimitRefresh`, official `ItemLimitExcelConfigMgr`'s output caps from the optional
  `Server/ItemLimit.json` (`itemLimitType`, `itemType`, `indexValue`, `outputLimit`,
  `isForbidOutput`, `isForbidAlert`, `isAllowUnspecifiedItemLimit`) and
  `Server/OutputControlLimit.json` (`itemLimitType`, `refreshType`, `everydayLimit`,
  `historyLimit`, `activityLimit`) overlays, read into `ItemTables::item_limits`; a key capped
  twice under one type, a key whose rows disagree on other sources, or a type given two refresh
  rows, fails the load.
- `server/item/main_prop_guarantee.rs`: `MainPropGuaranteeRow`, the optional
  `Server/ReliquaryMainPropGuarantee.json` (official 3.4 `ReliquaryMainPropGuaranteeExcelConfig`:
  each row's main prop depot, its count range `ceil(range * base)`), read into
  `ItemTables::main_prop_guarantees`; an unknown main prop or a range without two ends fails the
  load.
- `server/item/material_delete.rs`: `MaterialDeleteRow`, `ExpireRule` and `RoundType`, the optional
  `Server/MaterialDelete.json` overlay of expiring materials (official 3.4
  `MaterialDeleteExcelConfig`: `id`, `expireType`, `expireTimeParam`, `returnItemMap`,
  `roundType`), read into `ItemTables::material_deletes`; a non-material, a zero count down, a
  delay outside 1 to 54 weeks, a bad date, a seed with returns or a bad return fails the load.
- `server/item/mod.rs`: Item limit, expiry and artifact stat overlay module list.
- `server/item/reliquary_weight.rs`: The optional `Server/ReliquaryMainStatWeight.json`,
  `Server/ReliquarySubStatWeight.json` and `Server/ReliquaryPowerupWeight.json` overlays, written
  onto the main prop, affix and power up rows; a weight for an id the excel lacks, or one id
  weighted twice, fails the load.
- `server/quest/accept.rs`: `AcceptData` and `OverlaySource` (`Curated` seen in game or
  maintainer-confirmed, `Inferred` hand-written and unchecked, `Extracted` server-only overlay
  rows), the optional
  `Server/QuestAccept.json` overlay of accept conds, begin execs, finish execs (appended after
  the binout's own), gain items (`{"itemId",
  "count"}`), the exclusive and shared NPC, exclusive place lists and priority (written only
  onto a sub quest listing none) and the finish and fail combs the 7.2 binout leaves
  `LOGIC_NONE`; `seededFrom` is
  accepted and ignored; a repeated `subId` or an unknown key fails the load.
- `server/quest/coop_point.rs`: `index_quest_points`, the optional `Server/QuestCoopPoint.json`
  (`subId`, `coopPointList`: the quest excel's server-only coop points) read as
  `CoopTables::quest_points`; a point the excel lacks, a repeated quest or an unknown key fails,
  and `keep_whole_hangouts` keeps only the rows of the coop series' mains (`hangout_mains`)
  whose every step has one.
- `server/quest/coop_point_end.rs`: `apply_point_ends`, the optional `Server/CoopPointEnd.json`
  (`id`, `endQuestList`, `endMainCoop`: 3.4's server-only coop point columns) written onto the
  excel points a column at a time, the excel's own winning; an unknown or repeated point fails.
- `server/quest/group_var_writer.rs`: `GroupVarWriterRow`, `GroupVarEvent` and `GroupVarOp`, the
  optional `Server/GroupQuestVarWriter.json` (a server resource holding group var writes) read as
  `QuestTables::group_var_writers` by group; a stray `param` or `configId` fails the load.
- `server/quest/mod.rs`: Quest overlay module list.
- `server/quest/video_key.rs`: The optional `Server/QuestVideoKey.json` overlay (`parentQuestId`,
  the `videoKey` u64 as a decimal string, an optional `aesKey` string), written onto
  `MainQuestRow::video_key` and `aes_key`; a main the excel lacks, or one keyed twice, fails
  the load.
- `server/reward_plan.rs`: `RewardPlan` and `RewardPlanOption`, the optional
  `Server/BattlePassRewardPlan.json` (`scheduleId`, `plan`, `options` of `optionValue`,
  `optionFlag` and `battlePassPlan`), written onto `BattlePassScheduleRow::reward_plan`; a schedule
  the excel lacks, one listed twice, a row without options, or an option value that is no level
  band fails the load.
- `server/world/arc_light.rs`: `ArcLightRow`, the optional `Server/ArcLight.json` read as
  `SceneTables::arc_lights`: the arc light that starts at a group's gadget, by group and config id.
- `server/world/death_zone.rs`: `DeathZoneConfig`, the optional `Server/ConfigDeathZone.json`
  (official `death_zone/ConfigDeathZone.json` rows: `id`, `isDefaultOpen`, optional `level`,
  `groupList`, `polygonList`), read as `ExplorationTables::death_zones`; a zone listed twice, or a
  group two zones list, fails the load.
- `server/world/gadget_controller.rs`: `GadgetControllerRow`, the optional fan-made
  `Server/GadgetController.json` overlay naming each gadget's controller script (official
  `server_script`, which 7.2 lacks); a gadget listed twice fails the load.
- `server/world/level_bank.rs`: `LevelBankRow`, the optional `Server/LevelBank.json` read as
  `AbilityTables::level_banks`: one kind of stuff a bank keeps, its most, the team's server values it
  counts in, the team ability and the Lua calls that empty the bank.
- `server/world/gadget_curve.rs`: `GadgetCurvePathRow`, the optional `Server/GadgetCurves.json` read as
  `GadgetTables::curve_paths`: the curves scripts send gadgets along, by scene and curve id.
- `server/world/maglev_line.rs`: `MaglevLineRow`, the optional `Server/MaglevLine.json` read as
  `SceneTables::maglev_lines`: the maglev curves of a scene players may ride.
- `server/world/mod.rs`: Open world overlay module list.
- `server/world/regional_play.rs`: `RegionalPlayConfigs`, the optional
  `Server/ConfigRegionalPlay.json` (official `regional_play/ConfigRegionalPlay.json`, plays by name:
  `playType`, `bindScene`, `abilityGroupNameList`, `isTeam`, `varList`, `offeringID`, the
  subclasses' SGV names as `PlaySgvNames`), read as
  `ExplorationTables::regional_plays`; `RegionalPlayVarType` with its id and name, lookups by
  scene and by var; a scene two plays bind, or a var type two plays list, fails the load.
- `server/world/scene_ability_group.rs`: `SceneAbilityGroups` over the optional
  `Server/SceneAbilityGroup.json` (`SceneAbilityGroupRow`: scene, team and avatar ability group
  names, an optional `GroupOutline`), read as `SceneTables::scene_ability_groups`; `of_scene` lists
  a scene's rows and `SceneAbilityGroup::holds` checks a position; a row that could hold nothing
  fails the load.
- `server/world/spawn.rs`: `WorldSpawnRow` and `WorldSpawn`, the fan-made `Server/WorldSpawns.json`
  overlay (Grasscutter's `Spawns.json` shape, plus an optional `refreshId`) keyed by scene and
  group, required once asked for.
- `server/world/team_ability_zone.rs`: `TeamAbilityZones` over the optional
  `Server/TeamAbilityZone.json` (`TeamAbilityZoneRow`: ability name, scene, `bottom`, `top` and an
  outline of `ZonePoint`s), read as `SceneTables::team_ability_zones`; `abilities_at` lists the
  names whose outline and height band hold a position; a blank name or a `bottom` above `top`
  fails the load.
- `server/world/viewpoint_oneoff.rs`: `ViewpointOneoffRow` and `ViewpointOneoffs`, the optional
  `Server/ViewpointOneoff.json` overlay (048: viewpoints one-off against their script) by group
  and config id, read into `SceneTables::viewpoint_oneoffs`; one listed twice fails the load.
- `server/world/vision.rs`: `VisionRow` and `VisionRows`, the `Server/VisionLevel.json` overlay
  (040) by level name with `iter` over every row, read into `SceneTables::vision`; empty when the
  pack has none.
- `table.rs`: `Row`, `Table` (sorted, binary search, duplicate and key-0 rules) and `MultiTable`.
