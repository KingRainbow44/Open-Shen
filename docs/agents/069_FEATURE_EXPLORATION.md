# Human - Exploration

"World / player / features"

"Pure logic, outbox + events"

"Own schema, modelled on official"

"Own resource pack repo"

"Design fully, mark newer quests blocked"

"World first"

---

# Agent - Exploration

## Scope

Builds `crates/open-shen-feature-exploration`, the player-side records of open-world exploration
systems. One module per system, built in stages:

| Stage | Module | System |
|---|---|---|
| 1 | `city` | Statues of the Seven: city level from oculi, stamina, rewards |
| 1 | `blossom` | ley line blossoms: daily camps per city, claims, relocation |
| 1 | `offering` | offering trees (sacred sakura style): levels from offerings, level rewards |
| 2 | `explore` | area exploration points and percentages, read by reputation |
| 2 | `reputation` | city reputation: level and exp, requests, parent quest and explore rewards |
| 2 | `tribal` | tribal reputation (Natlan, post-3.4, recovered): level and exp per tribe, level, explore and parent quest rewards |
| 2 | `hunting` | bounties: weekly offers, clue chase, reward |
| 2 | `investigation` | handbook experience targets and enemy tracking |
| 3 | `routine` | world routines opened by offerings (the snow mountain kind) |
| 3 | `region_search` | region search plays (find groups in regions) |
| 3 | `group_link` | group link bundles (map-marked group sets and their rewards) |
| 3 | `aranara` | aranara-style collection catalogues |
| 3 | `fishing` | fishing records and the catch talent bonus |

Left to other plans: groups, suites, chests, monsters and challenges in the scene (046, 047,
048, 049); the resin payment and chest roll of a blossom claim (032's "chest with a cost"
transaction); quests started by requests and bounties (058 to 060); watcher progress (061); map
area unlocks (057 scene progression); fish pools and the fishing
minigame in the scene (048).

## Depends on

- 020, 021: as every leaf, plus `PersistScope::WorldOwner` for world-owner tags (below).
- 032_GAME_SEAM: `ChestOpened`, `MonsterDied`, `PlayerEnteredRegion` routes; the chest-with-cost
  transaction; intents `RegisterDynamicGroup`, `UnregisterDynamicGroup` are player-quest's in
  032; this plan defines its own group intents so it need not push quest-owned types.
- 046_WORLD_GROUP (through 032): `GroupMonstersCleared { scene_id, group_id, uid }` and
  `GroupTriggerFired { owner, uid, scene_id, group_id, trigger_config_id, .. }`, once planned as
  this crate's `GroupSignal`; superseded by direct seam calls (Tasks).
- 048_WORLD_GADGET (through 032): `Gathered { uid, gadget_id, item }`.
- 031_GAME_LOGIN_SAVE: `Registrar::login_notify` and `LoginRank` (ranks under Packets).
- 054_PLAYER_BASIC: `basic::add_stamina_limit(&mut World, Entity, StaminaValue)`,
  `basic::is_open`, `open_state::{register_cond, recheck}` with `CondKind::{OfferingLevel,
  CityReputationLevel, TribalReputationFinishNum}` and `CondFn`, `WorldLevel`, `PlayerLevel`;
  `PlayerEventKind::{PointUnlocked, ForceChanged, ItemsObtained}` for exploration points.
