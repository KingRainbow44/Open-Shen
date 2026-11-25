# Index of `src/`

Sources of `open-shen-player-watcher`. Owners add their watchers on `Login`; the burst at rank
2400 runs the global pass and lists them.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `add` (official `addWatcher` with its change notify; a watcher already at its target
  fires `WatcherProgressed` at once, others refresh), `remove`, `progress`, `report`,
  `report_with` and `report_with_cx` (`Leaf` kinds only; the last hands the matcher a `Cx` with
  the watcher's vars), `set_leaf_refresh` (a leaf's refresh for its kind, run on add
  like a server watcher's), `finish`, `add_raw` (official
  `tryAddWatcherProgress` on a bare row id), `Step` (`Mark` also records a var), and
  `apply`, which emits `WatcherProgressed` and retires a finished global watcher.
  - [x] **In-game:** run `give 101301 50` so achievement 81057 (stage two of 81056) counts up,
    note its count in the achievements menu, then relog; it shows the same count.
- `client.rs`: `WatcherEventNotify` (client watchers only, every kind with the bare id),
  `WatcherEventTypeNotify` (client watchers of the 3.4 type code, or of a post-3.4 type by its
  7.2 code from the protocol's client codes, whose filled params, as numbers, equal the list),
  `WatcherChangeNotify` once the burst has run, `WatcherAllDataNotify` of every
  live watcher, and the `COMBAT_CONFIG_COMMON` ability grant (official
  `processAbilityGroupOnAddWatcher`): each live watcher's `params[1]` ability group, limited to
  avatars holding the `params[2]` feature tag when set, written to every formal and trial
  avatar's `GrantedAbilities` under `Watcher` when such a watcher is added or removed and on
  `AvatarObtained`.
  - [ ] **In-game:** finish quest 35101, which gates the first combat tutorial (global row 1001,
    a `COMBAT_CONFIG_COMMON` client watcher with no ability group); its tip appears in the tips
    list.
  - [ ] **In-game:** open the role combat shop (global row 10223, `ROLE_COMBAT_OPEN_SHOP`, 7.2
    code 4711); the gate trace shows `WatcherEventTypeNotify` with type 4711 answered by
    `WatcherChangeNotify` removing 10223.
  - [ ] **In-game:** open the role combat build event detail (global row 10258,
    `ROLE_COMBAT_OPEN_BUILD_EVENT_DETAIL`, code 4714); 10258 is removed the same way.
  - [ ] **In-game:** open a character mastery detail page (global row 10225,
    `CHAR_MASTER_OPEN_DETAIL_PAGE`, code 4807); 10225 is removed the same way.
  - [ ] **In-game:** open the music game book, a beatmap, an album, play one for the first time,
    open an official detail and the mod page (global rows 10292, 10293, 10294, 10295, 10403 and
    10422, codes 19, 20, 21, 22, 27 and 28); each row is removed the same way.
  - [ ] **In-game:** open the relic dust page (global row 5003, `RELIC_DUST_PAGE`, code 23);
    5003 is removed the same way.
  - [ ] **In-game:** get the dungeon rewind hint (global row 10508, `DUNGEON_REWIND_HINT`, code
    29); 10508 is removed the same way.
  - [ ] **In-game:** unlock an adventure glossary entry (global row 10561,
    `ADVENTURE_GLOSSARY_UNLOCK`, code 30); 10561 is removed the same way.
  - [ ] **In-game:** finish a Natlan relation (achievement 84328, `NATLAN_RELATION_COMPLETE`, code
    18); 84328 completes.
  - [ ] **In-game:** once a Beyond handbook owner adds its watchers, open the handbook's
    subscribe and personal edit pages (`CLIENT_SUBSCRIBE_BEYOND_LEVEL` and
    `CLIENT_OPEN_EDIT_BEYOND_PERSONAL`, codes 6111 and 6113); each watcher finishes.
  - [ ] **In-game:** `OPEN_INSTRUMENT_WIDGET_PAGE` (code 24) and `OPEN_TEAM_SIDE_SELECT_DIALOG`
    (code 5031) have no 7.2 pack row; once one is listed, open that page and the row finishes.
  - [ ] **In-game:** once 067 adds achievements, log in with a team holding an avatar whose
    feature tags include 1055 and one without; achievement 82003's watcher (group
    `Achievement_Avatar_Shooter`) puts `Avatar_Common_Achievement_Listener` in the first's
    scene-entry abilities only (an `AbilityChangeNotify` carries it only for a watcher
    added mid-session).
  - [x] **In-game:** on a fresh account, meet monster 20010901 for the first time (global row
    2009, a `NEW_MONSTER` client watcher with no predicate); tip 2009 enters the tips list.
  - [ ] **In-game:** on an account whose burst still lists 8001 (`WIND_CRYSTAL`), walk up to an
    uncollected Anemoculus near Stormterror's Lair (scene 3 group 133007007 config 20, gadget
    70590004) from out of its sight, never `tp` onto it (the client reports type 11 on sighting
    it, so a teleport gathers it first and nothing is sent); the camera stays free and the Anemoculus is collected, the Anemoculus count rises,
    the gate trace shows one `WatcherEventTypeNotify` of type 11 answered by
    `WatcherChangeNotify` removing 8001, and tip 1037 enters the tips list.
