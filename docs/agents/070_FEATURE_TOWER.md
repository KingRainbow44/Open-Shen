# Human - Tower

"World / player / features"

"In the host's world task"

"Pure logic, outbox + events"

"Own schema, modelled on official"

"Own resource pack repo"

"World first"

---

# Agent - Tower

## Scope

Builds `crates/open-shen-feature-tower`, the player side of the Spiral Abyss: which schedule is
current and when it changes, floor and level records, stars, best records per schedule, floor star
rewards and first-clear rewards, team setup validation, the monthly reset, the record handbook, and
the hand-off of a level entry to the world.

Left to other plans: the tower floor runtime (dungeon scene, the two halves, the challenge timer,
live star conditions, the mid-level team change, settle) is 050_WORLD_DUNGEON; the crossing glue
(route of `DungeonSettled`, the `TowerEnterLevelReq` answer, putting the mirror avatar values on
the real avatars) is 032_GAME_SEAM; reward granting is player-core (055); teams outside the tower
are 057. The mirror avatars' HP and energy are kept here as state (below), not as 050 entities.

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE: as in every leaf (`Plugin`, `Registrar`, `HandlerCtx`,
  `Outbox`, `SignalQueue`, `emit`, `request`, `WallClock`, `Timers`, `PersistEntry`).
- 017_RESOURCES_TABLES: adds rows to the existing `Area::Tower` and `reward::items`.
- 032_GAME_SEAM: feature-tower is named there as `on_dungeon_settled`; this plan fixes its
  signature (below) and adds one intent row.
- 003_TYPES: `Guid`, `AvatarId`, `DungeonId`, `RewardId`, `UnixMillis`, `Retcode` (constants
  spelled as the generated proto names, `Retcode::NOT_IN_TOWER_LEVEL`), `ItemCount`.
- 054_PLAYER_BASIC: `basic::is_open(&World, Entity, OpenStateId) -> bool`,
  `PlayerEventKind::OpenStateChanged { id, value }`, `DailyRules { reset_hour,
  timezone }` for the schedule boundaries.
- 055_PLAYER_ITEM: `item::grant(&mut World, Entity, &[ItemCount], ActionReason) -> GrantReport`
  with `ActionReason::{TOWER_FIRST_PASS_REWARD, TOWER_FLOOR_STAR_REWARD}`.
- 056_PLAYER_AVATAR: `avatar::by_guid(&World, Entity, Guid) -> Option<Entity>`,
  `avatar::is_trial(&World, Entity) -> bool`.
- 058, 059 player-quest: `player_quest::trigger(&mut World, Entity, QuestTrigger::TowerLevel
  { floor, level })` for `FINISH_TOWER_LEVEL`.
- 061_WATCHER: `player_watcher::report(&mut World, Entity, WatcherTriggerType, param, delta)`.
- 050_WORLD_DUNGEON (through 032): `tower::outcome(&World, Entity) -> Option<TowerOutcome {
  uid, attempt, finished_conds }>`, which 032 maps into this crate's `TowerSettle`;
  `world_dungeon::tower::enter_level(&mut World, Entity, TowerLevelPlan)
  -> Result<Entity, DungeonError>`, built by 032 from `EnterTowerLevel`;
  `world_dungeon::tower::surrender` and `add_buff`; 050's event
  `TowerEnterFailed { uid, attempt, live }`, which an `Err` from `enter_level` also emits;
  `TowerLevelStarCondNotify` and `TowerMiddleLevelChangeTeamNotify` are sent by 050.

Crate dependencies: `open-shen-ecs`, `open-shen-player-core`, `open-shen-player-quest`,
`open-shen-player-watcher`, `open-shen-resources`, `open-shen-types`, `open-shen-proto`.

## Design

### Module layout

```
crates/open-shen-feature-tower/
  proto/save.proto  TowerCompBin
  src/lib.rs        PLUGIN, TowerError
  src/schedule.rs   current, next_change, open floors (pure over tables)
  src/record.rs     TowerRecords: floors, levels, stars, monthly summaries
  src/mirror.rs     AvatarState, OverworldAvatars: mirror avatars as state
  src/progress.rs   TowerProgress: chosen teams, current level, buffs, mirror values
  src/team.rs       team validation (pure)
  src/reward.rs     floor star and first-pass reward ids (pure)
  src/settle.rs     on_dungeon_settled, TowerSettle
  src/skip.rs       a period's first visit: the floor skip and the commemorative reward
  src/handlers.rs   the tower requests
  src/persist.rs    PersistEntry and save/load
```

### Ids and components

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TowerScheduleId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TowerFloorId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TowerBuffId(pub u32);

/// Bit i set means star condition i + 1 of that level was met; 0b111 is three stars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StarMask(pub u8);