- 055_PLAYER_ITEM: `item::{Cost, check_cost, pay, grant}` with `ActionReason` and `GrantReport`;
  the tribe exp items (`TribalReputation.virtualItemId`, 319 to 324 in 7.2, `ITEM_VIRTUAL`) emit
  `ItemsObtained` only, as `HomeExp` and `GcgExp` do (reported to 055's owner).
- 057_PLAYER_TEAM_PROGRESS: `scene_progress::is_area_unlocked(&World, Entity, SceneId, u32)`.
- 058_QUEST_CORE: `player_quest::accept(&mut World, Entity, QuestId, AcceptSource::Reputation)`,
  `cancel_parent(&mut World, Entity, MainQuestId)`, `state(&World, Entity, QuestId) ->
  QuestState`, `parent_state`, event `QuestStateChanged { uid, quest_id, state }`.
- 061_WATCHER: `player_watcher::{add, remove}` with `WatcherId::new(kind, id)` and
  `&WatcherConfig`, event
  `WatcherProgressed { uid, watcher_id, cur, total, status: WatcherStatus }`, for targets whose
  official config is a watcher trigger.
- 003_TYPES: `Uid`, `SceneId`, `GroupId`, `QuestId`, `MainQuestId`, `ItemId`, `RewardId`,
  `DropId`, `Vec3`, `UnixMillis`, `Retcode`, `MonsterId`.

## Design

### Crate layout and shared pieces

```
crates/open-shen-feature-exploration/
  proto/save.proto      one CompBin per module
  src/lib.rs            PLUGIN, stage registration
  src/daily.rs          DayClock: server day and week boundaries (from 054's offset)
  src/groups.rs         GroupRequest intents (GroupSignal, RegisteredGroups superseded)
  src/events.rs         the events this crate publishes
  src/watchers.rs       those events as player-watcher leaf reports
  src/conds.rs          the three CondKind evaluators
  src/city.rs  src/blossom.rs  src/offering.rs  src/explore.rs  src/reputation.rs  src/tribal.rs
  src/hunting.rs  src/request.rs  src/investigation.rs  src/routine.rs  src/aranara.rs
  src/fishing.rs  src/group_link.rs  (region_search: not built, see its section)
  src/persist.rs
```

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CityId(pub u32);

/// Group registration asked of world-group, executed by the seam.
#[derive(Debug)]
pub enum GroupRequest {
    Register { owner: Uid, scene: SceneId, group: GroupId, reason: GroupReason },
    Unregister { owner: Uid, scene: SceneId, group: GroupId, reason: GroupReason },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupReason { Blossom, Hunting, Routine, RegionSearch, GroupLink }
impl Intent for GroupRequest {}

/// 046's group events for one of this crate's groups, built by 032 from the world event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupSignal {
    MonstersCleared { scene: SceneId, group: GroupId },
    TriggerFired { scene: SceneId, group: GroupId, trigger_config_id: u32 },
}

/// Runtime only: which module registered which group, rebuilt at login.
#[derive(Component, Debug, Default)]
pub struct RegisteredGroups(pub BTreeMap<GroupId, GroupReason>);

pub fn on_group_signal(world: &mut World, owner: Entity, signal: GroupSignal);
```

Built: `GroupRequest { Register { uid, groups, revise_level } | Unregister { uid, groups, force }
}`, which the seam runs through 046 `register_dynamic_group` on the scene whose script holds each
group (official `getGroupSceneMap`). Official blossoms need no `GroupSignal`: their feeds are the
group scripts' `ScriptLib` calls (below). `GroupSignal` and `RegisteredGroups` are superseded
and not built: official 3.4 hunting and routines take their feeds directly (a clue finished, a
monster of a group died, a gather, a challenge), so the seam calls `hunting::on_clue_finished`,
`hunting::on_monster_died`, `routine::on_monster_died`, `routine::on_gathered` and
`routine::on_challenge_finished` with the group, and each module matches the group itself. Every
module that registers groups registers them again at its owner's `Login` in their own world
(blossom's `start_all`), because dynamic groups are world runtime state.

Day boundaries: `DayClock::day_start(now)` and `week_start(now)` come from 054's daily refresh
offset (04:00 server time officially); modules refresh lazily on login, on their requests, and
from one wall timer per player at the next boundary (agent).

### `city` (stage 1)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cities(pub BTreeMap<CityId, CityRecord>);
pub struct CityRecord { pub level: u32, pub crystals: u32 }   // level 1 at the start
pub fn level(world: &World, player: Entity, city: CityId) -> Option<u32>;
pub fn fill_scene_area_rsp(world: &World, player: Entity, rsp: &mut GetSceneAreaRsp);
```

`LevelupCityReq { scene_id, area_id, item_num }`, the crate's handler, built as official
`onLevelupCityReq`, checked
in its order: own world (`NOT_IN_SELF_SCENE`), `item_num` 0 (-1), area unlocked
(`AREA_LOCKED` 508), the area's city (`CityConfigData.areaIdVec`, -1), a next
`CityLevelupConfigData` row (`CITY_MAX_LEVEL` 507), the area's level 1 scene is `scene_id`
(`AREA_NOT_IN_SCENE`), the items (`ITEM_COUNT_NOT_ENOUGH`). The oculi add to `crystals`; each
level they fill emits `CityLevelChanged { uid, city_id, level }`, grants `rewardID` unchecked
(`CITY_LEVELUP_REWARD`) and runs `actionVec`: `IMPROVE_STAMINA` through
`basic::add_stamina_limit` (points times 100), `UNLOCK_FORCE` through player-core's `set_forces`
(official unlocks it on the player), `ACTIVATE_ITEM` as `CityActionRequested { uid, city_id,
scene_id, old_gadget_id }` (official `replaceAmberWindWithNewGadgetId` reads `param1Vec` only).
The seam's executor (`seam/exploration.rs`) acts in the owner's world only: in the intent's scene,
each loaded block group whose `area` lies in the city (`city::city_of_area`, official
`findAreaCityId`) has every gadget member of the old id removed silently, then each is spawned
again from its config (official `Scene::delEntity`, then `createGadget`). The new id comes at that
create, in world-gadget's `amber_wind.rs` (official `getModifiedCreateGadgetId`'s `AmberWind`
branch, after the blossom chest's row and before a gather row): a script gadget whose
`GadgetExcelConfigData` type is `AmberWind`, in a group whose block `area` is nonzero, spawns as
`new_gadget_id(pack, city, level, script id)` (official `getAmberWindNewGadgetId`), the
`param2Vec` of the first `ACTIVATE_ITEM` with exactly one `param1Vec`, naming the script's gadget,
and exactly one `param2Vec`, over the city's `CityLevelupConfigData` rows from level 1 up to
`level` in order; no match keeps the script's id. `city` is the area's `CityConfigData` city
(official `Group::getCityId`, 0 without one, which matches no row); `level` is the world owner's
reached level there (official `tryGetCityLevel` on the scene's own player, starting from 1), read
through `CityLevelRead(fn(&World, city_id) -> Option<u32>)`, a resource the seam installs over
`city::level` since world-gadget cannot depend on this crate; without the read or a record the
level is 1. It runs at every group create (load, suite, refresh and the executor's remake); as in
official, a level-up changes a spawned gadget only through the executor, and nothing else
refreshes it. The vision level stays the script gadget's, as for gather rows (048). Neither half
changes a 7.2 world: its one action (city 1 level 2, 70220012 to 70220011) names an old id no 7.2
script places, and its `AmberWind` placements (70220011, 70220124) match no action.
Oculi past the last row come back (`CITY_LEVELUP_RETURN`). `GetSceneAreaRsp.city_info_list`
lists every city (official `getAllUnlockedArea`). The handbook's `TRIGGER_CITY_LEVEL_UP` targets
finish on `CityLevelChanged` and, for a level already reached, when their watcher is added
(official `CityLevelUpWatcher`). `watchers.rs` reports each `CityLevelChanged` as
`TRIGGER_CITY_LEVEL_UP` (the level that step crossed); player-watcher has no leaf for it yet, so
the report is dropped and the 8 achievements on it wait (Tasks). Official `onLevelup` also runs
`tryAcceptQuestByCond(QUEST_COND_CITY_LEVEL_EQUAL_GREATER)` and moves
`QUEST_CONTENT_CITY_LEVEL_UP`; player-quest has neither, so 7.2's world quests 469 (sub 46902,
city 1 level 2) and 800 (sub 80013, city 1 level 3) cannot finish yet (Tasks).

### `blossom` (stage 1), world-owner scope

Built as official `PlayerBlossomComp`, which differs from the first design:

```rust
#[derive(Component, Debug, Default)]
pub struct Blossoms {
    pub refreshes: BTreeMap<u32, RefreshRecord>,        // BlossomRefresh id
    pub recent_sections: BTreeMap<u32, u32>,            // section -> unix second last used
    pub initial_sections: BTreeMap<u32, (u32, u32)>,    // city -> (section, unix second)
}
pub struct RefreshRecord { pub camps: BTreeMap<u32, Camp>, pub last_refresh_time: u32,
                           pub used_camps: BTreeSet<u32> }
pub struct Camp { pub refresh_id: u32, pub round: u32, pub state: u32, pub progress: u32,
                  pub guide_opened: bool, pub moved_rounds: BTreeSet<u32>,
                  pub world_level: u32, pub delay_unload: BTreeSet<u32> }  // last one runtime
```

- Refresh (official `tryRefresh`, at login, every 60 s, on level up): a refresh lapses at its
  row's `refreshTime` the day after it was placed, or once it is no longer due; it is due when
  `BlossomOpen.openLevel` is met, every `refreshCondVec` cond holds and `refreshCount` is not 0.
  Due refreshes take free initial camps of matching `refreshTypeVec`, walking the city's sections
  in `BlossomSectionOrder` order from the day's first section, drawn among the sections not used
  yesterday. Drops and the brief info's preview read `dropVec[world_level]` of the camp's
  `world_level`; the groups register at `ReviseLevelGrow[reviseLevel]` of it.
- Feeds are the group scripts' calls, exposed for a `ScriptLib` binding: `refresh_camp`
  (`RefreshBlossomGroup`: a camp due by `campUpdateNeedCount` moves along `nextCampIdVec`, else
  the caller refreshes the group and calls `next_round`), `add_progress`, `schedule_state`,
  `set_schedule_state` (`STATE_REWARD` emits `BlossomProgressFinished` for every player in the
  world, which `watchers.rs` reports as `TRIGGER_FINISH_BLOSSOM_PROGRESS` and
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`), `schedule_info`, `chest_plan`
  (`CreateBlossomChestByGroupId`'s checks) and
  `refresh_type`.
- The same finish reports `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER`, official
  `FinishSpecifiedTypeBlossomClimateMeterWatcher`: params refresh type, climate type, meter (the
  two 7.2 rows, activity watchers 1300136 and 1300146, are `["7", "1", "20"]`; no 7.2 activity
  lists either, so neither is added on 7.2 data). A finish of
  another refresh type adds nothing; of that type it adds 1 unless the player's meter is filling
  for the param's climate type (`getCurJsonClimateType`) and has reached the param's meter
  (official adds while `(float)meter_param > meter`). The meter is read from 054's props
  `CUR_CLIMATE_TYPE` (10036) and `CUR_CLIMATE_METER` (10035, hundredths), which the seam mirrors
  from 039's meter: hundredths below `100 * meter_param` is the same test for an integer param.
  Player-watcher gets a `Leaf` entry for the kind. Test: the type, the other climate type, the
  meter below and at the param.
- Packets: `BlossomBriefInfoNotify` (login, rank 2900), and on each change that and
  `WorldOwnerBlossomBriefInfoNotify` to every player in the world; `GetBlossomBriefInfoListReq`;
  `OpenBlossomCircleCampGuideNotify`. The world answers through `BlossomReads` (a group's place,
  the shown monster level, and whether groups can register: world-group's `can_register_groups`,
  official `canRegisterGroups`, asked of each loaded scene holding them).
- The section day starts at `DailyRules.reset_hour`: official `getTimeOffsetSec`, the offset the
  player's daily refresh (`checkAndSetLastRefreshTime`) reads too, so a city's first section turns
  with the daily reset. The first 60 s check after that reset (official `Player::onTimer`) moves
  the camps of a `"04:00:00"` refresh and sends the new list without a relog; a refresh of a later
  `refreshTime` (the `"06:00:00"` crystal rows) keeps its camps past it (`past_refresh_time`, 079
  "Blossom day offset", settled).
- Activity conds are official `isActivityCondMeet` (`BlossomReads::activity_cond`: the activity
  opening and its cond met), rerun by official `onActivityCondMeet` and `onActivityCondExpire`.
  7.2's `UNLOCK_ANY_AREA_IN_CITY` (recovered under Tasks) names the row's own city: every 7.2 row
  carrying it has its `cityId` as the param, and each `CityConfigData.areaIdVec` of cities 3 to 8
  lists only level 1 `WorldAreaConfigData` areas. The cond is newer than 3.4. Official reruns the
  refresh on level up, the finish of a row's quest, an activity cond change and a scene tag
  change; rerunning it on the unlock of an area in a city some row's cond names
  (`PlayerEventKind::AreaUnlocked`) is an agent pick (the 60 s check would place it within a
  minute). 7.2's
  `BlossomOpen` has rows for cities 1 to 4, 11, 12 and 100 only, and official
  `checkCityBlossomIsOpen` fails a city without one, so cities 5 to 8 place no blossom of any
  type, their daily ones included. The guest brief info, `TO_BAG` rewards, scene tag conds and
  group replacement are under "The blossom world side".
- Scope `WorldOwner`: a guest's own blossoms stay dormant in the host's world (021), and the host's
  camps are the ones every player in the world sees, as officially.

#### The blossom world side

Official `notifyWorldAndOwnerData`'s blossom part, `tryGrantBagReward`, the scene tag cond with
`onSceneTagChange`, and `onGroupsReplace`:

```rust
// blossom.rs
pub struct BlossomReads { .., pub scene_tag: fn(&World, Entity, u32) -> bool }
pub fn world_notify(world: &World, owner: Entity) -> WorldOwnerBlossomBriefInfoNotify;
pub fn on_scene_tag_changed(world: &mut World, owner: Entity);
pub fn on_groups_replaced(world: &mut World, owner: Entity, replaced: &[GroupId]);
pub fn on_chest_opened(world: &mut World, player: Entity, refresh_type: u32);
/// What a `TO_BAG` camp pays each player near it at a finish.
pub struct BagReward { pub drop_id: DropId, pub reason: ActionReasonType }
fn bag_reward(row: &BlossomRefreshRow, world_level: u32) -> Option<BagReward>;
// events.rs
pub struct GrantBlossomBagReward { pub group_id: GroupId, pub reward: BagReward }
impl Intent for GrantBlossomBagReward {}
```

- `world_notify`: the owner's brief info list as `WorldOwnerBlossomBriefInfoNotify`. The seam
  sends it, big worlds only, to a guest on `PlayerJoinedWorld` after the routines and before the
  group link bundles, and to the owner with the routines on their first `SceneInitFinished`
  (official `notifyWorldAndOwnerData` order: routines, blossoms, group links).
- Scene tags: `BLOSSOM_REFRESH_COND_SCENE_TAG_ADDED` (one param, a scene tag id) holds while
  `BlossomReads::scene_tag` does: official `getPersonalScene(tag row's scene)->isSceneTagValid`,
  which the seam reads as world-scene's `active_scene_tags` of that scene; a tag with no row
  fails. `on_scene_tag_changed` is official `onSceneTagChange`: `try_refresh` with the notify.
  The seam routes world-scene's `SceneTagChanged` to the world owner. 7.2's two rows (15 and 16)
  also carry an activity cond, so neither places a camp yet.
- Group replacement: each replaced group that is a live camp's new group moves that camp to
  `next_camp` (official `findNextCircleCampId`) with no forced delay (`updateCircleCampId(.., 0)`,
  the camp row's `delayUnloadSec` still applies); a camp with nowhere to go stays. The seam
  routes world-group's `GroupsReplaced` (its `old` groups) to the world owner.
- `TO_BAG`: `bag_reward` is official `tryGrantBagReward` up to its player loop: a refresh row of
  `BLOSSOM_REWARD_TYPE_TO_BAG` whose drop at the camp's world level exists and whose type has an
  official reason (`getCampRewardActionReason`: the island sentry towers
  `SUMMER_TIME_SENTRY_TOWER_REWARD`, the island bomb `SUMMER_TIME_BOMB_REWARD`, any other type
  fails and pays nothing). `add_progress` asks for it at every finish, after the finish it
  returns (official raises `EVENT_BLOSSOM_PROGRESS_FINISH` first). The seam, for every player in
  the world whose current avatar stands within `CONST_VALUE_BLOSSOM_BAG_REWARD_RADIUS` of the
  group's place (plane distance, official `getPlaneDistance`), rolls the drop once and grants it
  with the stack limit (official `addItemBatchWithStackLimit`). The row's `itemLimitType` is not
  read: 7.2's rows carry no key for it. 7.2's three `TO_BAG` rows are the island blossoms, all
  behind activity conds, so none pays yet.
- `on_chest_opened`: official `OpenBlossomChestEvent` from the chest's claim (world-gadget's
  `BlossomChestOpened`, routed by the seam), reported as `TRIGGER_OPEN_BLOSSOM_CHEST`: official
  `OpenBlossomChestWatcher`, a refresh type set as `"1;3"`, empty for any.
- `TRIGGER_FINISH_BLOSSOM_GROUP_VARIABLE_GT`: official 3.4 `FinishBlossomGroupVariableGTWatcher`
  (061 Progress 11-25-2026): p0 the refresh type, p1 the camp group's variable, p2 the least
  value (not strict), the variables read when the script set the reward state.
- Tests: `a_scene_tag_cond_holds_only_while_its_tag_is_on`,
  `a_replaced_camp_group_moves_its_camp_to_the_next_camp`,
  `a_replaced_group_of_no_camp_moves_nothing`,
  `only_an_island_to_bag_blossom_pays_into_the_bag_at_the_camp_world_level`; `watchers.rs`:
  `an_open_blossom_chest_watcher_reads_its_refresh_types_or_takes_any`. The notifies, the seam's
  routes and the bag grant are in-game checks.

#### The blossom chest

`CreateBlossomChestByGroupId` (053) checks `chest_plan`, then world-gadget (048) creates the
group's chest gadget with official `BlossomChestComp`'s state; the seam claims it:

```rust
// open-shen-world-gadget, blossom_chest.rs
#[derive(Component)]
pub struct BlossomChest { pub blossom_chest_id: u32, pub drop: DropId, pub refresh_id: u32,
    pub qualify: BTreeSet<Uid>, pub remain: BTreeSet<Uid>, /** unix s, 0 none */ pub dead_time: u32 }
pub fn create(world: &mut World, group: Entity, config_id: ConfigId, chest: BlossomChest)
    -> Result<Entity, GroupError>;
pub struct BlossomChestPlan { pub gadget: Entity, pub uid: Uid, pub cost: Option<ItemCount>,
    pub drop: DropId, pub drop_count: u32, pub refresh_id: u32 }
pub fn is_blossom_chest(world: &World, gadget: Entity) -> bool;
pub fn plan(world: &World, player: Entity, gadget: Entity, cost_type: ResinCostType)
    -> Result<BlossomChestPlan, Retcode>;
pub fn apply(world: &mut World, plan: &BlossomChestPlan);
```

- `create`: qualify and remain are every player in the world (official `foreachPlayer`); the
  gadget is the chest row's `chestGadgetId` in place of the script's, as official
  `getModifiedCreateGadgetId`; 7.2's key for it is a client recovery (Tasks), so until then a 7.2
  row reads 0 and the chest keeps the script's gadget (70210106 at 133001375's 375006); the
  component rides into the gadget's builder, so the first appear carries `blossom_chest`
  (`resin`, `blossom_refresh_type` from `BlossomChest`, the uid lists, `dead_time`,
  `refresh_id`). The binding sends `BlossomChestCreateNotify` (refresh and camp id) to the
  group's viewers. A live chest of that config is refused.
- `plan`, official `interactCheck` order: a state other than 0 and 102 `CHEST_IS_LOCKED` (804);
  past `dead_time` `BLOSSOM_CHEST_LIFE_TIME_OVER` (815); not qualified
  `BLOSSOM_CHEST_NO_QUALIFICATION` (814); claimed `BLOSSOM_CHEST_HAS_TAKEN` (816); a guest whose
  own world level is below the host's `BLOSSOM_CHEST_GUEST_WORLD_LEVEL` (817). Cost: original
  resin (106) times the chest row's `resin` for one roll, none when it is 0; condensed resin
  (`CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT`) for three rolls (official 3.4 rolls two;
  the 7.2 recipe takes 60 original resin, three 20-resin claims) only where `resin` equals
  the count it replaces, else `INVALID_REPLACE_RESIN_COUNT` (681). `REUNION_PRIVILEGE` asks
  world-gadget's `reunion_privilege_valid` with the chest row's refresh type before the cost
  (official `isReunionPrivilegeValid`, kind 2; `FAIL` when it says no, nothing is installed or
  the refresh type has no name),
  then prices one claim of original resin for two rolls; the seam spends the use with FUT-13's
  `use_privilege` after the grant.
  `OP_ACTIVITY` prices the row's original resin; once the seam's cost check passes, 062's
  `pick_op_bonus` (official `tryGetMaxDropCountInBlossom`) gives the rolls and the seam spends the
  bonus with `use_op_bonus` after the grant (062 "Operation activities").
- The seam, as the reward statue: world-gadget's `interact::reachable` first (official
  `onGadgetInteractReq`: `ENTITY_NOT_EXIST` unseen, `DISTANCE_LONG` past the check distance,
  either answered with interact type `NONE`),
  then the cost check, any refusal `RESIN_NOT_ENOUGH` (660, official `checkSubItem`, condensed
  resin included), Start stops there; Finish rolls the drop
  `drop_count` times, checks the bag, pays, grants to the bag (official `addItemBatch`), then
  `apply`: the uid leaves `remain`, state 102. With nobody left, or in single player, the chest
  goes (`destroy`: interact off, `ANY_GADGET_DIE`, `VISION_DIE`, then `EVENT_BLOSSOM_CHEST_DIE`
  with `param1` the config id); in co-op the first claim sets `dead_time` 10 s out with a wall
  timer and sends `BlossomChestInfoNotify` to the viewers.
- Open state 45 (`OPEN_STATE_RESIN`): official `interactCheck` sets it once the claim checks
  pass, before the cost. `check` holds those checks (`plan` runs it first), and the seam sets the
  state between `check` and `plan`, Start included. 7.2's row 45 is `defaultState`, so on 7.2
  data the state is already open and nothing changes.
- `BlossomChestOpened { uid, gadget_id, refresh_type }` (official `OpenBlossomChestEvent`, the
  chest row's refresh type): `apply` emits it after state 102, before the chest goes; the seam
  hands it to 069's `blossom::on_chest_opened`.
- The save part: official `GroupGadgetBin.blossom_chest` (103, `BlossomChestBin` 1 to 5 and 7)
  as `GadgetPartBin.blossom_chest`, kept on every live blossom chest; `item_limit_type` (6) is not
  kept, the limit being unbuilt. A reload spawns the chest from its part (it lies outside the
  suites), with the row's chest gadget again and its uid lists and `dead_time`; a set
  `dead_time` starts the life timer again (official `start`). A changed `BlossomChest` dirties
  the part.
- The reward point records (world-gadget `reward_point.rs`) and the item limit: official takes
  the refresh row's `itemLimitType`, else `ITEM_LIMIT_BLOSSOM_CHEST_DROP` (56); the grant takes
  `ItemLimit::BlossomChestDrop`. Not built: the 7.2 rows 13 to 17's own activity limits, which
  resources does not read and `ItemLimit` has no variant for.
- Tests (world-gadget), added: `a_reloaded_group_brings_its_blossom_chest_back_with_its_claims`,
  `a_claim_tells_who_opened_a_chest_of_which_refresh_type`.
- Tests (world-gadget): `a_created_chest_appears_with_its_blossom_info`,
  `a_created_chest_takes_its_rows_chest_gadget_and_a_row_without_one_the_scripts`,
  `a_claim_checks_lock_life_qualification_and_taken_in_official_order`,
  `a_guest_below_the_hosts_world_level_is_refused`,
  `original_resin_pays_the_row_resin_for_one_roll_and_condensed_three`,
  `a_free_chest_costs_nothing_and_condensed_resin_is_refused_on_it`,
  `a_single_player_claim_destroys_the_chest_and_raises_blossom_chest_die`,
  `a_coop_claim_keeps_the_chest_for_ten_seconds_then_it_goes`; world-gadget's
  `reachable_hands_back_a_near_gadget_and_refuses_a_far_or_unseen_one`. The seam:
  `a_blossom_chest_claim_grants_the_roll_once_and_a_start_only_checks`,
  `a_resin_blossom_chest_claim_pays_the_row_resin_then_grants_the_roll`,
  `a_blossom_chest_claim_short_of_resin_or_condensed_resin_is_resin_not_enough`, and on the real
  pack `a_statue_or_blossom_chest_out_of_reach_answers_with_no_interact_type`; resources'
  `a_blossom_chest_row_reads_resin_but_not_the_unverified_chest_gadget_key`. The chest
  spawning, its claim and its leaving are in-game checks.

### `offering` (stage 1)

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Offerings(pub BTreeMap<u32, OfferingRecord>);
pub struct OfferingRecord { pub level: u32, pub taken_level_rewards: BTreeSet<u32>,
                            pub new_max_level: bool, pub last_version_max_level: u32,
                            pub first_interact: bool }
pub fn level(world: &World, player: Entity, offering_id: u32) -> u32;
```

Built as official `PlayerOfferingComp`. Every request first checks the open state row (-1),
coop mode (`MP_IN_MP_MODE` unless `isAllowHostInMpMode`, and then only in the own world), the
open state (`OFFERING_NOT_OPEN`) and the activity (`ACTIVITY_CLOSE`, no activity being built).
The cap is the highest `OfferingVersion.levelLimit`, else the last level row; a Michiae cap reads
as reached. `PlayerOfferingReq { offering_id }`: a continuous offering levels while the items
last (none at all still succeeds) and while each level's explore gate holds; a gated next level
refuses the request with `OFFERING_LEVEL_LIMIT`. The gate is post-3.4 (`FGPPGFADOCH` areas,
pooled, at each `LAEPNAIGBIH` percent; only continuous 7.2 offerings carry it); otherwise the next `OfferingLevelUp` row's
`consumeItemConfigVec` is paid for one level, and an `isAutoTakeReward` level grants its reward in
the reply. A successful offer also resends `PlayerOfferingDataNotify` with every offering (official
`notifyAllData`, which official 3.4 does not send here) on a zero-delay timer, so it follows the
reply: the 7.2 reply handler raises its level change event and runs the offering's own handler
only when the reply's level is above the one it holds, so a notify sent first hid both (B-31).
The open panel redraws only through the offering's own handler, which needs the offering gadget
registered by its appear's `offering_info` (048's `Offering`): it plays the level row's `cutSceneId`
on that gadget, closes the panel and reopens it at the new level; with no gadget registered it does
nothing and the panel stays stale (FEA-140's panel check; most post-3.4 groups lack the script key,
079#offering-gadget-ids).
A level up runs `NOTIFY_GROUP` (`NotifyOfferingGroup`, `EVENT_OFFERING_LEVELUP` with
the offering and level), rechecks `CondKind::OfferingLevel`, then emits `OfferingLevelChanged {
uid, offering_id, level }` (official `OfferingLevelupEvent`), reported as `TRIGGER_OFFERING_LEVEL`
(level reached or passed; dropped until player-watcher has the leaf). `TakeOfferingLevelRewardReq`:
reached and not taken (`OFFERING_LEVEL_NOT_REACH`, `OFFERING_LEVEL_HAS_TAKEN`). Both level reward
paths pass `ACTION_REASON_OFFERGING_LEVEL` with the open state row's `itemLimit`, as official
(89, 2002, 2500 and 2600 in 3.4); the names newer than 3.4 read as the 7.2 client's codes
(`ITEM_LIMIT_SILONG` 4400, `ITEM_LIMIT_OFFERING_PARI_LEVEL` 3602,
`ITEM_LIMIT_FIRMAMENTMNEMO_OFFERING_REWARD` 6506, `ITEM_LIMIT_ALTAR_OFFERING_REWARD` 7012), and an
unknown name as none.
`OfferingInteractReq`: first talk flag. Login sets a new record to its first level row and flags
a raised version cap. `SET_GADGET_CHAIN_LEVEL` (param `"<chain>,<level>"`) sets the chain through
player-core's `set_chain_level` with the notify, as official `execAction`; a param that is not at
least two numbers is logged and skipped. The routine actions are under `routine`.

The 7.2 action types have no official 3.4 behaviour; each reading below is an agent pick from its
7.2 rows, and a param that does not parse is logged and skipped. On a level row:
`SET_QUEST_GLOBAL_VAR` (`"<key>,<value>"`) sets the var through player-quest's `set_global_var`,
as the quest exec of that name; `GRANT_UNIQUE_ITEM` (`"<item>"`, a stack-limit-1 widget) grants
one, cut to the stack limit (official `addItemBatchWithStackLimit`), only while the player holds
none. `IMPROVE_TPS_STAMINA` (`"<points>"`, `"40"` on offering 19's levels 1 to 5) raises
player-core's `MAX_TPS_STAMINA` (10080, hundredths) by the points, bounded by the 7.2
`CONST_VALUE_TPS_STAMINA_LIMIT` plus `CONST_VALUE_TPS_EXTRA_STAMINA_LIMIT[0]`, and leaves
`CUR_PERSIST_TPS_STAMINA` (10081) as it is, as official `addPersistStaminaLimit` leaves the
current stamina (agent pick by that analogy; no reason notify, 7.2's `PropChangeReason` has no
offering value). Both props start at `CONST_VALUE_TPS_STAMINA_LIMIT`, also in older saves.

An `OfferingOpenState` row's `actionVec` runs when the row's open state opens (`OpenStateChanged` to non-zero, the shape of official
`onOpenStateChange` hooks), so once per opening: `SET_OPEN_STATE` (`"<id>,<value>"`) through
player-core's `open_state::set`; `ADD_SCENE_TAG` and `DEL_SCENE_TAG` (`"<scene>,<tag>"`) as
player-quest's `SetSceneTag`; `UNLOCK_POINT` (`"<point>"` in the row's `sceneID`, or
`"<point>,<scene>"`) through `unlock_point`; `REFRESH_GROUP_SUITE` (`"<group>,<suite>"`) as
`GroupRequest::Refresh`, which the seam sends on as a `RefreshGroupSuite` in the group's own
scene; `PLAY_CUTSCENE` (`"<cutscene>"`) a `CutSceneBeginNotify` to the player alone, nothing
waited on. `open_state.rs` names the post-3.4 offerings' open states with the 7.2 client's
`OpenStateType` constants. Pari search is under `pari`.

### `pari` (stage 3): Paimon's hint, FEA-173

```rust
/// One hint gadget of a pari row's groups, as the seam read it from their scripts.
pub struct PariPoint { pub group: GroupId, pub config: ConfigId, pub pos: Vec3, pub got: bool }
/// The hint each offering's last search placed, until its gadget is got; not saved.
#[derive(Component)] pub struct PariHints(pub BTreeMap<u32, PariHint>);
pub struct PariHint { pub group: GroupId, pub config: ConfigId, pub centre: Vec3 }

pub fn row(world: &World, offering_id: u32) -> Option<OfferingPariRow>;
pub fn search(world: &mut World, player: Entity, offering_id: u32, points: &[PariPoint],
              from: Option<Vec3>) -> Result<(), Retcode>;
pub fn point_got(world: &mut World, player: Entity, group: GroupId, config: ConfigId,
                 gadget: GadgetId);
pub fn take_finish_reward(world: &mut World, player: Entity, offering_id: u32,
                          points: &[PariPoint]) -> Result<Vec<ItemParam>, Retcode>;
/// The seam's read of a pari row's points; until it installs one an offering has none.
#[derive(Resource)] pub struct PariPointsRead(pub fn(&mut World, u32) -> Vec<PariPoint>);
/// The points got, dead or kept: what the search opens on and the offering page shows.
pub fn got_count(world: &World, player: Entity, offering_id: u32, points: &[PariPoint]) -> usize;
```

Official 3.4 has no pari search: it came with 3.6's Gift of Amrita (offering 6, the 7.2 rows add
offering 8). Its rules here follow the closest official system, the one-off gather point
detector (official `WidgetOneoffGatherPointDetector::onQuickUse`), and the 7.2
`OfferingPariExcelConfigData` row (017 reads it as `ExplorationTables::offering_paris`). The
points are the gadgets of the row's `hintGroupIdList` whose gadget id is in `hintGadgetIdList`,
read from each group's script in the scene whose block lists it, or, for a group no block lists,
the scene of the row's first listed group. One is got when its group holds it dead, one-off or
not (world-group's `dead_gadgets`, loaded or saved), or when `point_got` kept it in
`OfferingRecord::pari_got` (saved, `OfferingBin` 8): a gathered hint gadget without `isOneoff`
respawns after its gather refresh and leaves the dead list, so a kept point stays got (an agent
pick: once got, a point counts for good). All agent picks on that analogy:

- `OfferingPariSearchReq` (in the seam): `check_access` as every offering request, then no pari
  row or fewer points got than `openHintGadgetLimit` answer `OFFERING_PARI_SEARCH_NOT_OPEN` (the
  Fandom wiki: the Reveal button appears after 30 Plumes, the row's 30), every point got
  `OFFERING_PARI_SEARCH_ALL_FINISH`, and no avatar in the own world's main scene
  `AVATAR_NOT_ON_SCENE`. A held hint whose point is still live is sent again unchanged, as the
  detector keeps its hint; otherwise the nearest live point on the plane is picked and its centre
  scattered `sqrt(rand) * hintPositionOffset` from it at a random angle (the detector scatters by
  half its hint radius), height kept. `OfferingPariSearchResultNotify` carries the centre, the
  point's group and config and `hintRedius` as the radius, sent before the reply (the order is a
  client recovery); the reply carries the offering and the retcode.
- `point_got` (the seam's `Gathered` and `GadgetDied` on the world owner): a hint gadget of a
  row's groups is kept got for that offering, then a held hint whose point that is sends
  `OfferingPariSearchFinishNotify` with the offering, group and config and is dropped.
- `OfferingPariTakeFinishRewardReq` (in the seam): `check_access`, then no pari row `FAIL`, no
  `finishReward` `OFFERING_PARI_NO_FINISH_REWARD`, taken `OFFERING_PARI_FINISH_REWARD_HAS_TAKEN`,
  no points, a hint group without one or one not got `OFFERING_PARI_NOT_FINISH`, so a pack
  whose scripts lack some hint gadgets never pays; else the reward is paid under
  `ACTION_REASON_OFFERING_PARI_FINISH_REWARD` with the open state row's item limit, as the level
  rewards, and `OfferingRecord::pari_finish_taken` is set and saved (`OfferingBin` 7). The 7.2
  client sends it only for offering 6.
- `PlayerOfferingData` carries `OfferingPariDetailData { is_taken_finish_reward }` for an
  offering with a pari row, and at 13 (`JDCCOJLEIBP`) the points got as `got_count` counts them
  for the search, so the 7.2 page's Reveal shows when the search opens. The seam installs
  `PariPointsRead`, its script read, for `OfferingInteractRsp`, `PlayerOfferingRsp` and the login
  notify; without it the count is 0. Official sends `PlayerOfferingDataNotify` only from
  `notifyAllData` at login and has no pari, so a point got mid-session pushes nothing and a page
  opened without a fresh talk shows the last count (an agent pick). The pack's hint group scripts lack most of offering 6's hint gadgets (079 "Pari
  search hint gadgets"), so its search stays closed and its reward unpaid until they are there;
  every hint group of both offerings loads, so offering 8's search can open.

### `explore` (stage 2)

```rust
/// Points per level-1 area, on the big world owner (official `SceneAreaComp`).
#[derive(Component, Debug, Default)]
pub struct AreaExplore(pub BTreeMap<u32, AreaPoints>);
pub struct AreaPoints {
    pub points: u32, pub events: u32,
    pub unlocked_points: BTreeSet<PointId>,          // official unlock_point_set_
    pub temples: BTreeSet<(GroupId, ConfigId)>,      // official interact_temple_set_
}
pub enum PaidOnce { Waypoint(PointId), Temple(GroupId, ConfigId) }

pub fn add_points(world: &mut World, owner: Entity, area_id: u32, points: u32);
/// False when already paid or worth 0; only a paid one is remembered.
pub fn add_points_once(world: &mut World, owner: Entity, area_id: u32, points: u32, once: PaidOnce) -> bool;
pub fn waypoint_points(point: &ScenePoint, unlock_point: u32) -> u32;
pub fn add_item_points(world: &mut World, owner: Entity, area_id: u32, item: ItemId);
pub fn city_explore_percent(world: &World, player: Entity, city: CityId) -> u32;
```

As official `Area::addExplorePoint`: zero points add nothing, otherwise the area's points rise and
its event count (`explore_num`) by one. The seam adds a gadget row's `explore.exp` at its `area_id`
when the world owner opens a chest or gathers a gadget in their own big world; a guest's chest or
gather adds nothing, and a chest in a pattern group adds nothing (official `ChestComp` skips them,
`GatherComp` does not). `WorldAreaExploreEventConfigData` is not read: official adds the gadget's
own value, and the table's rows are stale against the 7.2 areas. `city_explore_percent` follows
official `calculateCityExplorePercent`: when the city's first area has a non-zero
`reputationRatio`, each area's truncated percent times its ratio, truncated, summed; otherwise
`100 * points / totals` over the city's areas; capped at 100. `GetAreaExplorePointReq` answers the
world owner's points of the asked areas, 0 for an unlocked one without any (official makes the area's
record at its unlock), and leaves out the rest.
The 7.2 client's `GetMultiAreaExplorePercentReq` (27372, the area ids at 13), sent on each bag
or map open, has no official 3.4 counterpart, but official 7.2 answers it:
`GetMultiAreaExplorePercentRsp` (7858) echoes the areas at 5 with one `area_explore_percent` at 8
and the retcode at 10, as the 7.2 client's parser reads them. The game answers each request with
the world owner's pooled percent of the asked areas, the `MULTI_AREA_EXPLORE_PERCENT` watcher's
formula (`pooled_areas_percent`); an area with no total adds nothing, a guest in a home gets 0.

Every points add also re-reads the three post-3.4 `*_AREA_EXPLORE_PERCENT` watcher kinds (061,
QST-145), built on the assumed answer: `MULTI_AREA_EXPLORE_PERCENT` shows the listed areas' pooled
percent, the two level 1 kinds finish once any listed area alone reaches their percent. The same
reads are their refreshes, installed at world init.

Official GM `AREA_EXPLORE <area_id> <explore_point>` (`Area::gmSetExplorePoint`), behind 034's admin
`areaexplore <area_id> <points>|<percent>%`:

```rust
pub enum GmExplore { Points(u32), Percent(u32) }
pub enum GmExploreError { NotHere(u32), NoTotal(u32), NoRecords }
pub fn set_points_by_gm(world: &mut World, player: Entity, area_id: u32, to: GmExplore)
    -> Result<u32, GmExploreError>;
```

As official, the area must be a level 1 area of the player's current scene, and the points are
overwritten with no event count, watcher or notify; the client sees them at its next
`GetAreaExplorePointReq`. Not official: a percent sets the area's `totalExp` times it, rounded up,
so testers need not know the total. The records are the world owner's (`records_owner`).

The other official adds, built as official 3.4:

- Waypoint (`Area::onTransferPointUnlocked` on player-core's `PointUnlocked`, the world owner's
  only): a point of `$type` `SceneTransPoint` exactly, of `type` `NORMAL` (statues and portals pay
  nothing), pays `CONST_VALUE_EXPLORE` times its `exploreRatio` to its `areaId`, once per area
  (`unlocked_points`, remembered only when paid). The plan's earlier guess, the
  `WorldAreaExploreEventConfigData` weight, is not official: official multiplies
  `getExploreUnlockPoint`. Agent pick: that const is `CONST_VALUE_EXPLORE` (4 in 7.2), the only
  explore const in the data; the 3.4 loader of `explore_unlock_point_` is not in the decompiled
  sources. 7.2 gives `exploreRatio` only to the post-3.0 areas' waypoints.
- Waypoint reward (`Scene::onTransferPointUnlocked`, on the same `PointUnlocked`, FEA-370):
  `unlock_reward` reads the point's `TransPointRewardConfigData` row (keyed by scene and point)
  and grants its `rewardId` with `ACTION_REASON_UNLOCK_POINT_REWARD` and
  `ITEM_LIMIT_UNLOCK_TRANS_POINT` (5) through `grantReward`, no bag check, so the grant's
  `ItemAddHintNotify` is what the client shows; a row with reward 0 grants nothing. A point with
  no row grants its `DungeonEntryExcelConfigData` row's `rewardDataId` under
  `ITEM_LIMIT_UNLOCK_DUNGEON` (6). Player-core emits `PointUnlocked` only when the point enters
  the set, as official's insert, so it pays once per point unless a quest or GM relock takes the
  point out again, as official. Any row, a reward 0 one too, then raises `EVENT_UNLOCK_TRANS_POINT`
  (`param1` the scene, `param2` the point, the owner's uid, the point id as source name) to each
  of its groups loaded in the point's scene (official `findGroup`, no load; the
  `NotifyTransPointGroup` intent, run by the game seam), and unlocks each of its areas through
  player-core's `unlock_area` (official `unlockArea` with notify). Official 3.4 data holds the
  unlock areas (level 1 areas of the point's scene) in the column the 7.2 dump names `groupIdVec`
  and leaves the group column empty; the loader reads `groupIdVec` as the area list. Agent pick:
  the group list is `MNGLFLKHIDK`, the row's only other list, empty in every 7.2 row (client
  recovery: the 7.2 client's reader of the table would confirm it).
- Temple (`GadgetInteractComp::interact`, then `Area::tryAddExplorePointOnTempleInteract`): the
  seam, on `GadgetInteracted` of kind `Consume` (a gadget its interact row drives) whose group script
  gadget has an `interact_id` and an `explore`, outside a pattern group, by the scene owner, pays
  the gadget's `explore.exp` once per `(group, config)` per area (`temples`).
- Domain item (`DungeonScene::onItemAdd`): the seam, on `ItemsObtained` (not `ADD_AVATAR`) while
  the world owner stands in a dungeon scene they own, pays each item's
  `ExploreExcelConfigData.exp` to the dungeon's `DungeonMapAreaExcelConfigData` area, per grant
  line regardless of count.

### `reputation` (stage 2)

```rust
#[derive(Component, Debug, Default)]
pub struct Reputation(pub BTreeMap<CityId, CityReputation>);
pub struct CityReputation {
    pub level: u32, pub exp: u32,
    pub level_rewards: BTreeSet<u32>, pub parent_quest_rewards: BTreeSet<MainQuestId>,
    pub explore_rewards: BTreeSet<u32>,
    pub requests: BTreeMap<u32 /* request id */, RequestSlot>, pub history: VecDeque<u32>,
    pub last_request_refresh: u32, pub new_request: bool,
}
/// The quest stays 0 until the request is accepted.
pub struct RequestSlot { pub quest: QuestId, pub reward_taken: bool }
```

- Weekly refresh (official `next_refresh_time`, Monday at the reset hour), as the official
  `CityReputation::doRefreshRequest`: each open city
  (`ReputationCity.openState`) whose level row has a non-zero `requestNum` first pushes its
  current request ids onto `history`, dropping from the front while it holds more than the
  history size, the first value of `CONST_VALUE_CITY_REPUTATION_PARAM` (12 in 7.2). When the
  level's `requestGroupId` differs from the group of the oldest history entry, `history` is
  cleared. It then clears the slots and draws `requestNum` new ones from the `ReputationRequest`
  rows of that group, by `weight`, leaving out ids in `history`, and sets `new_request`.
- `AcceptCityReputationRequestReq`: slot exists, and the requests accepted in all cities together
  (the official `PlayerReputationComp::getAcceptRequestNum`) are below the city level row's
  `requestAcceptNum` (`CityReputationAcceptRequestLimit` otherwise), then `player_quest::accept(..,
  row.questId, AcceptSource::Reputation)`, recording the quest on the slot.
  `CancelCityReputationRequestReq`: `cancel_parent` on the main quest of the row's `questId` (its
  quest row's `mainId`). Feed: `ParentQuestStateChanged` to finished for a request's parent quest
  pays the row's `rewardId` once; its city exp item reaches `add_exp`, which levels up through
  `ReputationLevel.nextLevelExp` (`CityReputationLevelupNotify`, then
  `recheck(CondKind::CityReputationLevel)`). Each level reached is reported as
  `TRIGGER_CITY_REPUTATION_LEVEL` before its notify, open city or not (official
  `CityReputationLevelup` in `tryLevelup`): official `CityReputationLevelWatcher`, city then the
  level reached or passed, adding 1; its refresh adds 1 on add when the city's record already
  holds the level. Tests: `a_reputation_watcher_steps_on_its_city_at_or_past_its_level`,
  `a_reputation_watcher_added_after_its_level_counts_it_at_once`,
  `a_reputation_level_up_moves_a_live_reputation_watcher`. Player-quest reads
  `request::is_accepted_by_request`.
  After the reward the finish raises `ReputationRequestFinished { uid, city_id, request_id }`
  (official `CityReputationFinishRequest`), which `watchers.rs` reports as
  `TRIGGER_CITY_REPUTATION_FINISH_REQUEST`: official `CityReputationFinishRequestWatcher`, a city
  id set (as `"1;2"`), empty for any. Official finds the city through the request row's group;
  the event carries the city whose board held the request, which is the same city. Tests:
  `finishing_a_request_quest_reports_the_request_once`,
  `a_request_watcher_reads_its_cities_or_takes_any`.
- `TakeCityReputationParentQuestReq`: each `ReputationQuest.parentQuestId` must be finished
  (`quest::state`), grants `rewardId`, adds exp.
- `TakeCityReputationExploreRewardReq`: `explore::city_explore_percent` at or above
  `exploreProgress` (`CityReputationExploreNotReach`).
- `TakeCityReputationLevelRewardReq`, `GetCityReputationInfoReq`, `GetCityReputationMapInfoReq`.
- `GetCityReputationMapInfoReq`, as official `getCityReputationMapInfo`: each open city with a
  reward waiting joins `reward_city_list`, entrance-open hunter cities `unlock_hunting_city_list`,
  plus the two new flags. 7.2 reads none of these and lists `reward_info_list` instead, one
  `CityReputationRewardInfo` per reward type. `waiting_rewards` runs official `hasReward`'s four
  checks (level, parent quest, explore, bounty) as `RewardKind`s and the plain
  `reward_info_list` groups the cities and the Natlan tribes under each kind, in kind then id
  order, leaving out kinds nobody waits on. The 7.2 client reads the tribe list instead of the
  city list for a city with tribal reputation rows, so the tribes come from `tribal` (below); this
  goes beyond official 3.4, which has no tribes (assumption q257). Tests:
  `waiting_rewards_names_each_kind_of_reward_apart`,
  `reward_info_list_gives_each_waiting_kind_its_cities`,
  `reward_info_list_lists_tribes_beside_cities_under_each_kind`,
  `reward_info_list_is_empty_when_no_city_or_tribe_waits`,
  `the_map_info_lists_an_unclaimed_level_reward_under_the_level_entry`,
  `the_map_info_lists_a_tribe_s_unclaimed_level_reward_in_the_tribe_list`; in-game under PRO-97.
- Quests without pack data cannot start (human ruling): such a request slot is skipped at refresh
  with a `warn!`, never offered.
- Built as official `CityReputation`: `addExp` loops while `exp >= nextLevelExp` below the last
  level and clamps the last level's exp to its row; `CityReputationLevelupNotify` only for an open
  city. The entrances (`ReputationEntrance`: quest, request, explore, hunter) gate the claims with
  every cond (`7109`); a city exp item in a reward (`virtualItemId`) goes to `add_exp` instead of
  the bag. Requests and bounties refresh weekly, official `next_refresh_time` (Monday at the reset
  hour), not daily.
- Requests, built in `request.rs` as official `CityReputation`: the weekly `doRefreshRequest`
  above, which also cancels accepted parents and draws one request per NPC by weight (Algorithm
  S over the NPCs); accept in the official check order, then player-quest's `accept` with
  `AcceptSource::Reputation` (a refusal there is logged); cancel; the parent quest's finish pays
  the row's `rewardId` once (`CITY_REPUTATION_REQUEST`), so exp arrives through the reward's city
  exp item and no exp is added directly. `request_info`, `total_accept_request_num` and the map
  info's new flag fill the city info. The forced refresh time is built as official
  `refreshRequest`: `CONST_VALUE_CITY_REPUTATION_PARAM` slot 4, a `YYYY-MM-DD HH:MM:SS` time in
  the region's zone, also redraws once it passed after the last draw; the slot is blank in 7.2,
  so nothing is forced there. Official hunting reads the same time (`player_hunting_comp`),
  which `hunting.rs` does not yet. The quest's own `QUEST_COND_CITY_REPUTATION_REQUEST` is
  player-quest's (it reads `request::is_accepted_by_request`).

### `tribal` (stage 2), recovered

Natlan's tribal reputation postdates 3.4, so no official server code exists for it. The rules
below are recovered from the 7.2 data and marked as recovered; where a rule has an official 3.4
counterpart (`CityReputation`'s level, explore and parent quest claims), the official value is read
first and the 7.2 data only fills in the tribe tables (human).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TribeId(pub u32);

#[derive(Component, Debug, Default)]
pub struct Tribes(pub BTreeMap<TribeId, TribeReputation>);
pub struct TribeReputation {
    pub level: u32, pub exp: u32,
    pub level_rewards: BTreeSet<u32>, pub explore_rewards: BTreeSet<u32>,
    pub parent_quest_rewards: BTreeSet<u32>,
}

pub fn add_exp(world: &mut World, player: Entity, tribe: TribeId, exp: u32);
/// Tribes of `city` at their last level row.
pub fn finish_num(world: &World, player: Entity, city: CityId) -> u32;
```

- Tribes (recovered): six `TribalReputation` rows in 7.2, all `cityId` 6. The tribe id is the
  obfuscated `APMMIEAGIDA`, the one field every tribal table shares; its values 1 to 6 group the
  level, explore, quest and entrance rows, and it enters 018's name map as `tribeId`. A tribe is
  open when its `openState` is (`TribalReputationNotOpen` otherwise).
- Open check: `open_state.rs` resolves every 7.2 tribe's `OPEN_STATE_TRIBAL_REPUTATION_<TRIBE>`
  (Tasks). A name that still resolves to no id counts as open, and the load logs one `warn!` per
  such name: the 7.2 client gates a tribe page on its own copy of that state. The
  `[game.exploration] tribal_open_when_unresolved` switch is removed (human, 11-24-2026: "REMOVE
  the switch", 7.2 tribes now resolve).
- Exp (recovered): a tribe's exp is its `virtualItemId` (319 to 324). Every reward that pays tribe
  exp grants that item, so the feed is 054's `ItemsObtained`: for each tribe exp item obtained,
  `add_exp(tribe, count)`. Any later source (quests, the hunter and donation entrances) needs no
  change here.
- Levels (recovered): `TribalReputationLevel` rows per tribe run 0 to 4; the level-0 row has no
  `level` field (the pack omits zero values) and the last has no `nextLevelExp` (500, 600, 700,
  800 in 7.2). A tribe starts at level 0. `add_exp` levels up through `nextLevelExp` exactly as
  city reputation does, sends `TribalReputationExpNotify` (below), and calls
  `recheck(CondKind::TribalReputationFinishNum)` when the tribe reaches its last row. As the
  official 3.4 `CityReputation::addExp`, level-ups stop at the last row and the last row's exp is
  clamped to its row, as city reputation is built.
- Level rewards: claim per level, reached and not taken (`TribalReputationLevelNotReach`,
  `TribalReputationLevelTaken`), grants the level row's `rewardId`.
- Explore rewards: `explore::percent(tables, explore, &row.exploreAreaVec)`, the crate-private
  formula `city_explore_percent` runs over a city's areas, at or above
  the `TribalReputationExplore.exploreProgress` (20, 40, 60) of the asked `exploreId`
  (`TribalReputationExploreNotReach`, `TribalReputationTakenExploreReward`), grants `rewardId`.
- Parent quest rewards: each `TribalReputationQuest.parentQuestId` of the tribe must be finished
  (`quest::parent_state`; `TribalReputationParentQuestUnfinish`, `TribalReputationParentQuestTaken`),
  grants `rewardId`. Rows have no id of their own, so the record is keyed by parent quest id.
- Explore and parent quest claims also need their entrance's conds, as official
  `takeExploreReward` and `takeParentQuestReward` (`CITY_REPUTATION_ENTRANCE_NOT_OPEN`); the level
  claim needs none, as official `takeLevelReward`.
- Map reward marks (beyond official 3.4, assumption q257): `waiting_by_tribe` lists each open
  tribe with a reward waiting, and `GetCityReputationMapInfoRsp` puts it in the
  `reward_tribe_list` of each kind it waits on. `waiting_rewards` runs city reputation's
  `hasReward` rule over the tribe tables: a reached level reward not taken (level 0 has none), a
  finished tribe parent quest not taken, an explore row the tribe areas' percent reaches not
  taken. No entrance check, as official `hasReward`. Hunting stays empty: the Natlan bounty board
  keeps no waiting reward. Tests: `waiting_rewards_names_each_kind_a_tribe_has_waiting`,
  `waiting_by_tribe_leaves_out_closed_tribes_and_tribes_with_nothing_waiting`; in-game under
  PRO-97.
- Messages (recovered, 009's 7.2 map; 3.4 city reputation's shapes):
  - `GetTribalReputationInfoReq` (2632, the tribe) answers `GetTribalReputationInfoRsp` (20531):
    own world (`NOT_IN_SELF_SCENE`) and the tribe open (`TRIBAL_REPUTATION_NOT_OPEN`), then
    `TribalReputationInfo`: tribe, level, exp, `max_level` (the last level row), the taken levels;
    `explore_info` (explore entrance open; the taken explore ids and the percent over the tribe's
    areas), `quest_info` (quest entrance open; the taken parent quests and the finished ones among
    the tribe's quest rows), `hunt_info` (hunter entrance open), and `next_refresh_time`, the next
    bounty week start while the hunter entrance is open, as city reputation's.
  - `TribalReputationDataNotify` (2674) in the login burst at 6900: one `TribalReputationSimpleInfo`
    per tribe record, tribe, level, `max_level` and `is_open` (its open state). The 7.2 client
    copies each onto its tribe record, so this is what opens the tribe pages' level conds.
  - `TribalReputationExpNotify` (9664) after every `add_exp` that pays: tribe, level, exp and the
    level before the add (`old_level`); the 7.2 client shows its level-up popup when the two levels
    differ (agent: sent on every paying add, the client applies any).
  - `TakeTribalReputationLevelRewardReq` (8637, tribe and level) answers
    `TakeTribalReputationLevelRewardRsp` (27642), tribe, level and retcode; it has no item list.
  - `TakeTribalReputationExploreRewardReq` (4488) and `TakeTribalReputationParentQuestReq`
    (27435) carry id lists and answer 4390 and 1494 with the ids paid and their items, through city
    reputation's claim loop (success if any id paid, else the last refusal).
  - `max_level`: the 7.2 client counts a tribe as full when its level reaches the value (agent
    name, the field is obfuscated); its finished tribe count reads the same comparison, which
    `finish_num` already follows.
  - The Natlan total reward (`ReputationCityTotalReward`, recovered 11-29): the tribal
    page sends `GetCityTribalReputationInfoReq` (5191, the city) on opening and reads
    `GetCityTribalReputationInfoRsp` (28423: the city's tribe simple infos, the taken total
    reward ids, the city, retcode). A row's claim button sends `TakeCityReputationTotalRewardReq`
    (26462, the city and the row id as `config_id`), answered by `TakeCityReputationTotalRewardRsp`
    (4144, the same pair and a retcode); on retcode 0 the client adds the id to its taken list,
    on any other it shows the retcode's text and keeps the row as it was (009, 11-29). The
    client shows a row claimable when it is not taken and the city's tribes at their max level
    number at least its `LLJPGFLHBBJ`; the refusal retcodes are server rules
    (`079#tribal-reputation-refusals-and-info-extras`).
  - The total reward, built (FEA-315). The rows load as `CityTotalRewardRow` (`id`, `cityId`,
    `LLJPGFLHBBJ` as `finish_num`, `rewardId`; optional, as `tribe_entrances`); `functionId` and
    `KODFINONKBK` only steer the client's row display and are not read. Taken row ids live in
    `TakenTotalRewards(BTreeSet<u32>)` on the player, every city's together, saved as the new
    field 2 of `TribesCompBin`.

    ```rust
    pub fn take_total_reward(world: &mut World, player: Entity, city: CityId, config_id: u32)
        -> Result<Vec<ItemCount>, Retcode>;
    ```

    - 5191: own world (`NOT_IN_SELF_SCENE`) and a city with tribe rows (`FAIL` otherwise, as
      city reputation's info answers a city without a row; an agent pick, since 7203
      `CITY_REPUTATION_NOT_OPEN_TRIBAL` may be official's answer and its request is unknown,
      079), then one simple info per tribe of the city (the login notify's brief: tribe, level,
      `max_level`, `is_open`) and the taken ids of the city's rows. The city is echoed on every answer.
    - 26462, in this order: own world (`NOT_IN_SELF_SCENE`); a row with that id in that city
      (`FAIL`, official 3.4's answer for a missing level row); not taken
      (`CITY_REPUTATION_TOTAL_REWARD_TAKEN`, 7207); `finish_num(city)` at least the row's
      `finish_num` (`CITY_REPUTATION_TOTAL_REWARD_NOT_REACH`, 7208); the bag check, then the id
      is saved and the reward paid once. 4144 echoes the city and id with the retcode; it has no
      item list. Agent picks: 7207 and 7208 are the 7.2 retcode enum's own names for the two
      refusals (3.4 has neither, the 079 entry holds the official answer still wanted); the
      taken check runs before the reach check, as 3.4's `takeLevelReward`; the reward reason is
      `CITY_REPUTATION_LEVEL` with no item limit, as the tribal level claim (3.4 has no total
      reward to copy).
    - Not built: a city open check before the row check, as 3.4's `takeLevelReward` runs
      `checkCityReputationOpen` first. Natlan has no `ReputationCity` row, so that check would
      refuse every claim with `FAIL`.
    - Not built: a claimable total row on the reputation map (`CITY_REPUTATION_REWARD_TYPE_TOTAL`);
      nothing recovered says the 7.2 client reads it there, and its 4144 handler refreshes the
      city's tribe red points itself (009, 11-29).
  - Unmapped and not sent: the info's sub-message at 213 (`is_open` and an unread uint32), its
    uint32 at 15, and `TribalReputationHuntInfo`'s uint32 at 4. Their meaning is server data, as
    are the requests the 7210 and 7203 refusals answer
    (`079#tribal-reputation-refusals-and-info-extras`).
- Entrances: `TribalReputationEntrance` rows (hunter, donation, explore, quest per tribe) gate
  their pages on `REPUTATION_ENTRANCE_COND_TRIBAL_REPUTATION_LEVEL`, which the 7.2 client reads
  from the tribe level this module sends. The hunter page is `natlan_bounty` and the donation
  page `natlan_donation` (below). Both pay tribe exp through the tribe exp items, so `tribal`
  needs no change for them.
- Scope `Player`, as city reputation: it describes no groups the owner's world hosts (human).
  No tribal rule uses a watcher; one turned up by recovery registers with its own `WatcherKind`
  (human).

### `natlan_bounty` (stage 2), recovered

Natlan's bounties (`HuntingV2*` tables) postdate 3.4. The board, take and give up are recovered
from the 7.2 client (009's `GetHuntingV2OfferReq` on 26037, `TakeHuntingV2OfferReq` on 27080,
`HuntingV2GiveUpReq` on 28326 and their responses) and shaped on official `PlayerHuntingComp`:

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct NatlanBounties { pub taken: Option<TakenBounty>, pub last_refresh: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakenBounty { pub region: u32, pub tribe: TribeId }
```

- Board: one offer per `HuntingV2Region` row of the asked city, its bundle the row's first
  `GKBGLPFNIHO` (the 7.2 client reads it as a `HuntingV2MonsterBundle` id), `STARTED` with the
  taker's tribe for the taken region, `UNSTARTED` with tribe 0 otherwise. A city without rows is
  `FAIL`. `next_refresh_time` is the next week start and the finished count 0 (agent: the 3.4
  bounty week; nothing finishes yet).
- Take, as official `takeHuntingOffer`: own world, the region on the city's board and the tribe
  of the city (`FAIL` otherwise), the tribe open (`TRIBAL_REPUTATION_NOT_OPEN`) and its hunter
  entrance's conds held (`CITY_REPUTATION_ENTRANCE_NOT_OPEN`; `TRIBAL_REPUTATION_LEVEL` reads the
  tribe's level); taking the taken region again is `HUNTING_CANNOT_TAKE_TWICE`, another region
  replaces it. The response echoes region, tribe and city.
- Give up: the taken region only (`HUNTING_NOT_TAKE_OFFER`); the offer goes back unstarted.
- A new week (official `refreshAll`, the 3.4 week, agent) drops the taken offer, checked at login
  and on the board request.
- Saved as the `feature-exploration/natlan-bounty` part, scope `Player`.
- Tests: `the_board_offers_each_region_of_the_city_with_its_bundle`,
  `taking_a_bounty_starts_it_under_the_tribe`,
  `a_closed_tribe_or_hunter_entrance_refuses_the_take`, `taking_the_same_bounty_twice_is_refused`,
  `giving_up_needs_the_taken_region`, `a_new_week_drops_the_taken_bounty`,
  `natlan_bounties_round_trip`. The board in the client is an in-game check (FEA-167).

#### The fight, the reward and the weekly cap (FEA-352)

Built on 3.4's `HuntingRecord` shape (start, fail timer, success, terminate) with the 7.2 data
and the 079 entry (`079#natlan-bounty-fights-and-rewards`):

```rust
pub struct NatlanBounties { pub taken: Option<TakenBounty>, pub last_refresh: u32,
    pub week_finished: u32 }
/// Runtime only: a relog or a scene change ends the fight, as 3.4's begun chase.
#[derive(Component)] pub struct NatlanFight { pub region: u32, pub monster: u32,
    pub fail_at: u32 }
pub enum NatlanBountyMonster {                      // Intent, run by the game seam
    Spawn { uid: Uid, monster_id: MonsterId, level: u32, world_level: u32, affixes: Vec<u32>,
        pos: Vec3 },
    Remove { uid: Uid },
}
pub fn on_monster_killed(world: &mut World, owner: Entity)   // the seam's death feed
pub fn on_left_scene(world: &mut World, player: Entity)
```

- Resources: `HuntingV2Monster` (id, bundle `KDCPEOJMFPD`, difficulty, level, `limitTime`,
  `reviseLevelId`, affixes `DBHGLFOFDIE`), `HuntingV2MonsterBundle` (id, `monsterId`, affixes
  `DBHGLFOFDIE`), and `HuntingV2Region.groupId` and `centerPosList`. `TribalReputation`'s
  `CADGKKNAGKF` is the tribe's bounty reward per difficulty (easy, medium, hard) and
  `OAOIJDKDCHM` its donation reward, as the 7.2 client reads them (Progress 12-03-2026).
- Difficulty pick (`HuntingV2SelectDifficultyReq`, group and difficulty 0 easy, 1 medium, 2
  hard): own world (`FAIL`), the region whose `groupId` it names (`FAIL`), that region taken
  (`HUNTING_NOT_TAKE_OFFER`), no fight on (`FAIL`, agent), the week's cap not reached
  (`HUNTING_ALREADY_FINISH_OFFER_LIMIT`), and a `HuntingV2Monster` row of the region's bundle at
  that difficulty (`FAIL`). The answer echoes group and difficulty.
- Start: `fail_at` is now plus the row's `limitTime`; `HuntingV2StartNotify` (fail time,
  region, row id as the monster config id); the seam spawns the bundle's monster in the owner's
  main scene at the region's `centerPosList` (agent: the region groups have no 7.2 script, so no
  spawn point is known), affixes the bundle's and the row's. Its level is the row's `level` plus
  the revise level of `reviseLevelId` at the owner's world level, which the seam lifts at that
  world level and caps at the top monster curve, as a group monster's: 3.4 registers the bounty's
  group with the difficulty's revise level as its load revise, and the world level lifts that.
- Success: the spawned monster's death. `HuntingV2SuccessNotify`, the taken bounty drops, the
  week's count rises, the tribe's reward for the difficulty pays with
  `ACTION_REASON_HUNTING_V2_OFFER_REWARD` (1189, not in the base enum yet), then
  `HuntingV2OfferUpdateNotify` lists the city's offers (agent: sent after a win only, as 3.4
  redraws after its reward).
- Fail (`HuntingV2FailNotify`, the monster removed, the taken bounty dropped as 3.4's
  `internalTerminateHunting(false)`): the fail time (`TIMEOUT`), a give-up during the fight
  (`GIVEUP`; the give-up answers as before), leaving the scene or logging out (`LEAVE_SCENE`)
  and a new week (`CROSS_WEEK`), at the daily refresh that crosses it as 3.4's `onDailyRefresh`
  runs `refreshAll`, else at the next login or request.
- Weekly cap: `CONST_VALUE_CITY_REPUTATION_PARAM_V2` slot 1 (agent: the slot 3.4's
  `CONST_VALUE_CITY_REPUTATION_PARAM` keeps its bounty cap in; its 3 is the official cap, as is
  the hard row's reward and the rows' 600 s `limitTime`); the take refuses at the cap as
  3.4's `takeHuntingOffer`. The board's `cur_week_finished_count` is the week's count; a new
  week resets it. A pack without slot 1 falls back to 3.4's cap (`CONST_VALUE_CITY_REPUTATION_PARAM`
  slot 1), else to no cap, with a warning.
- Saved: `week_finished` joins `NatlanBountyCompBin` (field 4).
- Not built: `LEAVE_REGION` and `AVATAR_DIE` (no region radius rule or death feed is known for
  them), `HuntingV2OngoingNotify` (nothing recovered says when it is sent), the board gadget and
  the region groups' scripts (`079#natlan-bounty-fights-and-rewards`), and a main scene or region
  check on the pick. 3.4's `takeHuntingOffer` checks only `isInMyPlayerWorld`; its chase begins
  when the current avatar comes within the region's `centerRadius` of `centerPosList` (plane
  distance, checked on a 1 s player timer) and is repaired only on entering the owner's main
  scene, and leaving a scene fails it. The pick is sent from the board gadget, so it already
  comes from the owner's main scene.
- Tests: `picking_a_difficulty_starts_the_fight_with_its_row`,
  `the_spawn_carries_the_owner_s_world_level_for_the_seam_s_lift`,
  `the_pick_needs_the_taken_region_and_a_row_of_its_difficulty`,
  `killing_the_bounty_monster_pays_the_tribe_reward_once_and_counts_the_week`,
  `the_fail_time_fails_the_fight_and_drops_the_bounty`,
  `giving_up_or_leaving_the_scene_fails_a_running_fight`,
  `a_new_week_fails_a_running_fight_at_the_rollover`, `the_weekly_cap_refuses_the_take`,
  `the_weekly_cap_falls_back_to_3_4_s_bounty_cap_then_to_none`, game
  `the_bounty_level_is_lifted_at_the_world_level_and_capped_at_the_top_curve`, resources
  `natlan_bounty_monster_rows_read_their_obfuscated_7_2_keys`. The fight in the client is an
  in-game check (FEA-352).

### `natlan_donation` (stage 2), FEA-353

The tribe donation page (`ReputationDonation` rows), post-3.4, from the 7.2 messages and the 079
entry (`079#natlan-donation-rules`):

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct NatlanDonations { pub slots: Vec<DonationSlot>, pub last_refresh: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DonationSlot { pub donation_id: u32, pub tribe: Option<TribeId> }
```

- Resources: `ReputationDonation` (id `DNAFEFBFCHH`, `cityId`, `costItemList`).
- Info (`GetCityReputationDonationInfoReq`): a city without rows is `FAIL`. A city with no slots
  this week lists `CONST_VALUE_CITY_REPUTATION_PARAM_V2` slot 0 of its rows, listed by id: drawn
  from all of the city's rows, distinct, none fixed (7.2 behaviour; the uniform draw is the equal
  fallback, since the rows' weights are server data). A pack without slot 0 lists every row of the
  city and caps no donations, with a warning. Each slot answers its id, its
  donor tribe (0 until donated) and `is_finished`; `next_refresh_time` is the next week start.
- Donate (`CityReputationDonateReq`): own world (`FAIL`), a row of the city
  (`CITY_REPUTATION_NO_THE_DONATION`), a tribe of the city (`FAIL`), the tribe open
  (`TRIBAL_REPUTATION_NOT_OPEN`) and its donation entrance's conds held
  (`CITY_REPUTATION_ENTRANCE_NOT_OPEN`), the city's donations this week under slot 0
  (`CITY_REPUTATION_DONATION_LIMIT`), the row in this week's slots
  (`CITY_REPUTATION_NO_THE_DONATION`), not yet donated (`CITY_REPUTATION_DONATION_FINISHED`),
  then the cost. The cost is paid, the slot takes the tribe and the tribe's `OAOIJDKDCHM`
  reward pays with `ACTION_REASON_CITY_REPUTATION_DONATION` (1182, not in the base enum yet).
  The answer echoes donation, tribe and city.
- A new week (the 3.4 week, agent) clears the slots, checked on both requests.
- Saved as the `feature-exploration/natlan-donation` part (`NatlanDonationCompBin`), scope
  `Player`.
- Not built: the info's `total_accept_request_num` and its unmapped uint32 at 11 (no base field;
  079), `HCGOAMBFGDM` (no reader known).
- Tests: `the_info_draws_the_week_s_rows_once`,
  `every_row_of_the_city_is_drawn_and_none_is_listed_every_week`,
  `the_week_s_count_falls_back_to_every_row`, `donating_pays_the_cost_and_the_tribe_reward`,
  `a_donated_row_or_the_limit_refuses_another_donation`,
  `a_donation_needs_a_drawn_row_an_open_tribe_and_its_items`, `a_new_week_redraws_the_rows`,
  `natlan_donations_round_trip`, resources `donation_rows_read_their_obfuscated_7_2_keys`.

### `hunting` (stage 2)

Built as official `PlayerHuntingComp` and `HuntingRecord`:

```rust
pub struct Hunting { pub offers: Vec<HuntingOffer>, pub week_finished: Vec<HuntingPair>,
    pub last_refresh: u32, pub week_refresh_ids: BTreeSet<u32>, pub week_monsters: BTreeSet<u32>,
    pub new_hunting: bool }
pub struct HuntingOffer { pub pair: HuntingPair, pub city: CityId,
    pub difficulty: HuntingDifficulty, pub state: OfferState }
pub enum OfferState { Unstarted, Started, Succeeded }
/// Runtime only, never saved: a relog ends the chase as official `onLogout`.
pub struct OngoingHunt { .. }
/// Installed by the seam: the avatar's and a group's position, the game hour and the climate.
pub struct HuntingReads { pub avatar_pos: fn(&World, Entity) -> Option<Vec3>,
    pub group_pos: fn(&World, GroupId) -> Option<Vec3>,
    pub game_hour: fn(&World, Entity) -> Option<u32>,
    pub weather: fn(&World, Entity) -> Option<u32> }
pub fn on_clue_finished(world: &mut World, owner: Entity, group: GroupId);
pub fn on_monster_died(world: &mut World, owner: Entity, group: GroupId, config_id: u32);
```

- Weekly refresh: three offers per city, one per difficulty, each region's
  `certainFinalMonsterId` first, never a refresh id or monster used this week; the weekly cap is
  the second value of `CONST_VALUE_CITY_REPUTATION_PARAM`. A city missing a difficulty is skipped,
  not the whole refresh (agent).
- `TakeHuntingOfferReq` marks the offer started; nothing loads until the avatar enters the region
  (a 1 s wall timer, plane distance under `centerRadius`, cancelled once the chase starts or
  ends). Entering picks the destination by `createPosType`, starts the `limitTime` fail timer and
  loads the first clue: a random clue kind, placed in a ring sector toward the destination (60
  degrees wide in all, agent; R/2 to R), registered with `CONST_VALUE_HUNTING_REVISE_LEVEL` of the
  difficulty. Each finished clue unloads its group (force) and loads the next; after
  `searchPointNum` clues the final group loads (`HuntingRevealFinalNotify`). The bounty monster's
  death succeeds; the fail timer fails.
- `GetHuntingOfferRewardReq` pays `finishRewardId` once and redraws the slot; `HuntingGiveUpReq`
  and the other requests follow the official checks. Login repairs a started offer; an unfinished
  chase is told in the login burst at 3700 (official `HuntingRecord::onLogin`, filled as
  `notifyOngoing`), since the burst drops what login hooks send; leaving ends the chase.
- The rest of `HuntingRecord` (refresh conds, safe groups, finish types, the final group event,
  ability groups, watchers) is the next section.

#### Refresh conds, safe groups, finish types and ability groups

Official `isMeetRefreshCond`, `onGroupsReplace`, `onClearGroupMonsterEvent`,
`notifyHuntingFinalEvent`, the ability group calls and `WorldHuntingStartEvent` and
`WorldHuntingEndEvent`:

```rust
pub fn on_group_monsters_cleared(world: &mut World, owner: Entity, group: GroupId);
pub fn on_groups_replaced(world: &mut World, owner: Entity, replaced: &[GroupId]);
pub fn on_guest_entered(world: &mut World, owner: Entity, guest: Entity);
// events.rs
pub struct HuntingSettled { pub uid: Uid, pub outcome: HuntingOutcome }  // Event
pub enum HuntingOutcome { Finished, Failed }
pub struct HuntingAbilityGroup { pub uid: Uid, pub ability_group: String,
    pub change: AbilityChange }  // Intent
pub enum AbilityChange { Attach, Detach }
pub struct NotifyHuntingFinal { pub group_id: GroupId, pub succeeded: bool }  // Intent
```

- Refresh conds: entering the region starts the chase only while every `refreshCond` of the
  bounty holds: `HUNTING_REFRESH_COND_TIME` is `[from, to)` in game hours, and
  `HUNTING_REFRESH_COND_WEATHER` the climate type where the owner stands; a cond with the wrong
  param count fails, `NONE` holds. Until then the 1 s poll goes on. Every 7.2 row carries two
  empty (`NONE`) conds; the key names inside a cond are 3.4's (`condType`, `param`). The seam's
  `HuntingReads` gives the game hour and the climate.
- Safe groups: when the seam reports the loaded group replaced (official `GroupsReplaceEvent`),
  the chase drops it from its chosen set and loads a random `safeDestinationGroup` (for a final
  group) or `safeClueGroup` (any other), drawing the ref index by the new group's own point type
  as official `processClueGroup` does, which `advance` now shares. No notify is sent, the replaced
  group is not unregistered and the destination does not move, as official. 14 of the 83 7.2
  safe groups have no `HuntingGroupInfo` row; official then loads nothing, and so does this. The
  seam routes world-group's `GroupsReplaced` (its `old` groups) to the world owner.
- Finish types: `HUNTING_FINISH_TYPE_ALL` succeeds when the seam reports every monster of the
  loaded final group dead (official `ClearGroupMonsterEvent`); any other type succeeds on the
  bounty monster's death. Every 7.2 row reads `NONE`, which official never finishes, so `NONE`
  finishes on the kill (agent); the real values are server data
  (`079#hunting-bounty-finish-type-and-associated-group`). Both checks read the loaded group's
  `HUNTING_CLUE_FINAL` row instead of the destination, so a safe destination counts.
- Success and the time limit tell a loaded final group `EVENT_HUNTING_FINISH_FINAL` (`param1` 1
  or 0) through `NotifyHuntingFinal`; 7.2 groups such as 133212187 set `IS_BOSS_DEAD` on it.
  They also raise `HuntingSettled`: `Finished` on success, `Failed` on the time limit only, as
  official `HuntingFailEvent` (a give-up or a new week fails silently). `watchers.rs` reports
  them as `TRIGGER_HUNTING_FINISH_NUM` (932) and `TRIGGER_HUNTING_FAIL_NUM` (933), leaves in
  061's table (achievements 81026 to 81028 and 81032, battle pass mission 73013).
- Ability group: the bounty's `abilityGroup` (51 of the 137 7.2 rows) goes on the owner's
  avatars from the take (and the login repair) until the chase is cleared (claim, give-up, time
  limit, new week, leaving), through `HuntingAbilityGroup`; the seam attaches it as a none filter
  group. Guests take it when the chase starts in the region and when they join a begun chase
  (`on_guest_entered`, from 033's `PlayerJoinedWorld`), and drop it when the chase succeeds or
  fails. A guest leaving the world takes its runtime ability groups with it, so official
  `onPlayerLeaveWorld` needs nothing.

#### `ScriptLib` clue spawning

Official `ScriptLib::RefreshHuntingClueGroup` and `GetHuntingMonsterExtraSuiteIndexVec` read the
owner's chase; the module answers with what to spawn, the binding (053) spawns it:

```rust
pub struct ClueSpawn { pub point: ConfigId, pub config_id: ConfigId, pub kind: ClueSpawnKind }
pub enum ClueSpawnKind {
    Monster { monster_id: MonsterId, level: u32, affixes: Vec<u32>, pose: u32 },
    Gather { gather_id: u32 },
}
#[derive(Debug)]
pub enum ClueRefusal { NotTheLoadedGroup, NotAHuntingGroup, NoClueRows, NoPoints, NoBountyRow }
/// `Ok(None)`: no chase begun, official 0 with nothing spawned.
pub fn clue_spawns(world: &mut World, owner: Entity, group: GroupId, points: &[ConfigId])
    -> Result<Option<Vec<ClueSpawn>>, ClueRefusal>;
/// The bounty row's `suiteId` on its loaded final group, else empty.
pub fn extra_suites(world: &World, owner: Entity, group: GroupId) -> Vec<u32>;
```

- A chase counts once begun (`OngoingHunt.started`, official `isStart`); `group` must be the
  loaded group, and its `HuntingGroupInfo` row says what it spawns.
- Clue monster and clue gather groups key `HuntingClueMonster.monsterGroupId` and
  `HuntingClueGather.gatherGroupId` by the chase's `ref_index` (official reads `cur_ref_index` as
  the clue group id). Count = min(points, rows of that id); the one `isClueMonster` (or
  `isClueGather`) row first, then `count - 1` drawn without repeats from the rest, one per point
  in the script's point order (official walks an `unordered_map`; agent). The clue gather is the
  owner's alone (official writes the owner into `only_vision_uid`). Clue monsters take
  `level + ReviseLevelGrow[reviseLevelId][owner world level]`; the `isClueMonster` one takes the
  affixes in `CONST_VALUE_CITY_REPUTATION_PARAM` slot 3 (`4043` in 7.2). No rows, no clue row or
  no point is -1, as official.
- The final group puts the bounty monster (config id = the pair's monster, `HuntingMonster`'s
  `monsterId`, level as above, `affix`, `initialPose`) on one random point, and every
  `HuntingClueMonster` row of its `associatedMonsterGroupId` (level as above, no affixes) on
  further random points, one each, while points last; an id with no rows is -1, as official. No
  7.2 row has an associated group (079 entry above). `routeId` (36 7.2 rows) rides on the bounty:
  official `RefreshHuntingClueGroup` copies it into the monster's `MonsterParam.level_route_id`,
  which the server only sends, as `SceneMonsterInfo.level_route_id` (field 20 in 3.4 and in the
  7.2 client), and the client walks that level route (`BinOutput/LevelDesign/Routes`); the
  server never moves it. `ClueSpawnKind::Monster` gains `level_route_id` (the row's `routeId` on
  the bounty, 0 on clue and associated monsters); the binding passes it in world-group's
  `SpawnSource::ScriptMonster`, whose world-gadget builder puts a `LevelRoute` on the monster
  as it spawns, and `scene_monster_info` sends it. `isDisableWandering` no official
  server code reads.
- An interact clue group spawns nothing and answers 0, as official.
- Tests: `a_clue_monster_group_puts_the_clue_monster_on_the_first_point_with_its_affixes`,
  `a_clue_group_draws_no_more_than_its_points_or_rows`,
  `a_clue_gather_group_puts_its_clue_gather_on_a_point`,
  `the_final_group_puts_the_bounty_monster_on_one_point_at_its_revised_level`,
  `the_final_group_puts_the_associated_monster_group_on_the_other_points`,
  `no_begun_chase_spawns_nothing_and_another_group_is_refused`,
  `extra_suites_are_the_bounty_monsters_on_its_final_group_only`. The spawns and the chase moving
  on are in-game checks (blocked on the seam feeds).

### `investigation` (stage 2)

```rust
#[derive(Component, Debug, Default)]
pub struct Investigations {
    pub chapters: BTreeMap<u32, ChapterRecord>,  // InvestigationConfig id
    pub targets_finished: BTreeSet<u32>,
    pub targets_rewarded: BTreeSet<u32>,
}
pub struct ChapterRecord { pub progress: u32, pub reward_taken: bool }
```

- Every target is a watcher, as official `PlayerInvestigationComp`: login adds
  `WatcherId::new(WatcherKind::Investigation, target)` with its `triggerConfig` and `progress`
  for each target not disused, finished or rewarded, in open chapters or not. `questId` is not a
  quest to watch: the proto's `quest_id` field carries the target id. The kind keeps target ids
  apart from achievement and activity watcher ids that share the same numbers (061).
  `WatcherProgressed` with `status == WatcherStatus::Finished` finishes it and calls
  `player_watcher::remove`. Chapter `progress` counts targets whose reward was taken.
- A chapter opens when its open state is open, `unlockLevel` is met and the chapter naming it in
  `nextInvestigationIdList` has its reward taken; checked at login (silently), on open state
  changes and level ups, and after a chapter reward (each sending the chapter and its targets).
- `TakeInvestigationTargetRewardReq { quest_id }` and `TakeInvestigationRewardReq { id }` grant
  once. `PlayerInvestigationAllInfoNotify` at login.
- `GetInvestigationMonsterReq { city_id_list, is_for_mark }` lists enemies from
  `InvestigationMonsterConfigData` with their lock state from the player's records; the live
  "is it refreshed" state is the world's, so the seam answers it with world-group's group state
  (agent; the request crosses the seam). As official `getInvestigationMonsterStatus`, an unlocked
  enemy with no monster in its group scripts is left out of the reply; an enemy in a loaded group
  is alive unless the group's killed record (`GroupRecords`) names it, as official
  `isGroupMonsterAlive`, and one in an unloaded group unless the whole group is dead or its saved
  group bin's killed record names it (official `isGroupMonsterAlive` reads the bin's
  `del_monster_list` for a group not loaded). World-group answers both with
  `load::is_monster_dead(world, scene_id, group_id, config_id) -> bool`, the loaded
  `GroupRecords` else the saved `world-group/group` part, as `load::last_refresh`. A killed
  one-off monster also lists as dead, though official reads only the init-suite record, which a
  refresh clears (agent: world-group never respawns a one-off kill).
- `next_refresh_time` is official `getNextRefreshTimeAndRefreshInterval` over the group entry's
  `refresh_id` policy and the group's last refresh; once now is past it, the enemy lists alive
  (official `isGroupMonsterAlive` is read only before it). The last refresh is official
  `SceneBlockGroupComp::getGroupLastRefreshTime`: the loaded group's, else the saved group bin's
  `last_refresh_time`, else 0. World-group answers it with `load::last_refresh(world, scene_id,
  group_id) -> UnixMillis` (the loaded `GroupRecords`, else the `world-group/group` part of the
  group's saved envelope in the block store or the instance seeds, else 0), and the seam takes the
  policy from the block entry's `refresh_id`, loaded or not. Official answers `u32::MAX` for both
  `next_refresh_time` and `refresh_interval` when the group has no refresh id (0), its id has no
  policy row (logged as `can not find refresh config`), the row has no time points, or its type is
  none of the four it refreshes on; now never passes it, so the alive rule above holds. Open Shen
  sends 0 for both in those cases instead (agent decision, 11-28-2026 entry): the 7.2 client runs
  a dead place's respawn countdown from `u32::MAX`, about 694000 hours. Tests (world-group): a
  loaded group's, an unloaded saved group's and a never saved group's last refresh; (seam)
  `a_group_without_a_refresh_id_or_its_row_has_no_next_refresh`.
- Official `getInvestigationMonsterStatus` skips a group (logging why) when `World::getScene`
  fails, when the scene has no script config, and when the group has no script or no group info;
  it skips a monster config the group script lacks. `getScene` makes a scene not made yet, and
  `PlayerWorld::createScene` fails only for a scene without a row or whose type is neither world
  nor room (`isPlayerScene`). So a place is skipped when its group is in no scene script, its
  script does not load, or its scene's row is missing or neither world nor room; a scene Open
  Shen has not spawned is not skipped, and its places read their saved state as an unloaded
  group's. World-group's `load::last_refresh`, `load::is_monster_dead` and `load::is_dead` take
  the scene id and read the block store when the scene is not spawned (agent: read rather than
  spawn the scene, so the request spawns nothing; the reply is the same). The lock is settled
  before any group (official returns the lock state first), so a skip never touches a locked
  enemy; an open enemy left with no place is left out, as above. Tests (seam):
  `an_enemy_whose_scene_has_no_row_or_is_neither_world_nor_room_is_left_out`,
  `a_killed_enemy_in_a_scene_not_spawned_since_keeps_its_saved_kill_and_refresh`.
- The tracked enemy (`TrackedMonster`, set by `MarkTargetInvestigationMonsterNotify`) is
  refreshed as official `refreshTrackingTarget`: on `MonsterDied` of the tracked scene, group and
  monster while the tracker stands in that scene, and on `GroupsReplaced` naming the tracked
  group, the seam recomputes the enemy's status (not for the map), tracks its best place while
  alive or stops tracking, and sends `InvestigationMonsterUpdateNotify` (26189).
- `resin` and `weekly_boss_resin_discount_info` (M8 sweep F), official
  `getInvestigationMonsterStatus`: a candidate's `resin` is the `boss_chest.resin` of its group
  script's boss chest, 0 without one, and the discount is player-core's `discount_info` for that
  resin when the scene and group are a world weekly boss (`WeeklyBossRules::world_groups`,
  official `isWorldWeeklyBossGroup`). Official finds the chest by the monster's `chest_config_id`;
  open-shen-lua reads the chest's `boss_chest.monster_config_id` instead, so the chest is the
  script gadget naming the monster's config id, as 048's boss chests do. Test (seam):
  `an_enemy_with_a_boss_chest_lists_its_resin_and_no_discount_outside_weekly_bosses`. In-game:
  the handbook entry of a world weekly boss shows its resin cost and the week's discount.
- The boss chest counts and `refresh_interval`, official `getInvestigationMonsterStatus`: a
  candidate's `max_boss_chest_num` is the same chest's `take_num` and `boss_chest_num` is
  player-core's `boss_chest_takes` for the place's scene, group and chest (official
  `refreshAndGetBossChestTakeNum`), both 0 without a chest. `refresh_interval` is the interval half
  of the policy's `getNextRefreshTimeAndRefreshInterval`
  (`RefreshPolicyRow::refresh_interval`), 0 without a policy as `next_refresh_time` (official
  `u32::MAX`, kept at 0 as above). The 7.2 client shows the chest line as `max - takes` over
  `max` while `max` is 1 to 99, and runs a place's respawn countdown only while
  `refresh_interval` is nonzero (009, 11-28 entry). Tests
  (seam): `an_enemy_with_a_boss_chest_lists_the_week_s_takes_of_its_take_num`,
  `a_place_lists_its_group_s_refresh_interval`,
  `a_place_s_info_carries_its_refresh_interval_and_boss_chest_counts`.
- Not built: `next_boss_chest_refresh_time` (the 7.2 client shows none: its Enemies page copies
  11 and never reads it back, 009 12-03), `exist_group_variable`, `is_use_group_position` and the replaced-group
  skip.

- The daily notify (official `sendQuestDailyNotify`): `Investigations.daily_notify_read`
  (official `quest_daily_notify_today_ack_`, saved as `is_today_quest_daily_notify_ack`) is set by
  the client's `InvestigationReadQuestDailyNotify` (7.2 22957, empty). While it is clear, an empty
  `InvestigationQuestDailyNotify` (20737) goes out on every scene entry, a same-scene teleport
  included (`on_entered_scene`, fed by the seam's `TransferFinished`), and every open state change
  (official `onEnterScene`, `onOpenStateChange`); a daily refresh clears it and sends one
  (official `onDailyRefresh`), before the first scene entry too. The login's own refresh only
  clears it (official `onLoginDailyRefresh`): a runtime marker set at spawn when the login passed a
  reset boundary swallows that one refresh. A world switch whose snapshot and restore straddle a
  reset (a co-op join or a home entry across 4 am) counts as such a login too: the refresh official
  sends live is swallowed, and the notify comes at the arrival's scene entry instead. A runtime
  marker set by the first scene entry keeps every open state change before it from sending, a
  deliberate deviation: official `onOpenStateChange` checks only the ack, and the first scene entry
  sends the notify anyway while it is unread. The 7.2 client shows its daily page (UI 1020) and acks
  once the page is shown, or acks at once when the page is not available. Unit tests: the notify
  waits for a scene, repeats until read, a refresh asks again, a refresh before the first scene asks
  at once but the login's own does not, a refresh still queued for a player who left sends nothing,
  a same-scene transfer sends it; the save round trip. In-game: the notify and its ack after a scene
  entry.

### `routine` (stage 3)

Built as official `PlayerRoutineComp`, saved per player (official) rather than on the world owner
as first designed; groups register only on the player's own world and feeds count only there.

```rust
pub struct Routines(pub BTreeMap<u32 /* routine type */, RoutineTypeRecord>);
pub struct RoutineTypeRecord { pub finished_num: u32, pub last_refresh: u32,
    pub routines: BTreeMap<u32, RoutineProgress> }
pub struct RoutineProgress { pub progress: u32, pub finished: bool }
pub fn on_monster_died(world: &mut World, player: Entity, group: GroupId);
pub fn on_gathered(world: &mut World, player: Entity, group: GroupId);
pub fn on_challenge_finished(world: &mut World, player: Entity, group: GroupId, success: bool);
pub fn world_notify(world: &World, owner: Entity) -> WorldAllRoutineTypeNotify;
```

- Offering actions `OPEN_ROUTINE` and `CLOSE_ROUTINE` (param `ROUTINE_SNOW_MOUNTAIN`) open and
  close a type. Opening draws at once and sends `PlayerRoutineDataNotify` and
  `WorldRoutineTypeRefreshNotify` (agent: the open's notify flag is lost in the source); closing
  unloads every group and tells the world `WorldRoutineTypeCloseNotify`.
- Draw (official `doRefreshSnowMountainRoutins`): up to the second value of
  `CONST_VALUE_SNOW_MOUNTAIN_ROUTINE` from the rows tagged with its first value (209), then the
  other non-backup rows, then the backup rows, uniform each, until `refreshNum`. Every 7.2
  `condVec` is empty, so routine conds are not read. The type's `refreshId` policy (weekly,
  Monday 04:00) decides when a type redraws: at login, on the daily refresh and before a feed.
- Feeds: a kill, gather or successful challenge in a routine's group adds one when the routine's
  `finishType` matches; reaching `progress` finishes it. Every player in the owner's world is
  credited on their own record (`finished_num + 1`, `PlayerRoutineDataNotify`,
  `RoutineFinished`), paid `rewardId` while `finished_num <= rewardLimitNum` (host or guest
  reason) and told `ROUTINE_TYPE_REWARD_MAX_NUM` past it; a player without the type is told
  `ROUTINE_TYPE_NOT_OPEN` unless they reached the closing offering level. The group unloads
  `delayUnloadTime` later; `WorldRoutineChangeNotify` goes to the world.
- `RoutineType`'s `refreshNum` and `rewardLimitNum` are scrambled (`AGOEELJPFGM`,
  `JBCBBJKPJNC`) and both read 5, so their order is an agent pick, read through aliases. The 7.2
  client cannot tell them apart (Progress 12-03-2026): behaviour only differs once the two values do.

### `region_search` (stage 3), world-owner scope

Official `PlayerRegionSearchComp` and `RegionSearchPlay` (FEA-173). A play opens only through an
activity cond's `NEW_ACTIVITY_ACTION_OPEN_REGION_SEARCH` and closes through
`NEW_ACTIVITY_ACTION_CLOSE_REGION_SEARCH`; the live pack's `Server/NewActivityCondExcelConfigData`
has both for Endora's activity 5020 (play 1001), so a calendar entry for 5020 reaches it. 062's
cond exec parses the two actions into `OpenRegionSearch` and `CloseRegionSearch` intents (the
open carries the activity and schedule ids, official's `RegionSearchSource { ACTIVITY,
schedule_id }`, and the play it replaces); the game seam runs them as `change` on the asking
player, fills `RegionSearchReads`, and gives 062 `play_finished`, `search_finished` and
`RegionSearchFinished`.

```rust
#[derive(Component, Default)] pub struct RegionSearches { pub plays: BTreeMap<u32, Play> }
pub struct Play { pub activity_id: u32, pub schedule_id: u32, pub searches: BTreeMap<u32, Search>,
    pub is_entered: bool }
pub struct Search { pub state: RegionSearchState, pub progress: u32, pub is_entered: bool,
    pub regions: BTreeMap<u32, Region> }
pub struct Region { pub oneoff: BTreeSet<GroupId>, pub recycle: BTreeSet<GroupId>,
    pub recycle_progress: u32 }
#[derive(Resource)] pub struct RegionSearchReads {
    pub activity_cond: fn(&World, Entity, u32, u32) -> bool,
    pub group_place: fn(&World, GroupId) -> Option<(SceneId, Vec3)>,
    pub avatar_pos: fn(&World, Entity) -> Option<Vec3>,
    pub is_relogin: fn(&World, Entity) -> bool,
}
pub enum PlayChange { Open { play_id: u32, activity_id: u32, schedule_id: u32,
    replaces: Option<u32> }, Close { play_id: u32 } }
#[derive(Component, Default)] pub struct PendingChanges(pub Vec<PlayChange>);
pub fn plays_of_region(tables: &ExplorationTables, region_id: u32) -> BTreeSet<u32>;
pub fn change(world: &mut World, player: Entity, change: PlayChange) -> bool;
pub fn open_play(world: &mut World, owner: Entity, play_id: u32, activity_id: u32,
    schedule_id: u32) -> bool;
pub fn close_play(world: &mut World, owner: Entity, play_id: u32) -> bool;
pub fn play_finished(world: &World, owner: Entity, play_id: u32) -> bool;
pub fn search_finished(world: &World, owner: Entity, play_id: u32, search_id: u32) -> bool;
// events.rs
pub struct RegionSearchFinished { pub uid: Uid, pub play_id: u32, pub search_id: u32 }
pub fn add_search_progress(world: &mut World, owner: Entity, region_id: u32, add: u32) -> i32;
pub fn add_recycle_progress(world: &mut World, owner: Entity, region_id: u32, add: u32) -> i32;
```

- `open_play`, official `addRegionSearchPlay`: refused when the play is held or has no
  `RegionSearch` row. Otherwise the play is held, refreshed, and `RegionSearchNotify` goes to the
  world.
- `change`: in the player's own world an open runs `open_play`, and once it opened, `close_play`
  of the play it replaces (official `WaterSpiritActivity::execAction` deletes the play it held
  after the base added the new one; 062's water spirit kind names it); a close runs
  `close_play`. A guest's change is appended to its `PendingChanges` instead: official adds and
  deletes plays on the player's own component wherever the player is, and here that component
  loads only in its own world.
- Refresh, official `RegionSearchPlay::refresh`: each search of the play's `searchGroupId` not yet
  held starts when its conds hold under its `logicType` (`LOGIC_NONE` reads as `AND`):
  `REGION_SEARCH_COND_ACTIVITY_COND` (activity, cond) is the reads' `activity_cond`,
  `REGION_SEARCH_COND_FINISH_SEARCH` (search) a held search of this play waiting for its reward or
  finished, any other type holds. A started search takes each of its regions that has a
  `RegionSearchRegion` row: the region's `oneoffGroupList` is held and registered at the play's
  revise level (`reviseLevel` through `ReviseLevelGrowExcelConfigData` at the owner's world
  level), then its recycle groups are drawn. Refresh runs on open, after a search finishes, at
  login and on each daily refresh (the daily one also notifies the world when a play is held;
  official notifies an empty list too, agent pick).
- Recycle draw, official `refreshRecycleGroup`: the candidates are the region's
  `recycleGroupList` less each held recycle group within 40 m (plane distance) of the owner's
  current avatar; with none left, the whole list. `recycleGroupNum` of them are drawn at random
  (`WorldRng`, without repeats). A drawn group already held is refreshed in place (official
  `Group::refresh`, here `GroupRequest::Refresh` with suite 0); a new one is unregistered at once,
  then registered at the revise level; the held groups not drawn are unregistered (out of range).
  The drawn set replaces the held one and the region's recycle progress returns to 0.
- `add_search_progress`, official `addSearchProgress`: 053's `AddRegionSearchProgress` on the
  scene's owner. -1 when the region belongs to no play. For each held play of the region, each
  search holding the region gains the progress; a search not started stops that play's walk
  (official returns -1 there, the progress added before it stays). A search reaching
  `totalProgress` waits for its reward (`rewardId` set) or finishes, its groups are unregistered
  at once, and the play refreshes after the walk. Each search that reached its total raises
  `RegionSearchFinished` (official `RegionSearchFinishSearchEvent`), which the seam turns into
  062's cond refresh. The world then gets `RegionSearchNotify`, and 0 is returned.
- `play_finished`, official `isPlayFinish`: the play is held and every search of its
  `searchGroupId` waits for its reward or finished; false for a play not held, without a row or
  whose group has no search. `search_finished`, official `isRegionSearchFinish`: the play is held
  and the search waits for its reward or finished. 062's `FINISH_REGION_SEARCH` and
  `FINISH_REGION_SEARCH_LOGIC` conds read them.
- `add_recycle_progress`, official `addRecycleProgress`: -1 when the region belongs to no play.
  For each held play, each search holding the region must be started (else that play stops); its
  region's recycle progress grows, and at `recycleParam` under
  `REGION_SEARCH_RECYCLE_PROGRESS` the recycle groups are drawn again. No notify. The region's
  row is read only after the progress is added, so a region without a row keeps the progress and
  draws nothing (official logs it).
- `close_play`, official `delRegionSearchPlay`: every search's groups are unregistered at once,
  the play is dropped and the world notified; refused for a play not held.
- `RegionSearchChangeRegionNotify` (only in the owner's own world): each held play of the region
  becomes entered, as does each held search holding the region; any change sends the owner
  `RegionSearchNotify`.
- `TakeRegionSearchRewardReq`: echoes `id` and `search_id`; -1 for a play not held,
  `REGION_SEARCH_NO_SEARCH` for a search not held, `REGION_SEARCH_STATE_ERROR` for one not
  waiting. The reward is checked, granted under `ACTION_REASON_REGION_SEARCH_REWARD` with the
  activity type's reward item limit (`getRewardLimitType`), and the search finishes; success sends
  the owner `RegionSearchNotify`. A waiting search whose row has no reward finishes and answers
  -1 with no notify, as official.
- `GetRegionSearchReq` (no reply): the player's own `RegionSearchNotify`, then the world owner's
  when the player is a guest.
- Login (`RANK_REGION_SEARCH`, 5200): the owner's plays refresh, and outside a relogin every held
  oneoff and recycle group is registered again, except a play whose `RegionSearch` row is gone
  (official only logs it). Then the `PendingChanges` a guest visit left are applied in order
  without a notify, and the burst sends the owner's notify.
- Persist: `feature-exploration/region-search`, world-owner scope, official
  `PlayerRegionSearchCompBin` (`RegionSearchPlayBin`, `RegionSearchBin`, `RegionSearchRegionBin`).
  An unknown state loads as not started. `feature-exploration/region-search-pending`, player
  scope, holds `PendingChanges` (`RegionSearchPendingBin`, `RegionSearchChangeBin`, `replaces` 0
  for none) so a guest's changes travel home.

- Ability group, official `refreshAbilityGroup` and `checkAbilityGroup`: for each held play whose
  `RegionSearch` row names an `abilityGroup`, each player of the owner's world whose check holds
  is asked to take it, and each whose check fails to drop it (`RegionSearchAbilityGroup`, run by
  the seam on world-ability's none filter; a group already held, or not held, is left alone, as
  official `isHasAbilityGroupInNoneFilter`). The check: the reads' `water_sprite_pos` (the
  player's quick-use widget is a `ConfigWidgetToyWaterSprite`, its scene a world scene, and its
  avatar's place), then over the play's started searches and each one's regions, in id order, a
  region whose `RegionSearchRegion` `regionCenter` lies within `regionRadius` on the plane. A
  region without a row, or whose center has fewer than three values, fails the whole check, as
  official. It runs on the timer and on `RegionSearchChangeRegionNotify` once the region has a
  play.
- Timer, official `tryStartTimer` and `onTimer`: a one-shot 3 s wall timer on the owner,
  restarted at login and on each open while any held play is not finished (`play_finished`; a
  play without a row counts as not finished). Each firing runs the ability refresh, then restarts
  by the same rule. Runtime only.
- A closed play's ability group comes off every player of the world (official
  `RegionSearchPlay::close`).

```rust
// RegionSearchReads gains
pub water_sprite_pos: fn(&World, Entity) -> Option<Vec3>,
// events.rs
pub struct RegionSearchAbilityGroup { pub uid: Uid, pub ability_group: String,
    pub change: AbilityChange }
```

017's rows gain `RegionSearch.abilityGroup` and `RegionSearchRegion.regionCenter` and
`regionRadius`; feature-widget gains `kind::is_water_sprite`.

Not built (agent picks): a guest's plays while it is a guest (official holds them at once and
registers their groups on the guest's main world scene; here they wait in `PendingChanges` for
its own world), and the stat logs. 062's `FINISH_REGION_SEARCH` and `FINISH_REGION_SEARCH_LOGIC` are built on
`play_finished` and `search_finished`: the 7.2 pack's Endora conds 5020008 (`FINISH_REGION_SEARCH`
of play 1001) and 5020003 (`FINISH_REGION_SEARCH_LOGIC` of play 1001, search 10010101) accept
quests 4142205 and 4142111 through their meet execs.

Tests: `a_region_maps_to_the_plays_of_its_search_groups`,
`opening_a_play_starts_the_searches_whose_conds_hold_and_registers_their_groups`,
`a_play_held_or_without_a_row_is_refused`, `a_play_whose_activity_cond_fails_starts_no_search`,
`search_progress_finishes_a_search_into_its_reward_and_starts_the_next`,
`search_progress_past_a_finished_search_adds_nothing_more`,
`search_progress_without_a_play_answers_minus_one`,
`recycle_progress_redraws_the_recycle_groups_at_its_param`,
`the_draw_skips_held_groups_near_the_avatar`,
`entering_a_region_marks_its_play_and_searches_entered`,
`taking_a_reward_pays_it_and_finishes_the_search`,
`taking_a_reward_refuses_a_missing_or_unready_search`,
`closing_a_play_unregisters_its_groups_and_drops_it`,
`the_notify_lists_each_play_with_its_searches`,
`a_daily_refresh_starts_a_search_whose_cond_now_holds_and_tells_the_world`,
`a_daily_refresh_without_a_play_sends_nothing`, `login_registers_every_held_group_again`,
`a_waiting_search_without_a_reward_finishes_but_answers_minus_one`,
`login_registers_no_group_of_a_play_whose_row_is_gone`, `finishing_a_search_announces_it_once`,
`a_play_finishes_once_every_search_of_its_group_has`,
`an_open_closes_the_play_it_replaces_only_once_it_opens`,
`a_guests_changes_wait_for_its_own_world`, `region_searches_round_trip`,
`pending_region_search_changes_round_trip`,
`the_ability_group_goes_on_inside_a_started_searchs_region_and_off_outside`,
`without_the_water_sprite_the_ability_group_comes_off`,
`a_region_without_a_row_fails_the_ability_check`,
`only_a_started_searchs_regions_hold_the_ability_group`,
`the_ability_check_reruns_every_3_s_while_a_play_is_ongoing`,
`a_finished_play_stops_the_ability_check`,
`closing_a_play_takes_its_ability_group_off_every_player`,
`entering_a_region_runs_the_ability_check`,
`a_login_with_a_held_play_starts_the_ability_check`; feature-widget
`the_water_sprite_reads_by_its_class`. The open through a calendar entry, the groups and the
client's map are in-game checks (FEA-173).

### `group_link` (stage 3), world-owner scope

Built as the bundle half of official `PlayerGroupLinkComp` (human, 2026-11-21: every
`ScriptLib` function, with the feature it needs). Its group links (`ActivityGroupLinksExcelConfig`,
`CIRCLE` bundle chains) are left out: the 7.2 table is empty. The earlier design here, bundles
registered at spawn and finished by `GroupSignal`, is superseded.

```rust
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupLinks {
    pub bundles: BTreeMap<u32, LinkedBundle>,
    /// Activity id to its schedule and the bundles finished under it.
    pub finished: BTreeMap<u32, FinishedBundles>,
}
pub struct LinkedBundle { pub activity_id: u32, pub schedule_id: u32, pub activated: bool, pub show_mark: bool }
pub struct FinishedBundles { pub schedule_id: u32, pub bundles: BTreeSet<u32> }

/// Mechanism 8; until the seam installs it no activity is open and no group has a place.
#[derive(Resource, Clone, Copy)]
pub struct GroupLinkReads {
    /// Official `isActivityOpen` and `BaseActivity::getScheduleId` on the owner.
    pub open_schedule: fn(&World, Entity, u32) -> Option<u32>,
    pub group_place: fn(&World, GroupId) -> Option<(SceneId, Vec3)>,
    /// Official `Player::isRelogin`: a held player taken back, its groups still registered.
    pub is_relogin: fn(&World, Entity) -> bool,
}

pub fn bundle_of_group(tables: &ExplorationTables, group: GroupId) -> Option<u32>;
pub fn is_registered(world: &World, owner: Entity, bundle_id: u32) -> bool;
pub fn register(world: &mut World, owner: Entity, bundle_id: u32, activity_id: u32) -> bool;
pub fn unregister(world: &mut World, owner: Entity, bundle_id: u32, force: bool) -> bool;
pub fn activate(world: &mut World, owner: Entity, bundle_id: u32) -> bool;
pub fn deactivate(world: &mut World, owner: Entity, bundle_id: u32) -> bool;
pub fn finish(world: &mut World, owner: Entity, bundle_id: u32) -> bool;
pub fn set_mark_shown(world: &mut World, owner: Entity, bundle_id: u32, shown: bool);
/// Official `isGroupBundleFinish`: in the activity's finished set, whatever the schedule.
pub fn is_finished(world: &World, owner: Entity, activity_id: u32, bundle_id: u32) -> bool;
/// `is_registered` and `is_finished`, false for a schedule its activity's open one replaced.
pub fn is_registered_current(world: &World, owner: Entity, bundle_id: u32) -> bool;
pub fn is_finished_current(world: &World, owner: Entity, activity_id: u32, bundle_id: u32) -> bool;
pub fn on_activity_settled(world: &mut World, owner: Entity, activity_id: u32, schedule_id: u32);
pub fn clear(world: &mut World, owner: Entity);
pub fn world_notify(world: &World, owner: Entity) -> GroupLinkAllNotify;

// events.rs
/// Official `GroupBundleFinishEvent`, after the reward.
pub struct GroupBundleFinished { pub uid: Uid, pub bundle_id: u32 }
/// A finish reward the bag refused; the seam lands it as official `Scene::dropItems`.
pub struct DropBundleReward { pub uid: Uid, pub items: Vec<ItemCount>, pub hint_group: GroupId }
```

- `false` is official's -1 everywhere. `register` (official `registerGroupBundle`) needs the
  bundle row, an open activity (`open_schedule`: official `isActivityOpen`, which is
  `isOpening`, the record's phase and its time window) and the bundle not yet registered; the new
  bundle takes the activity's schedule, `isDefaultActivate` (server-only, absent in 7.2, so
  false unless 017's `Server/GroupLinksBundleDefault.json` sets it:
  `079#group-link-bundle-server-fields`) and `isDefaultShowMark` (the 7.2 name, which official
  3.4's default mark column confirms, 017's 11-28-2026 entry), sends
  `GroupLinkChangeNotify` and asks for its `groupList` at its `reviseLevel` (`GroupRequest`).
- `unregister` (official `unregisterGroupBundle`) needs the bundle registered and its row (a
  bundle whose row is gone is erased and refused), unregisters its groups (`force` unloads them
  at once, official `is_force`) and sends `GroupLinkDeleteNotify`.
- `activate` and `deactivate` need the bundle registered and in the other state; each sends
  `GroupLinkChangeNotify`. `set_mark_shown` (official `updateBundleMarkShowState`) sends
  `GroupLinkMarkUpdateNotify` only on a change and never fails: official answers 0 for a bundle
  it does not hold.
- `finish` (official `finishGroupBundle`) is `unregister` without force, then the activity's
  finished set records the bundle (its schedule replaced, official logs a mismatch), then the
  reward: a `FINISH` row's `rewardId` names a `GroupLinksBundleReward` row whose `dropID` is
  rolled (`DropUtils::dropItems`) and granted under `GROUP_LINK_BUNDLE_FINISH`, or a Lantern
  Rite's `LANTERN_RITE_GROUP_REWARD` (055). A reward the bag refuses goes to the seam as
  `DropBundleReward` with the rolled items, that reason and the bundle's `hintGroup`; the seam lands it as official `Scene::dropItems` (each line by 048's landing: a
  direct-add line granted up to its stack room, as official `addItemBatchWithStackLimit`, the
  rest as trifles, with no bag check) at the owner's current avatar when it is in a scene, else
  at the hint group's place in its scene, else it is lost (logged). 7.2 carries `dropID` on 6 of
  43 reward rows (`079#group-link-bundle-server-fields`). Last, official's
  `GroupBundleFinishEvent` goes out as `GroupBundleFinished`; the seam hands it to 062's kinds
  and conds ("Group link bundles"). The `CIRCLE` next bundle is not built.