- `counters.rs`: `UpgradeCounters` (official `PlayerItemComp`'s level-up counts): each weapon
  level, weapon promote level and artifact rank's level a change passed, capped as official,
  and each gadget's finished interacts (official `PlayerSceneComp`'s); only refreshes read them.
- `event.rs`: `WatcherProgressed`, `PushTipsChanged`.
- `global.rs`: Global watchers: the login pass (official `onLogin`), `on_quest_finished` (official
  `onFinishQuest`), `finish` (official `finishGlobalWatcher`, which starts the push tips and sends
  `CataLogNewFinishedGlobalWatcherNotify` for a watcher a catalog syncs) and `catalog_all_data`
  (the burst's `CataLogFinishedGlobalWatcherAllDataNotify`); only `PREDICATE_QUEST_FINISH` is
  evaluated, so current avatar and card game level rows stay off.
  - [ ] **In-game:** log in on an account past the Deshret guide's first watchers (catalog 2,
    sync watchers 9013 to 9058 and 10046); the burst's `CataLogFinishedGlobalWatcherAllDataNotify`
    lists catalog type 2 with the finished ones, and the guide book shows those entries done.
  - [x] **In-game:** unlock waypoint 547 in scene 3 (global row 9013,
    `TRIGGER_UNLOCK_SPECIFIC_TRANS_POINT`) on an account that has not; the gate trace shows
    `CataLogNewFinishedGlobalWatcherNotify` with catalog type 2 and 9013.
  - [x] **In-game:** on a fresh account, obtain material 220008 (global row 7001, an
    `OBTAIN_MATERIAL_NUM` watcher with no predicate); tip 7001 enters the tips list. Relog; the
    tip is still listed and the burst's `WatcherAllDataNotify` no longer lists 7001.
  - [ ] **In-game:** finish quest 35725, which gates global row 1026 (an `ENTER_AIRFLOW` client
    watcher), then ride an airflow without relogging; the gate trace shows `WatcherChangeNotify`
    with 1026 in its new list and tip 1026 enters the tips list.
  - [ ] **In-game:** finish quest 35725, relog, then ride an airflow; the burst's
    `WatcherAllDataNotify` lists 1026 and tip 1026 enters the tips list.
