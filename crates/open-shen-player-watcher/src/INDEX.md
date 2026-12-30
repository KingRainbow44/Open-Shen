# Index of `src/`

Sources of `open-shen-player-watcher`. Owners add their watchers on `Login`; the burst at rank
2400 runs the global pass and lists them.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `add` (official `addWatcher` with its change notify; a watcher already at its target
  fires `WatcherProgressed` at once, others refresh), `add_from` (`add` starting a watcher not
  live at a given progress, not its save), `add_all` (`add` for each, the combat
  grants redone once at the end), `remove`, `delete` (official `delWatcher`: no change notify,
  a dormant save dropped too), `delete_kind` (`delete` for every live or dormant watcher of one
  kind), `progress`, `saved_progress` (a dormant watcher's
  saved progress, before its owner re-adds it), `report`,
  `report_with` and `report_with_cx` (`Leaf` kinds only; the last hands the matcher a `Cx` with
  the watcher's vars), `set_leaf_refresh` (a leaf's refresh for its kind, run on add
  like a server watcher's), `finish`, `add_raw` (official
  `tryAddWatcherProgress` on a bare row id), `Step` (`Mark` also records a var, `Sub` stops at 0), and
  `apply`, which emits `WatcherProgressed` and retires a finished global watcher, and
  `pay_rewards` (rewards checked together, the caller's mark, then each reward the output limits
  allow).