- `bundle_of_group` is official `getBundleIdByGroupId`, built from `groupList` (each 7.2 group
  is in one bundle at most; the lowest bundle id wins otherwise).
- `on_activity_settled` (official `onActivitySettle`, fed by 062's `ActivitySettled` through the
  seam) unregisters, without force, every bundle of that activity and schedule and drops the
  activity's finished set when its schedule matches. A schedule replacing a live one settles it
  after the new start has run, so the seam answers 062's `GroupBundleReads` with
  `is_registered_current` and `is_finished_current`, which skip what the replaced schedule
  still holds, and the new start's registers land once that settle dropped it. `clear` is
  official `onGMClearAll`: every bundle unregistered with force, the record emptied.
- Login (official `initAllGroupBundle`, own world only, skipped on a relogin as official
  `onLogin` skips it when `isRelogin`: the seam's `is_relogin` reads 031's `LoginKind::Relogin`,
  a held player taken back whose bundles and group registrations still stand): a bundle
  without a row or whose activity and schedule are no longer open is dropped (no notify); the
  rest ask for their groups again; a finished set of a closed activity is dropped. `GroupLinkAllNotify` (5800) lists every
  bundle; `world_notify` builds it from the owner's record, and the seam sends it to a guest on
  033's `PlayerJoinedWorld` too (official `notifyWorldAndOwnerData`, at every world enter). The
  change, mark and delete notifies go to every player in the world (official
  `notifyPlayerWorldAndSelf`). A bundle's message is official `fillGroupLinkBundle`: `hintGroup`'s
  scene and `pos` (`group_place`) as `scene_id` and `center`, `hintRadius`, both flags; a hint
  group without a place sends the bundle empty, as official.