- `input.rs`: `WatcherEvent` (`BossKilledByHate` is official `MonsterBeKilledByHateListEvent`,
  `GalleryTimeUp` official `GalleryTimeUpEvent`, `VehicleEntered` and `VehicleExited` official
  `EnterVehicleEvent` and `ExitVehicleEvent` with the 3.4 vehicle type code, `GroupActionMarked`
  official `GroupMarkPlayerActionEvent`, `DungeonFinished` from player-core's event with the run's
  mode, `DailyTaskFinished`, `MonsterDied` official `RoundMonsterDieEvent` (with the script area and
  describe id) and `MpMonsterKilled`
  official `MpKillMonsterNumEvent`, `WeeklyBossKilled` official `WeeklyBossKillEvent`, fed after a
  weekly boss domain's `DungeonFinished` or by the seam for an open-world kill, `LoggedIn`,
  `WorldLevelLimitChanged` from the `WorldLevelLimit` prop, `ElementEnergyItemUsed`,
  `GadgetInteractConsumed` and `MpAreaGathered` (official `MpAreaGatherTimesEvent`) from the game
  seam, `AvatarPromoted` with the avatar's
  element (none for the traveler), `ElementTypeChanged`, `ExpeditionFinished` with the row's city,
  `SkillUpgraded`, and `stats.rs`'s `Interval`,
  `IntervalAbilityStates`, `IntervalHurtByAbility` and `RecordRaised`, `KilledByAbility` official
  `KilledBySpecificAbilityEvent` from the game seam), `ChallengeSuccess`, `WeeklyBoss`, `EventKind`,
  `SceneClass`,
  `feed` (official `onBaseEvent`; `LoggedIn` skips a watcher an add made new during that login,
  as official raises `PlayerLoginEvent` before the later comps' logins add theirs) and the
  `PlayerEvent` translation (forge and furniture make reasons skipped, as official); `feed` counts
  a weapon or artifact level-up and a `GadgetInteractConsumed` into `UpgradeCounters` first.
- `lib.rs`: `PLUGIN` (adds player-core), the burst rank, the login burst, the `Login` hook that
  starts the stats timer.
- `persist.rs`: `WATCHERS`, the `player-watcher/watchers` entry: every watcher loads dormant with
  its vars, tips the pack lost are dropped, an unknown tip state loads `Finish`; the upgrade
  counters, the interact counts and the records ride along (an older save loads none of the last
  two).
- `proto.rs`: Generated `open_shen.player_watcher` messages and the lock test.
- `push_tips.rs`: `PushTipsState`, `PushTips` (`state`), `start` (official `internalAddPushTips`
  and its change notify), `read_finish` (official `onPushTipsReadFinish`: a held tip not
  finished turns `Read` with a change notify) and its `PushTipsReadFinishReq` (the response
  echoes the tip after the notify), `PushTipsAllDataNotify`, `take_reward` and its
  `GetPushTipsRewardReq` (official `takePushTipsReward`:
  every tip known, started and not finished or the batch is refused, the rewards checked together
  under `PUSH_TIPS_REWARD`, then every tip `Finish`, the grant, one change notify; the response
  echoes the list).
  - [x] **In-game:** on a fresh account, meet monster 20010901 so tip 2009 enters the tips list,
    open it and claim its reward; Primogems rise by one (reward 300001), and after a relog the tip
    shows as claimed and its reward cannot be claimed again.
  - [x] **In-game:** on a fresh account, meet monster 20010901 so tip 2009 enters the tips list,
    then open the tip and close it; its new mark clears, and after a relog it stays read.
- `report.rs`: `TypeReport`, `report`: the global rows per trigger type and whether a handler
  moves them; `render_text` and `render_json` for the game's `watcher-report`.
- `stage.rs`: `COMBAT_MULTICOND_CONFIG_COMMON` (official `CombatMulticondConfigCommonWatcher`):
  `WatcherEventStageNotify` adds to the stage's var when the stage is in `params[1]`, then sets
  progress to the lowest (`params[2]` 1, AND) or highest (2, OR) stage count; another logic code
  keeps the count only.
  - [ ] **In-game:** with achievement 82276 (`LevelAbility_Combat_Achievement_Watcher_4`, stages
    1, 2 and 3, AND) open, meet all three stages its level ability reports; the gate trace shows
    three `WatcherEventStageNotify` and 82276 completes only after the third.
- `state.rs`: `WatcherKind` (saved codes), `WatcherId`, `WatcherConfig`, `WatcherProgress`,
  `WatcherStatus`, `Watchers`, `Vars` (official `var_map_`), `Saved` (a dormant watcher's
  progress and vars), `WatcherIndex` (with `holds`); a live watcher keeps, runtime only, when an add made it new.
- `stats.rs`: Official `PlayerWatcherComp`'s collectors, on the player's game time:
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
  - [x] **In-game:** with achievement 82061 (`USE_ENERGY_SKILL_NUM_TIMELIMIT` 5) open, cast five
    elemental bursts within 15 s (switch avatars, `energy` refills them); 82061 completes.
  - [x] **In-game:** with achievement 81022 (`MAX_DASH_TIME` 15000) open, sprint without stopping
    for over 15 s, then stop; 81022 completes and still shows done after a relog.
  - [x] **In-game:** glide from a high cliff for a while and land; achievement 81021
    (`MAX_FLY_TIME` 80000) shows the glide's milliseconds, and 81020 (`MAX_FLY_MAP_DISTANCE` 500)
    the straight distance in metres. A shorter glide after leaves both unchanged.
  - [x] **In-game:** glide for 10 s; achievement progress for glide time/distance (81020/81021)
    rises and stamina drains while gliding.
  - [x] **In-game:** with activity 5006 open (delivery watchers 5006005 to 5006010,
    `CUR_AVATAR_ABILITY_STATE` 32768, 16777216, 32, 8388608, 4194304, 33554432), get the current
    avatar hit by Cryo, Pyro, Hydro and Electro in turn; watchers 5006005, 5006006, 5006007 and
    5006008 each progress on the next 1 s watcher tick after their element, with no tick skipped
    (up to about 1.2 s). Delivery watchers send the client no
    notify, as official; read the saved watcher progress, or see the check on feature-activity's
    `delivery.rs`.
  - [ ] **In-game:** with activity 5006's delivery watchers live, get the current avatar hit by
    Pyro, Hydro, Cryo and Electro ten times each; the matching watcher progresses within about a
    second of its element every time.
  - [ ] **In-game:** with achievement 82025 (`ELEMENT_REACTION_TIMELIMIT_NUM` `8:4`) open, freeze
    four hilichurls within 2 s; 82025 completes. Freezing one hilichurl four times does not.
  - [ ] **In-game:** with achievement 82028 (`ELEMENT_REACTION_TIMELIMIT_KILL_NUM` `16:4`) open,
    defeat four hilichurls with Superconduct within 2 s; 82028 completes.
- `table.rs`: `TriggerHandler`, `TriggerMode` (`Server` with an optional refresh, `Client`,
  `Leaf`, `Stage`), `Provenance`, `Cx`, the sorted `HANDLERS` and `handler`, `id_set` (a `;` or
  `,` separated param, public for leaf owners); `table/` holds the handlers. The 17 post-3.4
  client types the 7.2 client reports by code are `Recovered` client entries.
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
  `TRIGGER_FINISH_FIND_HILICHURL_LEVEL`, `TRIGGER_FUNGUS_FIGHTER_CAPTURE_FUNGUS`,
  `TRIGGER_VINTAGE_FINISH_CAMP`, `TRIGGER_VINTAGE_COLLECT_DECORATION_NUM`,
  `TRIGGER_DUNGEON_MIST_TRIAL_STAT`,
  `TRIGGER_FINISH_DUNGEON_WITH_MIST_TRIAL_STAT` and
  `TRIGGER_LUMINANCE_STONE_CHALLENGE_SCORE_REACH`, reported by feature-activity. `TRIGGER_QUEST_GLOBAL_VAR_EQUAL`,
  `TRIGGER_DAILY_TASK_VAR_EQUAL`, `TRIGGER_GALLERY_BALLOON_REACH_SCORE`,
  `TRIGGER_GALLERY_FALL_REACH_SCORE`, `TRIGGER_COIN_COLLECT_RESULT_REACH` and
  `TRIGGER_FINISH_DUNGEON_AND_CHALLENGE_REMAIN_TIME_GREATER_THAN` are the game seam's, which installs the first two's refreshes; `TRIGGER_USE_ENERGY_SKILL_NUM_TIMELIMIT` and
  the three `TRIGGER_ELEMENT_REACTION_TIMELIMIT_*` kinds are moved by `stats.rs`. `TRIGGER_DO_COOK`,
  `TRIGGER_SKILLED_AT_RECIPE`, `TRIGGER_DO_COMPOUND`, `TRIGGER_DO_FORGE`, `TRIGGER_FORGE_WEAPON`,
  `TRIGGER_DO_COMBINE`, `TRIGGER_COMBINE_ITEM`, `TRIGGER_UNLOCK_RECIPE` and
  `TRIGGER_UNLOCK_SPECIFIC_RECIPE_OR` are feature-craft's, which installs the recipe refreshes and
  reads `table::id_set`. `TRIGGER_FINISH_TOWER_LEVEL`, `TRIGGER_DONE_TOWER_STARS` (with its
  refresh), `TRIGGER_TOWER_STARS_NUM`, `TRIGGER_DONE_TOWER_UNHURT` and
  `TRIGGER_DONE_TOWER_GADGET_UNHURT` are reported by feature-tower. `TRIGGER_BUY_SHOP_GOODS`,
  `_AND`, `_ITEM_ID` and `_COUNT` are feature-shop's. The home formula, craft,
  level, coin, companion talk, reward, fetter and music kinds are feature-home's, and the home
  limited shop buy is the game seam's. Feature-home also reports the arrangement kinds (comfort
  level, suite type, furniture count, module comfort, arranged furniture, each with its refresh),
  the companion shown kinds, the own home and room entries, and the crop harvest kinds
  (`HOME_GATHER_COUNT`, `HOME_FIELD_GATHER_COUNT`). The card game's card,
  character card, world star, valid deck, gold face, character gold face, proficiency, hard
  character and boss challenge kinds, each with its refresh, are feature-gcg's;
  `TRIGGER_GCG_OBTAIN_COIN`, `_FINISH_WEEK_CHALLENGE` and `_CHALLENGE_PROGRESS` have no entry,
  as nothing raises them yet.
