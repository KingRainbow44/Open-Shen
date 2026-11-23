# Index of `src/`

Sources of `open-shen-player-watcher`. Owners add their watchers on `Login`; the burst at rank
2400 runs the global pass and lists them.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `add` (official `addWatcher` with its change notify; a watcher already at its target
  fires `WatcherProgressed` at once, others refresh), `remove`, `progress`, `report` and
  `report_with` (`Leaf` kinds only), `set_leaf_refresh` (a leaf's refresh for its kind, run on add
  like a server watcher's), `finish`, `finish_raw`, `Step` (`Mark` also records a var), and
  `apply`, which emits `WatcherProgressed` and retires a finished global watcher.
  - [ ] **In-game:** run `give 101301 50` so achievement 81057 (stage two of 81056) counts up,
    note its count in the achievements menu, then relog; it shows the same count.
- `client.rs`: `WatcherEventNotify` (client watchers only, every kind with the bare id),
  `WatcherEventTypeNotify` (client watchers of the 3.4 type code whose filled params, as numbers,
  equal the list), `WatcherChangeNotify` once the burst has run, `WatcherAllDataNotify` of every
  live watcher, and the `COMBAT_CONFIG_COMMON` ability grant (official
  `processAbilityGroupOnAddWatcher`): each live watcher's `params[1]` ability group, limited to
  avatars holding the `params[2]` feature tag when set, written to every formal and trial
  avatar's `GrantedAbilities` under `Watcher` when such a watcher is added or removed and on
  `AvatarObtained`.
  - [ ] **In-game:** finish quest 35101, which gates the first combat tutorial (global row 1001,
    a `COMBAT_CONFIG_COMMON` client watcher with no ability group); its tip appears in the tips
    list.
  - [ ] **In-game:** once 067 adds achievements, log in with a team holding an avatar whose
    feature tags include 1055 and one without; achievement 82003's watcher (group
    `Achievement_Avatar_Shooter`) puts `Avatar_Common_Achievement_Listener` in the first's
    scene-entry abilities only (an `AbilityChangeNotify` carries it only for a watcher
    added mid-session).
  - [ ] **In-game:** on a fresh account, meet monster 20010901 for the first time (global row
    2009, a `NEW_MONSTER` client watcher with no predicate); tip 2009 enters the tips list.
  - [ ] **In-game:** on an account whose burst still lists 8001 (`WIND_CRYSTAL`), walk up to an
    uncollected Anemoculus near Stormterror's Lair (scene 3 group 133007007 config 20, gadget
    70590004); the camera stays free and the Anemoculus is collected, the Anemoculus count rises,
    the gate trace shows one `WatcherEventTypeNotify` of type 11 answered by
    `WatcherChangeNotify` removing 8001, and tip 1037 enters the tips list.
- `event.rs`: `WatcherProgressed`, `PushTipsChanged`.
- `global.rs`: Global watchers: the login pass (official `onLogin`), `on_quest_finished` (official
  `onFinishQuest`), `finish` (official `finishGlobalWatcher`, which starts the push tips); only
  `PREDICATE_QUEST_FINISH` is evaluated, so current avatar and card game level rows stay off.
  - [ ] **In-game:** on a fresh account, obtain material 220008 (global row 7001, an
    `OBTAIN_MATERIAL_NUM` watcher with no predicate); tip 7001 enters the tips list. Relog; the
    tip is still listed and the burst's `WatcherAllDataNotify` no longer lists 7001.
  - [ ] **In-game:** finish quest 35725, which gates global row 1026 (an `ENTER_AIRFLOW` client
    watcher), then ride an airflow without relogging; the gate trace shows `WatcherChangeNotify`
    with 1026 in its new list and tip 1026 enters the tips list.
  - [ ] **In-game:** finish quest 35725, relog, then ride an airflow; the burst's
    `WatcherAllDataNotify` lists 1026 and tip 1026 enters the tips list.
- `input.rs`: `WatcherEvent` (`BossKilledByHate` is official `MonsterBeKilledByHateListEvent`,
  `GalleryTimeUp` official `GalleryTimeUpEvent`),
  `EventKind`, `SceneClass`, `feed` (official `onBaseEvent`) and the `PlayerEvent` translation
  (forge and furniture make reasons skipped, as official).
- `lib.rs`: `PLUGIN` (adds player-core), the burst rank, the login burst.
- `persist.rs`: `WATCHERS`, the `player-watcher/watchers` entry: every watcher loads dormant with
  its vars, tips the pack lost are dropped, an unknown tip state loads `Finish`.
- `proto.rs`: Generated `open_shen.player_watcher` messages and the lock test.
- `push_tips.rs`: `PushTipsState`, `PushTips` (`state`, `iter` over the held tips), `start`
  (official `internalAddPushTips` and its change notify), `read_finish` (official
  `onPushTipsReadFinish`: a held tip not finished turns `Read` with a change notify),
  `PushTipsAllDataNotify`, `take_reward` and its
  `GetPushTipsRewardReq` (official `takePushTipsReward`:
  every tip known, started and not finished or the batch is refused, the rewards checked together
  under `PUSH_TIPS_REWARD`, then every tip `Finish`, the grant, one change notify; the response
  echoes the list).
  - [ ] **In-game:** on a fresh account, meet monster 20010901 so tip 2009 enters the tips list,
    open it and claim its reward; Primogems rise by one (reward 300001), and after a relog the tip
    shows as claimed and its reward cannot be claimed again.