- Who registers: official 3.4 only activities (`NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE`, whose
  execs are server-only, and per-activity classes such as Vintage's camp stages) and GM
  (`GROUP_LINK REGISTER`). Here the console's `grouplink` (034) does what the GM command does;
  each 062 kind registers its own bundles from its own excel when it is built (orchestrator
  answer, banked pending review): the luminance stage track and the vintage camps do, through
  062's `RegisterGroupBundle`, which the seam runs as `register`; Lantern Rite's salvage bundles
  wait on its salvage stages (062 "Group link bundles"). `is_finished` is what 062's
  `GROUP_BUNDLE_FINISHED` cond and its kinds read, through the seam.

### `aranara` (stage 3)

Built as official `PlayerAranaraCollectionComp`:
`AranaraCollections(BTreeMap<u32 /* type */, BTreeMap<u32 /* id */, u32 /* state */>>)`, state 0
never kept.

```rust
pub fn set_state(world: &mut World, player: Entity, collection_type: u32, id: u32,
    state: u32) -> bool;
pub fn state(world: &World, player: Entity, collection_type: u32, id: u32) -> u32;
pub fn count(world: &World, player: Entity, collection_type: u32, state: u32) -> u32;
pub fn receive_all(world: &mut World, player: Entity, collection_type: u32) -> u32;
```

- `set_state` is official `modifyCollectionState`, the quest exec's call: its params are type,
  id and state (three, not two; 059's `SetAranaraCollection` carries only id and state, so it
  gains the type, Tasks), the row must exist with that type and the state must be valid.
  The same state does nothing; a change sends `AddAranaraCollectionNotify` and emits
  `AranaraStateChanged { uid, collection_type, id, state }`, which player-quest's
  `ARANARA_COLLECTION_STATE_EQ` re-check listens for.
- `count` and `receive_all` are `ScriptLib.GetAranaraCollectableCountByTypeAndState` and
  `RecieveAllAranaraCollectionByType` (collectable to collected) on the scene owner; both are
  catalogue stubs until the script binding's owner binds them (Tasks).
- Official 3.4 has no watcher link: its watcher observer only sends the catalog's global watcher
  notify, so no item changes state from a watcher and nothing is recovered for it.
- The 7.2 type field was obfuscated (`PHHOGPAAAPH`); the pack now names it `type`, and the row
  reads both.
- The 7.2 `AddAranaraCollectionNotify` maps `collection_type` (13), `collection_id` (11),
  `from_state` (8) and `target_state` (12), recovered from the 7.2 client (Tasks). The login
  `AranaraCollectionDataNotify` (suites on 2, map on 6, type on 4; state values 0 to 3 as official)
  carries the states.
- Official `notifyAllData` also sends `CataLogFinishedGlobalWatcherAllDataNotify`, per catalog
  type of `CatalogExcelConfigData` with a `syncWatcherList` the finished global watchers, and
  its watcher observer `CataLogNewFinishedGlobalWatcherNotify`. The 7.2 Aranara catalog row has
  no `syncWatcherList` (only the Deshret guide row does), so neither carries anything for the
  Aranyaka; player-watcher's `global.rs` sends both for the Deshret guide (Tasks).

### `fishing` (stage 3)

Official fishing is split between `PlayerFishingComp` (the rod record and the talent bonus) and
`FishPoolComp` (the pool, its anglers and every rule of a cast). Here the split follows the crate
rules (001): the pool and the angler state machine are world-gadget's (048, `fish_pool.rs`); this
crate holds the player record, the talent bonus, the team swap and the watcher reports; the seam
(`seam/fishing.rs`, 032's owner) answers the requests and crosses items, team, rewards, quest and
watcher on each step, in official order.

This crate (`fishing.rs`):

- `FishingRecord { last_rod: ItemId }`, `pub fn set_last_rod(world, player, rod)` (the seam's
  cast calls it on success; `PlayerFishingDataNotify` only on a change), the login notify.
- The catch talent bonus:

  ```rust
  pub fn modify_reward_by_talent(world: &mut World, player: Entity, pool_city: CityId,
      rewards: &mut [ItemCount]) -> Vec<ItemCount>;
  ```

  Official `modifyRewardItemByTalent`: each proud skill of each formal avatar whose
  `lifeEffectType` is `PROUD_EFFECT_FISHING_EXTRA_OUTPUT` (params: city ids, chance per 10000,
  extra count; 7.2 has one, city 3, 2000, 1) and whose cities hold the pool's city rolls its
  chance; the largest count that hits is added to every reward line and returned as the talent's
  own lines. A pool of city 0 gets nothing. It takes the pool row's `cityId`.
- The team swap, official `FishPoolComp::changeDefaultAvatar`, as a pure pick:

  ```rust
  pub enum FishingTeam { Keep, Swap { team: Vec<Guid>, lead: Guid } }
  pub fn fishing_team(team: &[Guid], current: Guid, choose: Guid, allowed: u32) -> FishingTeam;
  ```

  The current avatar already the choose avatar (the traveler) keeps the team. Otherwise the choose
  avatar joins the end of the team when missing, and only then the first avatar leaves when the
  team exceeds `allowed` (`getAllowAvatarNum`) and holds more than one; the choose avatar leads.
- Watcher reports (061 assigns the four fishing kinds here), one per official event:
  `report_succ(world, player, &Caught { furniture, in_other_world, feature_tags })`
  (`FISHING_SUCC_NUM`, official `FishingSuccNumWatcher`: param 0 set needs a furniture fish,
  param 1 set needs a catch in another player's world, param 2 lists feature tags of which the
  fish's monster needs one, empty takes any; +1), `report_fail` (`FISHING_FAIL_NUM`, +1),
  `report_shock` (`SHOCK_FISH_NUM`, +1 per shocking cast whatever the count),
  `report_empty_pool` (`EMPTY_FISH_POOL`, +1). The slots are read from the 7.2 achievements
  81131 to 81137 (`["1","",""]` furniture, `["","1",""]` other world, `["","","9302"]` a tag);
  param 2 is split on commas (agent: every 7.2 row holds one tag).

The seam (`seam/fishing.rs`), every handler on the requester's own pool, official order:

- `EnterFishingReq { fish_pool_id }` (an entity id): world-gadget's `check_enter` (avatar,
  distance 11004, combat 11005, already angling here is 0 at once), then the team swap above,
  reviving a dead choose avatar at the hurt revive percent first (official), the swap through
  player-core's `set_scene_team_led` and world-scene's `sync_player_team` at once, then
  world-gadget's `enter`. The flush is official `setSceneTeamAndAddToScene`, which sends the
  `SceneTeamUpdateNotify` in place: the traveler is fielded without the pool's ability groups,
  and their attach then sends `AbilityChangeNotify` to every field avatar, the traveler included.
  Left to the React pass, the groups rode in the traveler's first sync and the 7.2 client added
  them while it was off stage, losing their start trigger (R01-6). A swap stores the old current
  avatar and team on the player under the pool it was saved for (`AnglerTeams` in the seam,
  official `Angler::cur_avatar_guid` and `ori_avatar_guid_vec`, one per angler of a pool); that
  pool's `AnglerExited` restores it (official `recoverAvatar`), reviving the old current avatar
  if dead. A player leaving the world while fishing (disconnect, logout, transfer) has every saved
  team restored at once by the seam's `PlayerPhase::Leaving` hook, as official `onDisconnect`
  exits fishing synchronously: the queued `AnglerExited` would only settle after the leave's
  snapshot, saving the fishing team. As official, entering a second pool swaps for it first, then the first pool's exit
  restores the first pool's saved team, and the second pool's exit later restores its own. A
  player who held no scene team before the swap gets it dropped (`set_scene_team(&[])`) rather
  than set to the old team, so the presets come back (agent: official has no separate scene
  team).
- `StartFishingReq { rod_entity_id, fish_pool_id }`: world-gadget's `start`; echoes the pool id.
- `FishCastRodReq { pos, bait_id, rod_id, rod_entity_id }`: whether the bag holds one bait is
  checked first and handed to world-gadget's `cast` (official checks it between the bait's pool
  list, 11003, and the distance, 11004; 609); on success `set_last_rod(rod_id)` and, when the cast
  shocked a fish, `report_shock`.
- `FishBiteReq`: world-gadget's `check_bite` (-1 when not angling, 11002, 11007), the bait cost with
  `ACTION_REASON_FISH_BITE` (609), then `bite`.
- `FishBattleBeginReq`: world-gadget's `begin_battle`.
- `FishBattleEndReq { battle_result, max_bonus_time, is_always_bonus }`: world-gadget's
  `check_battle_end`. Not in the QTE fails the cast as `CANCEL` and answers 0; too early is 11006.
  A success runs official `onFishingSucc`: world-gadget's `take_catch` (the cached count, the day
  refresh and the pool's daily limit: `POOL_LIMIT`), then official `tryGrantFishReward` here: the
  fish's reward row and the drops of the fish's and the pool's `dropIdList` with
  `ACTION_REASON_FISH_SUCC` (a fish row listing no drop id takes its optional
  `Server/FishDrop.json` row instead, 018: each line drops on its share of the row's catches, `min`
  to `max` of the item, cut by the output limits as a rolled drop; the load refuses a 3.4 fish's
  row and a line paying what a pool stocking the fish drops), a strict bag check of the reward and a loose one per drop
  (`BAG_LIMIT`), `modify_reward_by_talent` on the reward lines with a fallback to the unmodified
  lines when the bag refuses the bonus, then one grant. The table half is pure (`catch_pay`: the
  merged reward, the fish's then the pool's nonzero drop ids, the pool's city; no row answers no
  reason, a broken reward row `BAG_LIMIT`) and so is the reply (`Paid`), both unit tested. Then
  the fish row's `compoundId` unlocks (068's `unlock_compound`), the fish row's `monsterId`
  unlocks its Archive entry (067's `record_catch`, official `PlayerCodexComp::onFishingSucc`;
  nothing for a fish with no row), 059's `FishingSucc` trigger,
  `report_succ`, and an emptied pool of a host's own world `report_empty_pool` (world-gadget
  sets state 202). A failure reports `report_fail`. Last, world-gadget's `finish_battle` removes
  the fish and raises `FISHING_QTE_FINISH`.
- `ExitFishingReq`: world-gadget's `exit` without the notify; answers 0, or -1 when not angling.
- `StopFishing` (053) calls world-gadget's `exit` with the notify (official `exitCurFishPool`).

Not built: official `is_always_bonus` raises `FishingKeepBonusEvent` for the server
`FishingKeepBonusWatcher`; 061's table holds `FISHING_KEEP_BONUS` as a client kind, so nothing
reports it. The Moonfin trial activity's `ACTIVITY_LIMIT` check has no activity to read (062).

Client recovery (7.2, done in 009's sixth batch): `StartFishingReq` is 28310 (`fish_pool_id` 13,
`rod_entity_id` 7), `ExitFishingReq` is 27833, `FishCastRodReq` carries `bait_id` 3, `rod_id` 6
and `rod_entity_id` 4, and `FishBattleEndRsp` carries `drop_item_list` 6 and `talent_item_list` 2.
The 7.2 client, like the 6.7 one, never fills `StartFishingReq.rod_entity_id`, so `start` stores
rod entity 0; the cast carries the rod entity the pool checks.

### `regional_play`: scene plays and their vars

Official `PlayerRegionalPlayComp`'s play half, over 017's optional `Server/ConfigRegionalPlay.json`
(official 3.4's file is in the live pack: `MichiaeMatsuri` bound to scene 7, `LightStone` to
scene 6, `DeathZone` to the `DeathZone` polygons), on each player. As official `toBin`, the
player's own var map and last play are saved (`feature-exploration/regional-play`,
`RegionalPlayCompBin`); the held plays and a guest's map are runtime only. As official `fromBin`,
a saved var id this build has no type for is kept and written back, and an id saved twice fails
the part. 053's four play bindings call it.

```rust
#[derive(Component)] pub struct RegionalPlays { plays, vars, guest_vars, unknown_vars, last_play }
pub struct PlayGroups { pub holder: GroupHolder, pub names: Vec<String> }
pub enum GroupHolder { Team, Avatars }
pub enum VarRefused { NoPlay, Locked, NoRange, Zero }
pub enum LevelRefused { NotMichiae, NoErosionArea }
pub fn enter_scene(world: &mut World, player: Entity, scene: SceneId,
    attach: impl FnOnce(&mut World, PlayGroups));
pub fn leave_scene(world: &mut World, player: Entity, detach: impl FnMut(&mut World, PlayGroups));
pub fn var_value(world: &World, player: Entity, var: RegionalPlayVarType) -> f32;
pub fn set_var(world: &mut World, player: Entity, var: RegionalPlayVarType, value: f32)
    -> Result<(), VarRefused>;
pub fn add_var(world: &mut World, player: Entity, var: RegionalPlayVarType, amount: f32)
    -> Result<(), VarRefused>;
pub fn set_dark_pressure_level(world: &mut World, player: Entity, level: u32)
    -> Result<(), LevelRefused>;
pub fn last_play_type(world: &World, player: Entity) -> u32;
pub fn on_timer(world: &mut World, player: Entity);
pub fn light_stone_slot_changed(world: &mut World, player: Entity, slotted: bool) -> bool;
#[derive(Resource)] pub struct RegionalPlayHooks {
    pub status: fn(&mut World, Entity, PlayStatus),
    pub team_value: fn(&mut World, Entity, &str, f32),
}
pub struct PlayStatus { pub play_type, pub enabled: bool, pub in_region: bool, pub is_last: bool }
#[derive(Resource)] pub struct LightStoneLevel(pub fn(&World, Entity) -> u32);

// michiae_play.rs
pub const PARAMS: &str = "CONST_VALUE_MICHIAE_MATSURI_ACTIVITY_REGIONAL_PLAY_PARAMS";
pub fn post_enter_scene(world: &mut World, player: Entity, scene: SceneId);
```

- `enter_scene`, official `onEnterScene`: the play bound to the scene starts, unless the player
  still holds it (a same-scene transfer runs no `onLeaveScene`, and official skips an enabled
  play: no notify, no group change, no reset). In the player's own world each var it lacks starts
  at `initValue` (`tryInitVariables`), and a var it holds keeps its value; it becomes the last
  play. As official `enable`, its `abilityGroupNameList` goes through `attach` first, on the team
  when `isTeam` (`addTeamAbilityGroup`), else on every avatar (`addNoneFilterAbilityGroup`). A
  guest in another's world then gets official `onEnabled`'s reset into its own map: Michiae
  Matsuri sets dark pressure to 0 and the crystal to its maximum (`refreshVarToDefault`), the
  light stone copies the guest's own energy (refused while the widget is not built). Then
  `RegionalPlayInfoNotify` (7103: name, type 2500, 2600 or 3000 as official's play constructors
  pass, 4100 or 6700 for 7.2's `DirtyWater` and `MoonFatigue`, each var's type, value, base and
  maximum as official `fillVarList`: the base is Michiae's dark pressure area past the ward, 0
  for every other var; the 7.2 client draws `min(value + base, maximum)`) goes
  to the player: one for the owner, and a guest hears one more per var reset first.
- `leave_scene`, official `onLeaveScene`: every held play ends, each with its groups through
  `detach` and then its notify, as official `disable`. The seam calls it on `LeftScene` (a
  transfer to another scene) and in a `PlayerPhase::Leaving` hook (a logout, a kick, a guest
  going home: the player is despawned before `LeftScene` drains), calls `enter_scene` on each
  `SceneInitFinished`, and applies the groups with 064's `attach_ability_groups` and
  `detach_ability_groups`.
- `var_value`, `set_var` and `add_var`, official `getVarValue`, `setVarValue`, `addVarValue` and
  `subVarValue`: the var's play (`findRegionalPlayVarJsonConfig`) must be held; the value is
  clamped into 0 to the play's maximum, which must be above 0, and each set sends the play's
  notify. Maximums: dark pressure `CONST_VALUE_MICHIAE_MATSURI_ACTIVITY_DARK_PRESURE_MAX_PARAMS`
  slot 0 (`getDarkPressureAccumulateMaxLimit`; both slots hold 100, so the slot is an agent
  pick that changes nothing), the crystal `MichiaeAntiErosionExcelConfigData`'s
  `crystalEnergyMaxLimit` at the player's level of the play's `offeringID` (official 3.4 and the
  7.2 pack: 300 to level 2, then 330, 360 and 390), `DirtyWaterErosion` (4100)
  `CONST_VALUE_DIRTY_WATER_PARAM` slot 0 (100; the slot is an agent pick after official's
  `CONST_VALUE_DEATH_ZONE_PARAM`), the death zone's `DeathZoneBaseErosion` (3000) and
  `DeathZoneExtraErosion` (3001) through `death_zone::erosion_var_max` over
  `CONST_VALUE_DEATH_ZONE_PARAM` slot 0 and the held base, `MoonFatigueValue` (6700) 100 (a
  guess: the 7.2 client's fatigue abilities treat 100 as full). A guest in another's world reads
  and writes its own map (`mp_var_map_`); an add of 0 is refused.
- `set_dark_pressure_level`: the last play, still held, must be Michiae Matsuri's and the level a
  `MichiaeErosionAreaExcelConfigData` area.
- The light stone's energy: official `isVarCanBeModified` and `getMaxVarValue` read
  `WidgetLightStone` (on the action panel; the limit from `levelEnergyLimitArray` at the gadget
  chain 100003 level). This crate cannot read feature-widget, so the seam inserts a
  `LightStoneLimit(fn(&World, Entity) -> Option<f32>)` resource: `None` refuses a var 2600 write
  (`Locked`), else the value is the maximum. Without the resource every write is refused (072,
  FEA-204).
- The item use, official `internalUseItem`'s `ITEM_USE_ADD_REGIONAL_PLAY_VAR`: the crate claims
  the op (`claim_use_op`) and on `ItemUsed` runs each of the item's ops of that kind: param 0
  names the var (`RegionalPlayVarType::from_name`; an unknown name only logs), param 1 is
  the amount, times the count used, through `add_var` (a non-positive total `subVarValue`). Under
  two params, a bad name or an amount that does not parse (or is not finite) only logs, as the
  item is already used.
  The light stone's energy item 101713 (`LightStoneEnergy`, 1) is `useOnGain`, so player-core
  lists the op among the ops run on gain, and the seam's trifle pickup grants it through the same
  path. 045's `AddRegionalPlayVarValue` and `SetRegionalPlayVarValue` reach `add_var` and
  `set_var` through world-ability's `RegionalPlayVarHooks`, which the seam fills.

- The status, official `RegionalPlayStatusChangeEvent`: `enable` reports the play enabled with
  its region side (in region for a scene play; the death zone's resume says which), `disable` and
  `leave_scene` report it disabled, and the death zone play reports each flip of its side while
  held (`onIsInRegionChange`). `is_last` compares the play with the last play after the change.
  The report goes at once through the `RegionalPlayHooks` resource the seam inserts (039's area
  play), so it lands before the play's notify as official; without the resource nothing goes
  out. As official `enable` and `onIsInRegionChange`, a play becomes the last play only in its
  region, so a death zone play resumed outside leaves the last play as it was.
- `last_play_type`, official `getLastPlayType`: the saved last play's wire type (2500, 2600, 3000,
  4100, 6700), held or not, 0 without one; 039's `detail_play_type` reads it.
- The team SGVs, official `setServerGlobalValue` on the team entity: each play's names come from
  the pack's `ConfigRegionalPlay.json` (`PlaySgvNames`), and the seam's `team_value` hook writes
  them on the player's team entity in their scene; an empty name or no hook sets nothing.
  `playStatusSGV` is 1 when a play starts in its region or flips into it, 0 when it starts or
  flips outside (`updatePlayStatusSgv`); no 3.4 or 7.2 play names one.
- The 1 s timer, official `startTimer` and `onTimer`: the seam's polygon check timer (1 s, skipped
  while the player is entering a scene, as official skips a transfer) calls `on_timer` after the
  death zone play's own step. It runs on the player's game clock, so it waits while the client is
  paused, as official's `PlayerTimer` does. Each held play but the death zone's runs its `update` and sends its
  notify; only Michiae Matsuri's `update` does anything.