- `table/avatar.rs`: `PLAYER_LEVEL`, `AVATAR_UPGRADE`, `AVATAR_PROMOTE`,
  `AVATAR_PROMOTE_EXCLUDING_PLAYER` (p0 the promote level, p1 the element; the traveler never
  counts) and their refreshes, `ELEMENT_TYPE_CHANGE` (the new element), `AVATAR_EXPEDITION` (an
  empty p0 or one listing the expedition's city) and `UPGRADE_TALENT` (its refresh: every skill
  and core proud skill level past the first over the formal avatars' depots, the core proud
  level being the talent count).
  - [x] **In-game:** `avatar add 10000021 @<uid>`, `give 202 1000000`, `give 104003 20`,
    `give 104111 1`, `give 100055 3`, `give 112011 3`; level Amber to 20 and ascend her once;
    handbook row 62000 (`AVATAR_PROMOTE_EXCLUDING_PLAYER` 1, Pyro) shows done.
  - [ ] **In-game:** resonate the traveler with Geo at a statue; achievement 80002
    (`ELEMENT_TYPE_CHANGE` 8) completes.
  - [ ] **In-game:** on an account with three talent levels already raised, open handbook
    chapter 10007; target 60053 (`UPGRADE_TALENT` 3) shows done without a new level-up.
  - [x] **In-game:** send any avatar on an expedition and wait it out; handbook row 60024
    (`AVATAR_EXPEDITION`) shows done.
  - [x] **In-game:** give Mora and an avatar's talent books, then level its talents three times;
    handbook row 60053 (`UPGRADE_TALENT` 3) counts each one.