#[derive(Component, Debug, Default)]
pub struct TowerRecords {
    pub schedule: Option<TowerScheduleId>,
    pub floors: BTreeMap<TowerFloorId, FloorRecord>,
    pub summaries: BTreeMap<TowerScheduleId, MonthlySummary>,   // 24 finished, lowest id dropped
    pub first_interact_done: bool,
    pub daily_offers: DailyOffers,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DailyOffers {
    pub levels: BTreeMap<u32, Vec<TowerBuffId>>,  // level id -> offers rolled today
    pub cleared: UnixMillis,                      // official last_daily_reward_time
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FloorRecord {
    pub levels: BTreeMap<u32, StarMask>,     // level index 1..=3 -> best stars
    pub star_reward_progress: u32,           // 0 to 3: index of the highest chest claimed
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonthlySummary {
    pub best_floor_index: u32,
    pub best_level_index: u32,
    pub total_stars: u32,
    pub combat: FightSummary,                // most used, most kills, highest hit, ...
}

#[derive(Component, Debug, Default)]
pub struct TowerProgress {
    pub floor: Option<TowerFloorId>,
    pub level_index: u32,                     // next level to fight, 1..=3
    pub teams: Vec<Vec<Guid>>,                // one per half, from TowerTeamSelectReq
    pub buffs: Vec<TowerBuffId>,
    pub state: RunState,
    pub reset_pending: bool,                  // a rollover found the run inside a level
    pub mirror: BTreeMap<Guid, AvatarState>,  // official mirror_avatar_prop_map
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunState { #[default] Idle, TeamsChosen, InLevel }
```

`TowerRecords` mirrors the official floor and monthly maps; `TowerProgress` mirrors
`cur_level_record` (named so it does not collide with 050's runtime `TowerRun`). The official
daily reward fields `daily_floor_index` and `daily_level_index` belong to a removed corridor
reward and are not modelled (agent); `last_daily_reward_time` also stamps the daily offers clear
and is kept as `DailyOffers::cleared`.

### Mirror avatars (`mirror.rs`)

Official 3.4 copies the chosen teams into `MirrorAvatar`s at team select
(`PlayerAvatarComp::addMirrorAvatars`), each alive with full HP and energy
(`MirrorAvatar::initByAvatar`). The copies' current props are saved when the run starts and after
each passed level but the last (`internalUpdateCurLevelRecord`); every entry, a retry included,
puts them back and revives an avatar at or above 0.01 HP or kills one below
(`resetCurLevelMirrorAvatarBeforeEnterLevel`, `resetMirrorAvatarCurProp`). The real avatars are
never touched. Built as state on the real avatars instead of new entities (agent):

```rust
/// HP and energy as fractions of their max; a dead avatar holds HP 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AvatarState { pub hp: f32, pub energy: f32 }
impl AvatarState {
    pub const FULL: Self;                      // official initByAvatar
    pub fn read(cur_hp: f32, max_hp: f32, alive: bool, energy: Option<(f32, f32)>) -> Self;
    pub fn alive_at(self, max_hp: f32) -> bool;   // at or above 0.01 HP
    pub fn energy_at(self, max_energy: f32) -> f32;
}
/// Saved: the real avatars' own values while a tower level holds them.
#[derive(Component, Default)]
pub struct OverworldAvatars(pub BTreeMap<Guid, AvatarState>);
impl OverworldAvatars {
    pub fn keep(&mut self, read: BTreeMap<Guid, AvatarState>);   // an avatar's first values
    pub fn take(&mut self) -> BTreeMap<Guid, AvatarState>;
}
pub fn level_start(run: &TowerProgress) -> Vec<(Guid, AvatarState)>;
```

- `TowerProgress.mirror` holds each team avatar's values at the start of the next level; an avatar
  missing from it starts `FULL`, so a team select (a new run) starts every avatar full. A pass on
  a level before the last stores `TowerSettle.avatars`, the team's values 032 read at settle; a
  fail or cancel keeps it, so a retry starts from the level's start values. Every reset of the
  run drops it.
- `EnterTowerLevel.avatars` is `level_start`: every team avatar with its stored or full values.
- 032, once 050's entry succeeded: the team's values, read before the entry, go into
  `OverworldAvatars` for each avatar not kept yet (the next level, a retry or the next floor's
  new team from inside a level read the run's values off the kept ones, which stay); then each
  team avatar takes its level start values, energy first, then its HP, a
  revive at that HP (`revive` with `ReviveHp::Ratio` and `HpReason::AddRevive`, as the dungeon
  revive) or a death (`set_life_state`), as official.
- 032 puts the kept values back the same way and clears them on `DungeonLeft`, on
  `PlayerPhase::Leaving` (a logout inside a level) and on any arrival outside a tower level (a
  crash saved the level's values; the next login's arrival restores them). So the real avatars
  hold the run's values only inside a tower level (agent: the overworld never sees them, closest
  to official leaving the real avatars alone).
- Picks (agent): the values are fractions, not official's absolute props, so a blessing that
  changes max HP does not skew them; of official's current props only HP and energy are kept.

### Schedule (`schedule.rs`)

```rust
pub struct CurrentSchedule<'a> {
    pub row: &'a TowerScheduleRow,
    pub start: UnixMillis,                         // first detail's open time, or the override's
    pub close: UnixMillis,                         // closeTime, or the override's end
    pub floors: Vec<(TowerFloorId, UnixMillis)>,   // every floor and the open time of its detail
    pub open_floors: usize,                        // how many of `floors` are open at `now`
}

pub fn current(tables: &TowerTables, rules: DailyRules, now: UnixMillis)
    -> Option<CurrentSchedule<'_>>;                // reads `tables.overrides` itself
pub fn next_change(tables: &TowerTables, rules: DailyRules, now: UnixMillis)
    -> Option<UnixMillis>;                         // the close, or the next excel or override start
pub fn check_floor_enterable(records: &TowerRecords, sched: Option<&CurrentSchedule>,
    entrance: &[TowerFloorId], tables: &TowerTables, floor_index: u32, tower_open: bool)
    -> Result<(), Retcode>;
pub fn is_finished_entrance_floor(records: &TowerRecords, entrance: &[TowerFloorId]) -> bool;
```

- The 7.2 `TowerScheduleExcelConfigData` carries real windows (`schedules[].openTime`,
  `closeTime`, local time strings). `current` picks the row whose first open time is at or before
  `now` and whose close time is after it, the highest `scheduleId` winning an overlap. Floors are
  the `floorList`s of every detail; the ones of the details already open count as open.
- The strings carry no zone; 054's `DailyRules::timezone` turns them into instants, so
  the tower rolls over on the same day boundary as every daily reset. Parsing into zone-less
  times happens once at load in 017's row; the zone is applied per call.
- The optional overlay `Server/TowerScheduleOverride.json` lets an operator pin one schedule id
  with its own window, for a server that wants an older rotation (agent):
  `[{ "id": 1, "scheduleId": 112, "start": "2026-11-16T04:00:00Z", "end": "2026-12-16T04:00:00Z" }]`.
  It replaces 018's planned `TowerSchedule` overlay, which this design does not need.
- `check_floor_enterable` ports the official `PlayerTowerComp::checkFloorEnterable`. Floors are
  addressed by `floorIndex` in entrance-then-schedule order (1 to 8 the permanent corridor
  `entranceFloorId`, 9 to 12 the schedule's floors). In order:
  1. A floor that already has a record is enterable.
  2. `open::TOWER` closed: `OPEN_STATE_NOT_OPEN`. No current schedule: `TOWER_NOT_OPEN`.
  3. `floor_index` above the last index whose schedule detail is open at `now` (the official
     `findLastFloorIndexByTimestamp`), or no such index: `TOWER_FLOOR_NOT_OPEN`. No floor row at
     that index: `NOT_FOUND_CONFIG`.
  4. Index 1 is enterable.
  5. The previous index's floor must have a record holding every level of its level group
     (`TOWER_PREV_FLOOR_NOT_FINISH`), and its total stars must reach the previous floor's own
     `unlockStarCount` (`TOWER_STAR_NOT_ENOUGH`); 6 on every 7.2 floor row.

  Every step uses this rule, the corridor-to-spire step (last entrance floor to the first
  schedule floor) included: floor 9 needs every level of floor 8 passed and its six stars, so six
  stars from two chambers do not open it. No AstaPS special case (human ruling).
- `is_finished_entrance_floor` (`TowerAllDataRsp.is_finished_entrance_floor` and the brief and
  record notifies): the highest floor index with a record is above the last entrance index, as
  the official `isFinishEntranceFloor`.

### Monthly reset (`record.rs`)

```rust
pub fn refresh_schedule(records: &mut TowerRecords, run: &mut TowerProgress,
    current: Option<TowerScheduleId>, entrance: &[TowerFloorId]) -> ScheduleChange;
/// Resets a run a rollover found inside a level, once it is out of it; true when it did.
pub fn reset_stale_run(run: &mut TowerProgress) -> bool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleChange { Unchanged, Started(TowerScheduleId), Ended(TowerScheduleId) }
```

Runs on `PlayerPhase::Login`, on `TowerAllDataReq`, on `open::TOWER` opening and from a wall
timer set at `next_change` (armed again on `PlayerPhase::Spawned`); nothing while `open::TOWER` is
closed, as official `checkAndRefresh`. When the saved id differs from the current one:

1. The old schedule's `MonthlySummary` is final; it already sits in `summaries`, and stays
   only when it passed the corridor (official `internalFinishSchedule`).
2. Every `FloorRecord` not in `entrance` is removed; entrance floors are permanent.
3. A run on a schedule floor (not in `entrance`, floor indexes 9 to 12, whose records step 2
   removed) resets to `Idle`; a run on an entrance floor (1 to 8) is kept (human, 11-19-2026;
   official never resets it). A schedule floor run inside a level is left for 050's settle and
   marked `reset_pending` (saved); every refresh, changed or not, then runs `reset_stale_run`,
   which resets a pending run once it is out of the level.
4. `schedule = current`, `first_interact_done` clears, an empty summary is inserted for it,
   finished summaries short of the corridor drop out, the rest are trimmed to 24 (lowest ids
   first, never the one just started), and the first entrance floor gets a record (official
   `internalStartSchedule`).
5. `TowerBriefDataNotify` is sent, and `TowerCurLevelRecordChangeNotify` when a run was reset.

A player offline across two rotations is handled the same way at login; nothing runs per month on
the server.

### First visit (`skip.rs`)

```rust
pub struct FirstVisit { pub skip_to_floor_index: u32, pub skip_rewards: BTreeMap<u32, u32>,
    pub commemorative_reward: Option<RewardId> }
pub fn skip_floor_index(tables: &TowerTables, full_star_floor_index: u32) -> u32;
pub fn skipped_floors(lineup: &[TowerFloorId], entrance: &[TowerFloorId], skip_index: u32)
    -> Vec<TowerFloorId>;
pub fn last_summary(records: &TowerRecords, entrance: &[TowerFloorId]) -> Option<TowerScheduleId>;
pub fn skip_answer(records: &TowerRecords, visit: &FirstVisit) -> (TowerSkipFloorState, u32);
```

Official `trySkipFloorAndGrantReward`, run by `TowerAllDataReq` with `is_interact` while
`first_interact_done` is false, before the next floor opens:

0. While no schedule is open (the tower closed between schedules) nothing can be skipped, so
   the summary is left unread for the next period's first visit, the commemorative reward with
   it (agent pick).
1. The last summary is the highest finished schedule id whose best floor is past the corridor
   with a level passed (official writes no summary for any other period). None, or one already
   `interacted` (saved), adds nothing; otherwise it is marked `interacted`.
2. The last summary's schedule row is looked up before anything is granted, as official: a
   missing row fails the answer (`FAIL`, `is_first_interact` set, `first_interact_done` left
   false, so the next visit goes on) with nothing skipped or granted.
3. Only on a schedule whose `floor_skip` is set (079), `TowerSkipFloorExcelConfigData` keyed by
   the summary's `full_star_floor_index` names the last floor index skipped
   (`findSkipFloorIndex`, 0 without a row). `refresh` saves that index when a period ends: the
   highest floor past the corridor holding nine stars (the Fandom wiki's full star rule; 0 in
   saves from before it, so no skip). Each lineup floor up to it past the entrance gets three
   stars on the levels its record lacks, passed levels kept as they are, `star_reward_progress`
   untouched so the chests stay claimable, and each filled level's first pass reward
   (`chamber_reward`) is granted or mailed under `TOWER_SKIP_FLOOR_REWARD` with the floor's
   item limit. The running period's summary counts the skipped floors' stars and its best
   floor, as official sums the floor records at period end. The answer carries
   `skip_to_floor_index` (the last floor index skipped, the row's `cur_level_index`, as 7.2
   sends it), the items actually granted or mailed as `skip_floor_granted_reward_item_map` and
   `skip_floor_state` `HAS_REWARD`. The index is saved on the running period's summary
   (`skip_to_floor_index`), and every later answer of that period carries it with
   `TAKEN_REWARD` and no items. While the tower is open, an answer of a period with no skip says
   `CAN_NOT_SKIP`; only a closed tower answers `NONE`. Official 3.4 loads the table and never
   reads it, so the grant is built on the 3.4 skeleton; 7.2 answers list no items in the map
   (079 "Spiral Abyss floor skip"). An answer before the period's first visit says
   `CAN_NOT_SKIP` even with a skip pending (7.2's answer there is open, 079). A period skipped
   under a save from before field 8 answers `CAN_NOT_SKIP` until it ends (accepted). A clock
   set back into a skipped period keeps its summary's index while its rollover drops the
   skipped floors' records, so it answers `TAKEN_REWARD` over empty floors (accepted, admin
   clock only).
4. The last summary's `commemorativeReward`, when set, is granted or mailed under
   `TOWER_COMMEMORATIVE_REWARD` and `TOWER_MONTHLY`, and named in `commemorative_reward_id`.

### Teams (`team.rs`)

```rust
pub fn order_teams(teams: &[TowerTeam]) -> Result<Vec<Vec<Guid>>, Retcode>;
pub fn check_teams(world: &World, player: Entity, floor: &TowerFloorRow, teams: &[Vec<Guid>])
    -> Result<(), Retcode>;
```

Rules, in order, as the official handler and `selectTowerTeam`: `FREQUENT` within 3 seconds of
the last accepted select; tower team ids must run 1 to n with no repeat (`FAIL`); `open::TOWER`
closed (`OPEN_STATE_NOT_OPEN`); no schedule (`TOWER_NOT_OPEN`); a floor id outside the lineup
(`NOT_FOUND_CONFIG`); `check_floor_enterable` for the floor's index (its retcode); a chosen run is
reset and notified; `teams.len() == teamNum` (`TOWER_TEAM_NUM_ERROR`); each team 1..=4 avatars
(`FAIL`); each guid an owned formal avatar (`CAN_NOT_FIND_AVATAR`); no avatar in two teams
(`DUPLICATE_AVATAR`). Ok moves the run to `TeamsChosen` at level 1 of the floor, as official
`internalCreateCurLevelRecord`. A run `InLevel` gets `IS_IN_DUNGEON` (158) before the reset, as
official refuses while the tower dungeon is unsettled. Official's in-transfer check (170) for a
team select is not built: a select during the transfer into a level answers 158.

### Entering a level (`progress.rs`)

Built from official 3.4 `onTowerEnterLevelReq` and `enterTowerLevelDungeon`.
`TowerEnterLevelReq { enter_point_id }` (7.2's `is_restart_floor` is read nowhere: official 3.4
has no such field), in order: a player outside their own world gets
`NOT_IN_SELF_SCENE`; no run (`Idle`, which a finished floor also is) or a run a rollover marked
`reset_pending` gets `TOWER_NOT_RECORD`; a missing floor or level row `FAIL`. Any other state
enters, `InLevel` included: the client sends the same request for the next level and for a retry
from inside the level, and 050 settles the left level as a cancel. `enter_level` returns the
answer (the offers, `floor_id` and `level_index`) and the `EnterTowerLevel` to run; the seam
registers the handler, runs 050's entry before answering and puts a refusal's retcode in the Rsp,
as official returns `enterDungeon`'s:

```rust
pub struct EnterTowerLevel {
    pub uid: Uid,
    pub attempt: u32,                        // TowerProgress.attempt, bumped per entry
    pub floor: TowerFloorId,
    pub level_index: u32,
    pub level_id: u32,                       // the seam reads the level row's conds by it
    pub dungeon_id: DungeonId,
    pub enter_point_id: u32,
    pub teams: Vec<Vec<Guid>>,
    pub buffs: Vec<TowerBuffId>,             // carried floor buffs plus this level's pick
    pub monster_level: u32,                  // the level row's monsterLevel
    pub avatars: Vec<(Guid, AvatarState)>,   // mirror::level_start
}
pub struct SurrenderTowerLevel { pub uid: Uid }
pub struct SelectTowerBuff { pub uid: Uid, pub buff: TowerBuffId }

pub fn enter_level(world: &mut World, player: Entity, enter_point_id: u32)
    -> Result<(TowerEnterLevelRsp, EnterTowerLevel), Retcode>;
pub fn select_buff(world: &mut World, player: Entity, buff: TowerBuffId) -> Result<(), Retcode>;
pub fn surrender(world: &mut World, player: Entity);
pub fn on_enter_failed(world: &mut World, player: Entity, attempt: u32, live: Option<u32>);
```

- `monster_level` is the level row's `monsterLevel`: official `setReviseLevel` adds it to every
  group member's level; the floor's `overrideMonsterLevel` equals chamber 1's `monsterLevel` + 1
  and the server never reads it.
- Offers (official `getRandomLevelBuffs`): one weighted pick from each
  `towerBuffConfigStrList` entry (`id:weight` pairs), rolled at a level's first entry of the day
  and kept in `TowerRecords::daily_offers` by level id (official `daily_level_buff_map`, saved),
  so a retry, a new team select or a relog the same day offers the same buffs.
- Daily clear (official `checkAndRefreshDailyReward`, the first step of `checkAndRefresh`):
  `record::check_and_refresh` runs it before the schedule refresh at login, on
  `TowerAllDataReq`, on the tower opening and on 054's `PlayerEventKind::DailyRefresh`. When
  `cleared` falls before today's reset boundary (054's `DailyRules`) and the run is not `InLevel`,
  the offers empty and `cleared` becomes now; inside a level nothing changes until the next
  check. The schedule timer and the refresh after a settle skip it, as official, whose
  `onDungeonSettle` does not call `checkAndRefresh`.

```rust
pub fn daily_offers_due(offers: &DailyOffers, run: &TowerProgress, now: UnixMillis,
    rules: DailyRules) -> bool;
pub(crate) fn check_and_refresh(world: &mut World, player: Entity);
```

- `TowerProgress` gains runtime `attempt` and `level_buff`, the official
  `cur_tower_buff_id`, which every entry clears, a retry included (official
  `resetCurLevelMirrorAvatarBeforeEnterLevel`).
- `TowerBuffSelectReq` (official `selectTowerBuff`): not `InLevel` `NOT_IN_TOWER_LEVEL`, no run
  `TOWER_NOT_RECORD`, a pick already made `ALREADY_HAS_TOWER_BUFF`, no level row, no cached offers
  for the level or an id not among them `FAIL`, no
  `TowerBuffExcelConfigData` row `NOT_FOUND_CONFIG`; else `level_buff` is set and
  `SelectTowerBuff` pushed. The response echoes the id.
- Applied buffs: `buffs` (carried `TOWER_BUFF_LASTING_FLOOR` picks) plus `level_buff` unless its
  `lastingType` is `TOWER_BUFF_LASTING_IMMEDIATE` (official `getCurrentTowerBuffs`).
- `TowerSurrenderReq` (official `surrenderTowerProgress`) answers success: an `InLevel` run pushes
  `SurrenderTowerLevel`, which 050 settles as a cancel; then the run resets and
  `TowerCurLevelRecordChangeNotify` goes out.
- 050's `TowerEnterFailed { uid, attempt, live }` reaches `on_enter_failed` through 032; the
  current attempt goes back to the attempt `live` names (a level not yet settled that the player
  stands in or is heading to), staying `InLevel`, else to `TeamsChosen`.
- The half (official `cur_tower_team_id`, not saved): `TowerProgress.tower_team` is 1 from every
  entry 050 accepts, a retry included; as official, only once the entry succeeded, so a refused
  entry keeps the half of the level the player stays in. The seam calls
  `progress::set_up_team(world, player, attempt, 1)` after 050's `enter_level` returns `Ok`, and
  again when 050's `set_up_team` (the level script's `TowerMirrorTeamSetUp`) fields the next team,
  with its `TowerRun`'s attempt and team. A stale attempt, a run not `InLevel` or a team id outside
  1 to the chosen count is left alone. `TowerCurLevelRecord.is_upper_part` is `tower_team <= 1`.
  As official, a pass keeps the half until the next entry (the settle's
  `TowerCurLevelRecordChangeNotify` after a second half says lower), the half change itself sends
  no `TowerCurLevelRecordChangeNotify`, and `TowerEnterLevelReq` names no half. The rest of the
  second half (the team change, the time over both halves, the star conditions) is 050's.

### Settle (`settle.rs`)

```rust
pub struct TowerSettle { pub attempt: u32, pub outcome: LevelOutcome, pub stars: StarMask,
    pub avatars: BTreeMap<Guid, AvatarState>,   // the team's values at settle, read by 032
    pub hurt: bool,                             // 050's hurt mark: an avatar took a damaging hit
    pub hurt_gadgets: BTreeSet<GadgetId>,       // gadgets hurt in the level
    pub fight: FightStatistic }                 // the level's sums, reveals empty
pub enum LevelOutcome { Success, Fail, Cancel }
pub fn on_dungeon_settled(world: &mut World, player: Entity, settle: &TowerSettle)
    -> TowerLevelEndNotify;
```

032 builds `TowerSettle` on `DungeonSettled` from 050's `tower::outcome` and puts the returned
notify in `DungeonSettleNotify.tower_level_end_notify`, as official `onDungeonSettle` fills it;
no separate `TowerLevelEndNotify` is sent. A surrender settles as `Cancel`, as official.

1. Another attempt, or a run not `InLevel`, answers a default notify and changes nothing
   (official `NOT_IN_TOWER_LEVEL`).
2. A run `reset_pending` resets (official: schedule changed during the level) with a default
   notify.
3. `Fail`: `is_success` false, `continue_state` 0; `Cancel`: a default notify. Both go back to
   `TeamsChosen` with no record change.
4. `Success`, official `updateTowerFloorRecordOnFinishLevel` and
   `composeSettleInfoOnFinishLevel`: the level's stars join the floor record (a union); a level
   with no record before is a first pass and grants the chamber reward (below) with
   `TOWER_FIRST_PASS_REWARD` through `grant_or_mail` into `reward_item_list`. The last level
   finishes the floor: the run goes `FloorFinished` (official `is_floor_finished`), keeping its
   floor, level and teams in the run notify, and the seam ends it unnotified at the player's
   next arrival outside a tower level (official `onPostEnterSceneEvent`); a save holds no
   finished run (official resets it at login), and it cannot enter (`TOWER_NOT_RECORD`).
   Otherwise `level_index` moves on, a
   `TOWER_BUFF_LASTING_FLOOR` pick joins `buffs` and `mirror` takes the settle's `avatars`. The
   next floor gets a
   record once `check_floor_enterable` passes. `TowerCurLevelRecordChangeNotify` and
   `TowerFloorRecordChangeNotify` (the floor and the next) go out. `continue_state` is 1 inside
   the floor; at its end 2 with `next_floor_id` when the next floor has a record, else 0.
   The summary keeps the best floor and level index and `total_stars`, the stars of the floors
   past the entrance (agent).
5. Then `record::refresh_and_notify`.
6. A `Success` also reports, in official order: the watchers and the fight statistics below,
   then official `FinishTowerLevelEvent` (the `FINISH_TOWER_LEVEL` watcher and quest content).

### Watchers, quest trigger and fight statistics (`watchers.rs`, `record.rs`)

Built from official 3.4 `updateTowerFloorRecordOnFinishLevel`, `onDungeonSettle`,
`updateFightStatistic`, `TowerMonthlyCombatRecord::updateAllData` and the watcher classes.
Events carry the floor's `floor_index` (1 to 12, entrance then schedule), as official.

```rust
/// Official `triggerDoneTowerStars`, after the floor record notify.
pub(crate) fn report_stars(world: &mut World, player: Entity, new_stars: u32);
/// Official `FinishTowerLevelEvent`, after the first pass reward.
pub(crate) fn report_finish(world: &mut World, player: Entity, floor_index: u32, level_index: u32);
pub(crate) fn install_refreshes(world: &mut World);       // DONE_TOWER_STARS on add
impl TowerRecords { pub fn entrance_stars(&self, entrance: &[TowerFloorId]) -> u32; }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FightStatistic {                                // official TowerFightStatistic
    pub reveals: BTreeMap<AvatarId, u32>,
    pub kills: BTreeMap<AvatarId, u32>,
    pub highest_hit: FightPair,
    pub damage_taken: BTreeMap<AvatarId, u32>,
    pub normal_skills: BTreeMap<AvatarId, u32>,
    pub bursts: BTreeMap<AvatarId, u32>,
}
impl FightStatistic {
    pub fn add_level(&mut self, avatars: &[AvatarId]);
    pub fn merge(&mut self, level: &FightStatistic);       // official updateFightStatistic
    pub fn most_revealed(&self) -> Vec<FightPair>;          // at most 4
    pub fn summarize(&self, combat: &mut FightSummary);    // official updateAllData
}
```

- `TOWER_STARS_NUM` (player-watcher leaf): adds the stars the pass added to the level's record,
  all of them on a first pass; nothing when none. Official `TowerStarsNumWatcher`.
- `DONE_TOWER_STARS` (leaf, with a refresh on add): the stars of every entrance floor record,
  set only when above the progress. Official `DoneTowerStarsWatcher` and
  `queryTotalStarsOfEntrance`.
- `FINISH_TOWER_LEVEL` (leaf): `params[0]` the floor index and `params[1]` the level index; an
  empty or 0 floor counts every pass. Official `FinishTowerLevelWatcher`. Its avatar set and
  logic params are not read: their `paramList` slots are not recovered and every 7.2 row leaves
  them empty. Its trace-back refresh is not built either: official runs it only with
  `is_trace_back`, whose source is not in the 3.4 code.
- Quest: player-quest's `QuestTrigger::FinishTowerLevel { floor_index, level_index }`, content
  `QUEST_CONTENT_FINISH_TOWER_LEVEL` matching `params[0]` and `params[1]`, needing this plugin.
  No 7.2 quest uses the content.
- Fight statistics: on a pass of a floor past the entrance, every avatar of every chosen team
  counts one reveal (official counts the mirror avatars of every tower team), and `merge` adds
  the level's sums from 050's dungeon statistic: kills, damage taken and both skill counts per
  avatar, the highest hit replaced only by a higher one. The running schedule's summary then
  takes, through `summarize`, the four most revealed, most first (agent: equal counts keep the
  lower avatar id first; official sorts unstably), the highest hit as kept, and for each other
  count its largest, the lower avatar id on a tie (official `max_element`); an empty count leaves
  its pair as it was. The statistic is saved and cleared on a schedule change, as official clears
  it when a schedule ends. The five single pairs reach a 7.2 client at the numbers 009 read from
  its record book (Progress 11-27 21:57:02).
- `DONE_TOWER_UNHURT` (leaf), after the stars: a pass with 050's hurt mark clear reports the
  floor and level index, matched as `FINISH_TOWER_LEVEL` (official `DoneTowerUnhurtWatcher`).
- `DONE_TOWER_GADGET_UNHURT` (leaf), after it on every pass: `params[0]` the floor index,
  `params[1]` the level index and `params[2]` a gadget id must all match, and the gadget must not
  be among the level's hurt gadgets (official `DoneTowerGadgetUnhurtWatcher`; the 7.2 row 82050
  reads `2, 2, 70350035`).

### Rewards (`reward.rs`)

```rust
pub fn star_reward(tables: &TowerTables, sched: &TowerScheduleRow, floor: &TowerFloorRow, tier: u32)
    -> Option<RewardId>;
pub fn chamber_reward(tables: &TowerTables, sched: &TowerScheduleRow, floor: &TowerFloorRow,
    level: &TowerLevelRow) -> Option<RewardId>;
```

Lookup order: the schedule's `rewardGroup` row of `TowerRewardExcelConfigData` for the floor's
`floorIndex` (`rewardId3Stars`, `rewardId6Stars`, `rewardId9Stars`, `rewardIdRoom[level - 1]`),
then the floor row (`rewardIdThreeStars`, `SixStars`, `NineStars`) or the level's
`firstPassRewardId`. This is AstaPS's reading of the 7.2 tables (agent).

`TowerGetFloorStarRewardReq { floor_id }` claims, in one request, every chest whose index (1 for
3 stars, 2 for 6, 3 for 9, official `rewriteTowerRewardConfig`) is above `star_reward_progress`
and whose stars the floor has, grants the merged items with
`ActionReason::TOWER_FLOOR_STAR_REWARD`, and sets the progress to the highest index claimed, which
`floor_star_reward_progress` carries unchanged. As official `getFloorStarReward`:
`TOWER_NOT_OPEN` with no schedule, `NOT_FOUND_CONFIG` for an unknown floor or a tier without a
reward, `TOWER_FLOOR_NOT_OPEN` when the floor has no record, `TOWER_NO_FLOOR_STAR_RECORD` when
nothing is claimable, the bag check's retcode; the floor record notify goes before the items.

### Errors

Handlers return retcodes. Row validation lives in `open-shen-resources`: an unparsable schedule
time, or an override naming no excel schedule or ending before it starts, fails the pack load.

## Persistence

Tag `feature-tower/tower`, scope `Player`, schema 1, holding `TowerRecords` and `TowerProgress`:

```proto
message TowerCompBin {
  uint32 schedule_id = 1;
  repeated FloorRecordBin floors = 2;
  repeated MonthlySummaryBin summaries = 3;
  bool first_interact_done = 4;
  TowerProgressBin progress = 5;
  FightStatisticBin fight = 6;
  map<uint32, TowerBuffListBin> daily_offers = 7;   // level id -> offers
  uint64 daily_offers_cleared_ms = 8;
  repeated AvatarStateBin overworld_avatars = 9;
}
message FightStatisticBin { map<uint32, uint32> reveals = 1; map<uint32, uint32> kills = 2;
                           FightPairBin highest_hit = 3; map<uint32, uint32> damage_taken = 4;
                           map<uint32, uint32> normal_skills = 5;
                           map<uint32, uint32> bursts = 6; }
message TowerBuffListBin { repeated uint32 buffs = 1; }
message AvatarStateBin { uint64 guid = 1; float hp_ratio = 2; float energy_ratio = 3; }
message FloorRecordBin { uint32 floor_id = 1; map<uint32, uint32> level_stars = 2;
                         uint32 star_reward_progress = 3; }
message MonthlySummaryBin { uint32 schedule_id = 1; uint32 best_floor_index = 2;
                            uint32 best_level_index = 3; uint32 total_stars = 4;
                            FightSummaryBin combat = 5; bool interacted = 6;
                            uint32 full_star_floor_index = 7; uint32 skip_to_floor_index = 8; }
message TowerProgressBin { uint32 floor_id = 1; uint32 level_index = 2; repeated TeamBin teams = 3;
                           repeated uint32 buffs = 4; reserved 5; uint32 state = 6;
                           bool reset_pending = 7; repeated AvatarStateBin mirror_avatars = 8; }
message TeamBin { repeated uint64 avatar_guids = 1; }
```

`FightSummaryBin` holds the official six pairs (most revealed, most kills, highest hit, most damage
taken, most normal skills, most bursts) as `(avatar_id, value)`. A saved `InLevel` state loads as
`TeamsChosen`: a logout inside a level abandons the attempt (no stars, run back to teams chosen),
as official, since the official server tears the dungeon down on logout.

## Events and intents

- Published intents: `SelectTowerBuff`, `SurrenderTowerLevel` (executed by the seam into 050).
  `EnterTowerLevel` is no intent: the seam's `TowerEnterLevelReq` handler runs it into 050.
- Consumed through the seam: `DungeonSettled` (as `on_dungeon_settled`), 050's
  `TowerEnterFailed` (as `on_enter_failed`).
- Consumed directly: `PlayerEventKind::OpenStateChanged` for `open::TOWER`, `OpenStateId(42)`
  (sends `TowerBriefDataNotify`), and `PlayerEventKind::DailyRefresh` (official `onDailyRefresh`),
  both into `record::check_and_refresh`.
- Published events: none. Achievements and activities see tower progress through the watcher
  reports and the quest trigger listed under settle.

## Packets

| Request | Response | Notes |
|---|---|---|
| `TowerAllDataReq` | `TowerAllDataRsp` | refresh first; the first `is_interact` runs the first visit, then sets `first_interact_done` |
| `TowerTeamSelectReq` | `TowerTeamSelectRsp` | `TowerCurLevelRecordChangeNotify` first |
| `TowerEnterLevelReq` | `TowerEnterLevelRsp` | 032 answers: 050's entry notifies, then the Rsp |
| `TowerBuffSelectReq` | `TowerBuffSelectRsp` | |
| `TowerSurrenderReq` | `TowerSurrenderRsp` | run notify, 050's cancel `DungeonSettleNotify`, Rsp |
| `TowerGetFloorStarRewardReq` | `TowerGetFloorStarRewardRsp` | item notifies, record notify, Rsp |
| `TowerRecordHandbookReq` | `TowerRecordHandbookRsp` | from `summaries` |

Sent: `TowerBriefDataNotify` at login (031 burst, rank 2600) and on schedule change,
`TowerFloorRecordChangeNotify`, `TowerCurLevelRecordChangeNotify`, and the `TowerLevelEndNotify`
the seam puts in `DungeonSettleNotify`. Not sent here: `TowerLevelStarCondNotify`, `TowerMiddleLevelChangeTeamNotify` (050).
`TowerDailyRewardProgressChangeNotify` is never sent. `skip_floor_state` is `HAS_REWARD` on the
first visit that skips floors, `TAKEN_REWARD` on that period's later answers, `CAN_NOT_SKIP` in a
period with no skip and `NONE` only while the tower is closed (First visit).

## Data

| Table | Source | 7.2 status |
|---|---|---|
| `TowerScheduleExcelConfigData` | excel | present, with real windows up to 2027-01; `CACGKJMEHFE` read as `floor_skip` (079) |
| `TowerFloorExcelConfigData` | excel | present |
| `TowerLevelExcelConfigData` | excel | present; `conds` read by 050 |
| `TowerRewardExcelConfigData` | excel | present |
| `TowerBuffExcelConfigData` | excel | present |
| `TowerSkipFloorExcelConfigData` | excel | present; keys aliased (full star floor 11 skips floor 9; 12 skips floors 9 and 10) |
| `TowerScheduleOverride` | overlay | optional, hand-authored |
| `RewardExcelConfigData` | excel | present (017) |

`scheduleRewards.minStarCount` has no named reward id; schedule star rewards are blocked.
`commemorativeReward` is set by no 3.4 row and absent from 7.2, so `commemorative_reward_id` is 0.

## Tests

Unit tests:

- `schedule.rs`: `the_schedule_open_at_now_is_current`, `an_overlap_picks_the_higher_schedule_id`,
  `no_schedule_is_current_after_the_last_close_time`, `next_change_is_the_current_close_time`,
  `the_daily_rules_time_zone_shifts_every_window`, `floors_of_a_later_detail_open_at_its_own_time`,
  `the_override_overlay_replaces_the_excel_window`, `a_floor_with_a_record_is_always_enterable`,
  `a_floor_past_the_last_open_detail_is_not_open`,
  `a_floor_needs_every_level_of_the_previous_floor_passed`,
  `a_floor_needs_the_previous_floors_unlock_star_count`,
  `six_stars_from_two_levels_of_the_last_entrance_floor_do_not_open_the_first_schedule_floor`,
  `the_entrance_is_finished_once_a_schedule_floor_has_a_record`.
- `record.rs`: `a_schedule_change_clears_schedule_floors_and_keeps_entrance_floors`,
  `summaries_keep_only_the_latest_twenty_four_finished`,
  `two_missed_rotations_reset_once_at_login`, `the_trim_never_drops_the_summary_just_started`,
  `a_cleared_period_survives_later_periods_short_of_the_corridor`,
  `a_run_left_in_a_level_at_rollover_resets_once_out_of_it` (on a floor both schedules list),
  `a_run_on_an_entrance_floor_survives_a_rollover`, `a_pending_reset_waits_for_the_level_to_end`,
  `a_chosen_run_with_no_rollover_survives_every_refresh`,
  `offers_cleared_today_are_not_due_again`, `offers_from_yesterday_are_due_after_the_reset_hour`,
  `offers_are_never_due_inside_a_level`, `the_daily_refresh_clears_the_offers_and_stamps_now`,
  `a_daily_refresh_inside_a_level_keeps_the_offers`.
- `team.rs`: `a_team_count_other_than_the_floor_team_num_is_refused`,
  `an_avatar_in_both_halves_is_refused`, `an_avatar_outside_the_roster_is_refused`,
  `team_select_starts_the_run_at_the_first_level`,
  `a_select_inside_a_level_is_refused_and_keeps_the_run`.
- `progress.rs`: `each_offer_list_gives_one_weighted_pick`, `an_immediate_pick_is_not_applied_again`,
  `entering_answers_the_offers_and_the_level_to_enter`, `entering_needs_a_run`,
  `a_guest_world_refuses_the_entry`, `a_retry_keeps_the_offers_and_takes_a_new_attempt`,
  `a_retry_drops_the_pick_and_takes_a_new_one`,
  `a_buff_is_picked_once_per_level_from_the_offers`,
  `entering_keeps_the_offers_by_level_id`, `a_new_team_select_the_same_day_offers_the_same_buffs`,
  `a_pick_must_be_among_the_cached_offers`, `a_finished_floor_cannot_enter`,
  `leaving_a_finished_floor_ends_its_run_without_a_notify`,
  `leaving_keeps_a_run_whose_floor_is_not_finished`,
  `surrender_in_a_level_cancels_it_and_resets_the_run`,
  `a_failed_entry_goes_back_to_the_chosen_teams_unless_stale`,
  `a_failed_entry_from_a_live_level_goes_back_to_that_level`,
  `an_entry_starts_the_upper_half_and_team_2_flips_it`,
  `a_stale_attempt_or_an_unchosen_team_keeps_the_half`,
  `passing_the_lower_half_keeps_it_until_the_next_entry`,
  `a_fail_in_the_lower_half_retries_the_level_from_the_upper_half`,
  `a_refused_entry_from_the_lower_half_keeps_it`.
- `settle.rs`: `stars_keep_the_best_bits_per_level`, `the_first_pass_reward_is_granted_once`,
  `a_schedule_floor_takes_the_reward_group_room_reward`,
  `the_last_level_opens_the_next_floor_and_names_it`, `a_failed_level_keeps_the_records_and_the_level`,
  `a_stale_attempt_changes_nothing`, `a_floor_pick_carries_to_the_next_level_and_a_level_pick_does_not`,
  `a_run_a_rollover_marked_resets_on_its_settle`, `a_pass_on_a_schedule_floor_updates_the_summary`,
  `a_pass_past_the_entrance_counts_every_team_avatar_once`,
  `a_pass_on_an_entrance_floor_counts_no_reveal`, `a_settled_pass_moves_every_tower_watcher`,
  `a_pass_past_the_entrance_merges_the_level_fight_into_the_summary`,
  `an_unhurt_pass_moves_both_unhurt_watchers_and_a_hurt_one_neither`.
- `record.rs`: `the_four_most_revealed_come_most_first`, `a_schedule_change_clears_the_statistic`,
  `entrance_stars_count_only_the_entrance_floors`,
  `merging_a_level_sums_the_counts_and_keeps_the_highest_hit`,
  `the_summary_takes_each_largest_count_and_the_lower_avatar_on_a_tie`,
  `an_empty_count_leaves_its_summary_pair`.
- `watchers.rs`: `tower_stars_count_only_the_stars_a_pass_added`,
  `entrance_stars_set_the_done_stars_watcher_only_upwards`,
  `a_finish_level_watcher_matches_its_floor_and_level_or_any`,
  `a_watcher_added_after_the_stars_counts_them_at_once`,
  `a_gadget_unhurt_watcher_needs_its_level_and_its_gadget_unhurt`.
- player-quest `content/dungeon.rs`: `finish_tower_level_matches_its_floor_and_level`.
- `reward.rs`: `the_reward_group_row_wins_over_the_floor_row`,
  `claiming_star_rewards_drains_every_reached_tier`, `a_claimed_tier_is_never_granted_twice`.
- `skip.rs`: `the_row_of_last_periods_full_star_floor_names_the_last_floor_skipped`,
  `a_skip_leaves_out_the_entrance_floors`,
  `the_last_summary_is_the_latest_finished_period_past_the_corridor`,
  `the_first_visit_after_a_full_star_floor_the_table_names_skips_its_floors`,
  `a_skip_grants_each_skipped_levels_first_pass_reward`,
  `a_full_star_floor_the_table_does_not_name_skips_nothing`,
  `a_summary_is_read_by_one_first_visit_only`,
  `a_later_answer_of_a_skipped_period_sends_taken_reward_and_the_floor`,
  `a_later_answer_of_a_period_without_a_skip_sends_can_not_skip`,
  `the_answer_reads_the_running_periods_skip_not_the_last_ones`,
  `a_look_before_the_periods_first_visit_sends_can_not_skip`,
  `the_first_visit_grants_the_last_periods_commemorative_reward`,
  `a_last_period_without_its_schedule_row_fails_one_first_visit`,
  `a_best_floor_short_of_full_stars_skips_nothing`,
  `a_schedule_without_the_floor_skip_switch_skips_nothing`,
  `a_skip_keeps_levels_already_passed_and_pays_only_the_others`,
  `a_skip_counts_its_floors_in_the_running_periods_summary`,
  `a_reward_the_limit_refuses_is_left_out_of_the_skip_map`,
  `a_visit_while_the_tower_is_closed_leaves_the_summary_for_the_next_period`,
  `a_last_period_without_its_schedule_row_grants_nothing`; `record.rs`
  `the_full_star_floor_is_the_highest_past_the_corridor_with_every_star`,
  `the_rollover_keeps_the_ended_periods_full_star_floor_on_its_summary`; `tests/pack.rs`
  `the_7_2_skip_rows_skip_floor_9_after_floor_11_and_floors_9_and_10_after_floor_12`,
  `the_7_2_schedules_switch_the_floor_skip_on_from_96`; resources `excel/tower.rs`
  `a_7_2_schedule_row_reads_its_floor_skip_switch`.
- `persist.rs`: `tower_records_round_trip` (the statistic, the daily offers, `interacted`,
  `full_star_floor_index` and `skip_to_floor_index` included),
  `a_saved_in_level_run_loads_as_teams_chosen`, `a_finished_floor_run_loads_as_no_run`,
  `the_kept_overworld_values_round_trip`.
- `mirror.rs`: `reading_takes_hp_and_energy_as_fractions_of_their_max`,
  `a_dead_avatar_reads_as_zero_hp`, `an_avatar_below_a_hundredth_of_hp_comes_back_dead`,
  `an_avatar_keeps_its_first_overworld_values_until_taken`,
  `the_level_start_lists_every_team_avatar_full_unless_carried`.
- `progress.rs` and `settle.rs` (mirror): `a_new_run_enters_with_every_team_avatar_full`,
  `a_pass_carries_the_team_values_into_the_next_level`,
  `a_retry_after_a_fail_starts_from_the_level_start_values`,
  `the_last_level_keeps_the_run_as_a_finished_floor`.

In-game checks live in `docs/CATALOGUE.md` (8.14 to 8.17, the Spiral Abyss) under the feature
each proves:

- `schedule.rs`, `record.rs`, `persist.rs`: DUN-52, DUN-53, DUN-54, DUN-56, DUN-102.
- `skip.rs`: DUN-115.
- `team.rs`, `progress.rs`: DUN-57, DUN-58, DUN-59, DUN-60.
- `mirror.rs`: DUN-66.
- `settle.rs`, `reward.rs`, `watchers.rs`: DUN-68, DUN-71, DUN-72.

## References

- hk4e-sources: `gameserver/src/player/tower/player_tower_comp.cpp` (`checkFloorEnterable`,
  `isFinishEntranceFloor`, `checkAndRefreshTowerSchedule`,
  `internalStartSchedule`, `internalFinishSchedule`, `selectTowerTeam`, `enterTowerLevelDungeon`,
  `onDungeonSettle`, `updateTowerFloorRecordOnFinishLevel`, `getFloorStarReward`,
  `composeSettleInfoOnFinishLevel`, `internalUpdateCurLevelRecord`,
  `resetCurLevelMirrorAvatarBeforeEnterLevel`, `resetMirrorAvatarCurProp`),
  `gameserver/src/player/avatar/mirror_avatar.cpp` (`initByAvatar`), `gameserver/src/handler/` tower
  handler, `hk4e_proto` `bin.server` `PlayerTowerCompBin`, `TowerCurLevelRecordBin`,
  `TowerMonthlySummaryBin`; `trySkipFloorAndGrantReward` and `requestAllData`, and
  `hk4e_data/src/txt_data_manual/TowerExcelConfig.cpp` (`rewriteTowerSkipFloorConfig`,
  `findSkipFloorIndex`).
- Fandom wiki: the Spiral Abyss page (floors 9 and 10 skipped after full stars on 11 or 12).
- Grasscutter: `src/main/java/emu/grasscutter/game/tower/TowerManager.java`,
  `game/tower/TowerSystem.java`, `game/tower/TowerScheduleConfig.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/tower/TowerManager.java` (resume rule, star claim
  loop),
  `game/tower/TowerRewards.java` (reward group first), `game/tower/TowerSystem.java`
  (schedule rotation), `src/test/java/emu/grasscutter/game/tower/TowerScheduleWindowTest.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_tower.proto`, `retcode.proto`.
- animegamedata2: `ExcelBinOutput/TowerScheduleExcelConfigData.json`, `TowerFloor`, `TowerLevel`,
  `TowerReward`, `TowerBuff`, `TowerSkipFloor`.

## Tasks

- [x] Create the crate and its `INDEX.md` entry; add the tower rows (with parsed open and close
  instants) to `Area::Tower` in `open-shen-resources`, with row tests.
- [x] `schedule.rs`: tests, then `current`, `next_change`, `check_floor_enterable`,
  `is_finished_entrance_floor`, the override overlay.
- [x] `record.rs`: refresh tests, then `refresh_schedule` and the schedule timer.
- [x] `team.rs`: tests, then `check_teams` and `TowerTeamSelectReq`.
- [x] `reward.rs`: tests, then lookups and `TowerGetFloorStarRewardReq`.
- [x] `progress.rs`, `settle.rs`: tests, then `EnterTowerLevel`, `TowerBuffSelectReq`,
  surrender, `on_dungeon_settled` (ending with `record::refresh_and_notify`).
- [x] `settle.rs`, `record.rs`, `watchers.rs`: the reveal statistic into the summary, the
  `TOWER_STARS_NUM`, `DONE_TOWER_STARS` and `FINISH_TOWER_LEVEL` reports, the quest trigger
  (player-quest's `content/dungeon.rs`).
- [x] `watchers.rs`, `record.rs`: `DONE_TOWER_UNHURT`, `DONE_TOWER_GADGET_UNHURT` and the other
  five combat pairs, once 050 tracks hurt avatars and gadgets and the dungeon fight statistic.
- [x] `team.rs`: the in-dungeon team select check (`IS_IN_DUNGEON`).
- [x] 032: the `TowerEnterLevelReq` handler, the `SelectTowerBuff` and `SurrenderTowerLevel`
  executors, the
  `TowerEnterFailed` route and the `TowerSettle` mapping, built in the seam's `tower.rs`.
- [x] Add the retcodes used here to 003's `retcodes!` list (report to 003's owner).
- [x] `persist.rs` with round trips; handbook handler; login notify through `login_notify` at
  rank 2600.
- [x] Record the in-game items; full gate.
- [x] `mirror.rs`: tests, then `AvatarState`, `OverworldAvatars`, `TowerProgress.mirror` and the
  save fields; 032 keeps, puts on and puts back the values in the seam's `tower.rs`.
- [x] `record.rs`, `progress.rs`, `persist.rs`: the daily offers cache (official
  `daily_level_buff_map`), cleared by `check_and_refresh` on a new day, saved with the tower.
- [x] `skip.rs`: tests, then the first visit (official `trySkipFloorAndGrantReward`) over
  `TowerSkipFloorExcelConfigData` and the commemorative reward.

## Open questions

1. Does the server answer `TowerLevelEndChoiceReq` (21034)? Official 3.4 has no such message, and
   the 7.2 client sends `TowerEnterLevelReq` right after it without waiting. The one reply the
   7.2 tower module registers that no tower request pairs is 26738 (retcode at 14, a `uint32`
   list at 13 the module keeps); whether it answers 21034 and what the list holds is not
   recovered, so nothing answers 21034 (11-30-2026 progress entry).

## Progress

- [11-17-2026] (19:35:45) Human answer applied: every floor unlock step, the corridor-to-spire step
  included, uses the official rule; the AstaPS special case is dropped.
- [11-19-2026] (21:02:11) Slice A built on `feat/feature-tower-core`: the tower rows in
  `Area::Tower` (`TowerTables`, `LocalTime` for the zone-less excel times, the optional
  `Server/TowerScheduleOverride.json` checked at load), the crate with `schedule.rs`,
  `record.rs`, `progress.rs` (the component only), `team.rs`, `reward.rs`, `handlers.rs`
  (all data, handbook, the brief at rank 2600) and `persist.rs`, the game's `feature-tower` Cargo
  feature and stock plugin. Open for slice B: `progress.rs` intents and `settle.rs`
  (`EnterTowerLevel`, `TowerBuffSelectReq`, surrender, `on_dungeon_settled`), the 032 executors
  and routes over 050's `open-shen-world-dungeon`, the dependencies on player-quest and
  player-watcher, and the in-dungeon team select check (`IS_IN_DUNGEON`).
- [11-19-2026] (21:02:11) Differences from main, used as main has them: `DailyRules` is
  `basic::daily::DailyRules`; `item::grant` takes an `ActionReason` built from
  `ActionReasonType`; there is no `avatar::is_trial`, and `avatar::by_guid` finds only `Roster`
  (formal) avatars, so a trial avatar fails as `CAN_NOT_FIND_AVATAR`; `basic::is_open` reads a
  missing open state row as open, and 7.2 has no row 42, so the tower is open for every player.
  `retcodes!` gained `CAN_NOT_FIND_AVATAR`, `DUPLICATE_AVATAR`, `OPEN_STATE_NOT_OPEN`,
  `TOWER_TEAM_NUM_ERROR`, `TOWER_FLOOR_NOT_OPEN` and `TOWER_NO_FLOOR_STAR_RECORD`, pinned by 003's
  protocol test; 003's list above does not show them.
- [11-19-2026] (21:02:11) Official 3.4 over the earlier text (design updated above): team select
  restarts the run at level 1, not at the first level below three stars; a team of 0 or 5 avatars
  is `FAIL` and a repeated avatar `DUPLICATE_AVATAR`; the 3 second select throttle and the 1..n
  team id check come from the handler; a star claim without a record is `TOWER_FLOOR_NOT_OPEN` and
  one with nothing to claim `TOWER_NO_FLOOR_STAR_RECORD`. Also official, where the plan was
  silent: `TowerAllDataReq` gives the floor after the highest recorded one a record once it is
  enterable; the handbook and `monthly_brief` leave out the running schedule, the handbook also
  months with no best floor; `last_schedule_monthly_brief` is schedule id minus one. Plan picks
  kept over official: 12 summaries (official keeps 24 and writes a summary only when a schedule
  ends past the corridor), the summary sitting in `summaries` from the start of its schedule.
- [11-19-2026] (21:02:11) Picks (agent): an override pins the excel row's floors and moves every
  detail's open time by the override's start minus the row's first open; with no current
  schedule, `floor_open_time_map` shows the next one, as official; `TowerError` is not built,
  since row validation lives in `open-shen-resources`. `is_upper_part` is always true until slice
  B tracks the second half.
- [11-19-2026] (21:02:11) The 7.2 protocol the repository uses has no cmd id for
  `TowerAllDataReq`, `TowerEnterLevelReq`, `TowerSurrenderReq` and `TowerRecordHandbookReq`, and
  lacks most tower fields: `TowerBriefDataNotify` carries only `is_finished_entrance_floor`,
  `TowerCurLevelRecord` has no `cur_floor_id` or `cur_level_index`, `TowerLevelEndNotify` no
  `continue_state` or `next_floor_id`, `TowerMonthlyCombatRecord` only `most_reveal_avatar_list`.
  The handlers are registered and fill every base field; on 7.2 the Abyss menu cannot load until
  the protocol maps them. Open question for the protocol owner.
- [11-19-2026] (21:31:17) Review fixes: `star_reward_progress` holds and sends the official chest
  index 1 to 3 (`rewriteTowerRewardConfig`), not the star count; the summary trim drops the
  lowest ids but never the schedule just started; `reset_stale_run` resets, on any refresh, a run
  left in a level at rollover once it is out of the level and its floor has left the lineup.
  003's `retcodes!` list now shows the six codes named above.
- [11-19-2026] (22:08:10) Second review fixes: 7.2 schedules share floor ids, so a rollover now
  marks a run it finds inside a level `reset_pending` (saved as `TowerProgressBin` field 7) and
  `reset_stale_run` resets it once out of the level whatever its floor; the entrance floor
  exception is dropped (agent). Settle step 6 makes slice B refresh after a level. The chest
  in-game check now reaches six stars after the 3-star claim, so it catches a wrong progress scale.
- [11-19-2026] (22:38:47) Client recovery, kept out of 079 (the 7.2 client holds it): the 7.2 cmd
  ids of `TowerAllDataReq`, `TowerEnterLevelReq`, `TowerSurrenderReq` and
  `TowerRecordHandbookReq`, and the 7.2 field numbers of the tower response fields v72 lacks
  (21:02:11 line), for 009 to map.
- [11-19-2026] (23:15:41) 009 mapped the 22:38:47 list (009's 22:23:51 and 23:12:50 entries):
  `TowerAllDataReq` 22477, `TowerEnterLevelReq` 24552, `TowerSurrenderReq` 5339 and
  `TowerRecordHandbookReq` 25739; `TowerCurLevelRecord`'s `cur_floor_id` and `cur_level_index`,
  `TowerLevelEndNotify`'s `continue_state` and `next_floor_id`, `TowerLevelStarCondData`'s
  `cond_value` and `star_cond_index`, and every `TowerBriefDataNotify` field but `unknown_1`.
  Still unmapped, with what was tried in 009: `TowerAllDataRsp`'s `commemorative_reward_id`,
  `valid_tower_record_num`, `skip_to_floor_index`, `daily_floor_id` and `daily_level_index`, and
  `TowerMonthlyCombatRecord`'s five single pairs.
- [11-20-2026] (00:43:49) Human answer applied on `fix/player-core-answer-batch`: a rollover drops
  the in-progress run only when it is on a schedule floor (9 to 12), once out of the level, and
  keeps a run on floors 1 to 8; the 22:08:10 "whatever its floor" rule is replaced (design step
  3). Checked: floor records 1 to 8 are kept and 9 to 12 removed per schedule, as built. Test
  `a_run_on_an_entrance_floor_survives_a_rollover`; in-game check recorded unticked in the
  crate's `INDEX.md`.
- [11-21-2026] (03:21:29) Slice B built on `feat/feature-tower-abyss`, from official 3.4
  `PlayerTowerComp`: `progress.rs` (entry checks, buff offers and pick, surrender, a refused
  entry), `settle.rs`, the seam's `tower.rs`. Corrections to the earlier design, all official:
  the monster level is the level row's `monsterLevel`, added on top of the script level; one
  weighted offer per buff list, not every id; a surrender settles as a cancel and answers success
  with the run reset; entering from inside a level is allowed (the next level and a retry);
  `TowerLevelEndNotify` goes in `DungeonSettleNotify.tower_level_end_notify`; `continue_state`
  is 1 for the next level and 2 for the next floor; a level's stars are a union, a first pass
  is a level with no record yet. The summary's `total_stars` counts the floors past the entrance
  (agent). Not built: fight statistics, the watcher reports, the quest trigger, mirror levels,
  the daily offers cache. Backlog guidance named the corridor-to-spire special case as kept; the
  human answer above dropped it and slice A follows that answer, so nothing changed.
- [11-21-2026] (04:12:34) Review fixes on `feat/feature-tower-abyss`, all official 3.4: a team
  select while a level runs gets `IS_IN_DUNGEON`; the seam answers `TowerEnterLevelReq` after
  050's entry, so a refusal's retcode reaches the client; `TowerEnterFailed` carries the attempt
  still live, and `on_enter_failed` goes back to it instead of dropping the running level;
  `EnterTowerLevel` is no longer an intent. The two message order rows corrected: the entry's and
  the cancel settle's notifies precede their Rsp. Plan text: `FightCounters` dropped from the
  layout, the floor override worded as chamber 1's `monsterLevel` + 1.
- [11-21-2026] (04:46:56) Second review fixes on `feat/feature-tower-abyss`, all official 3.4:
  every level entry clears `level_buff`, a retry included, so the retry's offers take a new pick;
  032 tells 050 whether a pick lasts, so an immediate one goes on once and no arrival repeats it.
  Plan text: a team select during a transfer answers 158, official's 170 for it is not built.
- [11-21-2026] (22:35:18) On `feat/script-dungeon-tower-bindings`, 050 does the tower team
  change for Lua `TowerMirrorTeamSetUp` (`tower::set_up_team`, then 032 locks the next chosen
  team and 050 moves it to the born point): the half change itself, with real avatars. This
  plan's `is_upper_part` and current tower team still read team 1, and mirror avatars are not
  built.
- [11-22-2026] (16:17:33) 009 remapped the 7.2 `TowerAllDataRsp` and `TowerBriefDataNotify`
  (`fix/proto-v72-tower-all-data`): open times and skip rewards, schedule start and next change
  were swapped, and `skip_to_floor_index`, `commemorative_reward_id` and
  `valid_tower_record_num` now have numbers. Checked against official 3.4
  `PlayerTowerComp::requestAllData`: `floor_open_time_map` is keyed by the schedule's floor ids
  with each detail's open time, as built here; 1134, 1135, 1142 and 1143 are floors 9 to 12 of
  the 7.2 pack, so the server side is unchanged. Official also sends `valid_tower_record_num`
  (the monthly summary count) and `daily_floor_id`/`daily_level_index`; this plan fills neither
  yet.
- [11-22-2026] (17:10:56) Daily offers cache built on `feat/feature-tower-daily-offers`, from
  official 3.4 `daily_level_buff_map_`, `getRandomLevelBuffs` and `checkAndRefreshDailyReward`:
  the offers sit in `TowerRecords::daily_offers` by level id and are saved (`TowerCompBin` fields 7 and 8),
  so a retry, a new team select or a relog the same day offers the same buffs; a buff pick is
  checked against them. `check_and_refresh` clears them on a new day outside a level, at login,
  on `TowerAllDataReq`, the tower opening and 054's `DailyRefresh`; the schedule timer and the
  refresh after a settle skip it, as official. The day is 054's `DailyRules` boundary (official
  reads its own time offset). `TowerProgress` loses the runtime `offers`.
- [11-22-2026] (19:10:45) Settle remainder built on `feat/feature-tower-stats-reports`, from
  official 3.4: `TOWER_STARS_NUM` (the stars a pass added), `DONE_TOWER_STARS` (entrance stars,
  refreshed on add) and `FINISH_TOWER_LEVEL` as player-watcher leaves reported from
  `watchers.rs`; player-quest's `QuestTrigger::FinishTowerLevel` and its content; the saved
  `FightStatistic` reveals and the summary's four most revealed. Not built: the two unhurt kinds
  and the other five combat pairs (050 tracks neither hurt nor the dungeon fight statistic),
  `FINISH_TOWER_LEVEL`'s avatar set params and trace-back refresh (not recoverable from the 3.4
  code; every 7.2 row leaves those params empty), and `TOWER_STARS_NUM_CROSS_BP_SCHEDULE`
  (post-3.4, two readings fit). The ticked next floor check on `settle.rs` is unticked, since
  the pass it runs through changed.
- [11-22-2026] (23:27:25) Mirror avatar state built on `feat/feature-tower-mirror-avatar-state` as
  designed: `mirror.rs` (`AvatarState`, `OverworldAvatars`, `level_start`), `TowerProgress.mirror`
  and its save fields, the settle carry and the seam's keep, put on and put back. The tests were
  written against `todo!()` stubs first. Not run in-game.
- [11-23-2026] (03:39:35) On `feat/world-dungeon-tower-fight-stats`, the watchers and combat pairs task:
  `DONE_TOWER_UNHURT` and `DONE_TOWER_GADGET_UNHURT` reported after the stars from 050's hurt
  marks (player-watcher gains both leaves), `FightStatistic` holds the five official sums with
  `merge` and `summarize`, `FightStatisticBin` gains fields 2 to 6, and 032's `level_fight`
  truncates the damage taken per avatar. Tests seen failing on `todo!()` first. The five single
  pairs still have no 7.2 field numbers, so only the save holds them. In-game checks for
  achievements 82047 and 82050 added, not run.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009), the 7.2 Abyss failure screen, read from
  the client's `DungeonSettleNotify` handler (report only, nothing built). With the tower detail
  (`tower_level_end_notify`) set, the handler hands it to the tower module, which keeps the next
  floor, stars, rewards and continue state and opens no page on a failure. The handler then
  returns at once on success; on a failure it opens the dungeon end dialog (the failure screen,
  with its strengthen tips and the close countdown from `close_time`) only when all of these
  hold: `strengthen_point_data_map` is not empty, the level did not end by surrender, and a
  `TowerEnterLevelRsp` with retcode 0 came this session (its flag; when unset the handler sets it
  and shows nothing). With an empty map nothing shows, which is the server's case: it never fills
  the map. A domain failure with an empty map falls back to a generic dialog instead, which is why
  domains show one and the Abyss does not. The map is keyed by strengthen point type (the dialog
  looks up keys 1 to 4); 7.2's `StrengthenPointData` has two uint32s at 1 and 4 whose meaning was
  not told apart, so v72 maps none; official fills it from server-only base scores (050). A
  surrender (`TowerSurrenderReq`, which 7.2 sends with a bool at 11 that base lacks) skips the
  dialog and reopens the tower team page with the floor and level, so the surrender check above
  is reworded.
- [11-23-2026] (16:45:00) `fix/world-home-batch7-follow-ups`: the tower settle's
  `strengthen_point_data_map` stays empty. Its values are server-only
  (`079#dungeon-strengthen-points`) and 7.2's `StrengthenPointData` fields 1 and 4 are not told
  apart; details in 050's progress.
- [11-25-2026] (19:40:00) on `fix/game-clock-shift-time-notify`: the L11-8 follow-up. `daily_offers_due` compared the
  reset boundaries of `cleared` and now for equality, so offers cleared at a later clock (the wall
  clock set back since) were due again. They are due only when `cleared` falls before today's
  boundary, as the daily clear above says. Test
  `offers_cleared_at_a_later_clock_stay_until_that_day_has_passed`, seen failing first; gate green.
- [11-27-2026] (21:57:02) 009's field audit batch 10 (`fix/proto-v72-field-audit-batch-10`) maps
  `TowerMonthlyCombatRecord`'s five single pairs from the 7.2 client's record book: most kills 11,
  strongest hit 10, most damage taken 6, most skills 12, most bursts 1, so every summary pair the
  handbook sends now reaches a 7.2 client. Golden test in v72's `golden.rs`; DUN-55 gains an
  unticked in-game check.
- [11-28-2026] (08:02:22) On `fix/game-settle-after-scene-despawn`: a teleport or logout out of a
  running chamber despawned its scene before the cancel settle reached the seam, so no
  `tower_level_end_notify`, no level combat end, no buff removal, and the run stayed in its level.
  050 now keeps the level's outcome at the despawn (050, 11-28 entry) and the seam takes it with
  `tower::settled_outcome`. Official 3.4 settles inside `playerLeave` with the scene intact, so a
  quit by teleport sends `DungeonSettleNotify` result 3 with `onDungeonSettle`'s cancel notify;
  this matches it. DUN-68 gains an unticked in-game check.
- [11-28-2026] (08:58:12) Coverage sweep of the 16 open items against main
  (`docs/plan-sweep-077-070-009-072-066-050`). Every open item was an `**In-game:**` copy, so no
  code changed.
  - STALE, the 16 `**In-game:**` items of the Tests list: copies of the checks
    `docs/CATALOGUE.md` holds under DUN-52 to DUN-72 and DUN-102, where their state lives (DUN-58,
    DUN-68, DUN-71, DUN-72 and DUN-66 have ticked ones there; none was run in this task). The list
    now names the catalogue features per file.
  - STALE, the buff choice item ("record whether the client shows a buff choice"): answered by
    DUN-58's ticked check, where the blessing choice shows the offered blessings; applying a pick
    is DUN-59's open check.
- [11-29-2026] (18:49:24) On `feat/world-dungeon-strengthen-advice` (050's DUN-41): a failed
  chamber's `DungeonSettleNotify` now carries `strengthen_point_data_map`, the team being both
  halves of the run's `TowerRun` teams, as official `getDungeonStrengthenPointData` reads the
  tower teams in a tower level. 7.2 maps `StrengthenPointData`'s base at 1 and the team's points
  at 4, read from the end dialog's bar. Official 3.4's base rows cover tower dungeons up to 3609
  (159 of 435), so the newer floors still send an empty map and show no advice bars (079).
  In-game: DUN-41's Abyss check, not run.
- [11-29-2026] (19:38:12) 050's DUN-41 follow-up: a failed chamber challenge's
  `DungeonChallengeFinishNotify` and the all-dead prompt now carry the same map, both halves of
  the `TowerRun` teams. A retry's `retire` cancel and a despawn cancel see no `TowerRun` and send
  the active team's half instead (050 records why). In-game: none new for the tower.
- [11-30-2026] (00:19:36) L34-2 (DUN-59) and the dungeon 3511 reloads, on
  `fix/dungeon-abyss-lead34-fails`; no server change for either.
  - L34-2: after a failed chamber, Challenge Again showed the same offers with the 7.2 client
    still holding the old pick (no Confirm on it). The server side matches official 3.4: the
    failed settle leaves `cur_level_record` alone and sends no `TowerCurLevelRecordChangeNotify`,
    `resetCurLevelMirrorAvatarBeforeEnterLevel` clears `cur_tower_buff_id` on every entry, and the
    current pick is never in `buff_id_list` (that is the carried `tower_buff_map`). The one
    difference on the wire is the scene: official `enterDungeon` makes a new `DungeonScene`, so
    `jumpToScene` sends `ENTER_DUNGEON` with a new transaction and begin time, while 050's retry
    resets the same scene and sends `ENTER_GOTO` with the old ones. Whether that is what makes
    the 7.2 client keep the pick is client recovery; the server fix it would need (a new scene
    instance for a retry into the scene the player stands in) changes 050's one instance per
    scene and world-scene's same-scene entry, so it waits for a decision.
  - Dungeon 3511 "reloading every 2 minutes" after floor 2 ended was the test run's own console
    teleport into the chamber, repeated by its helper loop; every reload in the log follows a
    console `teleport`, and no server timer fired after the settle.
- [11-30-2026] (01:15:42) `fix/proto-tower-surrender-and-21034`, two gaps the packet-log verifier
  saw in Spiral Abyss gate traces; protocol only, no server change.
  - `TowerSurrenderReq`'s bool at 11 is `is_reconfigure_party` (AstaPS, Starlight-Protocol's 7.0
    dump). Official 3.4 has no such field, so `on_surrender` ignores it: every surrender resets
    the run as before.
  - The empty 21034 before each next-chamber `TowerEnterLevelReq` is `TowerLevelEndChoiceReq`
    (Open Shen name): `is_restart_floor` at 12 and `is_show_end` at 3, sent as the client leaves
    a chamber's end page (next chamber, next floor, Try Again, the floor end page). It decodes
    now and has no handler; whether official answers it is open question 1.
- [11-30-2026] (01:52:10) `fix/tower-retry-restart-floor`, DUN-59 (L34-2) and the restart flag.
  - `TowerEnterLevelReq`'s bool at 11 is `is_restart_floor` (AstaPS, Starlight-Protocol's 7.0
    dump), base field 2. Official 3.4's `TowerEnterLevelReq` has only `enter_point_id` and no
    restart path, and every `TowerEnterLevelReq` in the lead34 traces, L34-2's Challenge Again
    included, came with only the enter point (2 bytes). Nothing reads it, as with the surrender's
    `is_reconfigure_party`; when the 7.2 client sets it is not recovered.
  - Official retry, step by step (`enterTowerLevelDungeon`,
    `resetCurLevelMirrorAvatarBeforeEnterLevel`, `onPostEnterSceneEvent`): the entry checks;
    `getRandomLevelBuffs` into the Rsp's offers; `delAllBuffs`, `cur_tower_buff_id` and its uid
    cleared, the mirror avatars' values put back;
    `enterDungeon` makes a new `DungeonScene` (`jumpToScene`: `ENTER_DUNGEON`, a new transaction
    and begin time, the full scene init); the old scene settles `CANCEL` only while its result is
    still none (a failed chamber's is not); a new level transaction, team 1, the failed conditions
    cleared. No `TowerCurLevelRecordChangeNotify` and no other tower notify; after the arrival
    skills are locked, the team buffs go back on and a forced `TowerLevelStarCondNotify`. Ours
    sent the same tower packets in the L34-2 trace; the scene was the only difference.
  - Decision: the in-game lead's note of 2026-11-30 06:18:58Z (lead35, floor 3 chamber 1, dungeon
    3312) showed a fresh entry (`ENTER_DUNGEON`, a new transaction) gives the old pick its Confirm
    and takes it again, while Challenge Again (`ENTER_GOTO`, the old transaction) did not. The
    coordinator took banked question q358 as yes on that evidence: 050 now enters a tower retry
    into the chamber the player stands in as a fresh dungeon scene instance (050, same date). The
    server side here is unchanged; DUN-59's FAIL is fixed for rerun.
  - The Abyss all-dead with no prompt: the 7.2 client answers `DungeonPlayerDieNotify` itself with
    `DungeonDieOptionReq` `OPT_CANCEL`, settled as result 2. Official 3.4
    `onDungeonDieOptionReq` sends `DIE_OPT_CANCEL` to `handlePlayerQuitDungeon(DIE_OPTION, 2, ...)`,
    a fail, so this matches official; nothing changed.
- [12-01-2026] (20:53:41) `feat/feature-tower-skip-floor`, DUN-115: the first visit (`skip.rs`,
  design above) and `TowerSkipFloorExcelConfigData`.
  - Official 3.4 `trySkipFloorAndGrantReward` grants only the commemorative reward: the skip map
    `rewriteTowerSkipFloorConfig` builds has no reader (`findSkipFloorIndex` is never called),
    and its 3.4 rows (best floors 1 to 12 to 0, 3, 6 or 9) are an older rule. The 7.2 rows are
    two: `LDKEKEKFOCM` is official `prev_level_index` (11, 12) and `HPPGLPGFOKP`
    `cur_level_index` (9, 10), as the rows' texts read "skip Floor 9" and "skip Floors 9 and 10";
    no seed is needed.
  - Built on the 3.4 skeleton (step 1's summary, its best floor as the key) with the Fandom
    wiki's outcome; whether 7.2 also asks full stars, which rewards it grants and when it sends
    `TAKEN_REWARD` are server data (079 "Spiral Abyss floor skip"). Agent picks: the running
    period's summary is left to the next pass, and the skip sends no floor notify, as the answer
    carries the records.
  - `MonthlySummary` gained `interacted` (save field 6).
- [12-01-2026] (21:41:57) `feat/feature-tower-skip-floor` review fixes, DUN-115 (First visit
  above).
  - The skip keys on the last period's highest floor past the corridor at nine stars, saved at
    the period's end as `full_star_floor_index` (save field 7), not on its best floor.
  - Levels already in a skipped floor's record keep their stars and are not paid again; the
    schedule row is looked up before anything is granted; a closed tower leaves the summary
    unread; the running period's summary counts the skipped floors (replacing the earlier agent
    pick that left it to the next pass).
  - The 7.2 schedule column `CACGKJMEHFE` is read as `floor_skip` and gates the skip (inferred,
    079).
  - `grant_or_mail` returns only the items given, so the skip map leaves out a reward the item
    limit refuses; the first pass notify still lists the reward's items, as official
    `composeSettleInfoOnFinishLevel` does.
  - Agent pick: a closed tower's first visit also defers the commemorative reward to the next
    period's first visit.
- [12-02-2026] (05:30:37) `fix/feature-tower-skip-answer`, DUN-115: the skip answer as 7.2
  sends it (First visit above).
  - The row pick is 7.2 behaviour: the last period's highest floor at nine stars picks the row
    (floor 11 full: row 11; floor 12 full: row 12; floor 12 reached with floor 11 short of nine
    stars: no skip).
  - `skip_to_floor_index` is the row's `cur_level_index` itself (row 11: 9, row 12: 10), no
    longer that plus one.
  - `skip_floor_state` is `CAN_NOT_SKIP` for a period with no skip, `HAS_REWARD` on the answer
    that grants and `TAKEN_REWARD` with the saved index on every later answer of the period;
    `NONE` is kept for a closed tower. `MonthlySummary` gained `skip_to_floor_index` (save
    field 8).
  - 7.2 answers list no items in `skip_floor_granted_reward_item_map`, the granting one
    included; the grant stays on the 3.4 skeleton until it is known whether 7.2 grants them
    (079 "Spiral Abyss floor skip").
- [12-02-2026] (05:54:28) `fix/feature-tower-skip-answer`, DUN-115 review fixes: the save block
  names field 8, two tests pin the answer to the running period's summary and to an answer
  before the first visit, and the old-save and clock-rewind edges are recorded as accepted
  (First visit above).
- [12-03-2026] (00:08:12) `feat/feature-tower-mirror-half`, DUN-117: the run's half, from official
  3.4 `forceSetUpTowerTeam`, `enterTowerLevelDungeon` and `TowerCurLevelRecord::toClient`
  (Entering a level above). `TowerProgress.tower_team` (runtime, as official does not save
  `cur_tower_team_id`) is 1 at every entry 050 accepts and takes 050's fielded team at the half
  change, so `is_upper_part` no longer stays true; a refused entry keeps the live level's half.
  Tests seen failing on `todo!()` first. The spire chambers' half change waits on their group
  triggers (079 "Server group, block and scene Lua"); DUN-117's floor 5 check does not. In-game:
  both checks, not run.
- [12-05-2026] (04:51:41) `fix/tower-release-audit`, release audit against official 3.4
  `onDungeonSettle`, `onPostEnterSceneEvent` and `onLogin`: passing a floor's last level reset the
  run, so the run notify after it said empty. Official sets `is_floor_finished` and keeps the
  floor, level and teams in `TowerCurLevelRecord` until the player arrives outside the level or
  logs in, and refuses an entry meanwhile. The run now goes `FloorFinished` (Settle step 4).
  In-game: DUN-107's next floor check, not run.
- [12-05-2026] (05:20:00) `fix/tower-release-audit`, official 3.4 `onScheduleChange` writes a
  summary only for a period whose best floor is past the corridor with a chamber passed, so the
  handbook and both `TowerAllDataRsp` briefs now leave out the others (`passed_corridor`, the
  first visit's rule). The 12 summaries kept from the start of a schedule stay a plan pick.
  In-game: DUN-55's floor 8 check, not run.
- [12-05-2026] (05:55:30) `fix/tower-release-audit`: `TowerAllDataRsp.valid_tower_record_num`
  is now sent as official 3.4 `requestAllData` does, the count of kept summaries, here the
  finished periods past the corridor. `daily_floor_id` and `daily_level_index` stay unfilled.
  In-game: DUN-55's `valid_tower_record_num` check, not run.
- [12-05-2026] (06:43:10) `fix/tower-release-audit`, review fixes: since the 05:20 entry the
  handbook and `monthly_brief` also leave out months short of the corridor. The 12 summaries pick
  is gone, so this now matches official 3.4 `internalFinishSchedule`: a finished period short of
  the corridor drops its summary at the rollover, and 24 finished summaries are kept besides the
  running one, so a cleared period no longer falls out after 11 periods that never count (Schedule
  rollover steps 1 and 4). DUN-107's next floor check is unticked, its code changed. In-game:
  DUN-107's finished run check, not run.