- Michiae Matsuri (`michiae_play.rs`, official `MichiaeMatsuriRegionalPlay`). Its rows are the
  `MichiaeErosionAreaExcelConfigData` area at the play's dark pressure level (`a1` to `a3`) and
  the `MichiaeAntiErosionExcelConfigData` row at the offering's level (`b1` to `b3`). Each second
  dark pressure grows by `max(p1*c*c + p2*c + p3, 0)` on `c = max(a2 - b2, 0)` and the crystal
  drains by the same form on `a3 - b3`, each skipped under `f32::EPSILON`, through the clamped
  `set_var` path without its notify (the timer's one notify follows). The six params are
  `CONST_VALUE_MICHIAE_MATSURI_ACTIVITY_REGIONAL_PLAY_PARAMS`; slots 0 to 2 for dark pressure and
  3 to 5 for the crystal is an agent pick (official reads them through accessors whose bodies
  are not in the sources; with this split both rates stay at 0 in area 0 and the ward slows
  both, while the other orders give a negative or unwarded rate). The dark pressure SGV is
  `floor(total) / 10 + 1` above 0, else 0, on the total `min(max(a1 - b1, 0) + var, max)`, where
  `max` is `CONST_VALUE_MICHIAE_MATSURI_ACTIVITY_DARK_PRESURE_MAX_PARAMS` slot 1
  (`getDarkPressureMaxLimit`; slot 1 against the accumulate limit's slot 0 is an agent pick,
  both hold 100). The crystal energy SGV is the var, the crystal level SGV the offering's level.
  A var write sets its SGV (`onVarChanged`), and so does `set_dark_pressure_level`. Its own
  offering levelling up (`OfferingLevelChanged`) sets the dark pressure SGV and notifies, sets
  the crystal level SGV, then refills the crystal to its new maximum. `post_enter_scene`, which
  the seam calls on `TransferFinished`, sets all three when the destination is the play's bound
  scene and the play is held.
- What the 7.2 client draws from Michiae Matsuri's play: the HUD's dark pressure button shows var
  2500's `min(value + base, maximum)`. The crystal (var 2501) has no HUD meter of its own: it is
  the meter of gadget 220049 (`ConfigWidgetToyCrystal`, `meterType`
  `MichiaeMatsuriCrystalEnergy` in the 7.2 pack), drawn only while that gadget is slotted. The dark
  pressure tip's text is the client's own: official 3.4 sends it no text or tip id, and the 7.2
  client has no `MichiaeMatsuriDarkPressureLevelUpdateNotify`.
- The light stone (official `LightStoneRegionalPlay::checkUpdateRelatedTeamEntitySgv`): while the
  play is held and the stone is on the action panel, its `energySGV` is the energy var and its
  `levelSGV` the stone's level, read through the seam's `LightStoneLevel` resource (072's
  `slotted_level`). They are set as the play starts, on any offering levelling up, and through
  `light_stone_slot_changed` when the stone goes on the panel with the light stone as the last
  held play; an energy write sets the energy SGV alone. `light_stone_slot_changed` answers
  whether the light stone is the last held play, which 072's group refresh reads.
- The respawn reset (`onRebornTeam`): only the death zone's extra erosion is flagged
  `isCanBeResetAfterRespawn` in 3.4 and 7.2, and `death_zone_play::on_reborn_team` resets it.

Not built:

- The death zone play's stop-adding switch (`setStopAddExtraErosion`); the play itself is built
  (`death_zone_play`, below). The limit is
  `CONST_VALUE_DEATH_ZONE_PARAM` slot 0 (100), and slot 1 (10) is the erosion per level
  (`getDeathZonePerLevelErosion`, the step of `updateErosionSGV`). Client recovery for it,
  done: 7.2 keeps the level row's `level` as `EKDJLHIJEKG`, its base erosion as `BHLAHIJIGCB` and
  its erosion rate as `DCBAGHCIKPI` (official 3.4's levels 0 to 3: 0/-30, 20/0, 40/0, 40/1).
  `ExplorationTables::death_region_levels` loads them (FEA-398).
- `MichiaeMatsuriDarkPressureLevelUpdateNotify` on a dark pressure level change: 7.2 maps no
  message for it.
- What starts the plays newer than 3.4: `DirtyWater` and `MoonFatigue` load and their vars are
  stored and synced while held, but no scene or polygon starts them; 7.2's other play types
  (`MagneticLightning`, `ThunderSnow`, `MpForbidden`, `TheGrey`) still fail the load
  (`079#death-zone-and-regional-play-configs`).

Tests: `entering_the_bound_scene_starts_its_play_with_its_ability_group`,
`a_same_scene_reentry_leaves_the_held_play_alone`,
`a_team_plays_groups_go_on_the_team_and_the_others_on_every_avatar`,
`the_owner_starts_michiae_at_its_init_values_with_one_notify`,
`the_owner_keeps_its_michiae_vars_from_one_entry_to_the_next`,
`a_var_is_clamped_into_its_plays_range`, `a_var_without_its_play_held_or_a_locked_one_is_refused`,
`a_guest_starts_michiae_reset_to_its_own_crystal_limit_in_its_own_map`,
`entering_and_leaving_a_play_reports_its_status_in_region`,
`the_last_play_type_outlives_the_play_and_is_0_before_any`,
`resuming_outside_reports_out_of_region_and_leaves_the_last_play` (`death_zone_play.rs`),
`a_named_play_status_sgv_follows_the_side_of_the_region` (`death_zone_play.rs`),
`a_slotted_light_stone_sets_its_sgvs_as_its_play_starts_and_its_energy_on_a_change`,
`the_light_stone_sgvs_wait_for_both_the_panel_and_the_play`,
`any_offering_levelling_up_sets_the_light_stone_sgvs_again`,
`each_second_notifies_every_held_play_but_the_death_zone`,
`a_step_follows_the_quadratic_past_the_ward_and_stops_under_epsilon`,
`the_dark_pressure_sgv_is_a_level_per_started_ten`,
`a_second_in_an_erosion_area_moves_both_vars_under_one_notify`,
`a_second_outside_every_erosion_area_only_notifies`,
`the_total_dark_pressure_is_the_base_past_the_ward_plus_the_var_up_to_100`,
`its_own_offering_levelling_up_sets_the_sgvs_and_refills_the_crystal`,
`entering_its_bound_scene_sets_all_three_sgvs` (`michiae_play.rs`),
`the_newer_plays_store_their_vars_in_range_and_sync_them`,
`the_dark_pressure_level_needs_michiae_last_and_an_erosion_area`,
`regional_plays_save_the_own_vars_and_the_last_play_only`; 017's
`the_plays_read_their_scene_vars_and_ability_groups`, `a_var_finds_its_play_and_row`,
`a_var_type_two_plays_list_fails_the_load`, `a_scene_two_plays_bind_fails_the_load`,
`an_unknown_var_type_is_refused`, `the_newer_plays_read_their_type_and_var_ids`,
`an_unknown_play_type_is_refused`, `michiae_level_0_rows_without_their_key_are_kept`. The seam's
call and the client's answer are in-game checks (FEA-176).

### `death_zone`: the zone map

The death zone half, which needs no regional play config, is built over 017's optional
`Server/ConfigDeathZone.json` (official `ConfigDeathZone`; empty when the pack has none, so
every zone call answers as before):

```rust
#[derive(Component)] pub struct DeathZones(pub BTreeMap<u32, bool>);   // zone id -> is_open
pub enum Switch { Unchanged, Changed }
pub fn zone_of_group(tables: &ExplorationTables, group: GroupId) -> Option<u32>;
pub fn is_open(world: &World, owner: Entity, zone_id: u32) -> Option<bool>;
pub fn set_switch(world: &mut World, owner: Entity, zone_id: u32, is_open: bool)
    -> Option<Switch>;
pub(crate) fn on_login(world: &mut World, player: Entity);
pub fn world_notify(world: &World, owner: Entity) -> DeathZoneInfoNotify;
```

- `on_login`, official `tryInitDeathZoneData`: in the owner's own world, each config zone the
  map lacks is added at its `isDefaultOpen`; a held zone keeps its state, and a zone the config
  dropped stays, as official. Saved as `feature-exploration/death-zone` (`WorldOwner`).
- `zone_of_group`, official `findDeathZoneIdByGroupId`: the zone whose `groupList` holds the
  group; the load refuses a group two zones list.
- `set_switch`, official `setDeathZoneSwitch` without its plays: `None` for a zone the config or
  the owner's map lacks, `Unchanged` when the state already matches, else the state is set and
  the owner's whole map goes to the world as `DeathZoneInfoNotify`. 053's `ChangeDeathZone` then
  raises `EVENT_DEATH_ZONE_STATUS_CHANGE` (param1 the zone, param2 `is_open`, the owner's uid) on
  each active group of the zone's `groupList`, as official does inside the switch.
- `world_notify`, official `fillDeathZoneDataNotify`: the seam sends it to whoever finishes
  scene init (official `PlayerRegionalPlayComp::onEnterScene`, every entry) and to a guest
  joining the world (`notifyWorldAndOwnerData`). 7.2 maps the notify (6911).

The death zone play official starts or tells on a switch (`tryStartDeathZone`,
`onDeathZoneStatusChange`) is `death_zone_play`, below.
Tests: `the_owner_starts_with_each_zone_at_its_default`,
`a_held_zone_keeps_its_state_and_a_missing_one_is_added_at_login`,
`a_guest_in_the_owners_world_is_not_seeded`,
`a_switch_tells_the_world_once_and_a_repeat_changes_nothing`,
`a_zone_the_config_or_the_owners_map_lacks_is_refused`, `zone_of_group_reads_the_group_lists`,
`the_world_notify_lists_the_owners_map_and_nothing_for_a_player_without_one`,
`death_zones_round_trip` (`persist.rs`), and the seam's
`a_guest_hears_the_owners_death_zones_on_joining_and_on_each_scene_init`.

### `death_zone`: the death zone play's erosion

[12-02-2026] The erosion math, over 017's `death_region_levels`
(`DeathRegionLevelExcelConfigData`, level 0 a row), as plain functions the play will call:

```rust
pub const BASE_EROSION_VAR: u32 = 3000;
pub const EXTRA_EROSION_VAR: u32 = 3001;
pub struct Erosion { pub base: f32, pub rate: f32 }
pub fn erosion_config(zones: &Table<DeathZoneConfig>, levels: &Table<DeathRegionLevelRow>,
    zone_id: u32) -> Option<Erosion>;
pub fn erosion_var_max(var: u32, base: f32, limit: f32) -> f32;
pub fn base_erosion_update(config_base: f32, base: f32, extra: f32, limit: f32)
    -> Option<(f32, f32)>;
pub fn extra_erosion_tick(rate: f32, base: f32, extra: f32, limit: f32, stopped: bool) -> f32;
```

- `erosion_config`, official `getDeathZoneErosionConfig`: the zone's `level` row; `None` for a
  zone the config lacks or a level without a row.
- `erosion_var_max`, official `getMaxVarValue`: var 3000 up to the limit, var 3001 up to what the
  base leaves under it (0 when the base is over it), any other var 0; both vars bottom out at 0.
- `base_erosion_update`, official `updateBaseErosionVar` past its lookups: when the zone's base
  differs from the held one, the base is set and the extra cut to `limit - base` if the two pass
  the limit.
- `extra_erosion_tick`, official `updateExtraErosionVarOnTimer` past its lookups: a positive rate
  adds to the extra up to its max unless the play stopped adding (`is_stop_add_extra_erosion`); a
  negative one wears it off to 0, stopped or not. Official takes the rate of the player's zone in
  its region and of the play's `defaultConfigId` level outside it.

[12-02-2026] The play's var maximums are wired: `regional_play`'s `set_var` and `add_var` clamp
the two erosion vars through `erosion_var_max`, with `EROSION_LIMIT`
(`CONST_VALUE_DEATH_ZONE_PARAM`) slot 0 as the limit and the held base var as the base.

The play that calls them is `death_zone_play`, below.
Tests: `erosion_config_reads_the_zones_level_row`,
`the_extra_var_tops_out_at_what_the_base_leaves_under_the_limit`,
`a_new_base_cuts_the_extra_to_stay_under_the_limit`,
`the_timer_grows_the_extra_to_its_max_and_wears_it_off_to_0`; 017's
`death_region_levels_read_the_scrambled_7_2_keys_level_0_included`;
`regional_play`'s `the_death_zone_extra_erosion_tops_out_at_what_the_base_leaves`.

### `death_zone_play`: the death zone play

[12-02-2026] Official `DeathZoneRegionalPlay` with `PlayerRegionalPlayComp`'s `onChangePolygon`
and `tryStartDeathZone`, over the `DeathZone` play of `Server/ConfigRegionalPlay.json`:

```rust
pub const EROSION_LEVEL_SGV: &str = "SGV_DeathZone_ErosionLevel";
pub enum Step { Start, End, Tick, Idle }
pub struct PlayState {
    pub held: bool, pub in_region: bool, pub extra: f32, pub init_extra: f32, pub wears_off: bool,
}
pub fn step(state: PlayState) -> Step;
pub fn timer_extra(in_region: bool, zone: Option<Erosion>, outside: Option<Erosion>,
    (base, extra, limit): (f32, f32, f32)) -> Option<f32>;
pub fn erosion_level(in_region: bool, base: f32, extra: f32, per_level: f32) -> Option<f32>;
pub fn on_check(world: &mut World, player: Entity, zone: u32,
    attach: impl FnOnce(&mut World, PlayGroups), detach: impl FnOnce(&mut World, PlayGroups))
    -> Option<f32>;
pub fn resume(world: &mut World, player: Entity, zone: u32,
    attach: impl FnOnce(&mut World, PlayGroups)) -> Option<f32>;
pub fn on_reborn_team(world: &mut World, player: Entity,
    detach: impl FnOnce(&mut World, PlayGroups)) -> Option<f32>;
```

- `step`: in region (`checkSpecialIsInRegion`: the player's zone is open in the scene owner's
  map) with no play held starts it (`checkCanCreateRegionalPlay`); a held play ends outside its
  region once the extra is back at its `initValue` (`REGIONAL_PLAY_MODE_DELAY`,
  `checkSpecialCanDestory`); anything else held ticks. Official checks it on a polygon change and
  after every var write (`setVarValue`), so the tick that wears the extra off ends the play, and
  so does a zone closed under the player once the extra is gone. `wears_off` is false on a pack
  without level 0's `DeathRegionLevelExcelConfigData` row; nothing could wear the extra off
  outside then, so a held play ends there at once and nothing resumes, rather than coming back on
  every scene entry.
- `timer_extra`: `extra_erosion_tick` at the zone level's rate in region and at level 0's outside
  (the play config sets no `defaultConfigID`); `None` without the row.
- `erosion_level`: `updateErosionSGV`'s level, base plus extra in region and the extra alone
  outside, over `EROSION_LIMIT` slot 1, rounded down; `None` for a slot at 0. The play config's
  `erosionSGV` is commented out in 3.4 and 7.2, so only the level SGV is set.
- `on_check`: the seam's one second polygon check calls it, the zone changed or not, so the
  play's own one second timer rides it. It starts (`enable`: vars at `initValue`, the ability
  group on the team, then `updateBaseErosionVar`), ends (`disable`), or ticks: the base update in
  region, which also picks up a zone switched meanwhile (`onDeathZoneStatusChange`), then the
  extra tick, which stores the extra only when it changed. Each start or tick sends
  `RegionalPlayInfoNotify`, with `is_in_region` false outside, then ends the play if `step` says
  so after the tick; it answers the level for the seam to set on the team entity only on a start
  or a changed var, as official sets it from `onVarChanged`. The seam sends
  `PlayerDeathZoneNotify` for a changed zone before it runs the play, as official
  `onChangePolygon` does.
- `on_change_polygon`: `on_check` without the extra tick, for a scene entry whose zone changed
  (official `onEnterScene` runs `updatePolygon`, so `onChangePolygon`, before the resume). It
  starts the play in an open zone with its base, takes a held play's base in region and ends a
  held play worn off outside; the extra waits for the next one second check.
- `resume`, official `tryResumeDeathZone`: on entering a world or room scene (the seam checks the
  kind and reads the zone at the entry position) with no play held, the play starts when the
  extra is away from its `initValue` or the zone is open (`checkCanCreateRegionalPlay`). In
  region it takes the zone's base as a start does; outside it wears the extra off and ends.
- `on_reborn_team`, official `onRebornTeam`: the seam's team revive (`rebornTeam`) calls it before
  the revive transfer. Each var of the held play flagged `isCanBeResetAfterRespawn` (7.2: only
  `DeathZoneExtraErosion`) goes to 0, the notify goes out, and the play ends if that leaves it
  worn off outside; it answers the level like `on_check`. A play not held is left alone.
- Official sends a second notify when a tick changes a var (`onVarChanged`, then `onTimer`); one
  is sent here.

Tests: `an_open_zone_starts_the_play_and_a_closed_one_or_none_does_not`,
`a_held_play_ends_outside_once_its_extra_wore_off`,
`the_timer_grows_the_extra_inside_and_wears_it_off_outside`,
`the_timer_does_nothing_without_the_level_row_it_reads`,
`the_erosion_level_counts_the_base_only_inside`,
`no_erosion_level_without_a_positive_erosion_per_level`,
`walking_into_an_open_zone_starts_the_play_once_with_its_groups`,
`a_closed_zone_starts_nothing`, `leaving_the_zone_with_no_extra_ends_the_play_at_once`,
`the_play_outlives_its_zone_while_extra_erosion_is_left`,
`the_tick_that_wears_the_extra_off_outside_ends_the_play`,
`a_zone_closed_under_the_player_ends_the_play_once_worn_off`,
`leftover_extra_erosion_resumes_the_play_outside_until_it_wears_off`,
`an_entry_into_an_open_zone_starts_the_play_with_its_base_before_the_resume`,
`an_entry_moving_a_held_play_into_the_zone_leaves_the_extra_to_the_timer`,
`nothing_resumes_without_leftover_extra_or_with_the_play_held`,
`entering_an_open_zone_resumes_the_play_in_region`,
`without_level_0s_row_the_play_ends_outside_and_does_not_resume`,
`a_team_revive_in_the_zone_zeroes_the_extra_and_keeps_the_play`,
`a_team_revive_outside_zeroes_the_extra_and_ends_the_play`,
`a_team_revive_without_the_play_held_changes_nothing`. The seam's SGV write, its resume on scene
entry, its revive hook and the client's answer are in-game checks (FEA-176, FEA-398).

### `death_zone`: zones matched from the client polygons

Without the pack's `Server/ConfigDeathZone.json`, the zone configs are matched from the client's
polygons and the world's death field groups. Every matched zone starts closed at level 0, so no
death field acts until the official defaults replace them
(`079#death-zone-and-regional-play-configs`) or a group's own script switches one: Marana's group
133301038 (`Boss_Marana`'s `LF_InitLevel`, on its load) reopens 330111 with `ChangeDeathZone`
whenever it reads it closed, as it would on the official server.

```rust
/// The zone configs the map and the scripts read; absent, the pack's overlay is read.
#[derive(Resource, Clone, Debug)]
pub struct DeathZoneConfigs(pub Arc<Table<DeathZoneConfig>>);
pub struct MatchedZones { pub zones: Vec<DeathZoneConfig>, pub unmatched: Vec<GroupId> }
pub fn match_zones(polygons: &CommonPolygons, groups: &[(GroupId, Vec3)]) -> MatchedZones;
pub fn polygon_at(polygons: &CommonPolygons, pos: Vec3) -> u32;
pub fn zone_of_polygon(world: &World, polygon: u32) -> u32;
pub fn with_configs<R>(world: &World, read: impl FnOnce(&Table<DeathZoneConfig>) -> R) -> R;
pub fn zone_of_group(world: &World, group: GroupId) -> Option<u32>;
```

- `match_zones`, per scene: each `DeathZone` polygon of 017's `scene<N>_common_polygons.json`
  becomes a zone with the polygon's id, `polygonList` of that id, `isDefaultOpen` false and
  `level` 0, and a `groupList` of the death field groups whose block position lies inside that
  polygon and no other (`isUseHeightBorder` applies `bottom` to `top`). A death field group is
  one whose script holds an `EVENT_DEATH_ZONE_STATUS_CHANGE` trigger, which
  `V3_0/DeathFieldStandard` inserts (046's `SceneGroups::death_zone_listeners`). A group inside
  no polygon, or inside several, stays unmapped and the game logs it. The 7.2 pack matches 311
  of scene 3's 323 such groups over 43 zones (12 in none, none in two) and scene 1's two
  polygons; the only zone a script names, 330111 (`V3_0/Boss_Marana.lua`), holds its group.
- 032's preset builds `DeathZoneConfigs` once at start from every scene with polygons and the
  startup group scripts, and every world shares it; a pack with the overlay keeps the overlay
  and nothing is matched. `on_login`, `is_open`, `set_switch`, `zone_of_group` and 053's
  `ChangeDeathZone` read the configs through `with_configs`.
- Walking the polygons, official `PlayerPolygonComp::updatePolygon` and
  `PlayerRegionalPlayComp::onChangePolygon`: the seam's 1 s wall timer rechecks every player in
  a scene and not `Entering` that moved past 039's `next_check`, takes `polygon_at` over the
  scene's common polygons (official `getPolygonIdByPos`: the first polygon holding the
  position, its height border applied), and when `zone_of_polygon` (official
  `findDeathZoneIdByPolygonId`, 0 for none) differs from the player's last zone, sends
  `PlayerDeathZoneNotify { cur_death_zone_id }` (22687). Every scene entry, a same-scene
  transfer included, runs the same check at once at the entry position (official
  `onEnterScene`'s `updatePolygon`), so the notify and the death zone play's start come with the
  entry, not a second later. The zone stood in is runtime only; official also sends it in the
  login burst (`notifyAllData`), not built.

Tests: `each_death_zone_polygon_becomes_a_closed_zone_at_level_0`,
`a_group_inside_one_polygon_joins_it_and_one_in_none_or_two_stays_unmatched`,
`the_height_border_keeps_a_group_out`, `polygon_at_reads_the_first_polygon_holding_the_position`,
`zone_of_polygon_reads_the_polygon_lists_and_0_for_none`,
`matched_configs_replace_the_packs_empty_overlay`; the seam's
`a_scene_entry_tells_the_zone_it_lands_in_at_once_and_only_on_a_change`; 046's
`death_zone_listeners_are_the_groups_with_a_zone_switch_trigger`; 017's
`common_polygons_read_each_polygon_with_its_height_border`. The walking notify and the closed
zones are in-game checks (seam `INDEX.md`).

### Events and conds (`events.rs`, `conds.rs`)

```rust
pub struct CityLevelChanged { pub uid: Uid, pub city_id: CityId, pub level: u32 }
pub struct OfferingLevelChanged { pub uid: Uid, pub offering_id: u32, pub level: u32 }
pub struct BlossomProgressFinished { pub uid: Uid, pub refresh_id: u32, pub refresh_type: u32 }
pub struct AranaraStateChanged {
    pub uid: Uid, pub collection_type: u32, pub id: u32, pub state: u32,
}
pub struct RoutineFinished { pub uid: Uid, pub routine_type: u32, pub routine_id: u32 }
```

032 was to write 058's `QuestFacts.city_levels`, `reputation_requests` and `aranara_states`;
058's facts are superseded by player-quest's `WorldReads`, so city levels and Aranara states reach
player-quest as a read with an accept re-check on `CityLevelChanged` and `AranaraStateChanged`,
and requests as the read `request::is_accepted_by_request`, once their cond and content handlers
exist (Tasks). In `init_world`
this crate registers `CondKind::OfferingLevel` (params: offering id,
level), `CondKind::CityReputationLevel` (city id, level) and
`CondKind::TribalReputationFinishNum` (city id, count: `tribal::finish_num(city) >= count`), each
a plain read of its component. The finish-num reading is the design's: 7.2's one use,
`OPEN_STATE_TRIBAL_REPUTATION_FINISH_NUM` with params 6 and 1 on open state 5016, reads as city 6
and one tribe at its last level. The 7.2 client does not evaluate the cond, so its meaning cannot
be obtained from the client (Progress 12-03-2026). 054's table names 069 as its registrar.

### Errors

Modules return retcodes to handlers. A blossom refresh with no drop at a world level reads its
last entry, as official `findBlossomDropReward`, so blossoms need no load-time error. The
reputation requests need no load-time error either: as official, a level whose group has no
rows draws nothing.

## Persistence

One tag per module, schema 1 each, payloads in `proto/save.proto` named after the component
(`CitiesCompBin`, `BlossomsCompBin`, ...), fields mirroring the official bins listed:

| Tag | Scope | Official counterpart |
|---|---|---|
| `feature-exploration/city` | `Player` | `PlayerCityCompBin` (55) |
| `feature-exploration/blossom` | `WorldOwner` | `PlayerBlossomCompBin` (25) |
| `feature-exploration/offering` | `Player` | `PlayerOfferingCompBin` (39) |
| `feature-exploration/explore` | `WorldOwner` | area explore points of `SceneAreaCompBin` |
| `feature-exploration/reputation` | `Player` | `PlayerReputationCompBin` (33) |
| `feature-exploration/tribal` | `Player` | none (post-3.4); fields recovered from the 7.2 data |
| `feature-exploration/hunting` | `Player` | `PlayerHuntingCompBin` (35) |
| `feature-exploration/natlan-bounty` | `Player` | none (post-3.4); `PlayerHuntingCompBin`'s shape |
| `feature-exploration/investigation` | `Player` | `PlayerInvestigationCompBin` (19) |
| `feature-exploration/routine` | `Player` | `PlayerRoutineCompBin` (40) |
| `feature-exploration/region-search` | `WorldOwner` | `PlayerRegionSearchCompBin` (46) |
| `feature-exploration/region-search-pending` | `Player` | none: the opens and closes asked while a guest |
| `feature-exploration/group-link` | `WorldOwner` | `PlayerGroupLinkCompBin` (53) |
| `feature-exploration/death-zone` | `WorldOwner` | `PlayerRegionalPlayCompBin`'s `death_zone_bin_list` |
| `feature-exploration/regional-play` | `Player` | `PlayerRegionalPlayCompBin`'s `var_bin_list` and `last_play_name` |
| `feature-exploration/aranara` | `Player` | `PlayerAranaraCollectionCompBin` (61) |
| `feature-exploration/fishing` | `Player` | `PlayerFishingCompBin` (54) |

World-owner scope, as official, is for state that describes groups the owner's world hosts: a
player's blossoms, region searches and group links belong to their own world only, and a guest
sees the host's. It loads only in a world the player owns (021). Routines are per player as
official, their groups registered on the player's own world. An ongoing bounty is not saved: as
official, a relog ends the chase and login repairs the offer.

## Events and intents

| Module | Fed by (world events through the seam unless noted) | Publishes |
|---|---|---|
| city | none | `CityLevelChanged`, `CityActionRequested`, watcher reports |
| blossom | the group scripts' `ScriptLib` calls (binding in Tasks), `PlayerEvent` level up, world level and daily refresh (player-core, direct), its 60 s timer | `GroupRequest`, `BlossomProgressFinished`, watcher reports |
| offering | hint answer from the world (stage 3) | `NotifyOfferingGroup`, `OfferingLevelChanged`, `recheck(OfferingLevel)`, watcher reports, routine opens (same crate, Tasks) |
| explore | `ChestOpened`, `Gathered` | none |
| reputation | `ParentQuestStateChanged` (player-quest, direct) for requests | `recheck(CityReputationLevel)` |
| tribal | `ItemsObtained` (direct) | `recheck(TribalReputationFinishNum)` |
| hunting | `on_clue_finished`, `on_monster_died`, `on_group_monsters_cleared`, `on_groups_replaced`, `on_guest_entered` (seam calls), `HuntingReads` | `GroupRequest`, `HuntingAbilityGroup`, `NotifyHuntingFinal`, `HuntingSettled`, watcher reports |
| investigation | `WatcherProgressed`, `PlayerEvent` open state and level up (direct) | none |
| routine | `on_monster_died`, `on_gathered`, `on_challenge_finished` (seam calls), offering actions, daily refresh | `GroupRequest`, `RoutineFinished`, watcher reports |
| region_search | 062's `OpenRegionSearch` and `CloseRegionSearch` (seam), the group scripts' `ScriptLib` calls, `RegionSearchReads`, daily refresh | `GroupRequest`, `RegionSearchFinished`, `play_finished` and `search_finished` (062's conds, seam) |
| group_link | the group scripts' `ScriptLib` calls, the console, 062's `ActivitySettled` and 033's `PlayerJoinedWorld` (seam) | `GroupRequest` |
| aranara | script calls (mechanism 7), `SetAranaraCollection` (032) | `AranaraStateChanged` |
| fishing | the seam's fishing handlers: `set_last_rod`, `modify_reward_by_talent`, `fishing_team` and the four reports | watcher reports |

The seam's new routes (reported to the lead for 032): `MonsterDied` to hunting and routine;
`Gathered` to routine; `ChestOpened` and `Gathered` to `explore::add_points`; `CityLevelChanged`
and `AranaraStateChanged` to player-quest's accept re-checks (see Events and conds); executors
for `GroupRequest`, `NotifyOfferingGroup`, `FindOfferingHint`, `CityActionRequested` and 059's
`SetAranaraCollection` (calls `aranara::set_state` with the exec's type, id and state); the
`BlossomReads` and `HuntingReads` installs. The blossom chest is world-gadget's, built from
`chest_plan` (Tasks).

### The seam's hunting and routine feeds

In `seam/exploration.rs`, each event going where official 3.4 sends it: `Monster::onDie`,
`GatherComp` (`WorldGatherEvent`) and the challenge comp tell the scene owner (the world owner
here); `QuestGadgetComp::interact` tells the gadget's user.

```rust
/// What a world event did inside a hunting group.
enum ClueAct { Killed(ConfigId), Gathered(ConfigId), Interacted }
/// Official `HuntingRecord`'s clue branches: the loaded group's point type, then its clue row.
fn finishes_clue(tables: &ExplorationTables, hunt: &OngoingHunt, group: GroupId, act: ClueAct)
    -> bool;
```

- `MonsterDied` to the owner: `hunting::on_clue_finished` when `finishes_clue` holds,
  `hunting::on_monster_died`, `routine::on_monster_died`. `Gathered` to the owner:
  `on_clue_finished` when it holds, `routine::on_gathered`. `ChallengeFinished` to the owner:
  `routine::on_challenge_finished`, successful only for `ChallengeResult::Success`. A quest
  gadget's `GadgetInteracted` to its user: `on_clue_finished` when it holds.
- `finishes_clue`, as official `onMonsterDie`, `onWorldGather` and `onInteractGadgetEvent`:
  `group` must be the chase's loaded group; by its `HuntingGroupInfo` point type an interact
  group takes any quest gadget use, a monster group only the death of the `isClueMonster` row
  (keyed by config id) whose `monsterGroupId` is the chase's `ref_index`, a gather group only the
  gather of the matching `isClueGather` row. Other kills and gathers in the group count for
  nothing.
- `HuntingReads`: `avatar_pos` is the player's `PlayerLocation` while they stand in their own
  world's main scene, else `None` (official ends a chase on any scene leave and repairs it only on
  entering the main scene); `group_pos` the group's place from the scene's block list.
- `routine::world_notify` on world entry, as official `playerEnter`'s `notifyWorldAndOwnerData`,
  big worlds only: a guest on `PlayerJoinedWorld`, before the group link notify (official
  order); the owner on their first `SceneInitFinished` in the world, held by a runtime marker so
  later scene changes send nothing.
- `HuntingReads::game_hour` is the world's game minutes into the day over 60 (official
  `PlayerBasicComp::getGameHour`), `weather` the owner's `PlayerWeather` climate code (official
  `getCurrentWeatherType`), `None` without one. `GroupMonstersCleared` and `GroupsReplaced` go to
  the world owner's `hunting::on_group_monsters_cleared` and `on_groups_replaced` (official
  `ClearGroupMonsterEvent` and `GroupsReplaceEvent` on the scene's owner).
- Scene changes, official `onLeaveSceneEvent` and `onPostEnterSceneEvent`:

  ```rust
  pub fn on_left_scene(world: &mut World, player: Entity);
  pub fn on_entered_main_scene(world: &mut World, player: Entity);
  ```

  `on_left_scene` is `internalTerminateHunting(true)`, as a logout: a begun chase fails, one
  still waiting for its region keeps its offer. `on_entered_main_scene` is `repairHuntingOffer`:
  the first started offer begins its poll again unless the live chase is that offer's; a live
  chase of another offer is cleared first. The seam calls `on_left_scene` on each `LeftScene`
  and `on_entered_main_scene` on the owner's `EnteredScene` into `WorldState::main_scene` of
  their own world; login keeps its own repair.
- Tests: `leaving_a_scene_fails_a_begun_chase`,
  `leaving_before_the_region_keeps_the_offer_and_the_main_scene_resumes_the_poll`,
  `entering_the_main_scene_leaves_a_live_chase_of_the_started_offer_alone`.
- Tests: `only_the_drawn_sets_clue_monster_finishes_a_monster_clue`,
  `the_clue_gather_and_a_quest_gadget_use_finish_only_their_own_kind_of_clue`,
  `a_group_other_than_the_loaded_one_finishes_no_clue`,
  `the_owner_hears_the_world_routines_on_the_first_scene_init_only`,
  `a_guest_joining_the_world_hears_the_owners_routines_before_the_bundles`. The routes themselves
  and the reads are in-game checks on the seam index.

## Packets

`on_request` in this crate: `LevelupCityReq`, `GetBlossomBriefInfoListReq`, `PlayerOfferingReq`,
`TakeOfferingLevelRewardReq`, `OfferingInteractReq`, `GetCityReputationInfoReq`,
`GetCityReputationMapInfoReq`, `TakeCityReputationLevelRewardReq`,
`TakeCityReputationParentQuestReq`, `TakeCityReputationExploreRewardReq`,
`AcceptCityReputationRequestReq`, `CancelCityReputationRequestReq`, `GetCityHuntingOfferReq`,
`TakeHuntingOfferReq`, `GetHuntingOfferRewardReq`, `HuntingGiveUpReq`, `GetHuntingV2OfferReq`,
`TakeHuntingV2OfferReq`, `HuntingV2GiveUpReq`, `TakeInvestigationRewardReq`,
`TakeInvestigationTargetRewardReq`, `TakeRegionSearchRewardReq`, `GetRegionSearchReq`,
`GetAreaExplorePointReq`. In the seam (world crossings): `GetInvestigationMonsterReq`,
`OfferingPariSearchReq`, `OfferingPariTakeFinishRewardReq`, the fishing requests.

Tribal packets are unnamed in the 7.2 schema; only their retcodes are (`TRIBAL_REPUTATION_*`,
7115 to 7119, 7201, 7202, 7210, and `CITY_REPUTATION_NOT_OPEN_TRIBAL`, 7203). Their names, cmd
ids and fields are recovered from the 7.2 client (under `tribal`, Messages): in `on_request`,
`GetTribalReputationInfoReq`, `TakeTribalReputationLevelRewardReq`,
`TakeTribalReputationExploreRewardReq`, `TakeTribalReputationParentQuestReq`,
`GetCityTribalReputationInfoReq` and `TakeCityReputationTotalRewardReq`.

Login burst (031), owner's own world, each through `login_notify` at 100 times the official
component's construction index: `PlayerInvestigationAllInfoNotify` (2200), `BlossomBriefInfoNotify`
(2900), `HuntingOngoingNotify` for an unfinished chase (3700; agent: official sends it from
`HuntingRecord::onLogin`, not `notifyAllData`, so it takes `PlayerHuntingComp`'s index; 031's table
and `burst.rs` carry it as `RANK_HUNTING`), `CityReputationDataNotify` (3900), `PlayerOfferingDataNotify`
(4400), `PlayerRoutineDataNotify` (4600; `WorldAllRoutineTypeNotify` goes on world entry through
`routine::world_notify`, as official `PlayerWorld`), `RegionSearchNotify` (5200),
`GroupLinkAllNotify` (5800), `PlayerFishingDataNotify` (5900), `AranaraCollectionDataNotify` (6700).
The tribe data notify has no official 3.4 component, so it takes 6900 (agent): the first slot past
the last 3.4 component (GCG, index 68), where a component added after 3.4 lands when appended to the
construction order. 031's table lists it. A level up sends the item notifies, then
`CityReputationLevelupNotify`, the tribe level-up notify or `LevelupCityRsp`.

## Data

| Table | Module | 7.2 status |
|---|---|---|
| `CityConfigData`, `CityLevelupConfigData` | city | present |
| `BlossomRefresh`, `BlossomGroups`, `BlossomOpen`, `BlossomSectionOrder`, `BlossomChest` | blossom | present; `BlossomChest` partly obfuscated (chest gadget id unverified, a recovery under Tasks) |
| `OfferingLevelUp`, `OfferingVersion`, `OfferingOpenStateConfigData` | offering | present |
| `ExploreAreaTotalExpExcelConfigData`, `WorldAreaExploreEventConfigData` | explore | present (73 areas, 78 events) |
| `ExploreExcelConfigData`, `DungeonMapAreaExcelConfigData` | explore | present (3 items, 1 dungeon) |
| `ReputationCity`, `ReputationLevel`, `ReputationRequest`, `ReputationQuest`, `ReputationExplore` | reputation | present; `ReputationLevel`'s `requestNum` and `requestAcceptNum` are obfuscated (`LBPGCPBMBBK`, `OOHICIKJAHN`), located through their 3.4 names in 018's name map; both are 3 on all 46 rows, so value matching cannot say which is which: 018 records `LBPGCPBMBBK` as `requestNum` and `OOHICIKJAHN` as `requestAcceptNum`; the 7.2 client reads neither, so the order cannot be obtained from it; behaviour does not depend on the order until the values differ |
| `HuntingRefresh`, `HuntingMonster`, `HuntingRegion`, `HuntingGroupInfo` | hunting | present; `HuntingMonster`'s `huntingFinishType` and `associatedMonsterGroupId` blank on every row (079) |
| `InvestigationConfigData`, `InvestigationTargetConfigData`, `InvestigationMonsterConfigData` | investigation | present |
| `RoutineType`, `RoutineDetail` | routine | present (one type, 28 routines); `RoutineType`'s `refreshNum` and `rewardLimitNum` obfuscated (`AGOEELJPFGM`, `JBCBBJKPJNC`, both 5), read through aliases in an agent-picked order the 7.2 client cannot settle |
| `RegionSearch`, `RegionSearchRegion`, `RegionSearchCond` | region_search | present (one play, five conds, five regions); `RegionSearch` (`id`, `searchGroupId`, `reviseLevel`, `abilityGroup`), `RegionSearchCond` (`id`, `groupId`, `regionList`, `cond`, `logicType`, `rewardId`, `totalProgress`) and `RegionSearchRegion` (`id`, the oneoff and recycle group lists, `recycleGroupNum`, `recycleType`, `recycleParam`, `regionCenter`, `regionRadius`) read, optional |
| `GroupLinksBundle`, `GroupLinksBundleReward` | group_link | present |
| `AranaraCollection` | aranara | present; type field obfuscated (`PHHOGPAAAPH`), named `type` in 018's map |
| `Fish`, `FishPool`, `FishStock`, `FishBait` | fishing (read by 048's fish pool and the seam) | present (121 fish, 162 pools, 322 stocks, 13 baits); new loaders in 017's gadget tables; `FishRod` and `FishSkill` are the client's (rod looks, QTE skills) and not read; official `FishExcelConfigData.dropIdList` is absent from every 7.2 row ([079](079_SERVER_DATA.md#fish-catch-drops)); the optional `Server/FishDrop.json` stands in (018) |
| `CONST_VALUE_FISHING` | 048's fish pool | `[10, 10, 30, 50, 1]`, slot order an agent pick (048's "Fish pools") |
| `TribalReputation`, `TribalReputationLevel`, `TribalReputationExplore`, `TribalReputationQuest`, `TribalReputationEntrance` | tribal | present (6 tribes, 30 levels, 18 explore, 29 quest, 24 entrance rows); tribe id obfuscated (`APMMIEAGIDA`), named `tribeId` in 018's map (recovered); `CADGKKNAGKF` (the bounty rewards by difficulty) and `OAOIJDKDCHM` (the donation reward) are read; `LMDHIMJPCMJ` (the tribe's `TribalQuestChapterGroup` id), `HLJNNCJBMMA` (its map mark key) and `LBDENHFGIFO` (its bounty `RewardPreview` id) only the client reads; `AAJDGNCEFMG` (a second open state per tribe) has no 7.2 client reader (Tasks) |
| `ReputationCityTotalReward` (Natlan rows) | tribal | present (6 rows, `LLJPGFLHBBJ` 1 to 6, the tribes at max level a row needs, read as `finish_num`); optional; the claim is built (FEA-315) |
| `ConstValueExcelConfigData` | reputation, hunting, routine | `CONST_VALUE_CITY_REPUTATION_PARAM` (history size 12, weekly bounties 3), `CONST_VALUE_HUNTING_REVISE_LEVEL`, `CONST_VALUE_SNOW_MOUNTAIN_ROUTINE` (tag 209, two tagged routines) |
| scene group scripts for the groups above | all | 7.1-era Lua (019), so 7.2-only groups are missing; stages 2 and 3 are built on them and the pack validation reports each group whose script is missing |

## Tests

Unit tests per module:

- `city.rs`: `oculi_fill_a_level_and_carry_the_rest`, `oculi_past_the_last_level_come_back`,
  `a_city_past_its_last_row_is_refused`, `a_level_up_runs_its_stamina_and_force_actions`,
  `a_level_up_emits_city_level_changed_and_asks_the_world_to_swap_the_statue`,
  `the_scene_area_reply_lists_every_city`, and the refusals in official order.
- game seam `exploration.rs`: `a_city_action_makes_each_old_gadget_again_and_leaves_the_others`,
  `a_city_action_from_a_guest_or_for_another_city_changes_nothing`,
  `a_wind_below_the_level_naming_a_new_id_keeps_its_own`,
  `a_city_action_remakes_the_wind_as_the_owners_level_names`,
  `a_wind_loaded_after_the_level_spawns_as_the_new_id`,
  `a_guests_city_level_does_not_change_the_wind`.
- world-gadget `amber_wind.rs`: `a_reached_level_names_the_new_gadget_and_a_lower_one_keeps_the_old`,
  `the_lowest_matching_level_wins_and_ids_are_not_chained`,
  `an_action_naming_more_than_one_id_or_another_kind_is_skipped`.
- `blossom.rs`: `login_places_each_due_refresh_on_an_initial_camp`,
  `the_days_first_section_is_never_one_used_yesterday`, `a_refresh_lasts_until_its_refresh_time`,
  `a_refresh_crosses_its_own_time_of_day_and_a_later_one_holds_past_the_reset`,
  `a_camp_moves_once_its_claims_reach_the_count`,
  `progress_counts_while_in_progress_and_finishes_at_the_camp_total`,
  `the_reward_state_tells_every_player_the_progress_finished`,
  `a_chest_needs_the_full_progress_and_drops_at_the_camp_world_level`,
  `a_world_level_change_reaches_only_camps_not_yet_started`, and the brief info and guide tests.
- `offering.rs`: `offering_pays_and_raises_one_level`, `the_version_cap_stops_offerings`,
  `an_auto_reward_level_grants_without_a_request`,
  `each_level_reached_emits_offering_level_changed`,
  `the_offering_level_cond_reads_the_offering_record`, `a_level_up_sets_its_gadget_chain_level`,
  `a_chain_action_needs_a_chain_and_a_level`, `a_level_up_sets_its_quest_global_var`,
  `a_unique_item_is_granted_only_while_none_is_held`,
  `an_offering_opening_runs_its_open_state_actions`,
  `another_open_state_runs_no_offering_actions`,
  `an_unlock_point_takes_the_row_scene_unless_it_names_one`, and the coop and claim tests.
- `open_state.rs`: `post_3_4_offering_names_resolve_to_their_7_2_ids`.
- `watchers.rs`: one matcher test per reported trigger, for example
  `a_city_watcher_steps_only_on_the_level_it_names`.
- world-group `api.rs` (the seam's `can_register`):
  `a_set_where_one_group_replaces_another_cannot_register`,
  `a_registered_replacement_that_is_itself_replaced_refuses_nothing`.
- `explore.rs`: `points_add_up_per_area_and_zero_adds_nothing`,
  `a_pooled_city_divides_its_points_by_every_area_total`,
  `a_sectional_city_weights_each_area_percent_by_its_ratio`.
- `reputation.rs`: `exp_levels_up_through_next_level_exp_and_notifies_an_open_city`,
  `exp_past_the_last_level_is_clamped_to_its_row`,
  `a_reward_paying_city_exp_raises_the_city_instead_of_the_bag`,
  `explore_reward_needs_the_exploration_percent`,
  `the_city_reputation_level_cond_reads_the_city_level`, and the claim, entrance and info tests.
- `tribal.rs`: `a_tribe_exp_item_adds_exp_to_its_tribe`, `exp_levels_up_through_next_level_exp`,
  `exp_past_the_last_level_is_clamped_and_the_level_stays`,
  `a_level_reward_needs_the_level_and_pays_once`,
  `an_explore_reward_needs_the_percent_of_the_tribe_areas`,
  `a_parent_quest_reward_needs_its_quest_finished`, `a_closed_tribe_is_refused_as_not_open`,
  `an_unresolved_open_state_follows_the_fallback_switch`,
  `the_finish_num_cond_counts_tribes_at_their_last_level`,
  `the_obfuscated_tribe_field_groups_the_tribe_rows`,
  `the_info_shows_level_exp_claims_and_the_open_pages`,
  `a_tribe_below_its_hunter_level_shows_the_hunter_page_closed`,
  `a_closed_tribe_or_another_world_refuses_the_info`,
  `the_login_notify_lists_every_tribe_with_its_cap_and_open_flag`,
  `every_exp_change_notifies_the_level_exp_and_the_level_before`,
  `the_level_claim_echoes_its_tribe_and_level`,
  `the_explore_and_parent_quest_claims_answer_the_ids_paid_and_their_items`,
  `a_closed_entrance_refuses_the_explore_and_parent_quest_claims`,
  `a_total_reward_needs_its_count_of_tribes_at_max_level_and_pays_once`,
  `an_unknown_total_reward_or_one_of_another_city_is_refused`,
  `the_city_info_lists_its_tribes_and_only_its_taken_total_rewards`,
  `the_total_reward_claim_echoes_its_city_and_id_and_needs_the_own_world`; 009's goldens
  `v72_tribal_reputation_maps_its_info_brief_exp_and_claims` and
  `v72_city_tribal_info_and_total_reward_claim_take_5191_28423_26462_and_4144`.
- `request.rs`: `requests_refresh_once_per_week`, `a_request_without_quest_data_is_never_offered`,
  `the_draw_leaves_out_the_history`, `a_new_request_group_clears_the_history`,
  `the_accept_limit_counts_every_accepted_request_finished_or_not`,
  `finishing_a_request_quest_pays_its_reward_once`, and the draw, cancel and info tests.
- `hunting.rs`: `taking_an_offer_waits_for_the_region_before_any_group_loads`,
  `the_area_check_stops_once_the_chase_starts`,
  `retaking_or_giving_up_leaves_no_area_check_behind`,
  `entering_the_region_loads_the_first_clue_and_starts_the_clock`,
  `a_clue_counts_only_ahead_between_half_the_radius_and_the_radius`,
  `a_relog_with_a_taken_offer_sends_the_ongoing_bounty_in_the_burst`,
  `the_ongoing_notify_carries_a_started_chase_and_skips_a_finished_one`,
  `the_last_clue_reveals_the_final_group`, `the_bounty_fails_at_its_time_limit`,
  `the_bounty_monster_succeeds_and_its_reward_pays_once_then_redraws_the_slot`,
  `a_refresh_cond_needs_its_game_hours_or_its_weather`,
  `the_chase_waits_in_the_region_until_its_refresh_conds_hold`,
  `a_replaced_clue_group_gives_way_to_a_safe_clue_group`,
  `a_replaced_final_group_gives_way_to_a_safe_destination_that_still_succeeds`,
  `the_finish_type_picks_between_the_bounty_kill_and_the_final_group_clear`,
  `a_success_tells_the_final_group_and_settles_as_finished`,
  `a_time_out_tells_a_loaded_final_group_and_settles_as_failed`,
  `the_bounty_ability_group_follows_the_owner_from_take_to_claim`,
  `guests_hold_the_ability_group_while_the_chase_runs`, and the cap and give-up tests (a give-up
  settles nothing). `watchers.rs`: `a_bounty_outcome_moves_only_its_own_hunting_watcher`. 017's
  `hunting.rs`: `the_3_4_only_hunting_columns_read_their_3_4_keys`, and the 7.2 keys test reads
  the ability group, the empty conds and the safe groups.
- `investigation.rs`: `login_gives_every_unfinished_target_its_watcher_under_the_investigation_kind`,
  `a_finished_watcher_finishes_its_target_and_drops_the_watcher`,
  `chapter_progress_counts_target_rewards_taken`, the claim and chapter unlock tests.
- `routine.rs`: `opening_draws_a_special_then_the_normal_then_the_backup_routine`,
  `a_routine_kill_counts_only_monsters_of_its_group`,
  `a_finish_pays_its_reward_until_the_weekly_limit`,
  `a_finished_group_unloads_after_the_type_delay`,
  `the_weekly_refresh_redraws_and_resets_the_finished_count`, and the close, relogin and notify
  tests.
- `aranara.rs`: `set_state_emits_aranara_state_changed`, `a_wrong_type_id_or_state_is_refused`,
  `receiving_all_moves_only_collectable_ones`, and the count and notify tests.
- `fishing.rs`: `a_new_rod_is_kept_and_sent`, `the_same_rod_again_sends_nothing`,
  `a_talent_for_the_pool_city_adds_its_count_to_every_line`,
  `the_largest_rolled_count_wins_and_only_in_its_cities`,
  `the_traveler_already_current_keeps_the_team`,
  `the_traveler_joins_the_end_and_leads_the_swapped_team`,
  `a_full_team_drops_its_first_avatar_for_the_traveler`,
  `a_catch_counts_for_furniture_other_world_and_tag_params`. The seam's handlers and world-gadget's
  pool are in-game checks (below); the pool's pure picks are tested in world-gadget (048).
- `group_link.rs`: `register_needs_the_row_an_open_activity_and_no_bundle_held`,
  `a_registered_bundle_takes_the_row_defaults_and_asks_for_its_groups`,
  `activate_and_deactivate_need_a_held_bundle_in_the_other_state`,
  `finish_unregisters_records_and_pays_the_finish_reward`,
  `finish_and_unregister_refuse_a_bundle_not_held`,
  `a_mark_change_notifies_once_and_a_bundle_not_held_is_ignored`,
  `an_activity_settle_drops_its_bundles_and_its_finished_set`,
  `clear_unregisters_every_bundle_at_once_and_forgets_the_finished_sets`,
  `login_drops_bundles_of_closed_activities_and_asks_for_the_rest_again`,
  `bundle_of_group_reads_the_group_lists`,
  `the_world_notify_lists_the_owners_bundles_and_nothing_for_a_player_without_any`,
  `a_finished_bundle_reads_as_finished_and_is_announced`,
  `a_reward_the_bag_refuses_drops_at_the_owner_instead`; the seam's
  `a_guest_joining_the_world_gets_the_owners_group_link_bundles`.
- `persist.rs`: a round trip per module, `only_blossoms_and_area_points_belong_to_the_world_owner`.
- resources: `the_obfuscated_type_field_reads_as_the_collection_type`,
  `routine_rows_read_their_7_2_keys`, `hunting_rows_read_their_7_2_keys`,
  `tribe_rows_read_their_7_2_keys`, `city_total_reward_rows_read_their_obfuscated_7_2_key`.

In-game checks live in `docs/CATALOGUE.md` (10.8 to 10.15, and 4.3 for the chest) under the
feature each proves:

- `city.rs`: FEA-121, FEA-123, FEA-125.
- `blossom.rs`: FEA-128, FEA-130, FEA-137; the chest's reload, WLD-238.
- `offering.rs`: FEA-140, FEA-142.
- `reputation.rs`: QST-36, FEA-306, FEA-307.
- `tribal.rs`: FEA-169, FEA-315.
- `hunting.rs`: FEA-308, FEA-164, FEA-166.
- `investigation.rs`: FEA-304.
- `routine.rs`: FEA-145.
- `aranara.rs`: FEA-170.
- `fishing.rs`: FEA-179, FEA-180.

## References

- hk4e-sources: `gameserver/src/player/city/player_city_comp.cpp` (`onLevelupCityReq`),
  `gameserver/src/player/blossom/player_blossom_comp.cpp` (`doRefreshCircleCamp`,
  `genCandidateSectionIdVec`, `createBlossomChestByGroup`, `findNextCircleCampId`),
  `gameserver/src/player/offering/player_offering_comp.cpp` (`playerOffering`, `upgradeLevel`,
  `execAction`), `gameserver/src/player/reputation/player_reputation_comp.cpp`
  (`getAcceptRequestNum`) and `city_reputation.cpp` (`doRefreshRequest`: history and draw; the
  accept check against `request_accept_num`),
  `hk4e_data/src/txt_data_manual/ConstValueExcelConfig.cpp` (`rewriteReputationParam`: history size
  and weekly bounty count), `gameserver/src/player/hunting/player_hunting_comp.cpp` and
  `hunting_record.cpp`, `gameserver/src/player/investigation/player_investigation_comp.cpp`
  (`onWatcherProgressUpdate`), `gameserver/src/player/routine/player_routine_comp.cpp`,
  `gameserver/src/player/region_search/player_region_search_comp.cpp`,
  `gameserver/src/player/group_link/player_group_link_comp.cpp`,
  `gameserver/src/player/collection/player_aranara_collection_comp.cpp`,
  `gameserver/src/player/fishing/player_fishing_comp.cpp`, `gameserver/src/gadget/` blossom chest
  and fish pool comps, `hk4e_proto` `bin.server` sub-messages listed under Persistence.
- Grasscutter: `src/main/java/emu/grasscutter/game/managers/blossom/BlossomManager.java`,
  `game/managers/SotSManager.java`, `game/city/CityInfoData.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/managers/blossom/`,
  `game/managers/StatueOfferRewardHelper.java`, `game/entity/gadget/GadgetOffering.java`,
  `game/world/InvestigationSpawnHelper.java`, `game/player/InvestigationHandbookHelper.java`,
  `src/test/java/emu/grasscutter/game/reward/BlossomRewardsTest.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_blossom.proto`, `cmd_investigation.proto`,
  `cmd_hunting.proto`, `cmd_region_search.proto`, `cmd_offering.proto`, `cmd_reputation.proto`,
  `cmd_group_link.proto`, `cmd_aranara_collection.proto`, `cmd_fish.proto`, `cmd_routine.proto`,
  `cmd_scene.proto` (`LevelupCityReq`), `retcode.proto` (the `TRIBAL_REPUTATION_*` retcodes).
- animegamedata2: the `ExcelBinOutput` tables listed under Data.

## Tasks

- [x] Create the crate, `daily.rs` and `conds.rs` with tests; add it to `crates/INDEX.md`.
- [x] `groups.rs` (`GroupRequest` and its seam executor) and `events.rs`, with the stage 1 modules.
- [x] `GroupSignal` and `RegisteredGroups` in `groups.rs`: superseded, not built; hunting and
  routines take official direct feeds from the seam instead.
- [x] Stage 1 data rows in `open-shen-resources` (city, blossom, offering) with row tests.
- [x] `city.rs`: tests, then implementation; the handbook's `TRIGGER_CITY_LEVEL_UP` targets.
- [x] Player-watcher leaves (player-watcher's owner) for the triggers `watchers.rs` already
  reports: `TRIGGER_CITY_LEVEL_UP` (8 achievements; investigation's own finish of its targets can
  go once it lands), `TRIGGER_OFFERING_LEVEL`, `TRIGGER_FINISH_BLOSSOM_PROGRESS` and
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM`.
- [x] Leaves and reports of `TRIGGER_OPEN_BLOSSOM_CHEST` (the chest claim, through the seam) and
  `TRIGGER_CITY_REPUTATION_FINISH_REQUEST` (`ReputationRequestFinished`).
- [x] `TRIGGER_CITY_REPUTATION_LEVEL` (5 7.2 rows, official `CityReputationLevelup`): 061's
  `Leaf` entry, the report on a reputation level-up and the refresh; tests first.
- [x] `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER` over the climate props, with 061's
  `Leaf` entry, as designed under `blossom`; tests first.
- [x] `TRIGGER_FINISH_BLOSSOM_GROUP_VARIABLE_GT` (4 7.2 activity watcher rows): the 3.4 class
  exists after all, `FinishBlossomGroupVariableGTWatcher` on `FinishBlossomProgressEvent`, adding
  1 when the refresh type is p0 and the camp group's variable p1 is at least p2 (official
  `variable_value <= value`), read at the `SetBlossomScheduleStateByGroupId` call; built with
  061's `Leaf` entry (061 Progress 11-25-2026), tests first.
  `TRIGGER_CITY_LEVEL_UP` and `TRIGGER_OFFERING_LEVEL` are official refreshable watchers: on add
  (and load) they read the current city or offering level, so a plain `Leaf` loses every level
  reached before the watcher exists. They need a refresh through a read this crate or the seam
  installs (a fn-pointer resource, as `BlossomReads`), since player-watcher cannot depend on us.
- [x] Player-quest (058 and 059's owner): `QUEST_COND_CITY_LEVEL_EQUAL_GREATER` and
  `QUEST_CONTENT_CITY_LEVEL_UP` over `city::level`, a `WorldReads` entry for it, and a seam route
  from `CityLevelChanged` running the cond's accept re-check and the content update (official
  `onLevelup`), for 7.2's 46902 and 80013.
- [x] `ScriptLib` `GetHostCityLevel` and `GetOfferingLevel` (catalogue stubs today) over
  `city::level` and `offering::level` (the script binding's owner).
- [x] The `CityActionRequested` executor (official `replaceAmberWindWithNewGadgetId`:
  each loaded gadget of the old id is removed and created again from its config).
- [x] World-gadget (048's owner) and the seam: official `getModifiedCreateGadgetId`'s `AmberWind`
  branch, a group gadget of excel type `AmberWind` in a group with an `area` spawning as the new
  id its city's reached levels name, through a city level read the seam installs. No 7.2 script
  places an old id, so it changes nothing on 7.2 data.
- [x] `blossom.rs`: tests, then refresh, the schedule calls and the brief info; the seam's group
  requests and world reads.
- [x] Blossom chest: `CreateBlossomChestByGroupId`, the chest gadget from `chest_plan` with
  `BlossomChestCreateNotify`, its claim checks (804, 814 to 817), the co-op life and the seam's
  claim, as designed under "The blossom chest".
- [x] Blossom world side, as designed under "The blossom world side": the brief info to a guest
  entering the world (and the owner), `TO_BAG` rewards, scene tag conds and their refresh,
  official `onGroupsReplace`; refreshing on quest finish is the 60 s check's. The chest's open
  state 45, `BlossomChestOpened` and save part, under "The blossom chest".
- [x] Blossom activity conds and refreshing on them (062's cond facts), and the chest's reward
  point records and item limit (`ITEM_LIMIT_BLOSSOM_CHEST_DROP`; rows 13 to 17's own activity
  limits are not kept), as designed in Progress 11-23 22:11:17.
- [x] The 7.2 field numbers of `BlossomChestInfo` (009's owner): the 7.2 client numbers it as the
  shared 3.4 message, so the chest's appear already sends the 7.2 numbers.
- [x] Recovery: what 7.2's `BLOSSOM_REFRESH_COND_UNLOCK_ANY_AREA_IN_CITY` (param: a city id)
  requires; until then cities 3 to 8 show no daily blossoms. R7, read from the client enum's
  name: held when the player has unlocked any level 1 area of the city's `areaIdVec`, each in
  its `WorldAreaConfigData` scene (player-core's `is_area_unlocked`, official
  `Scene::isAreaUnlocked`); an unknown city holds nothing. `cond_met` in `blossom.rs`.
- [x] `offering.rs`: tests, then implementation (without pari search).
- [x] The 7.2 cmd ids of `GetBlossomBriefInfoListReq` (27168), `OpenBlossomCircleCampGuideNotify`
  (26611), `PlayerOfferingReq` (148) and `OfferingInteractReq` (8367), mapped by 009.
- [x] Offering actions `OPEN_ROUTINE` and `CLOSE_ROUTINE`, with `routine.rs`.
- [x] Offering action `SET_GADGET_CHAIN_LEVEL`, over player-core's `set_chain_level`.
- [x] Offering actions `GRANT_UNIQUE_ITEM` and `SET_QUEST_GLOBAL_VAR`, the open state rows'
  `actionVec` (`SET_OPEN_STATE`, `ADD_SCENE_TAG`, `DEL_SCENE_TAG`, `UNLOCK_POINT`,
  `REFRESH_GROUP_SUITE`, `PLAY_CUTSCENE`) and the open state ids of the post-3.4 offerings
  (`OPEN_STATE_OFFERINGPARI` and later), as designed under `offering`.
- [x] Client recovery: the 7.2 client's `PROP_MAX_TPS_STAMINA` number (10080, with
  `PROP_CUR_PERSIST_TPS_STAMINA` 10081), then offering 19's `IMPROVE_TPS_STAMINA` as designed
  under `offering`.
- [x] Stage 2 rows for explore, reputation and investigation; `explore.rs`, `investigation.rs`
  and `reputation.rs` without requests, tests first each; the seam's `GetInvestigationMonsterReq`
  and explore point routes.
- [x] Stage 2 hunting rows and `hunting.rs`, built on the 7.1-era group scripts.
- [x] `ScriptLib` clue spawning: `clue_spawns` and `extra_suites`, bound by 053.
- [x] Hunting's time and weather refresh conds, safe groups on group replacement, the ability
  group, guest events, `HUNTING_FINISH_TYPE_ALL`, `EVENT_HUNTING_FINISH_FINAL`, watcher triggers
  932 and 933 (with 061's leaves) and the bounty's `associatedMonsterGroupId`; the seam's
  ability group and final event executors and its `PlayerJoinedWorld` call
  (`src/open-shen-game/src/seam/hunting.rs`).
- [x] The bounty's `routeId` as its `level_route_id`, which the client walks (official sends it,
  never moves the monster); tests first.
- [x] The seam (032's owner): fill `HuntingReads.game_hour` and `weather` (the world's game time
  hour and the owner's `PlayerWeather` climate), call `hunting::on_group_monsters_cleared` when
  the last monster of a group dies and `hunting::on_groups_replaced` once groups are replaced at
  runtime.
- [x] The seam (032's owner): install `HuntingReads`, call `hunting::on_clue_finished` and
  `hunting::on_monster_died`, and the routine feeds `on_monster_died`, `on_gathered` and
  `on_challenge_finished`; send `routine::world_notify` to whoever enters a world; run 059's
  `SetAranaraCollection` through `aranara::set_state` with its type (below); install
  `TribalRules` from `[game.exploration]`. As designed under "The seam's hunting and routine
  feeds".
- [x] The seam (032's owner): call `fishing::set_last_rod` from `FishCastRodReq`, as designed
  under "`fishing`".
- [x] Hunting: end a chase when its owner leaves a scene and repair it on entering the main scene
  (official `PlayerHuntingComp::onLeaveSceneEvent` and `onPostEnterSceneEvent`); needs a call
  from this crate for the seam to route `LeftScene` and `EnteredScene` to.
- [x] The seam (032's owner): on each catch call `fishing::modify_reward_by_talent` with the pool
  row's `cityId` and grant, keeping official `tryGrantFishReward`'s fallback to the unmodified
  reward when the bag check fails.
- [x] Fishing, as designed under "`fishing`": `fishing_team`, the four watcher reports, the seam's
  seven handlers over 048's fish pool, `StopFishing`'s exit; tests first for the pure parts;
  in-game checks on the seam index.
- [x] Integration Q review fixes: the saved team keyed by the pool it was saved for (`AnglerTeams`),
  `grant_catch`'s table half and reply pulled out pure (`catch_pay`, `Paid`) and tested first.
- [x] Client recovery (7.2): the cmd ids of `StartFishingReq` and `ExitFishingReq`, the
  `FishCastRodReq` fields `bait_id`, `rod_id` and `rod_entity_id`, and the `FishBattleEndRsp`
  lists `drop_item_list` and `talent_item_list`.
- [x] Login burst (031's owner): `RANK_HUNTING` (3700, `HuntingOngoingNotify`) in `burst.rs` and
  031's table; then this crate's rank pin test takes it.
- [x] Reputation requests: the weekly refresh, `AcceptCityReputationRequestReq`,
  `CancelCityReputationRequestReq`, the finish feed and `request_info` in the city info.
- [x] Reputation requests: the forced refresh time (`CONST_VALUE_CITY_REPUTATION_PARAM` slot 4).
- [x] Player-quest (058 and 059's owner): `QUEST_COND_CITY_REPUTATION_REQUEST` over
  `request::is_accepted_by_request` (without it player-quest refuses the request quests) and
  `ARANARA_COLLECTION_STATE_EQ` over `aranara::state`, re-checked on `AranaraStateChanged`. Both
  Aranara entries carry the collection type: 059's `SetAranaraCollection` gains
  `collection_type` (exec param 0; all 31 7.2 `QUEST_EXEC_MODIFY_ARANARA_COLLECTION_STATE` uses
  pass type, id and state), and the cond reads type, id and state, as official `checkCond`.
- [x] `ScriptLib` `GetAranaraCollectableCountByTypeAndState` and
  `RecieveAllAranaraCollectionByType` (catalogue stubs today) over `aranara::count` and
  `aranara::receive_all` on the scene owner (the script binding's owner).
- [x] The 7.2 cmd ids of `AcceptCityReputationRequestReq` (2948), `CancelCityReputationRequestReq`
  (22728), `GetCityHuntingOfferReq` (26957), `TakeHuntingOfferReq` (22553) and
  `GetHuntingOfferRewardReq` (25097), mapped by 009; their handlers are built on the base
  messages.
- [x] Explore points official adds: unlocking a waypoint (`CONST_VALUE_EXPLORE` times the point's
  `exploreRatio`, agent pick of the const), the temple interact and the dungeon item add.
- [x] `InvestigationMonsterUpdateNotify` when the tracked enemy dies or its group is replaced, and
  a loaded group's refresh time in the enemy list.
- [x] An unloaded group's refresh time in the enemy list, from its saved last refresh
  (`load::last_refresh`); tests first.
- [x] Enemy list fields not built: `next_boss_chest_refresh_time`. Settled as not sent: the 7.2
  Enemies page copies field 11 into its record and never reads it back, so the 7.2 client shows
  no boss chest refresh time (009 12-03; 7.2 behaviour).
  - [x] `resin` and the weekly boss discount, as designed under the enemy list (M8 sweep F);
    tests first.
  - [x] The boss chest counts and `refresh_interval` (7.2 fields 2, 14 and 13); tests first.
- [x] The daily investigation quest notify with its ack flag in `Investigations`; the ack is 7.2
  22957 (009, 11-28 entry). Tests first.
- [x] The 7.2 cmd ids of `TakeInvestigationRewardReq` (9056), `TakeInvestigationTargetRewardReq`
  (29063) and `GetCityReputationInfoReq` (26100), mapped by 009; `GetCityHuntingOfferReq` is 26957
  for `hunting.rs`.
- [x] `tribal.rs`: tribal rows, tests, then implementation and the `TribalReputationFinishNum`
  evaluator and `TribalRules`.
- [x] Tribal: `TribalRules` read from `[game.exploration]` (the game's `WorldPreset`); since
  removed (Progress 11-24-2026 19:59:15).
- [x] Tribal: its packets once the messages are recovered (below); built (Progress 11-25-2026
  23:30:00). Report to 018's owner (`tribeId` for `APMMIEAGIDA`) and 055's owner (tribe exp items
  emit `ItemsObtained` only).
- [x] Stage 3 rows and `routine.rs`, `aranara.rs` and `fishing.rs`.
- [x] Stage 3: pari search, as designed under "`pari`" (FEA-173); the pack validation report
  lists the groups these stages need whose scripts are missing, offering 6's hint gadgets among
  them (079 "Pari search hint gadgets").
- [x] `region_search.rs`: `plays_of_region` only, for 053's two region names.
- [x] `region_search.rs` plays, as designed under "`region_search`": 017's region search rows and
  the two exec names, 062's `OpenRegionSearch` and `CloseRegionSearch`, the save part, the
  requests, login and daily refresh, 053's two calls through to the plays, and the seam (FEA-173).
- [x] `region_search.rs` follow-ups: `RegionSearchFinished`, `play_finished` and
  `search_finished` for 062's two finish region search conds, the replaced play's close, a
  guest's changes held for its own world, and official's -1 for a rewardless take (FEA-173).
- [x] `region_search.rs` remainder: the play's ability group and its 3 s timer (FEA-173).
- [x] `group_link.rs`: bundles, finished sets, the reward drop, persist, login and settle, the
  `GroupLinkReads` seam and the `grouplink` console command.
- [x] `group_link.rs` follow-ups: activity kinds registering their own bundles, the reward the bag
  refuses dropped on the ground, `GroupBundleFinishEvent`, 062's `GROUP_BUNDLE_FINISHED` cond
  (Lantern Rite's salvage bundles stay a 062 task).
- [x] Recovery: which `GroupLinksBundle` column is `isDefaultShowMark` (017's task holds the
  evidence). The 7.2 name is read; AstaPS-Resource's `isDefaultShowMark` is the 7.2
  `trackShowMarkOnly`. Settled: official 3.4's default mark column matches the 7.2
  `isDefaultShowMark` on all 209 shared bundles (017, 11-28-2026).
- [x] Write `requestNum` (`LBPGCPBMBBK`) and `requestAcceptNum` (`OOHICIKJAHN`) into 018's name
  map on the Open-Shen-Resources branch `feat/pack-reputation-request-names`; the rows read both
  keys meanwhile, and the aranara `type` is already there.
- [x] Merge `feat/pack-reputation-request-names` into Open-Shen-Resources and re-pin the pack.
- [x] `RoutineType`'s `AGOEELJPFGM` and `JBCBBJKPJNC` (`refreshNum`, `rewardLimitNum` by agent
  pick, both 5): cannot be obtained (7.2 behaviour). The routine page shows `finished_num` over
  `AGOEELJPFGM` (0x154426840) and the finish tip shows it over `JBCBBJKPJNC` while below it
  (0x14E520AC0); both texts are textmap strings and nothing else reads either, so the client
  cannot place the official names. The aliases stay; no 7.2 behaviour differs while both are 5
  (Progress 12-03-2026).
- [x] Recover the aranara items' watcher links: official 3.4 has none (its watcher observer only
  sends the catalog's global watcher notify), so nothing is recovered.
- [x] Recovery (protocol): which of the 7.2 `AddAranaraCollectionNotify` fields 8 and 12 is
  `from_state` and which `target_state`; both are `AranaraCollectionState`, at struct offsets
  0x1C and 0x20 between `collection_type` and `collection_id`. Settled from the 7.2 client's
  870 handler: 8 is `from_state`, 12 `target_state` (Progress 11-23 08:50:16).
- [x] Official `notifyAllData`'s `CataLogFinishedGlobalWatcherAllDataNotify` and the watcher
  observer's `CataLogNewFinishedGlobalWatcherNotify` (the catalog table, the finished global
  watchers per catalog type); only the Deshret guide row has sync watchers in 7.2. Built in
  player-watcher's `global.rs` (Progress 11-23 22:11:17).
- [x] Recovery (this and each recovery task below is settled from the 7.2 client binary, not
  decided): `ReputationLevel`'s `LBPGCPBMBBK` and `OOHICIKJAHN` are both 3 on every 7.2 row, so
  value matching cannot say which is `requestNum` and which is `requestAcceptNum`. 018 records
  `LBPGCPBMBBK` as `requestNum`. Cannot be obtained (7.2 behaviour): the client reads neither
  column (Progress 12-03-2026).
- [x] Recovery: what makes a tribe count for `OPEN_STATE_TRIBAL_REPUTATION_FINISH_NUM` (params 6
  and 1 in 7.2). The design reads it as tribes of city `param` at their last level, at least
  `param2` of them. Cannot be obtained (7.2 behaviour): the client's open state checks evaluate
  only conds 1 to 3, so the design's reading stands (Progress 12-03-2026).
- [x] Recovery: the tribal reputation messages (info, data notify, level-up notify, level, explore
  and parent quest claims): names, cmd ids and fields, for the 7.2 schema (009's owner). Mapped
  (Progress 11-25-2026 23:30:00); the info's sub-message at 213, its uint32 at 15 and the hunt
  info's uint32 at 4 stay unread.
- [x] Recovery: the unused `TribalReputation` fields (`AAJDGNCEFMG`, `CADGKKNAGKF`, `OAOIJDKDCHM`,
  `LMDHIMJPCMJ`, `HLJNNCJBMMA`, `LBDENHFGIFO`); each is built once recovered. Settled
  (Progress 12-03-2026): `CADGKKNAGKF` and `OAOIJDKDCHM` are the bounty and donation rewards, as
  built; `LMDHIMJPCMJ`, `HLJNNCJBMMA` and `LBDENHFGIFO` are client-only lookups; `AAJDGNCEFMG`
  has no 7.2 client reader, so it cannot be obtained from the client. The Natlan
  `ReputationCityTotalReward` rows' `LLJPGFLHBBJ` and the requests that read and claim them are
  recovered (Progress 11-29-2026 01:30:00).
- [x] Recovery: the 7.2 codes of `ITEM_LIMIT_SILONG` (4400), `ITEM_LIMIT_OFFERING_PARI_LEVEL`
  (3602), `ITEM_LIMIT_FIRMAMENTMNEMO_OFFERING_REWARD` (6506) and `ITEM_LIMIT_ALTAR_OFFERING_REWARD`
  (7012) from the 7.2 client's `ItemLimitType` enum, which keeps every 3.4 code (009 12-03);
  offerings 6, 8, 16 and 19 reward under them.
- [x] The Natlan total reward: answer 5191 with the city's tribes and taken ids, and 26462 by the
  recovered claim rule (FEA-315); tests first. Built (Progress 11-29-2026 01:50:00); the
  refusal retcodes stay agent picks until 079's server-only data names the official ones.
- [x] Recovery: the open state ids of `OPEN_STATE_TRIBAL_REPUTATION_<TRIBE>` and their `_02` pair
  (Progress 11-24-2026 13:38:50); `open_state.rs` resolves all twelve, and the
  `tribal_open_when_unresolved` switch is removed (Progress 11-24-2026 19:59:15).
- [x] Recovery: which requests the 7.2 client expects to fail with `TRIBAL_REPUTATION_LEVEL_FULL`
  (7210) and `CITY_REPUTATION_NOT_OPEN_TRIBAL` (7203). A server rule the client does not hold,
  moved to `079#tribal-reputation-refusals-and-info-extras` (Progress 11-25-2026 23:30:00).
- [x] Recovery: `BlossomChest`'s `chestGadgetId` is `KDINCOCNHKF` (Progress 11-24-2026
  06:30:00); `BlossomChestRow` reads it. Pointing the blossom chest in-game checks at the row's
  gadget is left to the blossom owner.
- [x] Recovery: confirm a zone id equals its polygon id. Official 3.4's `ConfigDeathZone`, now
  the live pack's `Server/ConfigDeathZone.json`, gives each of its 45 zones a `polygonList` of its
  own id, and the 7.2 polygons are exactly those 45 (Progress 11-29-2026 12:00:00).
- [x] `persist.rs` for explore, reputation and investigation; their login notifies at 2200 and
  3900; their in-game items; full gate.
- [x] `persist.rs` for tribal, hunting, routine, aranara and fishing; their login notifies at 4600,
  5900 and 6700; their in-game items; full gate.
- [x] `persist.rs` for region search, with its plays (`region_searches_round_trip`). Group link's
  save part is built (`group_links_round_trip`, FEA-317), and the tribe data notify at 6900
  (Progress 11-25-2026 23:30:00).
- [x] `isDefaultActivate` from 017's optional `Server/GroupLinksBundleDefault.json` overlay, read
  onto the bundle rows at load, so `register` needs no change.
- [x] `regional_play`, as designed under "`regional_play`: scene plays and their vars": 017's
  `Server/ConfigRegionalPlay.json` and Michiae rows, the plays, vars and ranges, the seam's scene
  entry call, 053's four bindings; tests first (Progress 11-29-2026 12:00:00).
- [x] `death_zone_play`, as designed under "`death_zone_play`: the death zone play"; tests first
  (Progress 12-02-2026).
- [x] `regional_play`'s other timers and play SGVs: the 1 s timer, Michiae Matsuri's dark
  pressure and crystal steps, the team SGVs, the offering level and post enter observers
  (Progress 12-03-2026). `MichiaeMatsuriDarkPressureLevelUpdateNotify` stays unsent (7.2 maps
  none).
- [x] `death_zone`, the zone map over 017's optional `Server/ConfigDeathZone.json`, as designed
  under "`death_zone`: the zone map": seeding, save part, switch, the seam's notify on scene
  init and world join; tests first. Plays and polygon walking stay out.
- [x] Zones matched from the client polygons and the walking notify, as designed under
  "`death_zone`: zones matched from the client polygons": 017's common polygons, 046's
  listeners, `match_zones`, `DeathZoneConfigs` from 032's preset, the seam's walking timer;
  tests first.
- [x] Natlan bounties (`HuntingV2*`): the board, take and give up recovered and built, as
  designed under `natlan_bounty`; tests first.
- [x] Natlan bounty fights and rewards, as designed under "The fight, the reward and the weekly
  cap", on documented guesses where `079#natlan-bounty-fights-and-rewards` is still open; tests
  first.
- [x] Natlan donations (`ReputationDonation`), as designed under `natlan_donation`, on documented
  guesses where `079#natlan-donation-rules` is still open; tests first.

## Open questions

None.

## Progress

- [11-17-2026] (19:35:45) Human answer applied: the `tribal` module is designed from the 7.2 data
  and marked recovered. Review fixes: tribe exp follows official `CityReputation::addExp` (exp past
  the last row is kept); an unresolved tribe open state follows `[game.exploration]
  tribal_open_when_unresolved` (default `true`); 7203 joins the retcode list; the tribe data notify
  takes rank 6900, listed in 031; recovery items moved from Open questions to Tasks.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#server-group-block-and-scene-lua`.
- [11-21-2026] (04:09:34) Stage 2 explore, reputation and investigation built, as official 3.4
  where the plan differed: explore points come from the gadget row's `explore.exp` and save on the
  world owner; every handbook target is a watcher keyed by target id, and chapter progress counts
  rewarded targets; reputation requests refresh weekly and are left for a later task, as are
  hunting and the explore adds listed under Tasks. Agent picks: the 7.2 enemy list carries every
  place of an enemy in `investigation_monster_list`, best first; a reward's city exp item goes
  to `add_exp`, since player-core does not hold those items.
- [11-21-2026] (05:11:17) Review fixes: explore points come only from the world owner's own chest
  or gather, and the pattern group exclusion applies to chests; a missing `mapMarkCreateType` reads
  `AfterUnlock` (official default); chapter open states read through player-core's `is_open`, so a
  `defaultState` row such as `OPEN_ADVENTURE_MANUAL_CITY_MENGDE` is open unstored; the enemy list
  leaves out an enemy with no scripted place and reads a loaded group's enemy from its killed
  record. The request refresh text says weekly, the tribal explore claim names `explore::percent`,
  and `daily_notify_acked` moved to its unbuilt task. `open_shen::feature::exploration` is in the
  facade.
- [11-21-2026] (05:40:00) Review round 2 on `feat/feature-exploration-handbook`: the enemy alive
  check's one-off kill reading is named as a deviation from official `isGroupMonsterAlive`.
- [11-21-2026] (07:11:43) Stage 1 built on `feat/feature-exploration-city`, as official 3.4 where
  the plan differed: city levels, offerings and blossoms follow the official comps (design text
  updated above), with `GroupRequest` as the only group piece blossoms need. Agent picks: the
  section day of the blossom refresh uses the daily reset hour (official `TimeOffsetSec` is not in
  the pack); the 60 s check is a wall timer per owner; the post-3.4 offering open states and
  blossom conds read closed or unmet until recovered. Not built, listed under Tasks: the blossom
  world side, the statue swap executor, the city level-up watcher leaf and the newer offering
  actions.
- [11-21-2026] (07:54:10) Review fixes on `feat/feature-exploration-city`, each official 3.4:
  `OfferingLevelChanged` per offering level; `watchers.rs` reports the city, offering and blossom
  finish triggers to player-watcher (dropped until its leaves land); the seam's `can_register`
  is world-group's new `can_register_groups` (official `canRegisterGroups`). The blossom day
  offset is `079#blossom-day-offset`; the city quest cond and content, the script reads and the
  watcher leaves are Tasks for their owners. Stale design text (city and offering signatures, the
  login registration, errors, events table, tests, in-game items) now matches the build.
- [11-21-2026] (08:05:42) Orchestrator fixes after review round 2: the city and offering watcher
  leaves need the official refresh on add; the hunting re-registration reads at login.
- [11-21-2026] (09:15:00) The 7.2 numbering now maps the blossom, offering, handbook reward and
  city reputation requests above, and `GetCityHuntingOfferReq` (009), so the built handlers
  answer a 7.2 client; their in-game checks are recorded in the v72 crate's index.
- [11-21-2026] (08:57:31) Stages 2 and 3 built on `feat/feature-exploration-world`, as official
  3.4 where the plan differed: reputation requests, bounties (direct seam feeds, chase not saved),
  routines (per player), Aranara collections (three-param `set_state`, no watcher link) and the
  fishing rod record; the tribal exp clamp follows city reputation. `GroupSignal` and
  `RegisteredGroups` are superseded; region search and group link wait on activities. Agent picks:
  the bounty clue sector is 60 degrees wide in all; a city missing a bounty difficulty is skipped;
  the snow mountain const reads tag then count; `RoutineType`'s scrambled pair reads refresh count
  first; opening a routine type notifies at once. Seam, player-quest and cmd id follow-ups are
  under Tasks.
- [11-21-2026] (09:35:31) Review fixes on `feat/feature-exploration-world`, each official 3.4:
  the bounty region poll is cancelled once the chase starts or ends; an unfinished chase is told
  in the login burst at 3700 (`HuntingRecord::onLogin`), not from the login hook the burst
  silences; the fishing talent extra output (`modifyRewardItemByTalent`) is built, its call left
  to the fish pool. Agent picks: `RANK_HUNTING` 3700, `PlayerHuntingComp`'s index, reported to
  031; the talent call takes the pool row's `cityId`; Natlan bounties and donations go to a later
  plan, open question 1's recommended option. Stale text on requests, events, the seam routes,
  region search, group link and the in-game prerequisites now matches the build, and the Aranara
  type gap in 059 and the script bindings are Tasks.
- [11-21-2026] (10:51:39) 053's `open-shen-script-feature-exploration` binds the city and
  offering levels, the Aranara count and receive-all, and the blossom schedule calls with
  `RefreshBlossomGroup` (the world side's schedule notify and `EVENT_BLOSSOM_PROGRESS_FINISH`
  included). The blossom world-side task stays open for the chest gadget and the rest it lists;
  `CreateBlossomChestByGroupId` and the two hunting clue calls stay stubs until 069 builds them.
- [11-21-2026] (12:17:46) `RANK_HUNTING` (3700) is in the game's `burst.rs` and 031's table, and
  `the_burst_ranks_match_the_game_table` pins it. The fishing catch feed through the seam is not
  built: world-gadget has no fish pool yet (048's `FishPoolComp`), so nothing reports a catch.
- [11-21-2026] (12:38:09) From player-quest and player-watcher's owner on
  `feat/player-quest-watcher-exploration`, each official 3.4: player-watcher has `Leaf` entries for
  `TRIGGER_CITY_LEVEL_UP`, `TRIGGER_OFFERING_LEVEL`, `TRIGGER_FINISH_BLOSSOM_PROGRESS`,
  `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_NUM` and `TRIGGER_FINISH_ROUTINE`, and
  `set_leaf_refresh`; `watchers.rs` installs the city and offering refreshes at world init
  (`CityLevelUpWatcher` and `OfferingLevelWatcher::refreshProgressImpl`), so `investigation.rs`
  no longer finishes its statue targets itself. Player-quest has `CITY_LEVEL_EQUAL_GREATER`,
  `CITY_REPUTATION_REQUEST`, `ARANARA_COLLECTION_STATE_EQ`, content `CITY_LEVEL_UP` and exec
  `MODIFY_ARANARA_COLLECTION_STATE` (type, id, state), all needing this plugin. The seam
  (`seam/exploration.rs`, with player-quest) turns `CityLevelChanged` and `AranaraStateChanged`
  into quest triggers, runs `SetAranaraCollection` through `aranara::set_state` (that part of the
  seam task above), and installs `WorldReads`' city level, `is_accepted_by_request` and Aranara
  state (`aranara::is_valid` is now public for it). Still open, as listed:
  `TRIGGER_OPEN_BLOSSOM_CHEST`, the climate meter and group variable blossom triggers, none
  reported yet. 7.2's 469, 800 and 73090 stay unstartable on other sub quests' missing accept
  rows, and the request quests have no accept rows at all, so their in-game items wait on the
  pack.
- [11-21-2026] (23:19:22) Clue spawning and the blossom chest built, tests first:
  `hunting::clue_spawns` and `extra_suites` over the two clue tables (017), world-gadget's
  `blossom_chest.rs` with its claim checks and co-op life, the seam's claim in `interact.rs`, and
  053's `RefreshHuntingClueGroup`, `GetHuntingMonsterExtraSuiteIndexVec` and
  `CreateBlossomChestByGroupId`. The hunting in-game checks stay blocked on `TakeHuntingOfferReq`'s
  7.2 cmd id and the seam's `HuntingReads`; the chest's appear waits on 7.2's `BlossomChestInfo`
  field numbers.
- [11-21-2026] (23:59:53) Review fixes: the seam's statue and blossom chest claims check sight
  and reach first (`interact::reachable`); a blossom chest's cost refusal answers
  `RESIN_NOT_ENOUGH`; the chest spawns as its row's `chestGadgetId`; `RefreshHuntingClueGroup`
  skips a failed spawn and still answers 0, and shows the clue gather to its hunter alone. Tests
  first; in-game checks recorded, not run.
- [11-22-2026] (00:27:00) Second review fixes: `KDINCOCNHKF` is no longer read as the blossom
  chest's `chestGadgetId` (matched by value only), so a 7.2 chest keeps the script's gadget until
  the client recovery under Tasks; a statue or blossom chest claim refused on sight or reach
  answers interact type `NONE`, as official. Tests first; in-game checks reworded, not run.
- [11-21-2026] (23:31:17) On `feat/script-world-records-bindings`: 053's `StopFishing` bound in
  `open-shen-script-feature-exploration` (`fishing.rs`) with official's return codes; the pool exit
  waits on 048's fish pool.
- [11-22-2026] (01:10:00) `group_link` built on `feat/script-group-link-bindings`: the 7.2 rows
  (017), the bundle record with world-owner persist, login rebuild and `GroupLinkAllNotify`,
  the reward drop, settle on 062's `ActivitySettled` through the game seam, and the `grouplink`
  console command (034). Not built, as tasks: per-kind registration, the ground drop for a full
  bag, `GroupBundleFinishEvent` and the `GROUP_BUNDLE_FINISHED` cond read.
- [11-22-2026] (02:30:00) Group link review fixes: a guest joining the owner's world gets the
  owner's `GroupLinkAllNotify` (`world_notify`, seam on `PlayerJoinedWorld`); `open_schedule`
  reads `is_opening(now)`, official `isOpening`; the `isDefaultShowMark` naming conflict with
  AstaPS-Resource is a recovery task.
- [11-22-2026] (03:56:00) `region_search.rs` with `plays_of_region` and its test, seen failing
  first, for 053 batch 13 (`feat/script-activity-bundle-play-bindings`); 017's region search rows.
- [11-22-2026] (10:40:55) `regional_play` designed as not built on
  `feat/script-death-zones-bindings`: both of its configs are server-only (079); 053's six
  bindings answer official's empty-config values.
- [11-22-2026] (11:22:12) `regional_play` review fixes: the zone ids and polygons are a client
  recovery (section and Tasks), moved out of 079.
- [11-22-2026] (16:41:32) Seam feeds on `feat/game-exploration-feeds`, as designed under "The
  seam's hunting and routine feeds": `HuntingReads`, the clue and bounty monster feeds through
  `finishes_clue`, the routine kill, gather and challenge feeds, `routine::world_notify` to a
  joining guest and to the owner's first `SceneInitFinished`, and `TribalRules` from
  `[game.exploration]` in the game's `WorldPreset`. A chase ending on a scene leave and its
  main scene repair are a new Tasks line; `set_last_rod` stays blocked on 048's fish pool.
- [11-22-2026] (17:16:42) The `CityActionRequested` executor in `seam/exploration.rs` on
  `feat/game-exploration-statue-swap`, as official `replaceAmberWindWithNewGadgetId`, with
  `city::city_of_area` made public for it. The create-time new id is a new task for world-gadget.
- [11-22-2026] (17:40:39) Hunting's rest built on `feat/feature-exploration-hunting-rest`: refresh
  conds, safe groups, `HUNTING_FINISH_TYPE_ALL`, `EVENT_HUNTING_FINISH_FINAL`, watchers 932 and
  933, the ability group for the owner and guests, the associated monster group, and the seam's
  executors in a new `seam/hunting.rs`. Agent picks: `NONE` finish type finishes on the kill
  (every 7.2 row is blank; 079 entry `hunting-bounty-finish-type-and-associated-group`); the
  refresh cond keys are 3.4's. `routeId` stays blocked on 048's monster scene routes.
- [11-22-2026] (18:34:45) Handbook leftovers on `feat/feature-exploration-handbook-rest`, as
  official 3.4: the reputation forced refresh time, the waypoint, temple and domain item explore
  adds, `InvestigationMonsterUpdateNotify` for the tracked enemy and a loaded group's
  `next_refresh_time`. Agent picks: `CONST_VALUE_EXPLORE` as official `explore_unlock_point_`;
  an unloaded group or a missing refresh policy sends a refresh time of 0. Not built, under
  Tasks: resin and the weekly boss discount, the boss chest counts, the daily quest notify.
- [11-22-2026] (18:36:31) `fix/proto-v72-reputation-hunting` (009): the reputation request and
  bounty requests have 7.2 cmd ids, `AcceptCityReputationRequestReq` 2948,
  `CancelCityReputationRequestReq` 22728, `TakeHuntingOfferReq` 22553 and
  `GetHuntingOfferRewardReq` 25097, and `BlossomChestInfo` keeps its shared numbering in 7.2. The
  bounty checks now wait only on the seam feeds, the request board on the pack's accept rows.
- [11-22-2026] (19:08:34) `group_link` follow-ups on `feat/feature-activity-kind-bundles`:
  `is_finished`, `GroupBundleFinished` after each finish, and `DropBundleReward` for a reward the
  bag refuses, landed by the seam at the owner's current avatar or the hint group; 062's kinds
  register through the seam. Tests written against `todo!()` stubs before the implementation; no
  compile slot to see them fail first. In-game checks recorded unticked, not run.
- [11-22-2026] (19:38:22) Tasks tidied on `docs/m8-plan-tidy`, docs only: seven unticked boxes
  that repeated a ticked one were dropped (the first offering actions line, the blossom and
  offering cmd ids, the first `tribal.rs` line, the first stage 3 line, the 018 name map line,
  the aranara watcher link recovery, the investigation cmd ids). Each was checked against main:
  the 7.2 ids are mapped (27168, 26611, 148, 8367, 9056, 29063, 26100), the modules exist, and
  what is still open stays on its later box.
- [11-22-2026] (20:08:05) Offering action `SET_GADGET_CHAIN_LEVEL` designed and built on
  `feat/feature-exploration-offering-actions`, as official 3.4 `execAction`. The 7.2 action types,
  the open state `actionVec` and the post-3.4 open state ids stay on their Tasks box: no official
  behaviour or design, and the ids are client values.
- [11-22-2026] (20:15:12) `group_link` follow-ups built. Red run with `is_finished` stubbed: the
  finished test failed; the drop test was not stubbed. The seam lands the drop as official
  `Scene::dropItems` (no bag check), not through the monster drop path. Gate passed: fmt,
  clippy and `cargo test --workspace`. In-game checks recorded unticked, not run.
- [11-23-2026] (02:23:58) Review fixes built and gated. Red run with the `DropBundleReward`
  request stubbed: the drop test failed. The seam drops at the hint group's place when the
  current avatar is in no scene. Gate passed: fmt, clippy and `cargo test` on
  feature-exploration, feature-activity and game. In-game checks unchanged, unticked, not run.
- [11-23-2026] (04:18:04) `feat/feature-exploration-world-rest`: the blossom world side, the
  hunting scene feeds, `ReputationRequestFinished` and the `OPEN_BLOSSOM_CHEST` and
  `CITY_REPUTATION_FINISH_REQUEST` leaves built as designed above. Red run against `todo!()`
  stubs: the 11 new feature-exploration tests, the 4 world-gadget tests and the guest ordering
  seam test failed. Gate: fmt and workspace clippy passed; `cargo test` passed on
  feature-exploration, world-gadget, player-watcher and the game lib and seam tests. The game's
  `tests/pack.rs` fails at pack load (the test pack carries an accept source this branch's base
  predates), untouched by this change. Not built: `FINISH_BLOSSOM_GROUP_VARIABLE_GT` and the
  climate meter (no 3.4 class), activity conds, reward points and the item limit. Open state 45 is
  `defaultState` on 7.2, so its set is a no-op there. In-game checks added, unticked, not run.
- [11-23-2026] (05:00:48) The group link default overlay is read by 017
  (`feat/player-quest-video-keys`); `register` takes the overlaid `isDefaultActivate` unchanged.
  Gate passed (fmt, workspace clippy, `cargo test` on resources and feature-exploration). Its
  in-game check is on 017's `server/group_link_default.rs` entry, unticked, not run.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: nothing new to tick; the blossom world
  side, hunting seam reads, chase end and repair, and the 061 blossom chest and reputation request
  reports were already ticked. Added a task for `TRIGGER_CITY_REPUTATION_LEVEL`, which has no
  `Leaf` entry or report on main. Still open: the blossom activity conds (062's cond facts are on
  main now, the blossom refresh still never reads them), `feat/pack-reputation-request-names`
  (unmerged in Open-Shen-Resources), and the client recovery and fish pool tasks.
- [11-23-2026] (06:08:27) Integration I and J review fix on `fix/game-integration-ij-review`:
  `GrantBlossomBagReward` drops its `uid`, which the seam's executor never read (it pays the
  players of the world it runs in).
- [11-23-2026] (06:26:14) `TRIGGER_CITY_REPUTATION_LEVEL` on `feat/player-watcher-m8-leaves`:
  `add_exp` reports each level reached through `watchers::report_city_reputation_level`, and
  `install_refreshes` adds its refresh over `reputation::level`; 061 has the `Leaf` entry.
- [11-23-2026] (06:53:26) The reputation request names merge in Open-Shen-Resources (`90ab138`)
  is on its main and a pack was rebuilt from it. Open Shen pins no resource revision, so nothing
  changed here; the rows keep reading both keys for older packs.
- [11-23-2026] (07:04:18) Designed `death_zone` on
  `feat/resources-reward-plan-and-death-zone-overlays`: the owner's zone map seeded from 017's
  optional `Server/ConfigDeathZone.json`, saved, switched by 053's `ChangeDeathZone` and sent as
  `DeathZoneInfoNotify` on every scene init and world join; the plays and polygon walking stay
  out (`079#death-zone-and-regional-play-configs`). Tests written against `todo!()` stubs; not
  yet compiled.
- [11-23-2026] (07:34:19) Built `death_zone` as designed, its tests seen failing on `todo!()`
  stubs first; the save part's `schema.lock` lines blessed through the lock test. Gate: fmt and
  workspace clippy pass; feature-exploration, script-feature-exploration and game (all features)
  tests pass. The in-game checks are unticked, not run.
- [11-23-2026] (07:55:00) On `fix/game-tester-archive-aranyaka-realm`, the tester's empty
  Aranyaka: the book was opened in the session the quest finished collection 1, whose login
  `AranaraCollectionDataNotify` was empty, and the live `AddAranaraCollectionNotify` went out
  with type and id only because the 7.2 state fields 8 and 12 are unmapped; the next login
  notify did carry collection 1 as finished. The login notify matches official 3.4 (types with
  their non-zero states, values 0 to 3). No code change: a recovery task for the two fields, a
  task for the catalog global watcher notifies (nothing for the Aranyaka in 7.2 data), and the
  in-game check split into a live one (waits on the fields) and a relog one, neither run.
- [11-23-2026] (08:54:38) Integration N review, disputed: a reviewer asked whether the owner's
  `DeathZoneInfoNotify` should go out during scene entry rather than on `SceneInitFinished`. Kept:
  official `PlayerRegionalPlayComp::onEnterScene` runs from `Player::onEnterScene`, which
  `playerEnterScene` calls from `Player::sceneInitFinish`, the `SceneInitFinishReq` handler, so
  the notify already goes out at the same step. The scene init in-game check on the death zone
  entry stays the proof.
- [11-23-2026] (08:50:16) Client recovery batch 4 on `fix/proto-v72-client-recovered-ids-4`: the 7.2
  `AddAranaraCollectionNotify` maps `from_state` to 8 and `target_state` to 12. The client's 870
  handler finds the collection group by type, stores 12 as the collection's state and never reads 8.
  The live notify now carries the state the Aranyaka book needs; the in-game check is recorded in
  the v72 `INDEX.md`, not run.
- [11-23-2026] (12:20:41) On `fix/world-dungeon-tester5-findings`: a condensed resin blossom
  chest claim rolls three times, as the reward statue does (050), since 7.2's condensed resin
  costs 60 original resin and replaces the same 20 here. The in-game check on world-gadget's
  `blossom_chest.rs` now expects three rewards, not run.
- [11-23-2026] (11:24:23) On `feat/feature-exploration-fishing`: fishing designed end to end under
  "`fishing`" (this crate's team pick and watcher reports, the seam's seven handlers) over 048's
  new "Fish pools"; the 7.2 mapping gaps listed as client recovery, the fish drops as 079's "Fish
  catch drops".
- [11-23-2026] (12:19:52) On `feat/feature-exploration-fishing`: fishing built end to end: `fishing_team` (a full team drops its first
  avatar only when the traveler joins it, as official), the four watcher reports, the seam's seven
  handlers in `seam/fishing.rs` over 048's fish pool, `StopFishing`'s exit. The team pick and the
  watcher matcher were seen failing on `todo!()` stubs first; the handlers are in-game checks on
  the seam index, unticked, and blocked past entering a pool on the 7.2 client recovery (Tasks). Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (12:59:14) Client recovery batch 6 (009, `fix/proto-v72-client-recovered-ids-6`)
  mapped the fishing gaps listed under "`fishing`": `StartFishingReq` 28310, `ExitFishingReq` 27833,
  the cast's bait, rod and rod entity, and the catch reply's drop and talent lists. Base marks
  every `fish_pool_id` of the enter and start pairs and the fish ids of the chosen, escape and
  attract notifies as entity ids. The fishing in-game checks no longer wait on recovery; none run.
- [11-23-2026] (13:56:49) Review fixes on `fix/game-integration-q-review`: the saved team is kept
  per pool (`AnglerTeams`) and restored for the pool that was left; the catch's pay is a pure
  `catch_pay` with five tests seen failing on a stub first. Leaving the pool's range, changing
  scene and `ExitFishingReq` (27833 since batch 6) all restore the team.
  Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: the
  seam restores a fishing player's saved team in its `Leaving` hook, before the leave's save, so a
  disconnect while fishing no longer saves the traveler-led fishing team. Wiring only, no unit
  test; in-game check recorded in `seam/INDEX.md`, not run. The pool-switch order stays as
  official (enter B's swap, then A's exit restores).
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: `death_zone` builds as
  designed above: `match_zones`, `DeathZoneConfigs`, `polygon_at`, `zone_of_polygon`,
  `with_configs`, and the seam's walk; every matched zone is closed at level 0, so no death field
  acts.
- [11-23-2026] (18:04:50) Matched zones task ticked: tests seen failing on `todo!()` stubs of
  `match_zones`, `polygon_at` and `zone_of_polygon` first; fmt, workspace clippy with
  `-D warnings` and workspace tests pass. Its in-game checks stay unticked.
- [11-23-2026] (21:34:00) In-game T2-2 on `fix/game-ingame-t2-findings`: zone 330111 opening
  after the all-closed login notify is the Marana group's own script (`LF_InitLevel` on its
  group load calls `ChangeDeathZone(330111, {is_open = true})` when `GetDeathZoneStatus` reads 0),
  which the official server runs the same way; the matched zones still start closed. No code
  change; the seam's in-game check is reworded to expect the reopen, not run.
- [11-23-2026] (22:11:17) Design, W7 on `feat/feature-exploration-blossom-conds-and-catalog`:
  - Activity conds (official `checkRefreshCondIsMeet`, `onActivityCondMeet`/`Expire`):
    `BlossomReads::activity_cond: fn(&World, Entity, u32, u32) -> bool` (official
    `PlayerActivityComp::isActivityCondMeet`: the activity's record is opening and the cond met),
    false by default; `BLOSSOM_REFRESH_COND_ACTIVITY_COND` holds when every `(activity, cond)`
    pair of its params does, an odd count fails. `blossom::on_activity_cond_changed(world,
    player, cond_id)` runs `try_refresh` with the notify, own world only, when some refresh row's
    activity cond names the cond (official `isRefreshActivityCond`, whose table is not in the 3.4
    sources: agent pick). The seam (feature-activity built in) installs the read and routes 062's
    `ActivityCondChanged` to it. Tests: `an_activity_cond_holds_only_when_every_pair_is_met_and_an_empty_one_holds`,
    `a_refresh_activity_cond_change_refreshes_and_another_cond_does_not`. The seam is an in-game
    check.
  - Reward points (official `PlayerWorld::reward_point_map_`): world-gadget `reward_point.rs`,
    `RewardPoints` (a world resource by group and config id: create second, qualified and
    remaining uids), `create`, `interact`, `destroy` and `latest_reserved_time(world, uid)`
    (official `getRewardPointLatestReservedTimeForPlayer` over
    `CONST_VALUE_MP_REWARD_RESERVED_TIME_CONFIG`). `blossom_chest::create` records one for the
    qualified players, `apply` takes the claimer off it and the chest's `destroy` drops it. Not
    saved, as official. Its readers (033's kick check and `quit_mp_valid_time`) stay 033's.
    Tests: `reward_point.rs`'s `a_point_reserves_its_remaining_players_until_the_reserved_time`,
    world-gadget's `a_blossom_chest_records_its_reward_point_until_it_goes`.
  - Item limit: world-gadget's `ItemLimit::BlossomChestDrop` (official
    `ITEM_LIMIT_BLOSSOM_CHEST_DROP`, 56), the blossom claim's grant; nothing reads the limit yet.
    The 7.2 rows 13 to 17 carry their own `itemLimitType` (the dragon spine and summer time
    activity limits); resources does not read it and `ItemLimit` has no activity limits, so
    those rows take 56 too.
  - Catalog (official `PlayerAranaraCollectionComp::notifyAllData` and
    `onWatcherProgressUpdate`): resources' `CatalogRow { id, kind: CatalogType, sync_watcher_list }`
    from `CatalogExcelConfigData` in `WatcherTables::catalogs`; player-watcher's login burst sends
    `CataLogFinishedGlobalWatcherAllDataNotify` after `PushTipsAllDataNotify` (one entry per
    catalog type with sync watchers, its finished ones; official sends it after
    `AranaraCollectionDataNotify`: agent pick, the finished set is this crate's), and
    `global::finish` sends `CataLogNewFinishedGlobalWatcherNotify` for a watcher a catalog
    syncs. Tests: resources' `a_catalog_row_reads_its_type_and_sync_watchers`, player-watcher's
    `the_burst_lists_each_catalogs_finished_global_watchers` and
    `finishing_a_catalogs_global_watcher_tells_the_client`. Notifies are in-game checks.
- [11-23-2026] (22:42:52) W7 built as designed above. Tests seen failing against `todo!()` first:
  `an_activity_cond_holds_only_when_every_pair_is_met_and_an_empty_one_holds`,
  `a_refresh_activity_cond_change_refreshes_and_another_cond_does_not`, both `reward_point.rs`
  tests, `a_blossom_chest_records_its_reward_point_until_it_goes` and both catalog notify tests;
  resources' `a_catalog_row_reads_its_type_and_sync_watchers` was written with the row and not
  seen failing. The fixture pack gains two catalog rows. Boxes ticked: the activity cond, reward
  point and item limit task and the catalog notify task. In-game checks on the
  feature-exploration `blossom.rs` and player-watcher `global.rs` entries, unticked, not run.
- [11-23-2026] (23:17:21) In-game finding R12-2 on `feat/feature-exploration-blossom-conds-and-catalog`: a
  teleport to a Mondstadt camp loaded enough groups that the 800 signal settle guard dropped the
  queued `GroupDispatch`es, so the camp's `EVENT_GROUP_REFRESH` never created the outcrop.
  020's `Event::COUNTS_TOWARD_CAP` and 046's per group loop cap fix it; the script binding
  tests (the camp group's own load creates the outcrop, a 900-gadget group loading in the same
  settle) failed first and pass on that exemption. In-game check on
  `open-shen-script-feature-exploration`'s `blossom.rs` entry, unticked, not run.
- [11-23-2026] (23:47:43) `fix/game-ingame-t2-r14-fails`: `reputation::on_player_event` adds a
  city's exp for every city exp item in `ItemsObtained` (official `addExpItem`), so `add_exp` runs
  for an item grant outside this crate's rewards too (055 now classifies the items). Test
  `granting_a_city_s_virtual_item_adds_that_city_s_exp` seen failing first. In-game check on
  `reputation.rs`, not run.
- [11-24-2026] (00:02:18) In-game R14-4 on `fix/game-ingame-t2-gacha-face-fails`: the owner got
  `GroupLinkAllNotify` only in the login burst, before the world's owner is known, and the 7.2
  client then treats every bundle as another world's: its bundle reader adds a map mark only for
  a row with an icon (or a mark id) when the row is `guestShow` or the world is the player's own,
  so luminance bundle 50790101 never got its mark. The seam now sends the owner's
  `GroupLinkAllNotify` after the routines and blossoms on the owner's first `SceneInitFinished`,
  as official `notifyWorldAndOwnerData` does at every world enter (the login one stays, as
  official's `notifyAllData`); the client's notify handler clears its bundles and re-adds them,
  marks included. `is_activated` plays no part in the mark.
- [11-24-2026] (02:26:53) In-game L3-3 on `fix/game-ingame-lead3-fails`: the broken link was 062's,
  not this crate's: 2005041 is outside activity 2005's resolvable conds (its `condGroupId` names a
  server-only cond group), so it never met and `on_activity_cond_changed` never ran. 062's
  `ActivityIndex` now tracks conds a blossom refresh row pairs with an activity. This crate is
  unchanged; its `blossom.rs` checks stay unticked, not run.
- [11-24-2026] (03:40:00) On `fix/game-ingame-lead3-fails-2`, the in-game report that group
  133001184 still loaded and started challenge 2010070 after activity 2016's calendar entry was
  removed and the player relogged at the camp: the removal settled the activity, and
  `on_activity_settled` unregistered bundle 20160112 without force, as official
  `onActivitySettle` (`unregisterGroupBundleByActivity(..., false)`). Official keeps such a group
  loaded until no player is in range (`isGroupDelayUnregister`), and the relog was a reconnect
  of the held player standing in range, so the group staying is official. The check now
  teleports out of range and back. One real gap found on the way: official `onLogin` skips
  `initAllGroupBundle` on a relogin, while this crate ran it, dropping a closed activity's bundle
  from the record but leaving its groups registered in the reused world. `GroupLinkReads` gains
  `is_relogin` (the seam reads `LoginInfo`) and `on_login` returns on it; test
  `a_relogin_keeps_every_bundle_and_asks_for_no_group`, seen failing first. Checks stay unticked,
  not run.
- [11-24-2026] (05:58:00) On `feat/m8-small-leftovers-2`: `TRIGGER_FINISH_SPECIFED_TYPE_BLOSSOM_CLIMATE_METER`
  built as designed under `blossom` (official `FinishSpecifiedTypeBlossomClimateMeterWatcher`, the
  meter read from 054's climate props), with player-watcher's `Leaf` entry. Tests seen failing on
  a `todo!()` stub first. In-game check on `watchers.rs`, not run (no 7.2 activity lists either
  watcher).
- [11-24-2026] (05:57:28) On `feat/m8-small-leftovers-2`: an unloaded group's refresh time in
  the enemy list, as designed under the investigation notes: world-group's `load::last_refresh`
  (official `getGroupLastRefreshTime`: loaded, else the saved bin, else 0) and the seam's policy
  from the block entry. Test seen failing on a `todo!()` stub first. In-game check on the seam's
  `exploration.rs`, not run.
- [11-24-2026] (06:01:51) On `feat/m8-small-leftovers-2`: the bounty's `routeId` built as
  designed under the clue spawns: 017's `HuntingMonsterRow.route_id`, `ClueSpawnKind::Monster`'s
  `level_route_id`, world-group's `SpawnSource::ScriptMonster` field, and world-gadget's
  `LevelRoute` sent as `SceneMonsterInfo.level_route_id`. Tests seen failing first. In-game check
  on the script binding's `hunting.rs`, not run (no 7.2 command id takes a bounty).
- [11-24-2026] (06:30:00) Exploration column recovery (`feat/m8-recovery-r3`):
  - `KDINCOCNHKF` is `chestGadgetId`. The 7.2 chest row class holds four plain uints and two enums
    in 3.4's order of kinds (`id`, `chest_gadget_id`, `world_resin`, `resin`, then
    `refresh_type`, `client_show_type`); the client's resin reader takes `resin` from offset
    0x1C and matches the refresh type at 0x14, `id` shares its identifier with every other
    table's id, and of the two uints left only `KDINCOCNHKF` holds gadget ids (70210109 Mora,
    70210110 EXP, 70210113 the free ones; the other is 1). Test
    `a_blossom_chest_row_reads_resin_and_the_chest_gadget_at_its_7_2_keys` and the real pack
    load test, seen failing first.
  - Not settled statically, left to a runtime read: `isDefaultShowMark`, `RoutineType`'s
    `AGOEELJPFGM` and `JBCBBJKPJNC`, `ReputationLevel`'s `LBPGCPBMBBK` and `OOHICIKJAHN`, the
    unused `TribalReputation` fields and `LLJPGFLHBBJ`. The paired columns hold the same value on
    every 7.2 row and the client's readers copy them in file order without a use that tells
    them apart.
- [11-24-2026] (08:36:59) M8 recovery batch R5: the sector `deathZoneId` is not in the 7.2 dump.
  No `BinOutput` file holds the key (the death zone abilities and gadgets name zones only through
  global values), and the sector volumes are scene assets outside the dump, so the polygon id
  assumption stays unconfirmed and is left to a runtime read of the client's loaded sectors.
- [11-24-2026] (13:38:50) M8 recovery batch R6 (`feat/m8-recovery-r6`), from the 7.2 client's
  metadata and code:
  - Tribal open states, the client's `OpenStateType` constants: `HOOKWALKER` 5006,
    `MOSASAURUS` 5007, `DRILLHEAD` 5008, `FLAMINGO` 5208, `SHAMANSAURUS` 5209, `BISONSAURUS`
    5502; `_02`: `FLAMINGO` 5210, `SHAMANSAURUS` 5211, `HOOKWALKER` 5213, `MOSASAURUS` 5214,
    `DRILLHEAD` 5215, `BISONSAURUS` 5503. The 7.2 open state table agrees: the six tribe states
    open on quest 500119, the six `_02` states have no cond and set `KEOKMMKAPGD`. Built into
    `open_state.rs` with test `tribal_reputation_names_resolve_to_their_7_2_ids`, seen failing
    first; the tribal in-game check now expects the quest gate instead of the fallback.
  - `TribalReputation`'s `AAJDGNCEFMG` is typed `OpenStateType` in the client row class and holds
    each tribe's `_02` state; what opens or reads that state is not recovered, so it stays unread.
    The retcode enum confirms 7210 `RetTribalReputationLevelFull` and 7203
    `RetCityReputationNotOpenTribal`; which requests answer them is a server rule the client
    does not hold.
  - `OPEN_STATE_TRIBAL_REPUTATION_FINISH_NUM` is cond type 7 of the client's open state cond
    enum; 7.2 row 5016 is its only use (`param` 6, `param2` 1). The client's check for it was
    not located, so the params' meaning stays the design's reading.
  - `RoutineType`: the client shows the snow mountain progress as `finished_num` over
    `AGOEELJPFGM` (offset 0x20) on the routine page, and after a finish raises its progress tip
    only while `finished_num` is below `JBCBBJKPJNC` (0x28). Official 3.4 compares `finished_num`
    with `reward_limit_num` for the reward and draws `refresh_num` routines; both readings fit
    either order, so the name map is unchanged and the agent pick stands.
  - Not reached in this batch: `ReputationLevel`'s request counts, `isDefaultShowMark`, the other
    unused `TribalReputation` fields and `LLJPGFLHBBJ`, `FINISH_BLOSSOM_GROUP_VARIABLE_GT` and
    `BLOSSOM_REFRESH_COND_UNLOCK_ANY_AREA_IN_CITY`.
- [11-24-2026] (20:25:00) M8 recovery batch R7 (`feat/m8-recovery-r7`), section 1b leftovers:
  - Built: `BLOSSOM_REFRESH_COND_UNLOCK_ANY_AREA_IN_CITY` in `blossom.rs` (the Tasks box above),
    test seen failing first; in-game check on the `blossom.rs` entry, unticked.
  - Read, not built: `FINISH_BLOSSOM_GROUP_VARIABLE_GT`'s params (the Tasks box above); when the
    variable is read and whether the comparison is strict stay server rules.
  - Not settled statically: `ReputationLevel`'s `LBPGCPBMBBK` and `OOHICIKJAHN` (the row getter's
    callers read neither offset directly), `isDefaultShowMark`, the unused `TribalReputation`
    fields and `LLJPGFLHBBJ`. Each stays a runtime read; no 7.2 behaviour differs while both
    request counts are 3.
- [11-24-2026] (17:40:00) Design and build, M8 sweep F (`feat/m8-sweep-f`): the enemy list's
  `resin` and `weekly_boss_resin_discount_info`, official 3.4 `getInvestigationMonsterStatus`, on
  048's `boss_chest` table (`feat/m8-sweep-e-batch-3`) and player-core's `discount_info`. The
  chest is the script gadget whose `boss_chest.monster_config_id` names the monster, since
  open-shen-lua does not read the monster's `chest_config_id`. Test seen failing with the fields
  at 0, then passing; in-game check unticked on the seam's `exploration.rs`, not run. The boss
  chest counts stay out: the 7.2 `InvestigationMonsterInfo` has no field for them.
- [11-24-2026] (19:59:15) Human, 11-24-2026: "tribal_open_when_unresolved: REMOVE the switch"
  (7.2 tribes now resolve). On `fix/round3-answers`: `TribalRules`, `[game.exploration]` and its
  preset entry are gone; a name with no known id counts as open, as the switch's default did.
  The switch's test went with it; the level reward test still covers an unresolved name. In-game
  check on `tribal.rs` unchanged, not run.
- [11-25-2026] (04:45:39) On `fix/player-core-daily-roll-future-stamp`: a reputation request or
  hunting draw stamped in a later week, a routine refresh whose next refresh lies past now's, and a
  blossom section used on a later day (all left by 034's admin clock going back) are stale: the
  first two redraw, the routine redraws, the section is pruned. Tests seen failing first. Gate: fmt,
  workspace clippy with `-D warnings` and workspace tests pass.
- [11-25-2026] (16:23:48) On `feat/world-gadget-amber-wind-level`: official
  `getModifiedCreateGadgetId`'s `AmberWind` branch in world-gadget's `amber_wind.rs`, with the
  seam's `CityLevelRead` over the owner's `city::level`, as designed under `city`. A level-up
  changes a spawned wind only through the existing executor, as official. Tests seen failing
  first. FEA-124's in-game check recorded, not run.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `hunting::on_clock_rewound` moves a begun chase's
  `fail_at` back by `WallClockRewound::back_secs`, arms a fail timer at it (the old one finds
  another `fail_at` and does nothing) and resends `HuntingOngoingNotify`, which official also
  sends mid-session from its scene entry repair (agent: keep the time left). The fail timer moved
  into `arm_fail_timer`. Test seen failing first; in-game check under FEA-311, not run.
- [11-25-2026] (20:10:47) On `feat/feature-exploration-post34-offering-actions`: the 7.2 offering
  actions and the post-3.4 offerings' open state ids, as designed under `offering`. Agent picks,
  none with an official 3.4 reference:
  - `GRANT_UNIQUE_ITEM` grants one only while none is held (offerings 10 to 12 grant the same
    stack-limit-1 widget on levels 1 to 3), cut to the stack limit, reason `OFFERING_LEVEL`.
  - `SET_QUEST_GLOBAL_VAR` reads `"<key>,<value>"` and sets it as the quest exec does.
  - An open state row's `actionVec` runs when its open state opens, not on the first
    `OfferingInteractReq`: its `SET_OPEN_STATE` opens the region's offering UI state (6013, 6703,
    7020, each `allowClientOpen` with a system open popup), which reads as part of the offering
    becoming available. It runs again only if a GM closes and reopens the state.
  - `UNLOCK_POINT` reads `"<point>"` in the row's `sceneID` or `"<point>,<scene>"` (rows 17 and
    18 carry `"14,102"` and `"55,102"` with `sceneID` 102 and `scenePointID` 14 and 55).
  - `REFRESH_GROUP_SUITE` goes to the group's own scene (rows 22 and 24 name groups of scenes 1159
    and 1164 while their `sceneID` is 3), through the seam's `GroupRequest::Refresh`.
  - `PLAY_CUTSCENE` is a `CutSceneBeginNotify` to the player alone with nothing waited on, so a
    guest in the scene is not shown another player's offering opening.
  - The open state ids are the 7.2 client's `OpenStateType` constants; the 7.2 open state table
    agrees (each opens on a quest, and 6013, 6703 and 7020, the values the rows' `SET_OPEN_STATE`
    sets, are the `_UI` states).
  Not built: `IMPROVE_TPS_STAMINA` (offering 19, `"40"` on levels 1 to 5): Genshin-Reverse's 7.1
  metadata index names `PROP_MAX_TPS_STAMINA` and `PROP_CUR_PERSIST_TPS_STAMINA`, but their
  numbers are not recovered (Tasks). Tests seen failing against `todo!()` stubs first. In-game checks under FEA-143,
  unticked, not run.
- [11-25-2026] (22:06:32) On `feat/feature-exploration-natlan-bounties`: `natlan_bounty.rs` built
  as designed above, tests seen failing against `todo!()` stubs first; 017 reads
  `TribalReputationEntrance` and `HuntingV2Region` as optional tables, `ReputationEntrance` gains
  `Donation` and `EntranceCondType` gains `TribalReputationLevel`. Static analysis of the 7.2
  client mapped the board, take and give up into 009 (base commands 1817 to 1822). Agent picks:
  25569 answers the give up (the board's confirm dialog sends 28326 and its handler puts the offer
  back unstarted, no reward path); the board's week and its refresh time are the 3.4 bounty week;
  `GKBGLPFNIHO` is the region's bundle list (the client reads the offer's bundle through
  `HuntingV2MonsterBundle`). Also read from the reputation module and left unmapped, for the
  tasks that need them: the difficulty pick 26913 (group id at 15, difficulty at 9; answer 8205),
  the fight notifies 1078 (start), 5171 (success), 20770 (fail, with a give up, timeout, leave
  region, leave scene, cross week and avatar die reason), 25214 and 23694; the donation info 5202
  (city at 1; answer 20272: donation id, tribe and finished flag per row, the refresh time at 14),
  the donation 9391 (donation id at 7, city at 5, tribe at 3; answer 21715); and for FEA-169 the
  tribe info 2632 (tribe at 4; answer 20531), its data notify 2674, a level and exp notify 9664, and
  the level, explore and parent quest claims 8637, 4488 and 27435 (answers 27642, 4390, 1494).
  In-game checks under FEA-167, unticked, not run.