- `table/challenge.rs`: `FINISH_CHALLENGE` (dungeon or scene, group, challenge id or index),
  `FINISH_CHALLENGE_IN_DURATION`, `FINISH_CHALLENGE_LEFT_TIME`, fed by the game seam.
  - [x] **In-game:** `tp -3815 336 -3096 3`, `godmode on`, then defeat monster 25100101 of group
    133213151 within 30 seconds of the fight starting; achievement 81120
    (`FINISH_CHALLENGE_IN_DURATION`) completes.
- `table/dungeon.rs`: `FINISH_DUNGEON`, `TAKE_DUNGEON_FIRST_PASS_REWARD` (its refresh reads
  player-core's passed dungeons) and `MP_DUNGEON_TIMES` (co-op runs), on `DungeonFinished`, and
  `WEEKLY_BOSS_KILL` (any weekly boss domain run, or an open-world kill whose `group:config` p0
  lists), and `WORLD_BOSS_REWARD` (each open-world boss chest take; with p0 set its refresh raises
  it to player-core's lifetime takes).
  - [x] **In-game:** with battle pass mission 73008 (`FINISH_DUNGEON` 10) open, clear any domain;
    the mission's count rises by one.
  - [ ] **In-game:** with the Adventurer Handbook's boss reward target 60055 (`WORLD_BOSS_REWARD`
    10) open, claim a world boss chest such as the Electro Hypostasis's; the target's count rises
    by one.
- `table/equip.rs`: `WEAPON_UPGRADE`, `WEAPON_PROMOTE`, `RELIQUARY_UPGRADE`,
  `RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL` (refreshes read the upgrade counters, the artifact ones
  only with trace back `1`), `SPECIFIED_WEAPON_UPGRADE` and `SPECIFIED_WEAPON_AWAKEN`
  (refreshes read the bag), and `ANY_WEAPON_UPGRADE_NUM`, `ANY_RELIQUARY_UPGRADE` and
  `ANY_RELIQUARY_UPGRADE_NUM` (each enhance request, level-up or not).
  - [ ] **In-game:** on an account in a reunion, feed one Enhancement Ore to any weapon without
    levelling it; reunion mission 52017 (`ANY_WEAPON_UPGRADE_NUM`) completes.
  - [ ] **In-game:** on an account in a reunion, feed one artifact to another without levelling
    it; reunion mission 52018 (`ANY_RELIQUARY_UPGRADE_NUM`) completes.
  - [ ] **In-game:** waits on the 7.2 web event listing watcher 5002005
    (`ANY_RELIQUARY_UPGRADE`): with it open, enhance any artifact once; 5002005 finishes.
  - [x] **In-game:** `prop player_level 25`, `give 11101`, `give 202 1000000`,
    `give 104013 100`, `give 114001 1`, `give 114002 1`, `give 112014 5`, `give 112011 3`; level
    the new Dull Blade to 20, ascend it, level it to 40 and ascend it again; achievement 80017
    (`WEAPON_PROMOTE` 2) completes.
  - [x] **In-game:** `give 75410`, `give 105003 100`, `give 202 1000000`; enhance the new
    4-star ring to +16; achievement 80027 (`RELIQUARY_UPGRADE_EQUAL_RANK_LEVEL` 17, rank 4)
    completes.
  - [x] **In-game:** level any weapon past 10, then open the Adventurer Handbook; row 60010
    (`WEAPON_UPGRADE` 10) shows done, and still does after a relog.
  - [x] **In-game:** `give 11406`, `give 104013 100`, `give 202 1000000`; level the new
    sword 11406 to 20; handbook row 62029 (`SPECIFIED_WEAPON_UPGRADE` 11406, 20) shows
    done.
- `table/item.rs`: `OBTAIN_MATERIAL_NUM`, `OBTAIN_ITEM_NUM`, `POSSESS_MATERIAL_NUM`,
  `OBTAIN_RELIQUARY_NUM`, `COST_MATERIAL`, `USE_ITEM`.
- `table/player.rs`: `LOGIN` and `ACCUMULATE_DAILY_LOGIN` (a login on another reset day than the
  last; the refresh counts the login a watcher was added in), `WORLD_LEVEL_UP` (the limit crossing
  p0; the refresh reads the stored limit).
  - [x] **In-game:** with battle pass mission 72001 (`LOGIN`) open, log out before the daily
    reset and log in after it; `BattlePassAllDataNotify` and the page show 72001 at 1/1, done.
    Relog the same day; it stays at 1. (A session left open across the reset reads 2 after the
    next relog, as official 3.4 does.)
  - [ ] **In-game:** on an account about to reach world level 3, raise adventure rank past it
    (`prop player_level 25`, finish its ascension quest); the burst no longer lists global
    watcher 3003 (`WORLD_LEVEL_UP` 3) after a relog.
- `table/quest.rs`: `FINISH_QUEST_AND`, `FINISH_QUEST_OR`, `FINISH_PARENT_QUEST_AND`,
  `FINISH_PARENT_QUEST_OR`, through player-core's quest conds, and `DAILY_TASK`.
- `table/scene.rs`: `KILL_GROUP_MONSTER`, `KILL_GROUP_SPECIFIC_MONSTER`,
  `KILLED_BY_CERTAIN_MONSTER`, `BATTLE_FOR_MONSTER_DIE_OR`, `BATTLE_FOR_MONSTER_DIE_AND` (its
  fallen monsters kept in the watcher's vars), `BOUNCE_CONJURING_FINISH_COUNT`,
  `ENTER_SCENE_NOT_DUNGEON`, `UNLOCK_SPECIFIC_TRANS_POINT`, `UNLOCK_TRANS_POINT` (city, plain
  waypoint and area filters; its refresh counts the city scenes' recorded unlocks), `UNLOCK_AREA`
  (areas recorded in scene 3 count as marked), `OPEN_WORLD_CHEST` (world scenes only, the
  area's city and the listed areas), `ENTER_VEHICLE` (the vehicle type) and `VEHICLE_DURATION`
  (the type, then the fewest seconds seated before getting off).
  - [ ] **In-game:** on an account without achievements 81074 and 81075, summon a Waverider at
    waypoint 1003 (`tp 4887 440 4703 3`), board it, sail for over three minutes, then get off;
    81074 completes on boarding and 81075 on getting off.
  - [x] **In-game:** on an account that never ran `unlockmap`, check achievement 80030
    (`UNLOCK_AREA` 1;2;3;4) is open, run `unlockmap`; 80030 completes with no relog.
  - [x] **In-game:** note achievement 80061's count (Dragonspine chests, of 40), run
    `tp 1394 242 -316 3` and open the common chest of group 133002424 (config 424001); 80061
    shows one more. Open a chest outside Dragonspine; it does not move.
  - [x] **In-game:** on a fresh account, the login burst's `WatcherAllDataNotify` lists 9013;
    unlock waypoint 547 of scene 3 (global row 9013), then relog; it no longer lists 9013.
  - [x] **In-game:** on an account that never ran `unlockmap`, note achievement 80031's count
    (Mondstadt waypoints, of 23) in the achievements menu, run `tp 2381 230 37 3` and step onto
    waypoint 34 (scene 3, x 2376, z 35) until it activates; 80031 shows one more.
  - [x] **In-game:** after that, relog; achievement 80031 shows the same count.
- `table/stats.rs`: `FLY`, `DASH`, `CLIMB`, `CUR_AVATAR_HURT` (each `Interval` of its activity),
  `CUR_AVATAR_ABILITY_STATE` (p0 in the tick's state bits), `CUR_AVATAR_HURT_BY_SPECIFIC_ABILITY`
  and `KILLED_BY_SPECIFIC_ABILITY` (p0's names, `;` or `,` separated, list the tick's or the
  death's ability), `MAX_DASH_TIME`, `MAX_FLY_TIME` and
  `MAX_FLY_MAP_DISTANCE` (progress set to the record, the last only above 0, on a rise and as
  their refresh), and `ABILITY_STATE_PASS_TIME` (p0's state bit held at least p1 ms).
  - [ ] **In-game:** with achievement 82019 (`ABILITY_STATE_PASS_TIME` 65536, 10000 ms) open,
    freeze a hilichurl (Hydro, then Cryo) and keep it frozen for more than 10 s; 82019 completes.
    A freeze of a few seconds leaves it open.
  - [ ] **In-game:** with activity watchers 5006001 to 5006004 (`CLIMB`, `FLY`, `DASH`,
    `CUR_AVATAR_HURT`) live, climb, glide, sprint and take a hit, a second apart; each counts one.
  - [ ] **In-game:** with achievement 81045 (`SceneObj_Storm_Lightning`) open, stand in a
    thunderstorm until lightning strikes the current avatar; 81045 completes.
  - [ ] **In-game:** with achievement 81033 (`ClimateAbility_Cold`) open, let Sheer Cold defeat
    an avatar on Dragonspine; 81033 completes. A death to a monster there leaves it open.
- `table/world.rs`: `GROUP_NOTIFY` (the action tuples, the group area's city and the listed
  areas), `OPEN_CHEST_WITH_GADGET_ID` (any scene), `MONSTER_DIE` (a co-op kill only with
  `可联机`), `MONSTER_CATEGORY_DIE` (the handbook category code, the same co-op rule),
  `STEAL_FOOD_TIMES` (`MpAreaGathered` in a listed area), `MP_KILL_MONSTER_NUM` (describe ids),
  `MP_KILL_MONSTER_ID_NUM`, `ELEMENT_BALL`, `UNLOCK_GATE_TEMPLE` (the gadgets, the area's city and the listed areas; with no city its
  refresh reads the interact counts) and `KILL_MONSTER_IN_AREA` (the script areas, describe ids).
  - [ ] **In-game:** on a fresh account, pick up an elemental particle, then relog; the login
    burst's `WatcherAllDataNotify` no longer lists global watcher 1019 (`ELEMENT_BALL`).
  - [ ] **In-game:** with a reunion watcher of `MONSTER_CATEGORY_DIE` p0 3 open, defeat a
    handbook boss (Andrius, 29020102); its progress rises by one, and an elite does not move it.
  - [x] **In-game:** obtain a Mondstadt Shrine of Depths key and open a Mondstadt shrine;
    achievement 80033 (`UNLOCK_GATE_TEMPLE` 70360041, city 1) shows one more, and handbook row
    60029 shows done, also after a relog.
  - [ ] **In-game:** waits on the 7.2 web event listing watcher 5003020 (`KILL_MONSTER_IN_AREA`,
    slimes in areas 100 to 103): with it open, kill a slime of a group in one of those areas;
    5003020 counts one, and a slime killed elsewhere does not.
  - [x] **In-game:** note achievement 80058's count (`GROUP_NOTIFY` `2013,3,1`), run
    `tp 1338 290 -455 3` and ride the moving platform of group 133002434 (config 434002) to its
    last point, whose action marks `2013, 3, 1`; 80058 shows one more.
  - [x] **In-game:** note achievement 80037's count (`OPEN_CHEST_WITH_GADGET_ID` common chests),
    open a common chest; it shows one more.
- `testing.rs`: Test-only `Harness` over a hand-built pack with four global watchers, a tip and
  two rewarded ones, a city scene's waypoints, statue and domain plus a scene outside every city
  and a dungeon scene, a weekly boss dungeon, two avatars with two watcher ability groups, one
  avatar holding a feature tag, two weapons and two artifact ranks.