- `report.rs`: `TypeReport`, `report`: the global rows per trigger type and whether a handler
  moves them; `render_text` and `render_json` for the game's `watcher-report`.
- `state.rs`: `WatcherKind` (saved codes), `WatcherId`, `WatcherConfig`, `WatcherProgress`,
  `WatcherStatus`, `Watchers`, `Vars` (official `var_map_`), `Saved` (a dormant watcher's
  progress and vars), `WatcherIndex`.
- `table.rs`: `TriggerHandler`, `TriggerMode` (`Server` with an optional refresh, `Client`,
  `Leaf`), `Provenance`, `Cx`, the sorted `HANDLERS` and `handler`, `id_set` (a `;` or `,`
  separated param, public for leaf owners); `table/` holds the handlers.
  `Leaf` kinds: `TRIGGER_GACHA_NUM`, reported by feature-gacha's wish, and
  `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_FINISH_BLOSSOM_PROGRESS`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`, `TRIGGER_FINISH_ROUTINE`,
  `TRIGGER_HUNTING_FINISH_NUM`, `TRIGGER_HUNTING_FAIL_NUM` and `TRIGGER_OFFERING_LEVEL`, reported
  by feature-exploration, which installs the city and offering refreshes;
  `TRIGGER_EXHIBITION_ACCUMULABLE_VALUE` and `TRIGGER_EXHIBITION_REPLACEABLE_VALUE_SETTLE_NUM`,
  reported by feature-activity, which installs the first's refresh. `TRIGGER_DO_COOK`,
  `TRIGGER_SKILLED_AT_RECIPE`, `TRIGGER_DO_COMPOUND`, `TRIGGER_DO_FORGE`, `TRIGGER_FORGE_WEAPON`,
  `TRIGGER_DO_COMBINE`, `TRIGGER_COMBINE_ITEM`, `TRIGGER_UNLOCK_RECIPE` and
  `TRIGGER_UNLOCK_SPECIFIC_RECIPE_OR` are feature-craft's, which installs the recipe refreshes and
  reads `table::id_set`. `TRIGGER_FINISH_TOWER_LEVEL`, `TRIGGER_DONE_TOWER_STARS` (with its
  refresh) and `TRIGGER_TOWER_STARS_NUM` are reported by feature-tower. The home formula, craft,
  level, coin, companion talk, reward, fetter and music kinds are feature-home's, and the home
  limited shop buy is the game seam's. Feature-home also reports the arrangement kinds (comfort
  level, suite type, furniture count, module comfort, arranged furniture, each with its refresh),
  the companion shown kinds, and the own home and room entries.
- `table/avatar.rs`: `PLAYER_LEVEL`, `AVATAR_UPGRADE`, `AVATAR_PROMOTE` and their refreshes.
- `table/item.rs`: `OBTAIN_MATERIAL_NUM`, `OBTAIN_ITEM_NUM`, `POSSESS_MATERIAL_NUM`,
  `OBTAIN_RELIQUARY_NUM`, `COST_MATERIAL`, `USE_ITEM`.
- `table/quest.rs`: `FINISH_QUEST_AND`, `FINISH_QUEST_OR`, `FINISH_PARENT_QUEST_AND`,
  `FINISH_PARENT_QUEST_OR`, through player-core's quest conds.
- `table/scene.rs`: `KILL_GROUP_MONSTER`, `KILL_GROUP_SPECIFIC_MONSTER`,
  `KILLED_BY_CERTAIN_MONSTER`, `BATTLE_FOR_MONSTER_DIE_OR`, `BATTLE_FOR_MONSTER_DIE_AND` (its
  fallen monsters kept in the watcher's vars), `BOUNCE_CONJURING_FINISH_COUNT`,
  `ENTER_SCENE_NOT_DUNGEON`, `UNLOCK_SPECIFIC_TRANS_POINT`, `UNLOCK_TRANS_POINT` (city, plain
  waypoint and area filters; its refresh counts the city scenes' recorded unlocks).
  - [ ] **In-game:** on a fresh account, the login burst's `WatcherAllDataNotify` lists 9013;
    unlock waypoint 547 of scene 3 (global row 9013), then relog; it no longer lists 9013.
  - [x] **In-game:** on an account that never ran `unlockmap`, note achievement 80031's count
    (Mondstadt waypoints, of 23) in the achievements menu, run `tp 2381 230 37 3` and step onto
    waypoint 34 (scene 3, x 2376, z 35) until it activates; 80031 shows one more.
  - [x] **In-game:** after that, relog; achievement 80031 shows the same count.
- `testing.rs`: Test-only `Harness` over a hand-built pack with four global watchers, a tip and
  two rewarded ones, a city scene's waypoints, statue and domain plus a scene outside every city,
  and two avatars with two watcher ability groups, one avatar holding a feature tag.