- [11-25-2026] (23:30:00) On `feat/feature-exploration-tribal-reputation`: the tribal messages
  mapped into 009 (base commands 1827 to 1836, the 7.2 classes read statically from the 7.2
  client's reputation module) and built in `tribal.rs` as designed under `tribal`, Messages:
  the info, the login data notify at 6900, `TribalReputationExpNotify` on each exp change, and the
  level, explore and parent quest claims; the explore and parent quest claims now need their
  entrance, as official. Tests seen failing against `todo!()` stubs first (the protocol golden was
  written after the mapping). Agent picks:
  - Names: every tribal message is unnamed in 7.2; each takes its 3.4 city reputation
    counterpart's name with `Tribal`, the 9664 notify is `TribalReputationExpNotify` (it carries
    exp and the level before, unlike `CityReputationLevelupNotify`).
  - `max_level` for the info's and the brief's uint32 the client compares the level against as
    full; `old_level` for the 9664 uint32 the client compares with the level for its popup;
    `finished_parent_quest_list` for the quest info list the page reads as claimable (the taken
    one is the list the parent quest response adds to).
  - `TribalReputationExpNotify` goes out on every exp change; an add that changes nothing at the
    last level sends none.
  - The level claim's response has no item list in 7.2; the reward shows through the item
    notifies.
  Also read: the 7.2 client counts finished tribes over a tribe list as those whose level reaches
  `max_level`, the reading `finish_num` follows; that this is open state 5016's check is still not
  traced, so its recovery task stays open. Not built: the 7210 and 7203 refusals and the three
  unread info fields, server data (`079#tribal-reputation-refusals-and-info-extras`). In-game
  checks under FEA-169, unticked, not run; FEA-167's two checks no longer wait on FEA-169.