- `client/mod.rs`: `WatcherEventNotify` (client watchers only, every kind with the bare id),
  `WatcherEventTypeNotify` (client watchers of the 3.4 type code, or of a post-3.4 type by its
  7.2 code from the protocol's client codes, whose filled params, as numbers, equal the list),
  `WatcherChangeNotify` once the burst has run, `WatcherAllDataNotify` of every
  live watcher, and the `COMBAT_CONFIG_COMMON` ability grant (official
  `processAbilityGroupOnAddWatcher`): each live watcher's `params[1]` ability group, limited to
  avatars holding the `params[2]` feature tag when set, written to every formal and trial
  avatar's `GrantedAbilities` under `Watcher` when such a watcher is added or removed and on
  `AvatarObtained`; a hold defers those refreshes to one at its end, and a nested hold leaves
  it to the outer one.
- `client/stage.rs`: `COMBAT_MULTICOND_CONFIG_COMMON` (official
  `CombatMulticondConfigCommonWatcher`): `WatcherEventStageNotify` adds to the stage's var when the
  stage is in `params[1]`, then sets progress to the lowest (`params[2]` 1, AND) or highest (2, OR)
  stage count; another logic code keeps the count only.
- `event.rs`: `WatcherProgressed`, `PushTipsChanged`.
- `global/legend.rs`: The Valiant Chronicles: the Local Legends met, `TakeLocalLegendRewardReq` against a
  group's finished world watchers, `ViewLocalLegendReq`, `LocalLegendInfoNotify` and the
  `player-watcher/legends` save part.
- `global/mod.rs`: Global watchers: the login pass (official `onLogin`, every predicate kind as
  `checkGlobalWatcherPredicateConfig`), `on_quest_finished`, `on_current_avatar_changed` and
  `on_gcg_level_up` (official `onFinishQuest`, `onChangeAvatar`, `onGCGLevelUp`), `finish`
  (official `finishGlobalWatcher`, which starts the push tips and sends
  `CataLogNewFinishedGlobalWatcherNotify` for a watcher a catalog syncs) and `catalog_all_data`
  (the burst's `CataLogFinishedGlobalWatcherAllDataNotify`).
- `global/push_tips.rs`: `PushTipsState`, `PushTips` (`state`), `start` (official
  `internalAddPushTips` and its change notify), `read_finish` (official `onPushTipsReadFinish`: a
  held tip not finished turns `Read` with a change notify) and its `PushTipsReadFinishReq` (the
  response echoes the tip after the notify), `PushTipsAllDataNotify`, `take_reward` and its
  `GetPushTipsRewardReq` (official `takePushTipsReward`:
  every tip known, started and not finished or the batch is refused, the rewards checked together
  under `PUSH_TIPS_REWARD` through `pay_rewards`, then every tip `Finish`, the grant, one change
  notify; the response echoes the list).
- `global/world_watcher.rs`: `on_spawned`, the owner of 7.2's `WorldWatcherConfigData`: every row
  not disused is a `World` watcher from spawn, and a finished one stays live.
  `WorldWatcherAllDataNotify` in the login burst, `UpdateWorldWatcherNotify` on a change once the
  burst ran, `take` and its `TakeWorldWatcherRewardReq` and batch request (a row known, not disused,
  finished and not taken is marked taken, then its reward granted under `WORLD_WATCHER`; the batch
  takes each row on its own and its reply lists only the taken ones).
- `input/mod.rs`: `WatcherEvent` (`BossKilledByHate` is official `MonsterBeKilledByHateListEvent`,
  `GalleryTimeUp` official `GalleryTimeUpEvent`, `ScenePlayBattleSettled` and
  `ScenePlayBattleSettleResult` official `ScenePlayBattleSettleEvent` and its result event,
  `MpPlayBattleSettled` official `MpPlayBattleSettleEvent`, `CrucibleMaxScore`, `CrucibleMaxBall`
  and `CrucibleBallSubmitted` official `CrucibleMaxElementScore`, `CrucibleSubmitMaxBall` and
  `CrucibleSubmitBall` from the game seam, `VehicleEntered` and `VehicleExited` official
  `EnterVehicleEvent` and `ExitVehicleEvent` with the 3.4 vehicle type code, `VehicleDashed`
  official `VehicleDashEvent` from the game seam, `VehicleKilled`
  official `VehicleKilledEvent` (type code, killed by a monster), `GroupActionMarked`
  official `GroupMarkPlayerActionEvent`, `DungeonFinished` from player-core's event with the run's
  mode, `DailyTaskFinished`, `MonsterDied` official `RoundMonsterDieEvent` (with the script area and
  describe id) and `MpMonsterKilled`
  official `MpKillMonsterNumEvent`, `KilledWithoutVehicle` official
  `KillMonstersWithoutVehicleEvent` from the game seam, `ChestOpened` with the chest's and its
  group's areas, `WeeklyBossKilled` official `WeeklyBossKillEvent`, fed after a
  weekly boss domain's `DungeonFinished` or by the seam for an open-world kill, `LoggedIn`,
  `WorldLevelLimitChanged` from the `WorldLevelLimit` prop, `ElementEnergyItemUsed`,
  `GadgetInteractConsumed` (with the interact id), `GadgetInteractable` (official
  `GadgetInteractableEvent`) and `GadgetKilledByAbility` (official
  `KillGadgetsBySpecificSkillEvent`) from the game seam, `MpAreaGathered` (official
  `MpAreaGatherTimesEvent`), `WorldGathered` (official `WorldGatherEvent`), `PlatformStarted`,
  `TalkCompleted`, `ClimateAreaEntered`, `EnvAnimalCaught` (official `EnvAnimalEvent`) and
  `AnimalCaptured` (official `CaptureSuccEvent`) from the game seam, `AvatarPromoted` with the avatar's
  element (none for the traveler), `AvatarObtained` (official `ObtainAvatarEvent` with the row's
  weapon type and the avatar's current element), `ElementTypeChanged`, `ExpeditionStarted`, `ExpeditionFinished`
  with the row's city,
  `SkillUpgraded`, `FetterLevelUpdated` from player-core's `FetterLevelUp`, `RelicChanged`
  (official `WearOrTakeOffEquipEvent` for a formal avatar's
  artifact, with what it wears after that step), `DungeonTeamDone` (fed after a `DungeonFinished`,
  the most of the player's field avatars sharing a current element), `DungeonEntryToBeExplored`
  (official `DungeonEntryChangeToBeExploredEvent`) and `PointJumped` from the game
  seam, `ShieldSourceNumUpdated` (official `ShieldSourceNumUpdateEvent`) from the game seam, and
  `input/stats.rs`'s `Interval`,
  `IntervalAbilityStates`, `IntervalHurtByAbility` and `RecordRaised`, `KilledByAbility` official
  `KilledBySpecificAbilityEvent` from the game seam), `ChallengeSuccess`, `WeeklyBoss`, `EventKind`,
  `SceneClass`,
  `feed` (official `onBaseEvent`; `LoggedIn` skips a watcher an add made new during that login,
  as official raises `PlayerLoginEvent` before the later comps' logins add theirs) and the
  `PlayerEvent` translation (forge and furniture make reasons skipped, as official); `feed` counts
  a weapon or artifact level-up and a `GadgetInteractConsumed` into `UpgradeCounters` first.
- `input/stats.rs`: Official `PlayerWatcherComp`'s collectors, on the player's game time:
  `skill_used` (the 15 s skill window; above 2 energy skills it steps each
  `USE_ENERGY_SKILL_NUM_TIMELIMIT` watcher whose p0 the count reaches, once per 15 s),
  `element_reaction` (official `ElementReactionStatCollector`: `ReactionStats`, the 2 s window,
  kept only while the player holds an `ELEMENT_REACTION_TIMELIMIT_NUM`, `_KILL_NUM` or
  `_DAMAGE_NUM` watcher; above 2 reactions each such watcher steps, once per 2 s, when every
  `type:num` pair of its p0 has that many distinct targets, killed or damaged ones for the last
  two), `mark`, `mark_ability_state` and `hurt_by_ability` (flags the 1 s timer, judged at each
  tick's due time, feeds as
  `Interval`, `IntervalAbilityStates` and `IntervalHurtByAbility`, then clears; only
  `SceneObj_Storm_Lightning` is kept, official `ALLOW_ABILITY_NAME_SET`), `state_code` (3.4's `ConfigElementType` bits, as the 7.2 client keeps them), `Records`
  (saved, each only rises, `RecordRaised` on a rise), `raise_dash`, `raise_fly`,
  `raise_critical_damage`, `ability_state_passed` (a monster's state held above 2999 ms with a
  3.4 bit, as `AbilityStatePassed`), `is_animal` (feature tag 9001), and `motion_changed`
  (`MotionTimes` on the avatar: a dash start shake, a climb, a dash or glide starting, a stop
  raising its record, a running one raising it at most every 2 s; no fly record in a transfer).
- `lib.rs`: `PLUGIN` (adds player-core), the burst rank, the login burst, the `Spawned` hook that
  adds the world watchers, the `Login` hook that starts the stats timer.
- `persist.rs`: `WATCHERS`, the `player-watcher/watchers` entry: every watcher loads dormant with
  its vars, tips the pack lost are dropped, an unknown tip state loads `Finish`; the upgrade
  counters, the interact counts, the records and the taken world watchers ride along (an older
  save loads none of the last three).
- `proto.rs`: Generated `open_shen.player_watcher` messages and the lock test.
- `report.rs`: `TypeReport`, `report`: the global rows per trigger type and whether a handler
  moves them; `render_text` and `render_json` for the game's `watcher-report`.
- `state/counters.rs`: `UpgradeCounters` (official `PlayerItemComp`'s level-up counts): each weapon
  level, weapon promote level and artifact rank's level a change passed, capped as official,
  and each gadget's finished interacts (official `PlayerSceneComp`'s); only refreshes read them.
- `state/mod.rs`: `WatcherKind` (saved codes), `WatcherId`, `WatcherConfig`, `WatcherProgress`,
  `WatcherStatus`, `Watchers`, `Vars` (official `var_map_`), `Saved` (a dormant watcher's
  progress and vars), `WatcherIndex` (with `holds`); a live watcher keeps, runtime only, when an add made it new.
- `table/avatar/equip.rs`: `WEAPON_UPGRADE`, `WEAPON_PROMOTE`, `RELIQUARY_UPGRADE`,
  `RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL` (refreshes read the upgrade counters, the artifact ones
  only with trace back `1`), `SPECIFIED_WEAPON_UPGRADE` and `SPECIFIED_WEAPON_AWAKEN`
  (refreshes read the bag), and `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE` and
  `ANY_RELIQUARY_UPGRADE_NUM` (each enhance request, level-up or not),
  `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` (the levels an artifact of rank p0 or above gains),
  `ANY_WEAPON_UPGRADE_LEVEL` (the levels any weapon gains),
  `ANY_TPS_WEAPON_ACCESSORY_NUM_REACH` and `TPS_WEAPON_ACCESSORY_NUM_REACH` (the shooter's guns and
  their accessories, read from the bag),
  `WEAR_RELIQUARY` (a wear
  reaching p0 artifacts adds, a take-off leaving one below p0 subtracts) and `RELIQUARY_SET_NUM`
  (an avatar starting or stopping to wear the same-set count, empty read as 4, of one set at rank
  p0 or above), whose refreshes set progress to the formal avatars matching, and `worn_relics`.
- `table/avatar/mod.rs`: `avatar_filter_param` (official `getAvatarFilterParam` on the formal
  avatar,
  shared with the global predicates), `OBTAIN_AVATAR` (p0 the filter type, 1 avatar id, 2 weapon type, 3 element,
  p1 the value; the slot order is the human's), `PLAYER_LEVEL`, `AVATAR_UPGRADE`, `AVATAR_PROMOTE`,
  `AVATAR_PROMOTE_EXCLUDING_PLAYER` (p0 the promote level, p1 the element; the traveler never
  counts) and their refreshes, `ELEMENT_TYPE_CHANGE` (the new element), `AVATAR_EXPEDITION` (an
  empty p0 or one listing the expedition's city), `START_AVATAR_EXPEDITION` (every start),
  `SHIELD_SOURCE_NUM` (an avatar's shield abilities above 2 and at least p0),
  `FETTER_LEVEL_AVATAR_NUM` (step and refresh set it to the formal avatars at friendship p0 or
  above), the post-3.4 `ANY_AVATAR_UPGRADE_LEVEL` (every level any avatar gains) and
  `UPGRADE_TALENT`
  (its refresh: every skill
  and core proud skill level past the first over the formal avatars' depots, the core proud
  level being the talent count).
- `table/item.rs`: `OBTAIN_MATERIAL_NUM`, `OBTAIN_ITEM_NUM`, `POSSESS_MATERIAL_NUM`,
  `OBTAIN_RELIQUARY_NUM`, `COST_MATERIAL`, `CONSUME_RESIN` (Original Resin paid), `USE_ITEM`,
  `COLLECT_SET_OF_READINGS` (every book of the reading set ever obtained, also its refresh).
- `table/mod.rs`: `TriggerHandler`, `TriggerMode` (`Server` with an optional refresh, `Client`,
  `Leaf`, `Stage`), `Provenance`, `Cx`, the sorted `HANDLERS` and `handler`, `id_set` (a `;` or
  `,` separated param, public for leaf owners); `table/` holds the handlers. The 17 post-3.4
  client types the 7.2 client reports by code are `Recovered` client entries;
  `ANY_RANK_LEVEL_RELIQUARY_UPGRADE_LEVEL` is a `Recovered` server entry and
  `TOWER_STARS_NUM_CROSS_BP_SCHEDULE` (feature-tower) and `FINISH_CHAPTER` (the game seam, which
  installs its refresh) `Recovered` leaves, each on a reading the human confirmed; the three
  `*_AREA_EXPLORE_PERCENT` kinds (feature-exploration) and the six activity play level kinds
  (feature-activity's `play::level`) are on an assumed reading; the two
  `*_UNLOCK_ANY_SPECIFIC_AREA` kinds,
  `ANY_AVATAR_UPGRADE_LEVEL` and `ANY_WEAPON_UPGRADE_LEVEL` are `Recovered` server entries and
  `BEYOND_FINISH_PLAY_CNT_REACH` a `Recovered` leaf nothing reports yet, likewise assumed;
  `CONSUME_RESIN` is a `Recovered` server entry and `REUNION_FINISH_WATCHER` a `Recovered` leaf
  feature-reunion reports (084 "Reunion Gifts").
  `Leaf` kinds: `TRIGGER_GACHA_NUM`, reported by feature-gacha's wish, and
  `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_OPEN_BLOSSOM_CHEST`, `TRIGGER_FINISH_BLOSSOM_PROGRESS`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER`, `TRIGGER_FINISH_ROUTINE`,
  `TRIGGER_CITY_REPUTATION_FINISH_REQUEST`, `TRIGGER_CITY_REPUTATION_LEVEL`,
  `TRIGGER_HUNTING_FINISH_NUM`, `TRIGGER_HUNTING_FAIL_NUM` and `TRIGGER_OFFERING_LEVEL`, reported
  by feature-exploration, which installs the city, reputation and offering refreshes;
  `TRIGGER_OBTAIN_WOOD_TYPE` and `TRIGGER_OBTAIN_WOOD_COUNT`, reported by feature-home, which
  installs the type refresh;
  `TRIGGER_MAIN_COOP_SAVE_POINT_AND`, `TRIGGER_MAIN_COOP_SAVE_POINT_OR` and
  `TRIGGER_MAIN_COOP_VAR_EQUAL`, reported by the game seam from player-quest's coop events;
  `TRIGGER_UNLOCK_SPECIFIC_ANIMAL_CODEX`, reported by feature-achievement's codex;
  `TRIGGER_EXHIBITION_ACCUMULABLE_VALUE` and `TRIGGER_EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM`,
  reported by feature-activity, which installs the first's refresh;
  `TRIGGER_EFFIGY_CHALLENGE_V2_FINISH_ROOM`, `TRIGGER_CHAR_AMUSEMENT_FINISH_STAGE_ID`,
  `TRIGGER_CHESS_REACH_LEVEL`, `TRIGGER_FINISH_DAILY_DELIVERY_NUM`,
  `TRIGGER_IRODORI_FINISH_FLOWER_THEME`, `TRIGGER_IRODORI_FINISH_POETRY_THEME`,
  `TRIGGER_FINISH_FIND_HILICHURL_LEVEL`, `TRIGGER_FUNGUS_FIGHTER_CAPTURE_FUNGUS`,
  `TRIGGER_FUNGUS_FIGHTER_CULTIVATE_FUNGUS`,
  `TRIGGER_VINTAGE_FINISH_CAMP`, `TRIGGER_VINTAGE_COLLECT_DECORATION_NUM`,
  `TRIGGER_DUNGEON_MIST_TRIAL_STAT`,
  `TRIGGER_FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`,
  `TRIGGER_LUMINANCE_STONE_CHALLENGE_SCORE_REACH`, `TRIGGER_TREASURE_SEELIE_DONE_REGION`,
  `TRIGGER_GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS`,
  `TRIGGER_ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_CAMP`, the four
  `TRIGGER_FLEUR_FAIR_DUNGEON_FINISH_*` kinds and `TRIGGER_FLEUR_FAIR_DUNGEON_MISSION_FINISH`,
  reported by feature-activity. `TRIGGER_QUEST_GLOBAL_VAR_EQUAL`,
  `TRIGGER_DAILY_TASK_VAR_EQUAL`, `TRIGGER_GALLERY_BALLOON_REACH_SCORE`,
  `TRIGGER_GALLERY_FALL_REACH_SCORE`, `TRIGGER_COIN_COLLECT_RESULT_REACH` and
  `TRIGGER_FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN`, `TRIGGER_SIT_DOWN_IN_POINT`
  and `TRIGGER_FULL_SATIATION_TEAM_AVATAR_NUM` are the game seam's, which installs the first two's
  refreshes and the last's; `TRIGGER_USE_ENERGY_SKILL_NUM_TIMELIMIT` and
  the three `TRIGGER_ELEMENT_REACTION_TIMELIMIT_*` kinds are moved by `input/stats.rs`.
  `TRIGGER_DO_COOK`, `TRIGGER_SKILLED_AT_RECIPE`, `TRIGGER_DO_COMPOUND`, `TRIGGER_DO_FORGE`,
  `TRIGGER_FORGE_WEAPON`, `TRIGGER_DO_COMBINE`, `TRIGGER_COMBINE_ITEM`, `TRIGGER_UNLOCK_RECIPE`,
  `TRIGGER_UNLOCK_SPECIFIC_RECIPE_OR` and `TRIGGER_UNLOCK_SPECIFIC_FORGE_OR` are feature-craft's,
  which installs the recipe and forge refreshes and reads `table::id_set`. `TRIGGER_FINISH_TOWER_LEVEL`, `TRIGGER_DONE_TOWER_STARS` (with its
  refresh), `TRIGGER_TOWER_STARS_NUM`, `TRIGGER_DONE_TOWER_UNHURT` and
  `TRIGGER_DONE_TOWER_GADGET_UNHURT` are reported by feature-tower. `TRIGGER_BUY_SHOP_GOODS`,
  `_AND`, `_ITEM_ID` and `_COUNT` are feature-shop's. The home formula, craft,
  level, coin, companion talk, reward, fetter and music kinds are feature-home's, and the home
  limited shop buy is the game seam's. Feature-home also reports the arrangement kinds (comfort
  level, suite type, furniture count, module comfort, arranged furniture, each with its refresh),
  the companion shown kinds, the own home and room entries, the sowing kind (`HOME_DO_PLANT`)
  and the crop harvest kinds (`HOME_GATHER_COUNT`, `HOME_FIELD_GATHER_COUNT`). The card game's card,
  character card, world star, valid deck, gold face, character gold face, proficiency, hard
  character and boss challenge kinds, each with its refresh, are feature-gcg's;
  `TRIGGER_GCG_OBTAIN_COIN`, `_FINISH_WEEK_CHALLENGE` and `_CHALLENGE_PROGRESS` have no entry,
  as nothing raises them yet.
- `table/player.rs`: `LOGIN` and `ACCUMULATE_DAILY_LOGIN` (a login on a later reset day than the
  last, none while the daily reset holds a later day; the refresh counts the login a watcher was added in), `WORLD_LEVEL_UP` (the limit crossing
  p0; the refresh reads the stored limit).
- `table/quest.rs`: `FINISH_QUEST_AND`, `FINISH_QUEST_OR`, `FINISH_PARENT_QUEST_AND`,
  `FINISH_PARENT_QUEST_OR`, through player-core's quest conds, and `DAILY_TASK`.
- `table/stats.rs`: `FLY`, `DASH`, `CLIMB`, `CUR_AVATAR_HURT` (each `Interval` of its activity),
  `CUR_AVATAR_ABILITY_STATE` (p0 in the tick's state bits), `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY`
  and `KILLED_BY_SPECIFIC_ABILITY` (p0's names, `;` or `,` separated, list the tick's or the
  death's ability), `MAX_DASH_TIME`, `MAX_FLY_TIME` and
  `MAX_FLY_MAP_DISTANCE` (progress set to the record, the last only above 0, on a rise and as
  their refresh), and `ABILITY_STATE_PASS_TIME` (p0's state bit held at least p1 ms).
- `table/world/challenge.rs`: `FINISH_CHALLENGE` (dungeon or scene, group, challenge id or index),
  `FINISH_CHALLENGE_IN_DURATION`, `FINISH_CHALLENGE_LEFT_TIME`, fed by the game seam.
- `table/world/dungeon.rs`: `FINISH_DUNGEON`, `TAKE_DUNGEON_FIRST_PASS_REWARD` (its refresh reads
  player-core's passed dungeons) and `MP_DUNGEON_TIMES` (co-op runs), on `DungeonFinished`, and
  `WEEKLY_BOSS_KILL` (any weekly boss domain run, or an open-world kill whose `group:config` p0
  lists), `WORLD_BOSS_REWARD` (each open-world boss chest take; with p0 set its refresh raises
  it to player-core's lifetime takes), `DONE_DUNGEON_WITH_SAME_ELEMENT_AVATARS` (p0 or more
  field avatars of one element at the win), `LEVEL_AVATAR_FINISH_DUNGEON_COUNT` (a p2 dungeon
  won with an own field avatar of p1 at level p0, the order the human ruled) and
  `DUNGEON_ENTRY_TO_BE_EXPLORED` (entrance p0).
- `table/world/mod.rs`: `GROUP_NOTIFY` (the action tuples, the group area's city and the listed
  areas), `OPEN_CHEST_WITH_GADGET_ID` (any scene, the chest group's city and areas), `MONSTER_DIE` (a co-op kill only with
  `可联机`), `MONSTER_CATEGORY_DIE` (the handbook category code, the same co-op rule),
  `STEAL_FOOD_TIMES` (`MpAreaGathered` in a listed area), `MP_KILL_MONSTER_NUM` (describe ids),
  `MP_KILL_MONSTER_ID_NUM`, `ELEMENT_BALL`, `UNLOCK_GATE_TEMPLE` (the gadgets, the area's city and the listed areas; with no city its
  refresh reads the interact counts), `KILL_MONSTER_IN_AREA` (the script areas, describe ids),
  `INTERACT_GADGET_WITH_INTERACT_ID`, `GADGET_INTERACTABLE` (gadget p0),
  `KILL_GADGETS_BY_SPECIFIC_SKILL` (p0 the abilities, p1 the gadgets, p2 the groups, empty any),
  `KILL_MONSTERS_WITHOUT_VEHICLE` (p0 the monsters, p1 the groups, empty any),
  `WORLD_GATHER` (groups or point types, never both), `TAKE_GENERAL_REWARD` (the gadgets),
  `GROUP_VARIABLE_SET_VALUE_TO` (the groups, the name, the value), `PLATFORM_START_MOVE`,
  `TALK_NUM`, `ENTER_CLIMATE_AREA`, `CAPTURE_ENV_ANIMAL_REACH_NUM` (the gadget or monster ids) and
  `CAPTURE_ANIMAL` (p0 the net, p2 a match tag, p3 the monsters, p1 assumed the describe ids).
- `table/world/scene.rs`: `KILL_GROUP_MONSTER`, `KILL_GROUP_SPECIFIC_MONSTER`,
  `KILLED_BY_CERTAIN_MONSTER`, `BATTLE_FOR_MONSTER_DIE_OR`, `BATTLE_FOR_MONSTER_DIE_AND` (its
  fallen monsters kept in the watcher's vars), `BOUNCE_CONJURING_FINISH_COUNT`,
  `ENTER_SCENE_NOT_DUNGEON`, `UNLOCK_SPECIFIC_TRANS_POINT`, `UNLOCK_TRANS_POINT` (city, plain
  waypoint and area filters; its refresh counts the city scenes' recorded unlocks), `UNLOCK_AREA`
  (areas recorded in scene 3 count as marked), the post-3.4 `UNLOCK_ANY_SPECIFIC_AREA` (any p1
  area of scene p0) and `MULTI_SCENE_UNLOCK_ANY_SPECIFIC_AREA` (any p0 area,
  its refresh reading each area's level 1 scene), `OPEN_WORLD_CHEST` (world scenes only, the
  area's city and the listed areas), `ENTER_VEHICLE` (the vehicle type) and `VEHICLE_DURATION`
  (the type, then the fewest seconds seated before getting off), `VEHICLE_DASH` (the type, then
  the fewest seconds of one skiff dash), `VEHICLE_KILLED_BY_MONSTER`
  (the vehicle type), `UNLOCK_SCENE_POINT` (a listed
  domain entry of the scene; its refresh counts scene 3's recorded `Normal` entries),
  `TELEPORT_WITH_CERTAIN_PORTAL` (a jump to point p0 of scene 3), `MP_PLAY_BATTLE_WIN` (a won
  battle of play type p0), `MP_PLAY_GROUP_STATISTIC` (the player's uid value p0 against p1 by the
  ordering p2, won or lost), `REACH_MP_PLAY_SCORE` (a win scoring p1 in a world no lower than the
  player's own), `REACH_MP_PLAY_RECORD` (a win with mp play watcher p1 finished),
  `CRUCIBLE_ELEMENT_SCORE` (a Crucible battle's own element score, won or lost),
  `CRUCIBLE_WORLD_LEVEL_SCORE` (a win with a team score of p0 at the own world level),
  `CRUCIBLE_MAX_SCORE`, `CRUCIBLE_MAX_BALL` and `CRUCIBLE_SUBMIT_BALL` (p0 the element, 0 any).
- `testing.rs`: Test-only `Harness` over a hand-built pack with four global watchers, a tip and two
  rewarded ones, a city scene's waypoints, statue and domain plus a scene outside every city with
  one level 1 area, and a dungeon scene, a weekly boss dungeon, two avatars with two watcher ability
  groups, one bow avatar holding a feature tag, two weapons, two artifact ranks and a five-piece
  artifact set with an off-set circlet, worn through player-core's `wear` and `takeoff`.