- [11-25-2026] (23:16:45) on `fix/player-core-daily-reset-later-clock`: the later clock rule replaces the 04:45:39
  stale rule (054, q151, never grant twice). `daily::new_week` is true only once the week after
  `last` has begun, so a request draw, hunting offers and the Natlan bounty board stamped in a
  later week hold through it; a routine refreshes only once its next refresh time has come; and
  blossom section pruning keeps a recent section from yesterday on and a day's start from today
  on, later days included. Tests
  `a_stamp_in_a_later_week_holds_until_that_week_has_passed`,
  `a_draw_stamped_in_a_later_week_holds_until_that_week_has_passed`,
  `offers_stamped_in_a_later_week_hold_until_that_week_has_passed`,
  `a_refresh_stamped_in_a_later_week_holds_until_that_week_has_passed` and
  `sections_used_on_a_later_day_hold_until_that_day_has_passed` replace the stale ones, seen
  failing first.
- [11-26-2026] (06:38:50) on `fix/world-gadget-blossom-claims-and-difficulty` (WLD-397): the blossom
  chest's two unbuilt cost types now refuse as official 3.4 does with no reunion and no op
  activity open, the way DUN-96's statue claims do: `REUNION_PRIVILEGE` `FAIL` before the cost
  (and before the claim count); `OP_ACTIVITY` priced as original resin, then after the seam's cost
  check `blossom_chest::op_activity_drop_count` answers `FAIL` or `OP_ACTIVITY_NOT_OPEN` by the
  new resources `OpActivityBonusRow::blossom_refreshes`. `BlossomChestPlan` carries the chest's
  `refresh_id`. The claims themselves wait on 079's op activity schedules and FUT-13. Tests seen
  failing first; no in-game check, as no client offers either cost without an open bonus or
  privilege.
- [11-26-2026] (16:54:00) on `fix/game-fishing-enter-ability-order` (R01-6): a swap entry fields
  the traveler before the pool's ability groups attach, as official 3.4 `playerEnterFishing`
  (`changeDefaultAvatar`'s `setSceneTeamAndAddToScene`, then `addNoneFilterAbilityGroup`,
  `addTeamAbilityGroup` and `tryRefreshAbilityGroup`). The seam's `swap_team` calls world-scene's
  `sync_player_team`, now public, right after `set_scene_team_led`, and 044's group refresh tells
  an avatar in the scene whatever its client init (official `refreshAbilityOnGuardFinish` needs
  only an entity id). Tests `a_swap_fields_the_traveler_before_the_handler_attaches_the_fishing_groups`
  (game) and `a_group_attached_after_a_swap_reaches_the_avatar_that_joined` (world-ability), seen
  failing first. Still not official: the team update is followed in the same pass by the scene
  team resend for the traveler's team resonance list, which official sends in the first one.
  FEA-178's check is reworded for the rerun and stays unticked.
- [11-26-2026] (18:21:55) Client recovery (`fix/proto-v72-recover-fields-b`): the 7.2 client's prop type enum
  declares `PROP_MAX_TPS_STAMINA` = 10080 and `PROP_CUR_PERSIST_TPS_STAMINA` = 10081, so the
  Tasks item's numbers are settled; `IMPROVE_TPS_STAMINA` itself is still not built (FEA-143).
- [11-26-2026] (19:23:13) On `feat/feature-widget-build-recovered-fields`: `IMPROVE_TPS_STAMINA`
  built as designed under `offering`. Player-core gains `MAX_TPS_STAMINA` (10080) and
  `CUR_PERSIST_TPS_STAMINA` (10081) as a max and current pair like the dive stamina,
  `StaminaRules::tps` from `CONST_VALUE_TPS_STAMINA_LIMIT`, and fills both at that limit on any
  load that lacks them. Agent pick: the current is not filled, as official
  `addPersistStaminaLimit`. Tests seen failing against `todo!()` stubs first; the in-game check
  under FEA-143 is not run.
- [11-27-2026] On `fix/feature-exploration-unloaded-boss-alive` (in-game FAIL L22-3 of FEA-152):
  a boss killed before its group unloaded listed alive in the Enemies tab, since the seam read
  only the dead-group set for a group not loaded. World-group adds `load::is_monster_dead`, the
  loaded `GroupRecords` else the saved group bin's `dead` and `oneoff_dead`, as official
  `isGroupMonsterAlive` reads the bin's `del_monster_list`; the seam's `is_alive` uses it for both
  paths. Tests `a_killed_enemy_stays_dead_until_its_refresh_once_its_group_unloads` (game, seen
  failing first) and `a_monster_killed_before_an_unload_reads_dead_from_the_saved_group`
  (world-group). FEA-152's first in-game check stays unticked for the rerun.
- [11-27-2026] (22:21:02) `fix/proto-v72-field-recovery-batch-445` (009): client recovery tried and not settled. `InvestigationMonsterInfo`'s
  bools 3 and 4 are only copied into page records whose readers were not located, so
  `is_area_locked` stays unmapped; `GetCityReputationMapInfoRsp` replaced its city lists with a
  list of reward-type entries holding two city sets, which needs new base types before mapping.
- [11-27-2026] (23:03:03) On `feat/feature-reputation-72-map-entries`: PRO-97, the 7.2 map
  reply's reward entries (009 entry of the same time). `on_get_map_info` fills
  `reward_info_list` per reward type from official `hasReward`'s checks, as designed under
  `reputation`; tests seen failing against `todo!()` stubs first. Agent pick: the Natlan tribe
  lists stay empty, since official 3.4 has no tribes; a tribe's waiting rewards would come from
  `tribal.rs`. The in-game checks under PRO-97 are not run.
- [11-27-2026] (23:40:35) On `feat/feature-reputation-72-tribe-rewards`: the map reply's tribe
  lists (q257, an orchestrator assumption), beyond official 3.4, which has no tribes.
  `tribal::waiting_by_tribe` runs city reputation's `hasReward` rule over each open tribe's
  level, quest and explore rewards, and `reward_info_list` lists the tribes beside the cities
  under each kind; tests seen failing against `todo!()` stubs first. Hunting stays empty for
  tribes. The new Natlan check under PRO-97 is not run.
- [11-28-2026] (03:42:38) On `fix/game-verifier-side-findings`, from run logs: the Enemies reply
  gives a never loaded group a `next_refresh_time` of 300, 32400 or 43200 with `is_alive` set.
  Official 3.4 `getStatusByInvestigationMonsterConfig` does the same: `getGroupLastRefreshTime`
  answers 0 for a group with neither a loaded group nor a saved bin, the interval policy adds its
  interval to that 0, and with now past it the enemy is alive and the value is sent as is. On the
  7.2 client, the Enemies page fill (0x14B931880) only copies the field into its page record; no
  reader of that record was located, and FEA-152's ticked check saw such places alive with no
  respawn line. No change.
- [11-28-2026] On `fix/feature-handbook-monster-flags-and-reliquary-bonus`: client recovery of
  `InvestigationMonsterInfo`'s bools at 3 and 4 tried again and not settled, so both stay
  unmapped and FEA-152 says so. Static analysis of the 7.2 client: the Enemies page fill
  (0x14B931880) copies the first info of each enemy into a 96-byte page record, `is_alive` (6) at
  0x28 and the bools 4 and 3 at 0x44 and 0x45; the city list builder (0x14B9324A0) boxes each
  record into a list item at 0x18, so the bools sit at item 0x5C and 0x5D. No reader of either
  offset turned up in the page's code, so which one is `is_area_locked` is open. Official 3.4
  fills only `is_area_locked` (`!isAreaUnlocked` of the group's area, already computed for the
  ordering here); the other has no 3.4 counterpart (Starlight-Protocol's 7.0 dump calls it
  `is_respawning`). Leads for a later round: the 7.2 version dump also leaves the info's uint32s
  at 2, 8, 11, 13 and 14 unmapped, and AstaPS gives 8, 11 and 13 as `map_layer_id`,
  `refresh_interval` and `next_boss_chest_refresh_time`, so 2 and 14 may carry the boss chest
  counts FEA-153 waits on.
- [11-28-2026] (04:40:25) On `fix/proto-v72-investigation-monster-fields` (FEA-153): client
  recovery of `InvestigationMonsterInfo`'s unmapped uint32s (009 entry of the same time). The
  Enemies page fill copies 2, 11, 13 and 14 into its 96-byte record and leaves 8 out; the detail
  fill shows the boss chest line from 14 and 2, and the list cell and detail fill hand 13 to the
  respawn countdown beside `next_refresh_time`. 2 is `boss_chest_num`, 14 `max_boss_chest_num` and
  13 `refresh_interval` (AstaPS names 13 `next_boss_chest_refresh_time` and 11
  `refresh_interval`; the countdown reading 13 as its run flag decides against that, an agent
  reading). 11 and 8 stay unmapped (no reader of 11 located; 8 never reaches the record), as do
  the bools 3 and 4. Built as designed under `investigation`; resources and seam tests seen
  failing against `todo!()` stubs first. Official 3.4 sends `u32::MAX` for both
  `next_refresh_time` and `refresh_interval` when the group has no refresh id or its row is
  missing; the list keeps sending 0 for both, as before.
- [11-28-2026] (06:01:33) On `fix/game-enemies-tab-missing-refresh-policy` (FEA-152): the
  no-policy Enemies tab refresh values. Official 3.4's refresh id overload of
  `getNextRefreshTimeAndRefreshInterval` answers `u32::MAX` for both halves when the id is 0 or
  has no row (logging `can not find refresh config`), and the time-point overload does the same
  for an empty point list or a type outside the four; the earlier note that the missing-row value
  was absent from the sources was wrong. Open Shen's `group_next_refresh` is None in exactly those
  cases. On the 7.2 client a dead place hands both values to the respawn countdown (list cell
  0x14B96BA30, detail fill 0x14B94E630); the tick (0x14FFB5030) runs on the nonzero interval and
  prints `(u32::MAX - now) / 3600`, about 694000 hours, and the detail fill also shows its respawn
  line while now is before `next_refresh_time`. With 0 the tick never runs and that line stays
  hidden, so the reply keeps 0 for both (agent decision). Live places take the level branch and
  never read either value. Pinning test (seam)
  `a_group_without_a_refresh_id_or_its_row_has_no_next_refresh`, green on its first run since
  no behaviour changed. The new FEA-152 check is not run.
- [11-28-2026] (06:49:27) On `fix/game-enemies-tab-skip-missing-scene` (FEA-152): the Enemies
  tab's per-group failures. Official 3.4 `getInvestigationMonsterStatus` skips a group when
  `World::getScene` fails, the scene has no script config, or the group has no script or group
  info, and skips a monster config its script lacks; the lock state is settled before any group,
  and an enemy left with no place is left out. `World::getScene` makes a scene it does not hold
  through `PlayerWorld::createScene`, which fails only without a scene row or for a type other
  than world or room, so a scene not made yet is not a failure: its groups read as unloaded ones.
  Open Shen listed a place in a scene it had not spawned as alive with refresh 0; skipping it
  would have hidden places official lists. Built as designed under
  `investigation`: such places read their saved kill and last refresh by scene id, and a group
  whose scene row is missing or neither world nor room is skipped. Seam tests seen failing
  against the old code first. The new FEA-152 check is not run.
- [11-28-2026] (07:18:36) Coverage sweep of the 34 open items against main
  (`docs/plan-sweep-069-034-052`). Nothing was DONE but unticked and nothing is a GAP, so no code
  changed.
  - STALE, the 22 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-121 to FEA-308, QST-36 and WLD-238, where their state lives (several are
    ticked there, none here, as none was run in this task). The list now names the catalogue
    features per file.
  - STALE in part, `persist.rs` for region search and group link: group link's save part is built
    (FEA-317); the item now names region search alone.
  - BLOCKED, kept open: `next_boss_chest_refresh_time` (client recovery: field 11 has no located
    reader, FEA-152); the daily investigation notify (client recovery: its ack has no 7.2 command,
    FEA-151); region search plays and pari search (079 "Activity schedules and conditions" and
    "Death zone and regional play configs", FEA-173; pari search built since, 12-02) and so region
    search's save part; `isDefaultShowMark` (client recovery, PLT-175); `RoutineType`'s and
    `ReputationLevel`'s paired columns, open state 5016's params, the unused `TribalReputation`
    fields (FEA-315) and a zone id against `deathZoneId` (FEA-174), each a runtime read of the
    7.2 client; Natlan bounty fights and donations (079 "Natlan bounty fights and rewards" and
    "Natlan donation rules", FEA-352, FEA-353).
- [11-28-2026] (15:50:44) `feat/protocol-field-meaning-recovery` (FEA-152): 009 mapped
  `InvestigationMonsterInfo.is_area_locked` to the 7.2 bool at 3 from the client's track button,
  which shows the rest-of-map-locked hint for a place whose scene is not unlocked when 3 is set.
  The server already fills it as official (`!isAreaUnlocked` of the monster's or entry's area),
  so no server code changed; 4 stays unmapped. In-game check under FEA-152, not run.
- [11-28-2026] (15:50:44) `feat/protocol-field-meaning-recovery` (PRO-97): live trace wanted for
  `GetCityReputationMapInfoRsp`'s bools 2, 10 and 3. The map model's getters (0x14AF96E50,
  0x14AF96E70, 0x14AF96E90) and their any-of-three check (0x14AF96EB0) have no code caller, so
  the map page reads them from script; hook the four, open the map while the server sends only
  2 set, then only 10, then only 3, and note which reputation entry mark each lights (009 entry
  of the same time).
- [11-28-2026] (16:10:00) Daily investigation notify on `feat/protocol-minigame-command-ids`
  (FEA-151), designed under `investigation` above. The 7.2 client's 20737 handler (0x151F04130)
  sends the empty class whose getter returns 22957 when its daily page is not available, and the
  page (0x148A30190) sends it once shown, so `InvestigationReadQuestDailyNotify` is 22957 (009).
  Built as official 3.4: the saved read flag, the notify on scene entry and open state change
  while unread, the daily refresh clearing and resending it; a runtime marker set by the first
  scene entry holds the notify back during login, where official's login refresh only clears the
  flag. Tests seen failing on `todo!()` first; FEA-151's in-game check is unticked.
- [11-28-2026] (16:50:00) Review fixes for FEA-151: official `onEnterScene` runs on every enter,
  a same-scene teleport included, so the seam feeds `on_entered_scene` from `TransferFinished`
  (every finished transfer) instead of `EnteredScene` (a scene change only). Added tests for a
  refresh before the first scene entry and a same-scene transfer; the in-game check now enters a
  domain and expects the ack once the page is shown.
- [11-28-2026] (16:50:00) The `isDefaultShowMark` recovery task is closed by official 3.4 data
  (017's entry of the same date); PLT-175 loses its client recovery blocker and keeps the server
  data one. Docs only.
- [11-28-2026] (18:20:00) PRO-97 live trace: opening the map with the reply's bools set calls none
  of the four getters, so the reader is still unknown (009, same time).
- [11-28-2026] (18:04:53) `isDefaultActivate` is seeded for the 209 bundles official 3.4 shares
  with 7.2 (017 and 079 entries of the same time). Official 3.4 reads it in one place,
  `registerGroupBundle`, as the new bundle's `is_activated`; nothing activates a bundle at login
  that no activity registered, and a held bundle keeps its saved state. `register` already does
  the same, so no code changed; test
  `a_default_activated_bundle_registers_active_with_no_activate_call` covers the `true` path
  (held active, `GroupLinkChangeNotify` says so, `activate` refused). In-game check under PLT-175,
  not run.
- [11-29-2026] (01:30:00) `docs/proto-v72-recovery-batch-11-29` (FEA-315), static analysis of the
  7.2 client:
  - `LLJPGFLHBBJ` is the number of the city's tribes at their max level a total reward row needs:
    the rows' state (0x14EBABA50) counts the city's tribes whose level has reached their max level
    and shows the row claimable at `LLJPGFLHBBJ` or more, taken once its id is in the taken list.
    The other row fields: `KODFINONKBK`, when set, makes the row show an entry of another table
    in place of its reward preview (row 6, 33507).
  - The claim and the info it reads are mapped (009, 11-29 entry): 5191 and 28423 on the page's
    opening, 26462 and 4144 for a claim. Nothing answers them yet; the Tasks box above holds the
    build, and the refusal retcodes stay server rules (079).
  - Not settled, live trace wanted: the unused `TribalReputation` fields. Their row class keeps
    `CADGKKNAGKF` at 0x30, `LBDENHFGIFO` at 0x70, `LMDHIMJPCMJ` at 0x7C, `HLJNNCJBMMA` at 0x98 and
    `OAOIJDKDCHM` at 0x9C; no reader was located statically. Trace: with a memory read watch on
    those five offsets of one tribe's row (the row the tribal page's constructor, 0x14AEC34E0,
    looks its tribe up to), open that tribe's page, its reward dialog, its chapter page and its
    hunter, donation and explore entrances, and log the code address of every read; the code
    that reads each value names it.
- [11-29-2026] (01:50:00) `feat/feature-exploration-city-total-reward` (FEA-315): the Natlan total
  reward is answered (tribal, "The total reward, built"). `CityTotalRewardRow` loads the 7.2 rows
  (optional), `TakenTotalRewards` holds the taken ids and saves as `TribesCompBin` field 2 (lock
  blessed). 5191 answers the city's tribe briefs and its taken ids; 26462 refuses an unknown row
  or one of another city (`FAIL`), a taken one (7207) and one the city's tribes at max level do
  not reach (7208), then pays the row's reward once under `CITY_REPUTATION_LEVEL`. Agent picks:
  the two retcodes, the check order and the reward reason (no 3.4 analogue); `079`'s entry keeps
  the server-only data that would replace them. In-game check under FEA-315, not run.
- [11-29-2026] (02:07:47) `feat/feature-exploration-city-total-reward` (FEA-315), review fixes:
  the 7.2 client's 4144 handler marks a row taken only on retcode 0 (009), so the claim's refusals
  keep echoing the id. 5191 keeps `FAIL` for a city with no tribe rows and 26462 runs no city open
  check (Natlan has no `ReputationCity` row); both recorded under "The total reward, built".
- [11-29-2026] (20:53:25) `fix/player-watcher-coop-monster-die` (FEA-151, ACC-294): official 3.4
  `onDailyRefresh` sends the daily notify at once with no scene check, and only the login's own
  refresh goes through `onLoginDailyRefresh`, which just clears the flag. The scene-entry marker
  held a live refresh (the `daily` command, a 4 am boundary) after a fresh login until the first
  scene entry; a spawn-time marker now swallows only the login's own refresh, and every other
  refresh sends at once. Test seen failing first; FEA-151's in-game check is unticked for a rerun.
- [11-29-2026] (12:00:00) `feat/feature-exploration-regional-play-config` (FEA-174, FEA-176,
  FEA-204, PLT-272, PLT-311): the live pack's `Server/ConfigRegionalPlay.json` (official 3.4's
  three plays) is read, and `regional_play` built as designed: scene 7 starts Michiae Matsuri and
  scene 6 the light stone, with their team ability groups, vars, ranges and
  `RegionalPlayInfoNotify`; 053's var calls and `SetDarkPressureLevel` follow them. The live
  pack's `Server/ConfigDeathZone.json` is official 3.4's, so the zone id equals polygon id
  recovery is closed and FEA-174 no longer rests on the stand-in. `Server/GamePlayDeathZoneConfig.json`
  (centres and radii) gets no reader: official 3.4's server never loads it. Agent pick: the dark
  pressure limit's slot (both hold 100). In-game checks under FEA-176, not run.
- [11-29-2026] (21:03:02) `feat/feature-exploration-regional-play-config` (FEA-176), review fixes
  against official 3.4: only a guest in another's world gets the var reset, the owner keeps its
  vars and saves them with the last play; a same-scene transfer leaves the held play alone and
  `LeftScene` (a transfer out) ends the plays; a non-team play's groups go on every avatar.
  In-game checks under FEA-176, not run.
- [11-29-2026] (21:45:47) `feat/feature-exploration-regional-play-config` (FEA-176), second
  review fixes: a `PlayerPhase::Leaving` hook ends the plays on a logout or going home with the
  disabled notify; groups change before the notifies, as official `enable` and `disable`; the
  save part keeps unknown var ids and fails on a duplicate, as official `fromBin`, and a leave
  with nothing held no longer marks it changed. In-game checks under FEA-176, not run.
- [11-30-2026] (05:13:31) On `feat/features-misc-gaps` (FEA-204): the light stone energy's lock and
  range come from the seam's `LightStoneLimit` read (Design, regional plays), built with 072's light
  stone. Tests written first: `the_light_stone_energy_is_locked_until_the_widget_is_slotted`,
  `the_light_stone_energy_is_clamped_to_the_slotted_limit`. In-game checks under FEA-204, not run.
- [11-30-2026] (07:37:13) Region search plays on `feat/activity-requests-rest` (FEA-173), designed under
  "`region_search`" and built test-first: the plays open and close through Endora's cond execs
  (the live pack's `Server/NewActivityCondExcelConfigData` holds both for activity 5020), searches
  start on their conds, fill from 053's two calls, wait for or pay their rewards, and draw their
  recycle groups; saved as `feature-exploration/region-search` and sent at burst rank 5200. Agent
  picks: the play keeps the activity id beside the schedule (for the reward limit type), and the
  intents act on the world owner only. Not built: the ability group and its timer, the finish
  event and conds. In-game checks under FEA-173, not run.
- [11-30-2026] (09:27:54) Region search review fixes on `feat/activity-requests-rest` (FEA-173),
  against official 3.4: a search reaching its total raises `RegionSearchFinished`, and
  `play_finished` and `search_finished` answer 062's `FINISH_REGION_SEARCH` and
  `FINISH_REGION_SEARCH_LOGIC`, which the 7.2 pack's Endora conds 5020003 and 5020008 use (the
  earlier "no 7.2 activity row uses them" was wrong); an open closes the play it replaces once it
  opened; a guest's opens and closes wait in `PendingChanges` (player scope) for its own world's
  login; a rewardless take finishes and answers -1 with no notify; login skips the groups of a
  play whose row is gone. Tests seen failing first. In-game checks under FEA-173, not run.
- [11-30-2026] (10:39:21) Region search follow-up on `fix/activity-cond-expiry` (FEA-173):
  `add_recycle_progress` keeps a region's progress when its row is gone and draws nothing, as
  official. Tests seen
  failing first. In-game checks under FEA-173, not run.
- [11-30-2026] `feat/proto-v72-gaps` (FEA-352, FEA-353, FEA-315, mapping only): 009 maps the
  difficulty pick (`HuntingV2SelectDifficultyReq` 26913, answered on 8205), the fight notifies
  (`HuntingV2StartNotify` 1078, `HuntingV2OngoingNotify` 25214, `HuntingV2SuccessNotify` 5171,
  `HuntingV2FailNotify` 20770 with its reason enum) and `HuntingV2OfferUpdateNotify` 23694; the
  donation info (`GetCityReputationDonationInfoReq` 5202, `Rsp` 20272) and the donation
  (`CityReputationDonateReq` 9391, `Rsp` 21715); and `TribalReputationInfo.total_accept_request_num`
  at 15. Nothing here handles or sends them yet; the features stay on their 079 entries. The info's
  member at 213 and the hunt info's 4 stay unmapped.
- [11-30-2026] `feat/feature-exploration-natlan-bounty-fights` (FEA-352, FEA-353), designed under
  "The fight, the reward and the weekly cap" and `natlan_donation`, built test-first: the
  difficulty pick starts the fight (start notify, the bundle's monster spawned by the seam at the
  region's center, the fail timer), the monster's death succeeds it and pays the tribe's reward
  for the difficulty, a give-up, the time limit, leaving the scene and a new week fail it, and the
  week's wins are capped and saved; the donation page draws the week's rows, a donation pays its
  cost for the tribe's reward, once per row and up to the week's limit, saved as the
  `feature-exploration/natlan-donation` part. Agent picks: `CADGKKNAGKF` and `OAOIJDKDCHM` read as
  the tribe's bounty and donation rewards (client recovery), `CONST_VALUE_CITY_REPUTATION_PARAM_V2`
  slot 1 as the bounty cap and slot 0 as the donations per week, the spawn point, a fail dropping
  the taken bounty as 3.4's, the offer update after a win only, the uniform draw, the retcode for
  a second pick. The reasons 1189 and 1182 are sent by number until the base enum carries them.
  Not built: the fail on leaving the region or an avatar's death, the ongoing notify, the
  donation info's request count and uint32 at 11. In-game checks under FEA-352 and FEA-353, not
  run.
- [11-30-2026] `feat/feature-exploration-natlan-bounty-fights`, review fixes: the bounty monster's
  level is lifted at the owner's world level and capped at the top monster curve, as a group
  monster's; the daily refresh that crosses a week fails a running fight at once; the donation
  page lists the city's first row every week and draws the rest from its other rows; a pack
  without `CONST_VALUE_CITY_REPUTATION_PARAM_V2` falls back to 3.4's bounty cap (else none) and
  lists every donation row, with a warning. A main scene check on the pick is not built: 3.4's
  take checks only the own world (under "The fight, the reward and the weekly cap").
- [11-30-2026] (16:29:49) `feat/client-recovery-protocol-readers` (FEA-315), static reading of the
  7.2 client: of the unused `TribalReputation` fields, `HLJNNCJBMMA` (0x98) is a map key: the map's
  mark builder finds a tribe's row by a mark's two ids, the second matched against that column,
  so the client reads it on its own and the server needs nothing. No reader of `CADGKKNAGKF`
  (0x30, a list of ids) or `OAOIJDKDCHM` (0x9C) was found among the table's lookups and the
  classes that hold a row; their meaning stays a recovery item.
- [12-01-2026] `fix/feature-exploration-offering-limit-type`: offering level rewards take the open
  state row's item limit type instead of none (official `takeLevelReward` and the auto reward in
  `playerOffering`). Every offering reward with a `Server/RewardOutputControl` row has its
  offering's type as `sourceType`, so none is refused. The four post-3.4 names have no known code
  and stay none (client recovery: the 7.2 client's `ItemLimitType` values); their rewards carry no
  output control row, so nothing they would be checked against changes.
- [12-01-2026] `feat/world-scene-waypoint-unlock-reward` (FEA-370): unlocking a waypoint grants
  its `TransPointRewardConfigData` reward, else its domain entrance's `rewardDataId`, as official
  `Scene::onTransferPointUnlocked` (under `explore`). Resources load the table as
  `SceneTables::trans_point_rewards` (optional, unknown columns ignored) and the entrance's
  `rewardDataId`; types gain official 3.4's limit codes 5 and 6 for the two sources. The row's
  group event and area unlock list are left for later. In-game checks under FEA-370, not run.
- [12-01-2026] `feat/feature-exploration-unlock-point-groups` (FEA-370): the rest of official
  `Scene::onTransferPointUnlocked`: a waypoint's `TransPointRewardConfigData` row raises
  `EVENT_UNLOCK_TRANS_POINT` to each of its loaded groups and unlocks its areas, also when its
  reward is 0 (under `explore`). The 7.2 `groupIdVec` column is the area list, as official 3.4
  data shows; the group list is an agent pick. In-game check under FEA-370, not run.
- [12-01-2026] `feat/feature-exploration-newer-regional-plays` (FEA-176): 017 reads 7.2's
  `DirtyWater` and `MoonFatigue` plays and their vars `DirtyWaterErosion` (4100) and
  `MoonFatigueValue` (6700), the ids of the 7.0 and 7.1 clients' play and var type enums (7.2's
  not read); unknown names still fail the load. `set_var` and `add_var` store and sync them like
  the others, capped as designed under "`regional_play`: scene plays and their vars"; the 7.2
  pack's abilities add to both through `AddRegionalPlayVarValue`. Nothing starts either play yet
  (079). Tests written first and seen failing on `todo!()` stubs. In-game checks under FEA-176,
  not run.
- [12-01-2026] (22:51:29) On `feat/world-ability-regional-play-vars` (FEA-204): the item use
  `ITEM_USE_ADD_REGIONAL_PLAY_VAR` as official 3.4's `internalUseItem` (claimed op, run on
  `ItemUsed`, amount times the count through `add_var`; under two params, an unknown var or an
  unparsed amount only logs); player-core runs the op on gain, so the light stone energy item
  101713 is used, never stored, also when picked up as a trifle. 045's two var actions reach
  `set_var` and `add_var` through world-ability's `RegionalPlayVarHooks`. Tests: feature-exploration
  `a_gained_light_stone_energy_item_adds_its_amount_times_the_count`,
  `a_negative_item_amount_takes_off_the_var`,
  `an_item_naming_a_newer_var_or_no_amount_changes_nothing`,
  `a_non_finite_item_amount_names_no_change`; player-core
  `a_regional_play_var_material_is_used_on_gain_and_never_stored`; game
  `a_picked_regional_play_var_item_is_used_once_by_the_grant_and_never_stored`; resources
  `a_var_is_found_by_its_official_name_and_a_newer_name_is_none`, each seen failing first.
  In-game checks under FEA-204, not run.
- [12-02-2026] `feat/feature-exploration-newer-regional-plays` (FEA-176, FEA-204), after 045's var
  actions and the var item use: `DirtyWaterErosion` and `MoonFatigueValue` now name a var, so the
  actions and the item use reach `set_var` and `add_var` with them and are refused (`NoPlay`)
  while their play is not held; only an unknown name changes nothing. Tests: feature-exploration
  `an_item_naming_an_unknown_var_or_no_amount_changes_nothing`,
  `a_newer_var_item_adds_only_while_its_play_is_held`; world-ability
  `a_var_type_newer_than_3_4_reaches_the_hooks`, `an_unknown_var_type_changes_nothing`; resources
  `a_var_is_found_by_its_name_and_an_unknown_name_is_none`. The `MoonFatigue` check
  under FEA-176 now takes two gadgets, each adding 60 once.
- [12-02-2026] `feat/resources-fish-drop-bonus-schedule` (FEA-318): a caught fish whose row lists
  no drop id pays its optional `Server/FishDrop.json` row (018) as its drops, after the reward and
  before the pool's drop, as official `tryGrantFishReward` grants the fish's `dropIdList`: each line
  drops on its `catches` of the row's `catches`, `min` to `max` of the item, cut by the output
  limits and checked loosely like a rolled drop, and listed in `drop_item_list`. The loader fails a
  row for a fish with no fish row, a repeated fish, or a line outside its row's catches or with a
  count range starting at 0 or reversed. Official 3.4 gives no 3.4 fish a drop, so the pack keeps
  rows only for the fish newer than 3.4 (079 "Fish catch drops"). In-game check under FEA-318, not
  run.
- [12-02-2026] `feat/resources-fish-drop-bonus-schedule` (FEA-318), review fixes: the load now
  fails a `Server/FishDrop.json` row for a 3.4 fish (official 3.4's empty `dropIdList` stands),
  a line naming an unknown item, and a line whose item a pool stocking the fish can drop, which a
  catch would pay twice (`check_fish_drop_items`, once the drop and item areas load). Tests seen
  failing first; the in-game check now stocks a newer fish in pool 1002 by a pack edit.
- [12-02-2026] `feat/feature-exploration-pari-search` (FEA-173): pari search, as designed under
  "`pari`". Official 3.4 has no pari search (it came with 3.6's Gift of Amrita), so its rules follow
  the one-off gather point detector, each an agent pick: the search opens once `openHintGadgetLimit`
  hint gadgets are got, hints near the nearest one not got (centre within `hintPositionOffset`),
  sends a held hint again until its gadget is got, then sends the finish notify; the finish reward
  pays once every hint group has hint gadgets and all are got, and a got one is kept past its
  respawn (`OfferingBin` 8). Resources read `OfferingPariExcelConfigData` (`offering_paris`),
  world-group reads every dead gadget of a group (`dead_gadgets`), types name retcodes 7085 to 7089,
  and the offering save keeps the finish reward flag (`OfferingBin` 7). Left: offering 6's hint
  groups lack most hint gadgets and most hint groups are in no block (079 "Pari search hint
  gadgets") and `OfferingPariDetailData`'s uint32 at 13 is unset (client recovery). In-game checks
  under FEA-173, not run.
- [12-02-2026] On `fix/proto-v72-capture-abyss-pari` (FEA-173): the pari search command ids
  hold (009 12-02); the hint notify's 4 is `map_layer_id` (left 0) and `OfferingPariDetailData`'s
  uint32 at 13 has no direct caller found, so it stays unset.
- [12-02-2026] `feat/feature-blossom-refresh-rule` (FEA-128): the blossom day offset is settled
  (079 "Blossom day offset"). Official 3.4 reads one `getTimeOffsetSec` for the blossom section day
  and the player's daily refresh, and the first 60 s check after the 04:00 reset (official
  `Player::onTimer`) moves the camps of a `"04:00:00"` refresh, pushing `BlossomBriefInfoNotify`
  without a relog, while a `"06:00:00"` refresh keeps its camps past it: the build already did
  both, so only the lapse test is new (`past_refresh_time`, pulled out of `repair`, seen failing
  first). In-game check under FEA-128, not run.
- [12-02-2026] `feat/proto-v72-batch-r93` (FEA-173), static analysis of the 7.2 client (009
  12-02 r93). The Amrita Pool page shows Reveal (`btnRadar`) while offering 6 is below its max
  level and its `OfferingPariDetailData` uint32 at 13 (`JDCCOJLEIBP`) is at least the pari row's
  threshold column, read as `openHintGadgetLimit` (30), the only count column of the row; the
  Si Long page (offering 8) compares the same field with its own thresholds, not settled. So 13 is
  the hint gadgets got: `offering::client_data` now sends the kept count (`pari_got`), refreshed by
  each `OfferingInteractRsp`, the login notify and `PlayerOfferingRsp`. The hint notify's uint32 at
  11 is the hint mark's `GeneralMarkData.subAreaID`; mapped as `sub_area_id` and left 0, as no
  reader of it was found. Test `a_pari_offering_counts_its_kept_hint_gadgets`, seen failing first.
  In-game checks under FEA-173, not run.
- [12-02-2026] `feat/proto-v72-batch-r93` (FEA-173), review fixes: 13 now counts the points got
  as the search does (`got_count`: a script point dead or kept), over the seam's script read
  installed as `PariPointsRead`, so a kept point no longer in the script stops counting and a
  point dead before it was kept starts. Official sends `PlayerOfferingDataNotify` only from
  `notifyAllData` at login, so a point got mid-session still pushes nothing (an agent pick, under
  `pari`). The Si Long check's client recovery line is back. Test
  `a_pari_offering_counts_its_hint_gadgets_as_the_search_does`, seen failing first. In-game checks
  under FEA-173, not run.
- [12-02-2026] (18:48:00) `ExplorationTables::death_region_levels` loads
  `DeathRegionLevelExcelConfigData` from its 7.2 keys (FEA-398, `feat/world-home-play-table-readers`).
  Nothing reads it yet: official `getDeathZoneErosionConfig` belongs to the death zone play,
  still not built (FEA-176). No in-game check until the play exists.
- [12-02-2026] `feat/feature-exploration-death-zone-play` (FEA-176, FEA-398): the death zone play
  (`death_zone_play`) starts in a zone the owner holds open, ticks each second on the seam's
  polygon check (base and extra erosion, `RegionalPlayInfoNotify`, `SGV_DeathZone_ErosionLevel`
  on the team) and ends on a polygon change outside once its extra wore off. `regional_play`
  gains `enable`, `disable`, `store_var` and `send_info` for it. Tests written first and seen
  failing on `todo!()` stubs. In-game checks under FEA-176 and FEA-398, not run.
- [12-02-2026] Same branch, after review: the play ends on the tick its extra wears off outside
  (official `setVarValue` then `checkCanDestory`), not only on a polygon change; it resumes on
  entering a world or room scene with extra erosion left (`tryResumeDeathZone`); a team revive
  zeroes the extra (`onRebornTeam`, `isCanBeResetAfterRespawn`); a tick stores the extra only
  when it changed; `PlayerDeathZoneNotify` goes before the play runs; leaving the scene drops the
  outside marker. Tests written first and seen failing on `todo!()` stubs.
- [12-02-2026] Same branch, final review: `resume` reads the zone at the entry position, so an
  entry inside an open zone resumes in region as official; on a pack without level 0's erosion
  row a held play ends outside and leftover extra no longer resumes it on every entry. Tests
  written first and seen failing.
- [12-03-2026] Same branch, second review: a scene entry checks the zone at once
  (`onEnterScene`'s `updatePolygon`), sending `PlayerDeathZoneNotify` and running
  `on_change_polygon` on a change before the resume; the test zone sits at level 3 (base 40), so
  a start or resume that skips the base fails. Tests written first and seen failing.
- [12-02-2026] (23:51:45) `feat/feature-exploration-blossom-city-conds` (FEA-129): the activity
  and `UNLOCK_ANY_AREA_IN_CITY` conds were already built (the "Not built" line was stale, now
  rewritten under `blossom`). New: an area unlock reruns the blossom refresh at once, so a city's
  daily blossoms show without waiting for the 60 s check. Test
  `unlocking_a_city_area_places_its_city_area_refresh_at_once`, seen failing first. Cities 5 to 8
  stay without blossoms, as 7.2's `BlossomOpen` lacks their rows. In-game check under FEA-129,
  not run.
- [12-03-2026] `feat/feature-exploration-regional-play-timers` (FEA-176, FEA-204, WLD-423): the
  plays report their status (`RegionalPlayStatusChangeEvent`) and the last play type to 039's
  area play; the 1 s timer notifies every held play and runs Michiae Matsuri's dark pressure and
  crystal steps; the team SGVs (`PlaySgvNames`, the play status SGV, Michiae's three, the light
  stone's two) and the offering level and post enter observers. Built on two agent picks: the
  split of the six Michiae params (0 to 2 dark pressure, 3 to 5 crystal) and slot 1 of the dark
  pressure max pair for the total. The regional play and Michiae tests were written first and
  seen failing on `todo!()` stubs; the resources tests for the new fields were written with them.
  In-game checks under FEA-176 and FEA-204, not run.
- [12-03-2026] (08:32:09) Review fix: a death zone resumed outside its region reports its status
  once, as `resume` marks the player outside before `enable`; before, the following notify saw a
  side flip and reported it again. Test updated and seen failing first.
- [12-03-2026] `feat/feature-exploration-region-search-ability` (FEA-173): the region search
  play's `abilityGroup`, copied from official `refreshAbilityGroup` and `checkAbilityGroup`. Each
  player of the owner's world holding the water sprite in its quick-use slot, in a world scene,
  within a started search region's `regionRadius` (on the plane) takes the group; every other
  player drops it. The check runs on a one-shot 3 s timer restarted at login and on each open
  while a play is not finished, and on a region change; a closed play's group comes off every
  player. 017's rows gain the ability group and the region center and radius; feature-widget
  gains `is_water_sprite`. Tests written first and seen failing on `todo!()` stubs. In-game check
  under FEA-173, not run.
- [12-03-2026] `docs/protocol-client-field-recovery-12-03`, static reading of the 7.2
  client (FEA-315, FEA-352, FEA-353):
  - `TribalReputation` (row class at 0x30 to 0x9C): the bounty difficulty page (0x1513DB690)
    looks its tribe up and reads `CADGKKNAGKF[i]` for the page's row `i` (easy, medium, hard) as
    a `Reward` id, showing its first two items; the donation dialog (0x155B4ADC0) and its list
    rows (0x1568DBCF0) read `OAOIJDKDCHM` as a `Reward` id and show its count of the tribe's exp
    item. Both readings were built as agent picks and are now the client's. `LMDHIMJPCMJ` is the
    tribe's `TribalQuestChapterGroup` id, by which the chapter page finds its tribe (0x14DA7B1F0,
    0x1520ED2E0); `LBDENHFGIFO` is a `RewardPreview` id the hunting dialog shows (0x14B537F2C);
    `HLJNNCJBMMA` is the map mark key (11-30). The server needs none of the three. No 7.2 client
    reader of `AAJDGNCEFMG` (the tribe's `_02` open state) was found among the sites that
    read the tribe table, so it cannot be obtained from the client.
  - `OPEN_STATE_TRIBAL_REPUTATION_FINISH_NUM` (cond 7): the client's open state readers
    (0x1518C08B0 checks conds 1 to 3, 0x150AB9930 describes 0 to 2, 0x14D76C640 lists 1 to 3)
    never evaluate cond 7. Cannot be obtained (7.2 behaviour); the design's reading stands.
  - `ReputationLevel`'s `LBPGCPBMBBK` (0x20) and `OOHICIKJAHN` (0x30): the table's only accessors
    are its getters (0x14A711390, 0x14A711520), and none of their callers reads either column; the
    request page's limit comes from const value 5011 slot 7 (0x14FA44740, 3 when absent). Cannot be
    obtained (7.2 behaviour).
  - `RoutineType`'s `AGOEELJPFGM` (0x20) and `JBCBBJKPJNC` (0x28): the routine page formats
    `finished_num` with `AGOEELJPFGM` (0x154426840); the finish tip, sent while `finished_num` is
    below `JBCBBJKPJNC`, formats it with that one (0x14E520AC0). Which is `refreshNum` sits in the
    textmap strings, not in code, so it cannot be obtained statically.
  - No code changed: the resource comments on the two reward columns now name the client as the
    source. The in-game checks lose their client recovery lines; none run.
- [12-03-2026] (04:50:00) Client recovery on `feat/protocol-client-recovery-batch-12-03` (FEA-141, FEA-152): the 7.2
  `ItemLimitType` enum keeps every 3.4 code and gives the four offering limits 4400, 3602, 6506
  and 7012; types gains them and the offering open state rows read them, so offerings 6, 8, 16
  and 19 pay their level rewards under them. Test seen failing first. The Enemies page never
  reads `next_boss_chest_refresh_time`'s field back, so it stays unsent (7.2 behaviour).
- [12-03-2026] `fix/feature-natlan-official-values` (FEA-352, FEA-353): the official values
  settle most of the built guesses. The bounty week's cap of 3, the 600 s fail time, the hard
  bounty's reward (the tribe's `CADGKKNAGKF[2]`: 240 of its exp item and 3 of 105002), the
  donation limit of 3 and the donation reward (`OAOIJDKDCHM`: 160 and 2) all match what was
  built, so no value changed. The donation page's rows are drawn from all of the city's rows with
  none fixed, so the fixed first row is gone; test seen failing first. Still open
  (`079#natlan-bounty-fights-and-rewards`, `079#natlan-donation-rules`): the draw's weights and
  which `CONST_VALUE_CITY_REPUTATION_PARAM_V2` slot holds which count (both hold 3).
- [12-03-2026] On `feat/game-console-gcg-deck`: `explore::set_points_by_gm` behind 034's admin
  `areaexplore` (ACC-312), so an offering gated on an area's exploration percent can be tested
  without exploring. Tests `a_percent_is_rounded_up_to_whole_points_of_the_total`,
  `a_gm_set_overwrites_the_points_of_an_area_in_the_current_scene_only`, seen failing on
  `todo!()` stubs first. In-game check under ACC-312, not run.
- [12-03-2026] On `fix/game-dungeon-start-and-wavebinder`: the post-3.4 offering level explore
  gate (in-game fail B-32 took offering 10 from 0 to 4 at 10%). `OfferingLevelRow` reads
  `explore_area_list` and `explore_percent_list`; `offer_continuous` stops below a gated level and
  refuses a gated first one with `OFFERING_LEVEL_LIMIT` (agent pick, no 7.2 retcode names the
  gate). Tests `a_continuous_offering_stops_below_a_levels_explore_percent`,
  `a_continuous_offering_whose_next_level_is_unexplored_is_refused`, seen failing on a `todo!()`
  stub first. FEA-143's check reworded to offer at 10% then 30%, not run.
- [12-04-2026] (02:47:15) On `fix/game-sorush-and-airflow` (D-20, FEA-124), from the 7.2 pack, no
  code change: gadget 70220011 (`SceneObj_Amber_WindAmber`) is the wind amber, not the wind
  itself. Its ability keeps a modifier that any hit of 1 damage removes; on removal the client
  creates gadget 70270003 (`WindAmberField`, excel type `AirflowField`) on the spot and the amber
  kills itself. An unbroken amber shows no column and lifts nothing, as D-20 saw. FEA-124's check
  now breaks the amber first.
- [12-04-2026] (05:00:00) FEA-173, static read of the 7.2 client (009 12-04): the Si Long page has
  no Reveal threshold of its own. It hides its enlighten button once `OfferingPariDetailData` 13
  reaches offering 8's level cap times the next level's cost (50 in the 7.2.0 pack), above the
  pari row's 40, so the kept count the server sends never hides it. No change.
- [12-05-2026] (B-60, `fix/player-core-virtual-shop-currencies`): `GetCityReputationInfoReq` for
  city 6 answered -1, as official 3.4's handler does for a city with no record; Natlan has tribes
  and no `ReputationCity` row. The 7.2 client sends it for the player's current city when the
  reputation page opens (`DNLMFKCMIND`, 0x14EBA0170), shows the retcode on a refusal, and on
  success reads the info and its page infos. A city with tribe rows and no city row now answers
  retcode 0 with every page info present and closed (agent pick; what official fills for city 6 is
  not recovered, `079#tribal-reputation-refusals-and-info-extras`). A closed tribe now stores its
  exp without `TribalReputationExpNotify`, as a closed city holds its level-up notify. Tests
  `a_tribe_city_answers_its_info_with_every_page_closed`,
  `a_closed_tribe_keeps_its_exp_but_sends_no_exp_notify`. In-game checks under FEA-169, FEA-315
  and PRO-97, not run.
- [12-05-2026] (10:09:50) On `fix/world-scene7-pressure-hud` (FEA-176, lane B21's first scene 7
  entry), no code change. The notify at the second waypoint is official: its group's
  `SetDarkPressureLevel` sends one (base 15 at level 1), and the 1 s timer sends one each second.
  The 10 s without one were the client's pause (`PlayerSetPauseReq` with `is_paused` right after
  the entry, cleared on leaving), which stops the game clock timer as official's `PlayerTimer`.
  The missing crystal meter is gadget 220049's, not the HUD's (design above), and the tip's empty
  text is client-side. FEA-176's first and third checks reworded; not run.
- [12-30-2026] (02:40:00) Nefer's intelligence shop (FEA-431), read off the 7.3 client and its data.
  - The purchase: (C) `IntelligenceBuyGoodsReq` is 21045 with the goods at 5. Its one sender (0xA639D50) is the
    exchange button of the shop page, on `MonoInLevelClueShopPage`. The reply is 24063 with its
    retcode at 10: its handler (0xEE95D50) raises the one event that page answers with "exchanged".
  - `IntelligenceScanInfo`: (C) the page's "{0}/{1}" line (0xA6399B0) shows 8, then 4, so 8 is
    `current_scans` and 4 `max_scans`. An NPC can be scanned while 8 is below 4 (0x78F5AB0) and never
    again once its id is listed. The page drops the refresh line once the list is as long as
    `NPCIntelligenceExcelConfigData`, so the list is kept for good.
  - Rules by `IntelligenceConstExcelConfigData`: 6 scans per refresh, item 121330, avatars 10000122 and
    10000124. (I) The refresh is weekly (079), and a scan needs its avatar on the team. A purchase with too few
    Recorded Intel answers `ITEM_COUNT_NOT_ENOUGH`, a scan whose reward doesn't fit the bag's own code, and
    every other refusal `FAIL`, as no client text names a retcode of the shop.
  - The sixth piece is sold, but its main 76117 has to stay without an accept row: 7611703 waits for
    `Q7611703`, which falls to group 133607366 (7611702 registers it, 7611703 takes it away), and the
    pack has no script of it (079 "Server group, block and scene Lua"). Started, it would lend and
    take back avatar 164 for ever.
  - Not built: the 7.2 purchase (no 7.2 id) and the 7.2 names of `max_scans` and `current_scans`, so a 7.2
    client can't scan.
