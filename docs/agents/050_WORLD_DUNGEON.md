# Human - World Dungeon

"In the host's world task"

"World / player / features"

"Pure logic, outbox + events"

"World first"

---

# Agent - World Dungeon

## Scope

Builds `crates/open-shen-world-dungeon`: the world side of every dungeon, domain and Spiral Abyss
floor, run as an extra scene entity inside the host's world (human).

- Dungeon instances, one per dungeon scene per world: create on entry, entry points, enter, quit,
  restart in place, destroy when empty.
- Pass rules from `DungeonPassExcelConfigData`, the time limit, scripted success and failure.
- Revive rules and the die option flow, dungeon way points and slip revive points.
- Settle: success, failure, cancel; the settle countdown; the `DungeonSettled` event carrying
  everything the player side needs to grant rewards and first pass.
- Statue and boss chest claims as the world half of a 032 transaction; weekly boss claims.
- Dungeon scene team: what goes into 041's `TeamOverride` for a dungeon scene (trial avatars,
  tower halves, the avatars a co-op candidate team chose).
- Candidate teams: the official co-op entry flow (create, invite, reply, kick, leave, ready,
  avatar choice) that gathers the players of a world before a multi-player dungeon.
- Persistent dungeons: per-owner group state and way points that survive leaving.
- Tower level runtime: floor and level scenes, team halves, star conditions, level buffs,
  surrender.

Left to other plans: records, enter counts, first-pass and daily rewards, weekly boss counters
(057_PLAYER_TEAM_PROGRESS); tower records, schedule, team and buff choices (070_FEATURE_TOWER);
activity dungeons' own logic (062_FEATURE_ACTIVITY); challenges (047_WORLD_GROUP_CHALLENGE);
scene creation, transfer and scene team mechanics (039, 041); the settle notify composition and
every crossing handler (032_GAME_SEAM); the activity checks a candidate invite runs (062, through
the seam).

## Depends on

- 020_ECS_CORE: `Plugin`, `Registrar`, `Phase`, `PlayerPhase`, `HandlerCtx`, `Event`, `emit`,
  `Outbox`, `Recipient`, `Timers`, `TimerSpec`, `Clock`, `Repeat`, `Fired`, `schedule`, `cancel`,
  `PausableClock`, `WallClock`, `WorldRng`, `GameData`, `PlayerIndex`, `PlayerUid`, `ActiveTeam`.
- 021_ECS_PERSIST_MOVE: `PersistEntry`, `SaveCx`, `LoadCx`, `DirtyCx`, `changed_on_root`,
  `PartError`, `PersistScope::{Player, WorldOwner}`. Tags are `crate/component` strings
  (reconciliation ruling).
- 003_TYPES: `Uid`, `Guid`, `EntityId`, `DungeonId`, `SceneId`, `GroupId`, `ConfigId`, `PointId`,
  `QuestId`, `MonsterId`, `RewardId`, `DropId`, `ItemId`, `AvatarId`, `Vec3`, `UnixMillis`,
  `Retcode`, `ElementType`.
- 017_RESOURCES_TABLES: the area-7 dungeon and tower tables, `BinOutput/Scene/Point`.
- 039_WORLD_SCENE_CORE: `get_or_spawn_scene(&mut World, SceneId) -> Result<Entity, SceneError>`
  (one scene entity per `SceneId` per world), `despawn_scene(&mut World, Entity)`,
  `players_in_scene`, `SceneRoot`, events `EnteredScene`, `LeftScene`.
- 041_WORLD_SCENE_ENTER: `begin_transfer(&mut World, Entity, TransferDest, TransferReason)` with
  `TransferDest::{Dungeon { scene_id, dungeon_id, at }, Point { scene_id, point_id }, Pos {
  scene_id, pos, rot }, Born { scene_id }}`, `TransferReason::{DungeonEnter, DungeonQuit,
  DungeonReviveOnWaypoint}`, `TeamOverride` with `set_team_override` and `clear_team_override`,
  `set_return_location(world, player, scene_id, pos, rot)`, `in_dungeon`.
- 042 and 043 world-combat: `revive(world, entity, ReviveHp::Ratio(p), HpReason::AddRevive)`,
  `FightProps`, `add_server_buff`, `del_server_buff`, events `AllAvatarsDead { uid, scene,
  die_type, murderer }`, `AvatarDied`, `CreatureDamaged`, `CreatureDied`, `SkillCast`,
  `ElementReactionTriggered`.
- 046 and 047 world-group: `raise(world, GroupEvent { kind: EventType::DungeonSettle, target:
  GroupTarget::Scene(scene), evt })` with `param1` = 1 on success, 0 on failure, and the same
  shape for `DungeonRewardGet`, `DungeonAllAvatarDie`, `DungeonAvatarSlipDie`, `DungeonRevive`;
  `GroupSeeds`, `snapshot_groups`, `load_instance_groups`, `unload_group`, `group_cleared`;
  events `ChallengeFinished { scene_id, group_id, index, challenge_id: ChallengeId, result, .. }`,
  `GroupMonstersCleared { scene_id, group_id, .. }`; `finish_scene_challenges(world, scene,
  result, FinishReason::DungeonSettled)`, `SceneDungeonType` on a scene (047, asked by this plan;
  world-group sits below this crate, so 047 cannot read `DungeonScene`),
  `challenge_timing(world, group, index) -> Option<(Duration, Duration)>`, `ChallengeId`,
  `ChallengeResult`.
- 048 and 049 world-gadget: `MonsterDied { scene, killer, monster_id, group_id, config_id, kind,
  .. }` (049; a `monster_type` field is asked of 049 if `KILL_TYPE_MONSTER` needs more than
  `kind`), `SpawnLevelOverride` on a scene, `Gadget.kind == GadgetType::RewardStatue`, `Chest {
  kind: ChestKind::Boss }`, `InteractCost`.
- Base enums used as they are: `SettleShowType`, `PlayerDieType` (open-shen-proto).
- 071_FEATURE_MATCH: `match_state::on_team_started(world, host)`, which 032 routes from this
  crate's `CandidateTeamStarted` to interrupt a host that is still matching.

## Design

### Module layout

```
crates/open-shen-world-dungeon/src/
  lib.rs        PLUGIN, pub use of the API below
  def.rs        DungeonDef, DungeonKind, SubKind, Involve, SettleCountdowns, resolve()
  pass.rs       PassRule, PassCond, PassLogic, PassTracker, PassInput, PassState
  instance.rs   DungeonScene, DungeonPhase, create(), reset(), destroy_if_empty()
  enter.rs      EnterPlan, DungeonTeam, check_enter(), enter(), quit(), restart(), ReturnPoint
  candidate.rs  CandidateTeam, CandidateMember, slot_count(), the candidate team handlers
  revive.rs     ReviveState, ReviveRule, DungeonDeath, on_all_dead(), die_option()
  settle.rs     settle(), SettleResult, DungeonOutcome, FailReason, PlayerSettle, PlayerStats
  statue.rs     StatuePlan, StatueKind, ResinChoice, plan(), apply()
  points.rs     way points and slip revive points
  persistent.rs PersistentDungeons, PERSISTENT_ENTRY
  tower.rs      TowerLevelPlan, TowerRun, StarCond, TowerOutcome, enter_level(), surrender(),
                star logic
  handlers.rs   world-only packet handlers
  events.rs     DungeonStarted, DungeonSettled, DungeonLeft, DungeonStatueClaimed,
                TowerEnterFailed, CandidateTeamStarted
  error.rs      DungeonError
```

### Definitions (`def.rs`)

`DungeonDef::resolve(&GameData, DungeonId) -> Result<DungeonDef, DungeonError>` joins the
`DungeonExcelConfigData` row with its `DungeonPassExcelConfigData` row when an instance is created
(agent: two binary-searched rows per entry, nothing worth caching).

```rust
pub struct DungeonDef {
    pub id: DungeonId,
    pub scene_id: SceneId,
    pub kind: DungeonKind,            // `type`; 190 values in 7.2, unknown -> Other(String)
    pub sub_kind: SubKind,            // Talent, Weapon, Reliquary, Boss, LeyLineChallenge, None
    pub play: PlayType,               // None, TrialAvatar, MistTrial, FoggyMaze
    pub involve: Involve,             // OnlySingle, SingleMultiple
    pub pass: PassRule,
    pub revive: ReviveRule,
    pub countdowns: SettleCountdowns,
    pub statue: Option<StatueDef>,    // statueCostID/Count, statueDrop
    pub level_revise: u32,
    pub show_level: u32,
    pub forbid_restart: bool,         // forbiddenRestart
    pub pass_jump: Option<DungeonId>, // passJumpDungeon
    pub settle_shows: Vec<SettleShowType>,
}

pub struct SettleCountdowns { pub success: Duration, pub fail: Duration, pub quit: Duration }
pub struct ReviveRule { pub max: u32, pub interval: Duration, pub ban_after_settle: bool }
pub struct StatueDef { pub cost_item: ItemId, pub cost_count: u32, pub drop: DropId }
```

037 reads the same row's `type` from the pack for matchmaking (`DUNGEON_CHESS` caps a match at 2),
as the candidate team's `player_limit` below does. `reviveMaxCount` is one pool shared by every
player of the instance, and an absent value is 0 revives (official `getLeftReviveCount`). The
countdowns are the row's `settleCountdownTime`, `failSettleCountdownTime` and
`quitSettleCountdownTime`, read as the official `DungeonScene::settle` reads them (close time =
settle time + the countdown for the result); the 7.2 export drops zero values, so an absent field
is 0 and the scene closes at settle.

### Pass rules (`pass.rs`)

Pure, no ECS, unit tested. Condition types and their 7.2 counts: `FINISH_QUEST` 155,
`FINISH_CHALLENGE` 139, `END_MULTISTAGE_PLAY` 49, `KILL_GROUP_MONSTER` 47, `KILL_MONSTER` 18,
`IN_TIME` 5, `KILL_MONSTER_COUNT` 2, `KILL_TYPE_MONSTER` 1, the same eight classes as the
official `DungeonCondition` family.

```rust
pub enum PassCond {
    InTime { seconds: u32 },
    FinishQuest { quest: QuestId },
    FinishChallenge { index: ChallengeIndex },   // official matches the challenge index
    EndMultistagePlay { group: GroupId },
    KillGroupMonster { group: GroupId },
    KillMonster { monster: MonsterId, count: u32 },
    KillMonsterCount { count: u32 },
    KillTypeMonster { monster_type: u32, count: u32 },
    Unknown(String),
}
pub enum PassLogic { And, Or }   // absent logicType is And
pub struct PassRule { pub logic: PassLogic, pub conds: Vec<PassCond> }   // empty-param rows dropped

pub enum PassInput {
    QuestFinished(QuestId),
    ChallengeFinished { index: ChallengeIndex, result: ChallengeResult },
    MultistageEnded(GroupId),
    GroupMonstersCleared(GroupId),
    MonsterKilled { monster: MonsterId, monster_type: u32 },
    Elapsed { seconds: u32 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassState { Pending, Passed, Failed(FailReason) }

pub struct PassTracker { rule: PassRule, met: Vec<bool>, kills: u32, kills_by_type: Vec<u32> }
impl PassTracker {
    pub fn new(rule: PassRule) -> Self;
    pub fn apply(&mut self, input: &PassInput) -> PassState;
    pub fn unmet(&self) -> Vec<u32>;    // indices, the client's fail_cond_list
}
```

Rules (agent where the official source is not explicit):

- A rule with no conditions never passes; the dungeon ends only by script (`CauseDungeonSuccess`
  or `CauseDungeonFail`), which is how 1,204 of 2,426 rows work.
- `InTime` counts as met while the time has not run out; `Elapsed` past it turns it unmet.
  The result is official `checkDungeonResult`, checked only when a condition changes: `And`
  passes with every condition met and fails with any unmet `InTime`, `Or` passes with any met and
  fails only with all unmet (`Failed(TimeOut)`).
- `ChallengeFinished { result: Fail }` leaves a `FinishChallenge` condition unmet (official
  `DungeonCondFinishChallenge::onChallengeFinish` only meets on success); the dungeon fails by
  its script or its time.
- `Unknown` never becomes met and logs `warn!` once per dungeon id; under `Or` the others still
  pass it.
- `apply` after `Passed` or `Failed` returns the same state and changes nothing.

### Instances (`instance.rs`)

```rust
/// On the dungeon's scene entity; one per dungeon scene per world.
#[derive(Component)]
pub struct DungeonScene {
    pub dungeon_id: DungeonId,
    pub creator: Uid,
    pub phase: DungeonPhase,
    pub started_at: Option<UnixMillis>,     // scene game time at Running
    pub pass: PassTracker,
    pub revive: BTreeMap<Uid, ReviveState>,
    pub claimed: BTreeSet<Uid>,             // statue or boss chest taken
    pub way_points: Vec<PointId>,           // activation order, last is newest
    pub slip_points: Vec<PointId>,
    pub timers: InstanceTimers,             // time limit and countdown TimerIds
    pub tower: Option<TowerRun>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonPhase { Created, Running, Settled(DungeonOutcome), Closing }
```

The entity is the scene entity 039's `get_or_spawn_scene(scene_id)` returns; this crate inserts
`DungeonScene` on it. 039 keeps one scene entity per `SceneId` per world, so a world holds at most
one instance of a dungeon scene, and `DungeonScene` is found by its scene entity. In co-op every
member of the candidate team enters together (below), so they share the one instance.

State machine:

```
Created  --first player finished entering (EnteredScene)--> Running   emit DungeonStarted
Running  --PassTracker Passed or CauseDungeonSuccess-------> Settled(Success)
Running  --Failed, CauseDungeonFail, all players out of revives, last player quit--> Settled(Fail)
Settled  --countdown timer (success, fail or quit length)-> Closing  quit every player
Running | Settled --restart---------------------------------> Created (reset in place)
any      --no players left (LeftScene)---------------------> destroy: drop groups, despawn scene
```

`reset` (restart): unload every group of the scene (046 `unload_group`, `SceneClosed`), replace
`DungeonScene` with a fresh one built from the same `EnterPlan`, load the groups again
(`load_instance_groups`, with the stored seeds for a persistent dungeon, else empty), and move
every player of the instance through a same-scene transfer (`TransferDest::Dungeon`,
`DungeonEnter`). The scene entity stays, so 039's one-entity rule holds.

- `Settled` is entered once; `settle()` checks the phase first, so a script failing a dungeon
  while the pass condition completes in the same settle settles once (Grasscutter guards the same
  re-entry with its `ended` flag).
- A player who quits while `Running` in a single-player instance settles it as
  `Fail(Quit)` first (official `trySettleCurDungeonBeforeTransfer`), so records see the attempt.
- Destroying an instance with `Persistent` saves its groups first (below).

### Entering, quitting, restarting (`enter.rs`)

```rust
pub struct EnterPlan {
    pub dungeon_id: DungeonId,
    pub entry_point: Option<(SceneId, PointId)>,   // where quit returns to
    pub team: Option<DungeonTeam>,                 // None: the player's own ActiveTeam
    pub players: Vec<Entity>,                      // first is the creator
}
pub struct DungeonTeam { pub per_player: Vec<(Uid, Vec<Entity>)> }

/// World-side checks only: def exists, every player can transfer, involve type allows the count.
pub fn check_enter(world: &World, plan: &EnterPlan) -> Result<(), DungeonError>;
pub fn enter(world: &mut World, plan: EnterPlan) -> Result<Entity, DungeonError>;   // the scene
pub fn quit(world: &mut World, player: Entity, reason: QuitReason) -> Result<(), DungeonError>;
pub fn restart(world: &mut World, player: Entity, reason: RestartReason)
    -> Result<Entity, DungeonError>;

/// Runtime only: where `quit` sends the player. The saved return is 041's `SavedPresence.prev_*`.
#[derive(Component, Clone, Copy, Debug)]
pub struct ReturnPoint { pub scene_id: SceneId, pub pos: Vec3, pub rot: Vec3 }

pub enum QuitReason { Client, CountdownElapsed, Timeout, ForceAll, Gm }
pub enum RestartReason { DieRetry, DailyRestart }   // base DungeonRestartReason
```

`enter` order: `get_or_spawn_scene` (an instance already running joins its players instead of
creating), insert `DungeonScene` and 047's `SceneDungeonType` (the row's `type`, for the challenge
rules of `DUNGEON_EFFIGY` and `DUNGEON_CHAR_AMUSEMENT`), insert the scene's `SpawnLevelOverride`
when the dungeon fixes monster levels (049 reads it for monsters, 048 for client gadgets whose
config `levelOption` is 1, the official `AbilityComp::getDungeonReviseLevel`), load its groups (046
`load_instance_groups`, from persistent seeds when the dungeon is persistent, else empty seeds),
`set_team_override` per player when a `DungeonTeam` is given, store `ReturnPoint` on each player
(its current scene position, or the entry point's `tranPos` when given, then also
`set_return_location` so a logout returns there), then
`begin_transfer(TransferDest::Dungeon { .. }, DungeonEnter)` for each player. The player-side half (enter counts, tickets, level limits,
quest-gated entry) is the seam's check; `PlayerEnterDungeonReq` is a 032 transaction whose world
check is `check_enter`.

Co-op: a dungeon with `Involve::OnlySingle` cannot be entered while the world has more than one
player (`RETCODE_DUNGEON_CANNOT_ENTER_PLOT_IN_MP` for plot dungeons, else
`RETCODE_DUNGEON_ENTER_FAIL`). A `SingleMultiple` dungeon in co-op is entered through the world's
candidate team (below): the leader's `PlayerEnterDungeonReq` takes every member in.

`quit`: `clear_team_override`, transfer to `ReturnPoint` with `TransferDest::Pos` (or
`TransferDest::Born { scene_id: 3 }` when absent, with a `warn!`) and `DungeonQuit`, remove
`ReturnPoint`, emit `DungeonLeft`. `restart` refuses with
`RETCODE_DUNGEON_REPLAY_NEED_ALL_PLAYER_DIE` or the forbid flag as the official checks do, then
runs `reset` on the instance (same entry point and team); group state of the run is dropped,
which is how scripts reset.

Logging out inside a dungeon: nothing here. 041 never resumes a dungeon: the next login's
`Resume` goes to `SavedPresence.prev_*`, which `join_scene` wrote on the way in (or
`set_return_location` from an entry point), so the player starts at the entrance (official
`quit_scene_id`). Dungeons are not resumed after a logout, as the official server: the logout
leaves the instance like a quit, so a single-player instance still `Running` settles as
`Fail(Quit)` first and the attempt counts as failed.

### Revive (`revive.rs`)

```rust
pub struct ReviveState { pub used: u32, pub dead_since: Option<UnixMillis> }
/// From 043's `AllAvatarsDead`; named apart from 042's `DieInfo`.
pub struct DungeonDeath { pub die_type: PlayerDieType, pub murderer: Option<EntityId> }
pub fn on_all_dead(world: &mut World, scene: Entity, uid: Uid, death: DungeonDeath);
pub fn die_option(world: &mut World, player: Entity, option: DieOption) -> Result<(), DungeonError>;
pub enum DieOption { Revive, Replay, Cancel }   // PlayerDieOption 3, 1, 2
```

- `AllAvatarsDead` in a `Running` instance: record `dead_since`, raise
  `GroupEvent::DungeonAllAvatarDie` (89 trigger uses in the 7.1 scripts), send
  `DungeonPlayerDieNotify { revive_count: left, wait_time: interval, dungeon_id, die_type,
  murderer_entity_id }` to the player. When every player in the instance is dead with no revives
  left, settle `Fail(AllDead)`. A fall into a slip zone raises `DungeonAvatarSlipDie` and
  respawns at the newest slip revive point instead.
- `Revive`: refused with `RETCODE_DUNGEON_REVIVE_EXCEED_MAX_COUNT` when none left, or
  `RETCODE_DUNGEON_REVIVE_FAIL` inside the interval; otherwise `used += 1`, revive every avatar of
  that player with `revive(world, avatar, ReviveHp::Ratio(p), HpReason::AddRevive)` where `p` is
  the official `PlayerDungeonComp::getReviveHpPercent` over 100: 100 in a trial avatar activity
  dungeon, else `CONST_VALUE_HURT_REVIVE_HP_PERCENT` (35 in 7.2; the official 3.4 value when the
  row is missing), then transfer to the newest activated way point or the scene
  born point (`DungeonReviveOnWaypoint`), raise `DungeonRevive`.
- `Replay` is `restart(DieRetry)`; `Cancel` is `quit(Client)`.

A dungeon sets no 041 `ReviveOverride`: its revives are the die option above, and the official
`findRebornPositionRotation` has no dungeon branch. The `BeforeLastValid` slot belongs to the
transfer guard and multistage positions, the `AfterLastValid` slot to plays and galleries (051).

### Way points (`points.rs`)

`DungeonWayPointActivateReq { way_point_id }`: the point must exist in the scene's points and be a
dungeon way point; append it, broadcast `DungeonWayPointNotify { active_way_point_list, is_add }`
to the instance, respond. `DungeonSlipRevivePointActivateReq` the same for slip points. Persistent
dungeons keep the list per owner (below).

### Settle (`settle.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonOutcome { Success, Fail(FailReason), Cancel }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailReason { TimeOut, AllDead, Challenge, Script, Quit, Gm }

#[derive(Clone, Debug)]
pub struct SettleResult {
    pub outcome: DungeonOutcome,
    pub use_time: Duration,
    pub close_at: UnixMillis,           // DungeonSettleNotify.close_time
    pub creator: Uid,
    pub fail_conds: Vec<u32>,
    pub tower: Option<TowerOutcome>,
}
#[derive(Clone, Debug)]
pub struct PlayerSettle { pub uid: Uid, pub stats: PlayerStats }
#[derive(Clone, Debug, Default)]
pub struct PlayerStats {
    pub avatars_by_element: BTreeMap<ElementType, u32>,
    pub settle_show: Vec<(SettleShowType, u32)>,   // time cost, chests, kills per settleShows
    pub revives_used: u32,
    pub fight: FightStats,                         // tower levels only, else empty
}
/// Per avatar id, for 070's tower records (`TowerMonthlyCombatRecord`).
#[derive(Clone, Debug, Default)]
pub struct FightStats(pub BTreeMap<AvatarId, AvatarFight>);
#[derive(Clone, Copy, Debug, Default)]
pub struct AvatarFight { pub damage_dealt: f32, pub damage_taken: f32, pub kills: u32,
                         pub skill_casts: u32, pub burst_casts: u32 }

#[derive(Debug)]                       // 032 assumed this shape; this plan defines it
pub struct DungeonSettled {
    pub scene: Entity,
    pub dungeon_id: DungeonId,
    pub result: SettleResult,
    pub players: Vec<PlayerSettle>,     // instance players in entry order
}
impl Event for DungeonSettled {}

pub fn settle(world: &mut World, scene: Entity, outcome: DungeonOutcome);
```

`settle` order, each step pushing its own packets (matches 032's worked example):

1. Phase guard; set `Settled(outcome)`; cancel the time limit timer.
2. On success only, revive every dead avatar in the instance (official `settle` calls
   `reviveAllDeathPlayer` in the success branch).
3. `finish_scene_challenges(world, scene, result, FinishReason::DungeonSettled)`: 047 sends
   `DungeonChallengeFinishNotify`.
4. `raise(world, GroupEvent { kind: EventType::DungeonSettle, target: GroupTarget::Scene(scene),
   evt })` with `param1` the success flag: Lua triggers run in this settle, before step 5's
   subscribers, because 046 queues `GroupDispatch` signals FIFO before step 5's emit (020).
5. Build `PlayerSettle` per player (element counts from the dungeon team, settle shows from the
   instance counters) and `emit(DungeonSettled)`.
6. Schedule the countdown timer (`Clock::Wall`, success, fail or quit length) whose callback
   moves to `Closing` and quits every player with `CountdownElapsed`.
7. `pass_jump` set and success: after the countdown, enter the jump dungeon instead of quitting.

The seam's `dungeon::on_settled` grants rewards and sends `DungeonSettleNotify` (032); this crate
never sends it. First-pass and other settle rewards go through 055's `grant_or_mail`; only statue
and boss chest drops use `check_loose` (below). `settle_show` keys are the base `SettleShowType`
values, filled only for the dungeon's `settleShows`.

### Statue and boss chest (`statue.rs`)

The claim is 032's "chest with a cost" transaction. World-gadget sits below this crate and never
calls it: the seam (032's interact handler) checks the gadget's `Gadget.kind ==
GadgetType::RewardStatue`, or a `Chest { kind: ChestKind::Boss }`, and calls `statue::plan`.

```rust
pub enum ResinChoice { Original, Condensed, Fragile }   // from GadgetInteractReq fields
pub enum StatueKind { Normal, WeeklyBoss }
pub struct StatuePlan {
    pub scene: Entity,
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub kind: StatueKind,
    pub base_cost: InteractCost,   // 048's world-side cost, before any weekly discount
    pub choice: ResinChoice,
    pub drop: DropId,
}
pub fn plan(world: &World, player: Entity, gadget: Entity, choice: ResinChoice)
    -> Result<StatuePlan, Retcode>;
pub fn apply(world: &mut World, plan: &StatuePlan);
```

- `plan` refuses unless the instance is `Settled(Success)` (`RETCODE_DUNGEON_NOT_SUCCEED`), the
  player has not claimed, and the statue def exists. A cost id other than original resin (106)
  ignores `choice`; `Condensed` is allowed only when the base cost is 20, as in Grasscutter and
  AstaPS.
- `plan` returns `kind: Normal`. The seam sets `WeeklyBoss` when 057's `is_weekly_boss_chest`
  holds for the plan's dungeon and the gadget's scene and group (a dungeon under a
  `DUNGEON_ENTRY_TYPE_TRIAL` entry, or a `scene:group` listed in
  `CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM[2]`), and then 057's `weekly_boss_cost` turns
  `base_cost` into the paid cost: `ceil(base * 0.5)` (`[1]`) for the week's first three claims
  (`[0]`), else `base`. It rolls `drop` (doubled for `Condensed`), checks the items with 055's
  `check_loose` (032 runs the check before the pay step), pays, calls `apply` and grants them.
- `apply` inserts the uid into `claimed`, raises `GroupEvent::DungeonRewardGet`, and emits
  `DungeonStatueClaimed { uid, dungeon_id, kind }` for records.

### Persistent dungeons (`persistent.rs`)

A persistent dungeon keeps its group state and activated points per world owner, so re-entering
continues where the owner left (official `PersistentDungeonScene`, `persistent_dungeon_scene_bin`
on the owner's scene bin).

```rust
#[derive(Component, Default)]   // on the owner's player entity
pub struct PersistentDungeons(BTreeMap<DungeonId, PersistentState>);
pub struct PersistentState { pub groups: GroupSeeds, pub way_points: Vec<PointId>,
                             pub slip_points: Vec<PointId> }
```

- `PERSISTENT_ENTRY`: tag `world-dungeon/persistent`, scope `WorldOwner` (dormant while the owner
  is a guest), schema 1, message `PersistentDungeonsCompBin`; `changed_on_root`.
- On destroy of a persistent instance: `snapshot_groups` into the owner's entry. On create:
  `load_instance_groups` with the stored seeds.

A dungeon is persistent when its scene row's `subtype` is `SCENE_SUB_TYPE_PERSISTENT_DUNGEON`,
the field the official `SceneMgr::createScene` reads to build a `PersistentDungeonScene`. The 7.2
`SceneExcelConfigData` keeps `subtype` named: 30 scenes carry it, each the scene of one dungeon.
Lua `EnterPersistentDungeon` (one call in the 7.1 scripts) enters the same kind.

### Candidate teams (`candidate.rs`)

Co-op entry follows the official candidate team (`DungeonCandidateTeam`, one per host world on
`PlayerWorld`, handlers in `DungeonHandler`). A world 037 and 071 matched for a domain enters it
only through this team, opened by the host at the entrance like any co-op world.

```rust
/// On the world's root entity; runtime only, at most one per world.
#[derive(Component, Default)]
pub struct CandidateTeam {
    pub dungeon_id: Option<DungeonId>,         // None: no team
    pub entry_point: Option<PointId>,
    pub kind: CandidateKind,
    pub player_limit: u32,
    pub members: Vec<CandidateMember>,         // first is the leader
    pub invites: BTreeMap<Uid, UnixMillis>,    // invitee, expiry
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CandidateKind { #[default] Request = 1, Mechanicus = 3 }   // the official match_type
pub struct CandidateMember { pub uid: Uid, pub avatars: Vec<Guid>, pub ready: bool,
                             pub changing_avatar: bool, pub slots: u32 }

/// `4 / players`, the leader also takes `4 % players`; pure.
pub fn slot_count(players: u32, is_leader: bool) -> u32;
```

Every change below ends with `DungeonCandidateTeamInfoNotify` to the members.

- `DungeonCandidateTeamCreateReq { point_id, dungeon_id }`: the sender is the host in its own
  world, the world has more than one player, the dungeon allows co-op (`isCanMulEnter`:
  `SingleMultiple`), `point_id` is a dungeon entry of the sender's scene, the seam's activity
  dungeon check passes, and no gallery runs in the scene (`RETCODE_ANY_GALLERY_STARTED`). The team
  is reset with `player_limit` 4, or 2 for `DUNGEON_CHESS` and `DUNGEON_WIND_FIELD` dungeons, and
  the leader joins ready.
- `DungeonCandidateTeamInviteReq { player_uids }`: leader only; a full team
  `RETCODE_DUNGEON_CANDIDATE_TEAM_IS_FULL`. Each invitee must be in the world, not in a dungeon,
  have a living avatar and pass the seam's activity checks, else it is listed in
  `invalid_player_uids`; the invite expires after
  `CONST_VALUE_DUNGEON_CANDIDATE_INVITE_VAILD_TIME_SEC` (10 s in 7.2; 10 when the row is missing,
  as the official `resetAll`), and
  `DungeonCandidateTeamInviteNotify` goes to the invitee. When the request succeeds, emit
  `CandidateTeamStarted { host }`, which 032 routes to 071's `match_state::on_team_started`: a
  leader still matching is taken out with `Interrupted` (official
  `DungeonHandler::onDungeonCandidateTeamInviteReq` sends `MATCH_UNIT_REMOVE_OP_INTERRUPTED` for
  the sender after a successful invite).
- `DungeonCandidateTeamReplyInviteReq { is_accept }`: an expired invite `RETCODE_MP_REPLY_TIMEOUT`,
  no team `RETCODE_DUNGEON_CANDIDATE_TEAM_IS_DISMISS`, full `..._IS_FULL`, no avatar that can join
  `RETCODE_MP_REPLY_NO_VALID_AVATAR`. Accepting adds the member and moves it to the team's entry
  point (041 `begin_transfer` with `TransferDest::Pos`); refusing sends
  `DungeonCandidateTeamRefuseNotify` to the leader.
- `DungeonCandidateTeamKickReq { player_uid }`: leader only; the kicked member gets
  `DungeonCandidateTeamPlayerLeaveNotify`.
- `DungeonCandidateTeamLeaveReq`, and a member who leaves the world scene, leaves the world,
  disconnects or whose current avatar dies (`handlePlayerLeave`): the leader leaving dismisses the
  team (`DungeonCandidateTeamDismissNotify`), any other member leaves it
  (`DungeonCandidateTeamPlayerLeaveNotify`).
- `DungeonCandidateTeamSetReadyReq { is_ready }`, `DungeonCandidateTeamChangeAvatarReq
  { avatar_guid_list }` (at most the member's `slots`, its own avatars only) and
  `DungeonCandidateTeamSetChangingAvatarReq { is_changing_avatar }` update the member. Slots are
  recomputed with `slot_count` whenever the member count changes.
- Entering: the leader's `PlayerEnterDungeonReq` for the team's dungeon is checked by
  `check_enter`: another dungeon or a member who is not the leader `RETCODE_FAIL`, anyone not
  ready `RETCODE_DUNGEON_CANDIDATE_TEAM_NOT_ALL_READY`, an avatar chosen twice
  `..._HAS_REPEAT_AVATAR`, a member below the dungeon's `limitLevel` `..._SOMEONE_LEVEL_LIMIT`.
  Then `enter` runs with every member and a `DungeonTeam` of their chosen avatars (the official
  `setCandidateTeamPlayerMap` on the multi-player scene team), and the team is reset.

### Tower runtime (`tower.rs`)

070 owns schedules, records, floor unlocks, team and buff choices, and handles
`TowerEnterLevelReq` itself: it pushes `EnterTowerLevel`, which 032 executes by mapping it to a
`TowerLevelPlan` (guids to avatar entities, buff ids to `TowerBuff`) and calling `enter_level`.
070's `SurrenderTowerLevel` is executed by 032 into `surrender`.

```rust
pub struct TowerLevelPlan {
    pub dungeon_id: DungeonId,
    pub floor_id: u32,
    pub level_index: u32,                 // 1..=3
    pub halves: [Vec<Entity>; 2],         // avatar entities of TowerTeam 1 and 2
    pub buffs: Vec<TowerBuff>,            // ability buffs from TowerBuffExcelConfigData
    pub monster_level: u32,
    pub stars: [StarCond; 3],             // from TowerLevelExcelConfigData.conds
}
pub enum StarCond { LeftTimeMoreThan { challenge_index: u32, seconds: u32 },
                    GuardHpGreaterThan { challenge_index: u32, percent: u32 } }
pub enum TeamHalf { Upper, Lower }
pub struct TowerBuff { pub tower_buff_id: u32, pub buff_id: u32, pub lasting: BuffLasting }
pub enum BuffLasting { Floor, Level, Immediate }   // lastingType
pub enum StarStatus { Met { value: u32 }, Failed, Paused }
pub struct TowerRun { pub plan: TowerLevelPlan, pub half: TeamHalf, pub failed: [bool; 3],
                      pub paused: bool }
pub struct TowerOutcome { pub floor_id: u32, pub level_index: u32, pub stars: u8,
                          pub finished_conds: Vec<u32> }

/// An `Err` also emits `TowerEnterFailed { uid }` for 070.
pub fn enter_level(world: &mut World, player: Entity, plan: TowerLevelPlan)
    -> Result<Entity, DungeonError>;
/// Settles the running level as `Fail(Quit)`.
pub fn surrender(world: &mut World, player: Entity) -> Result<(), DungeonError>;
/// `limit` and `elapsed` come from 047's `challenge_timing`.
pub fn star_state(run: &TowerRun, limit: Duration, elapsed: Duration, guard_hp: Option<f32>)
    -> [StarStatus; 3];   // pure, tested
```

- `enter_level` is `enter` with `team = halves[0]` and `TowerRun` set, then `add_server_buff`
  for each buff on every avatar of both halves, then `TowerLevelStarCondNotify` with the three
  conditions. The outcome reaches 070 in `DungeonSettled`'s `SettleResult.tower`.
- Lua `TowerMirrorTeamSetUp(team)` (234 calls) switches the override to the other half and sends
  `TowerMiddleLevelChangeTeamNotify`; avatar HP carries over within a floor (official
  `checkAndResetMirrorAvatarCurProp`), which needs nothing here because avatars are the player's
  own entities.
- `TowerCountTimeStatus(status)` (34 calls) pauses or resumes the star timer (`paused`).
- Star conditions re-evaluate on challenge progress and on the guard gadget's `CreatureDamaged`
  (`guard_hp` is 042's `hp_ratio(cur_hp, max_hp)` from its `FightProps`); a newly failed
  condition sends `TowerLevelStarCondNotify` with `is_fail` set. On settle,
  `TowerOutcome.stars` is the count of conditions still met when successful, 0 otherwise.
- Monster level overrides the group's level for spawns in this scene: `enter_level` inserts 049's
  `SpawnLevelOverride(plan.monster_level)` on the scene.

### Fight statistics

While a tower level runs (`TowerRun` present), each player's `FightStats` counts, per avatar,
from 043's events: `CreatureDamaged` (dealt by the attacking avatar, taken by a target avatar),
`CreatureDied` (a `killer_entity` that is an avatar) and `SkillCast` (`burst_casts` when the
skill is the avatar's energy skill, else `skill_casts`). An attacker that is not an avatar counts
for the avatar it belongs to through `ChildOf`, else for nobody (agent). `settle` copies them
into `PlayerStats.fight`; 032 copies that into 070's `TowerSettle`. Other dungeons leave it
empty. Mist trial fight statistics (official `enableMistTrialStat`) belong to an activity
dungeon, a stub-only area owned by 062; nothing is built for them here.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum DungeonError {
    #[error("dungeon {0} is not in the pack")]
    UnknownDungeon(DungeonId),
    #[error("entity is not in a dungeon scene")]
    NotInDungeon,
    #[error("dungeon {0} refused: {1:?}")]
    Refused(DungeonId, Retcode),
    #[error("point {0} is not a way point of scene {1}")]
    BadPoint(PointId, SceneId),
}
impl DungeonError { pub fn retcode(&self) -> Retcode; }
```

## Persistence

- `world-dungeon/persistent`, scope `WorldOwner`, `PersistentDungeonsCompBin { repeated
  PersistentDungeonBin dungeons = 1; }` with `dungeon_id = 1`, `groups = 2` (046's group seed
  bytes), `way_points = 3`, `slip_points = 4`.
- Instance state and `ReturnPoint` are never saved: an instance does not outlive the world task
  or its players, and the saved return is 041's `SavedPresence`.

## Events and intents

Published (mechanism 1, routed by 032): `DungeonStarted { scene, dungeon_id, players }` (quest
`EnterDungeon` content, watcher), `DungeonSettled` (032 `dungeon::on_settled`, then tower and
activity; 070 reads `SettleResult.tower`), `DungeonLeft { uid, dungeon_id, reason }`,
`DungeonStatueClaimed { uid, dungeon_id, kind }` (player-core records), `TowerEnterFailed { uid
}` (070, when `enter_level` fails), `CandidateTeamStarted { host: Uid }` (071
`match_state::on_team_started`, after every successful `DungeonCandidateTeamInviteReq`).

Consumed, same side: `EnteredScene`, `LeftScene`, `AllAvatarsDead`, `ChallengeFinished`,
`GroupMonstersCleared`, `MonsterDied`; `CreatureDamaged`, `CreatureDied`, `SkillCast` (043) for
tower fight statistics.

Consumed through the seam, which calls this crate's functions: quest finished (player-quest
`QuestStateChanged` to `pass_input(world, player, PassInput::QuestFinished)`), `EnterDungeon {
uid, dungeon_id, point_id }` intent to `enter`, 070's `EnterTowerLevel` (mapped to
`TowerLevelPlan`) to `enter_level` and `SurrenderTowerLevel` to `surrender`, item effect
`RelaxDungeonTime` to `relax_time(world, player, seconds)` (moves the time limit end, official
`relaxTimeRestriction`), the statue claim to `statue::plan` and `apply`.

```rust
pub fn pass_input(world: &mut World, player: Entity, input: PassInput);
pub fn relax_time(world: &mut World, player: Entity, seconds: u32);
```

## Packets

Handled here (world only): `PlayerQuitDungeonReq`, `DungeonDieOptionReq`,
`DungeonWayPointActivateReq`, `DungeonSlipRevivePointActivateReq`, `DungeonRestartReq` (single
player; the invite flow for co-op is later), `DungeonInterruptChallengeReq` (forwards to 047), and
the candidate team requests: `DungeonCandidateTeamCreateReq`, `DungeonCandidateTeamInviteReq`,
`DungeonCandidateTeamReplyInviteReq`, `DungeonCandidateTeamKickReq`,
`DungeonCandidateTeamLeaveReq`, `DungeonCandidateTeamSetReadyReq`,
`DungeonCandidateTeamChangeAvatarReq`, `DungeonCandidateTeamSetChangingAvatarReq`.

Handled by 032 with this crate's checks: `DungeonEntryInfoReq` (world part:
`entry::dungeons_at(data, scene_id, point_id) -> Vec<DungeonId>` from the scene point's
`dungeonIds`), `PlayerEnterDungeonReq`, `GadgetInteractReq` on statues. `TowerEnterLevelReq` is
070's.

Sent here: `DungeonDataNotify` (end time, monster count, level config ids; after
`PlayerEnterSceneNotify` and before `EnterSceneDoneRsp`, per 041's sequence),
`DungeonPlayerDieNotify`, `DungeonWayPointNotify`, `DungeonReviseLevelNotify`,
`TowerLevelStarCondNotify`, `TowerMiddleLevelChangeTeamNotify`, `DungeonShowReminderNotify`,
`DungeonCandidateTeamInfoNotify`, `DungeonCandidateTeamInviteNotify`,
`DungeonCandidateTeamRefuseNotify`, `DungeonCandidateTeamPlayerLeaveNotify`,
`DungeonCandidateTeamDismissNotify`.

Orderings:

- Settle: `DungeonChallengeFinishNotify`, Lua side effects, quest and watcher updates, then the
  seam's reward and `DungeonSettleNotify` (032, the official order).
- Revive: life state and HP notifies from world-combat, the transfer notifies, then
  `DungeonDieOptionRsp`.
- Way point: `DungeonWayPointNotify` before `DungeonWayPointActivateRsp`.
- Candidate team: `DungeonCandidateTeamInfoNotify` before the request's response.

## Data

| Table | Use | 7.2 |
|---|---|---|
| `DungeonExcelConfigData` | defs (2,426 rows) | present; some fields still obfuscated |
| `DungeonPassExcelConfigData` | pass rules (405 rows) | present |
| `DungeonEntryExcelConfigData`, `BinOutput/Scene/Point` | entry points | present |
| `DungeonChallengeConfigData` | 047 | present |
| `TowerLevelExcelConfigData`, `TowerFloorExcelConfigData` | tower levels | present |
| `TowerBuffExcelConfigData` | tower buffs | present |
| `RewardPreviewExcelConfigData` | statue previews | present |
| drop overlay | statue drops | fan-made overlay (018) |
| `ConstValueExcelConfigData` | `CONST_VALUE_HURT_REVIVE_HP_PERCENT` (revive), `CONST_VALUE_DUNGEON_CANDIDATE_INVITE_VAILD_TIME_SEC` (invite expiry) | present, 35 and 10 |
| `SceneExcelConfigData.subtype` | `SCENE_SUB_TYPE_PERSISTENT_DUNGEON` marks persistent dungeons | present, 30 scenes |

Dungeon group scripts are the 7.1-era Lua set (018); dungeons whose common modules are stubs will
not pass by script and are blocked on data.

## Tests

Unit tests:

- `pass.rs`: `a_single_finish_challenge_condition_passes_on_success`,
  `and_logic_needs_every_condition`, `or_logic_passes_on_the_first_met_condition`,
  `an_expired_in_time_condition_fails_the_dungeon`,
  `in_time_counts_as_met_until_it_expires`, `a_failed_challenge_leaves_its_condition_unmet`,
  `kill_monster_count_passes_at_the_exact_count`,
  `kill_type_monster_counts_only_its_monster_type`, `a_rule_without_conditions_never_passes`,
  `apply_after_a_final_state_changes_nothing`, `unmet_lists_the_indices_of_unmet_conditions`.
- `def.rs`: `an_absent_revive_count_allows_no_revive`, `an_absent_countdown_is_zero`,
  `an_unknown_dungeon_type_resolves_to_other`.
- `instance.rs` (world tests with stub scenes): `settle_runs_once_when_pass_and_fail_race`,
  `the_last_player_leaving_destroys_the_instance`,
  `quitting_a_running_single_player_instance_settles_it_as_failed`,
  `logging_out_of_a_running_single_player_instance_settles_it_as_failed`,
  `a_second_entry_joins_the_running_instance`,
  `restart_resets_in_place_and_keeps_the_scene_entity`.
- `enter.rs`: `an_entry_point_with_tran_pos_sets_the_return_location`,
  `enter_puts_the_dungeon_type_on_the_scene`.
- `settle.rs`: `settle_raises_the_lua_event_before_emitting_dungeon_settled`,
  `settled_players_keep_entry_order`, `element_counts_come_from_the_dungeon_team`.
- `revive.rs`: `revive_is_refused_inside_the_interval`, `revive_is_refused_when_none_are_left`,
  `everyone_dead_without_revives_fails_the_dungeon`,
  `revive_restores_the_hurt_revive_percent`, `a_trial_avatar_dungeon_revives_at_full_hp`.
- `candidate.rs`: `two_players_get_two_slots_each`, `three_players_give_the_leader_two_slots`,
  `only_the_host_in_mp_can_create_a_team`, `a_chess_dungeon_limits_the_team_to_two`,
  `an_invite_to_a_full_team_is_refused`, `an_expired_invite_reply_is_a_timeout`,
  `the_leader_leaving_dismisses_the_team`, `entering_needs_every_member_ready`,
  `an_avatar_chosen_twice_blocks_entry`, `a_member_below_the_level_limit_blocks_entry`,
  `entering_takes_every_member_with_their_chosen_avatars`,
  `a_successful_invite_emits_candidate_team_started`,
  `a_refused_invite_emits_no_candidate_team_started`.
- `statue.rs`: `a_statue_cannot_be_claimed_before_success`,
  `a_statue_cannot_be_claimed_twice_by_one_player`,
  `condensed_resin_is_refused_when_the_base_cost_is_not_twenty`.
- `tower.rs`: `a_left_time_condition_fails_once_the_time_drops_below_it`,
  `a_paused_tower_timer_does_not_fail_time_conditions`,
  `stars_are_zero_when_the_level_fails`, `mirror_setup_switches_to_the_other_half`,
  `a_failed_enter_level_emits_tower_enter_failed`, `surrender_settles_the_level_as_quit`,
  `tower_fight_stats_count_damage_kills_and_casts_per_avatar`,
  `a_plain_dungeon_settles_with_empty_fight_stats`.
- `persistent.rs`: `persistent_state_round_trips_through_its_entry`,
  `a_guest_keeps_persistent_dungeons_dormant` (scope check),
  `a_persistent_subtype_scene_makes_a_persistent_dungeon`.

In-game checks, on the entries in `crates/open-shen-world-dungeon/INDEX.md`:

- `enter.rs`:
  - [ ] **In-game:** walk to a domain entrance, open it, enter the first difficulty; the loading
    screen clears inside the domain, the timer and objective show, and the party is the field
    party.
  - [ ] **In-game:** after clearing, press challenge again on the reward screen; a fresh run starts
    with the objective reset.
  - [ ] **In-game:** quit a domain from the pause menu; the player returns to the entrance, and
    logging out inside a domain then logging in starts at the entrance.
- `settle.rs`:
  - [ ] **In-game:** clear the domain; the challenge-complete banner shows and the reward tree
    appears.
  - [ ] **In-game:** let the domain timer run out; the fail screen shows and after the countdown
    the player stands at the domain entrance.
- `statue.rs`:
  - [ ] **In-game:** claim the reward tree with original resin; the reward list shows and resin
    drops by the cost.
  - [ ] **In-game:** claim a weekly boss reward twice in one week; the second claim costs the
    discounted or full resin as the client shows (needs 057).
- `revive.rs`:
  - [ ] **In-game:** let the whole party fall in a domain; the revive prompt shows the remaining
    revives, choosing revive brings the party back at the last activated way point with about a
    third of their HP.
- `candidate.rs`:
  - [ ] **In-game:** in co-op, the host opens a domain and invites the guest; the guest's invite
    prompt shows, accepting moves the guest to the domain entrance, both pick avatars (two slots
    each) and press ready, and the host's challenge button takes both players in with their
    picks.
  - [ ] **In-game:** let a candidate invite sit for more than ten seconds before accepting; the
    accept is refused as timed out.
- `persistent.rs`:
  - [ ] **In-game:** enter a persistent dungeon, open a mechanism, leave and enter again; the
    mechanism is still open.
- `tower.rs`:
  - [ ] **In-game:** enter Spiral Abyss floor 9 chamber 1 with two teams; the star conditions
    show, the first half fights, the mirror switch brings the second team, and the result screen
    shows the stars earned (needs 070).

## References

- hk4e-sources: `gameserver/src/dungeon/dungeon_scene.cpp` and `.h` (`checkDungeonResult`,
  `trySettle`, `settle`, `playerSettle`, `reviveAllDeathPlayer`, `relaxTimeRestriction`,
  `activateWayPoint`, `countPlayerAvatarsByElementType`, settle snapshot),
  `gameserver/src/dungeon/dungeon_mgr.cpp` (`createDungeon`, `destroyDungeon`, `onTimer`),
  `gameserver/src/dungeon/dungeon_condition.cpp` (the eight condition classes),
  `gameserver/src/dungeon/persistent_dungeon_scene.cpp`,
  `gameserver/src/dungeon/dungeon_scene_team.cpp`,
  `gameserver/src/dungeon/dungeon_candidate_team.cpp` (`resetAll`, `getPlayerSlotCount`,
  `handlePlayerLeave`, `isAllReady`, `isHasRepeatAvatar`, `getPlayerChooseAvatarMap`),
  `gameserver/src/handler/dungeon_handler.cpp` (`onDungeonCandidateTeam*Req`, the match interrupt
  in `onDungeonCandidateTeamInviteReq`, `getDungeonPlayerLimit`),
  `gameserver/src/ability/ability_comp.cpp` (`getDungeonReviseLevel`),
  `gameserver/src/player/avatar/player_avatar_comp.cpp` (`findRebornPositionRotation`),
  `gameserver/src/scene/scene_mgr.cpp` (`createScene`: the persistent subtype),
  `gameserver/src/dungeon/player_dungeon_comp.cpp` (`enterDungeon`, `quitCurDungeon`,
  `restartDungeon`, `revivePlayer`, `getReviveHpPercent`, `trySettleCurDungeonBeforeTransfer`,
  `isCanMulEnter`, the candidate team checks in `enterDungeon`, `setQuitPosRot`),
  `gameserver/src/dungeon/mist_trial_dungeon_stat_proxy.cpp`,
  `gameserver/src/player/tower/player_tower_comp.cpp` (`enterTowerLevelDungeon`,
  `calcCurLevelStarNum`, `checkStarCondFailAndNotify`, `addTowerTeamBuff`, `onGadgetHurt`),
  `hk4e_proto` server bin `PlayerDungeonCompBin` (quit scene and position).
- Grasscutter: `src/main/java/emu/grasscutter/game/dungeons/DungeonManager.java`,
  `game/dungeons/DungeonSystem.java`, `game/dungeons/pass_condition/`,
  `game/dungeons/TowerDungeonSettleListener.java`, `game/tower/TowerManager.java`,
  `game/entity/gadget/GadgetRewardStatue.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/dungeons/DomainClaimPaymentPreflight.java`,
  `DomainStatueClaimHelper.java`, `WeeklyBossDropResolver.java`, `DungeonRestartGuard.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_dungeon.proto`, `cmd_tower.proto`,
  `cmd_gadget.proto` (`ResinCostType`), `define.proto` (`PlayerDieOption`, `PlayerDieType`).
- animegamedata2: `ExcelBinOutput/DungeonExcelConfigData.json`,
  `DungeonPassExcelConfigData.json`, `TowerLevelExcelConfigData.json`.

## Tasks

- [x] Crate skeleton, `PLUGIN` depending on world-gadget; add to `crates/INDEX.md`.
- [x] `pass.rs`: tests red, then `PassTracker` (milestone 7, pure, can start any time).
- [x] `def.rs` with its row structs in 017's `excel/dungeon.rs`; resolve tests.
- [x] `instance.rs` and `enter.rs` against stub scene functions; enter, quit, reset, destroy
  tests.
- [x] `settle.rs` with ordering tests, `DungeonSettled`; seam route stub in 032.
- [x] `revive.rs`, `points.rs` and their handlers.
- [ ] `statue.rs` plan and apply; wire into 048's interact plan and 032's transaction.
- [ ] `persistent.rs` entries and round-trip tests.
- [ ] `tower.rs` star logic tests, then `enter_level` (after 070 defines its plan source).
- [ ] Tell 070 about `surrender`, `TowerEnterFailed`, `SettleResult.tower` and
  `PlayerStats.fight`, and 032 about the
  statue check on `GadgetType::RewardStatue` and the `EnterTowerLevel` mapping.
- [ ] `candidate.rs`: `slot_count` and flow tests, then `CandidateTeam` and its eight handlers;
  wire the leader's entry check into `check_enter` and the member-leave hooks to `LeftScene`,
  world leave, disconnect and 043's `AvatarDied` for the current avatar; tell 032 the
  `CandidateTeamStarted` route to 071's `match_state::on_team_started`.
- [ ] `enter.rs`: insert 047's `SceneDungeonType` once 047 defines it.
- [ ] `INDEX.md` with the in-game items; full gate.

## Open questions

None.

## Progress

- [11-19-2026] (02:35:44) From 049: `group_spawn_level` now keeps the script level for every group
  in a dungeon scene. A dungeon whose `DungeonExcelConfigData` row sets `isDynamicLevel` must
  instead adjust its monsters by the scene's created world level (official
  `DungeonScene::getGroupInitWorldLevel` returning `getCreatedWorldLevel`); this plan builds that.
- [11-19-2026] (20:49:45) Slice A built (`crates/open-shen-world-dungeon`): `pass.rs`, `def.rs`
  with 017's `DungeonRow` and `DungeonPassRow` (and the `DungeonWayPoint` and
  `DungeonSlipRevivePoint` point kinds), `instance.rs`, `enter.rs`, `settle.rs`, `revive.rs`,
  `points.rs`, `handlers.rs`, `events.rs`; the game registers the plugin, its seam answers
  `PlayerEnterDungeonReq` with world checks only, sends a reward-less `DungeonSettleNotify` from
  `DungeonSettled`, and hands a dungeon all-dead team to `on_all_dead`. The `isDynamicLevel` entry
  above is done: `create` puts world-gadget's new `DungeonWorldLevel` (the owner's world level at
  creation) on the scene and `group_spawn_level` uses it. Against main:
  - 039 has `get_or_spawn_scene_of_kind`, and despawns an empty dungeon scene itself
    (`WhileOccupied`), so destroy is 039's; the instance hooks `InfoHooks::despawning` to settle
    a run still `Running` as `Fail(Quit)`, which is also the logout case.
  - 041 has no `TeamOverride`, `set_team_override` or `clear_team_override`: `EnterPlan` has no
    team and `DungeonTeam` is not built. `EnteredScene` skips same-scene entries, so the instance
    starts on `TransferFinished`. `join_scene` overwrites `prev_*` after `set_return_location`, so
    the return location is written on the `DungeonEnter` `TransferFinished`.
  - 043 has no `AllAvatarsDead`; the seam's all-dead branch of `AvatarDieAnimationEndReq` calls
    `on_all_dead` with `LastDeath`.
  - 047 has no `finish_scene_challenges`, `FinishReason::DungeonSettled`, `SceneDungeonType` or
    `challenge_timing`: settle step 3 is skipped and the `SceneDungeonType` task stays open.
  - 049 has no `SpawnLevelOverride`; nothing is inserted for it.
  - The protocol has no `SettleShowType`: `def.rs` keeps its own `SettleShow`, and the notify
    leaves `settle_show` empty.
  - Official over the plan: `reviveMaxCount` is one shared pool and absent is 0; a failed
    challenge leaves its condition unmet; `KillMonster` reads its count param; the result is
    checked only when a condition changes; the fallen are revived only on success.
  - Agent picks: the settle revive and every dungeon revive use the hurt revive percent (100 in
    a trial avatar dungeon); only the world owner restarts; `DieRetry` needs every instance
    player's field team dead; a quit with no `ReturnPoint` goes to scene 3's born point; `reset`
    unloads the groups as `Replaced` and wipes the seeds from an event queued behind the unloads.
  - Not built in slice A: `DungeonDataNotify`, `DungeonReviseLevelNotify`,
    `DungeonShowReminderNotify`, `DungeonInterruptChallengeReq`, `pass_jump`, `relax_time`, the
    quest route into `pass_input`, the slip-zone revive (`DungeonAvatarSlipDie`), the open chest
    count, `ban_after_settle`, the co-op restart invite, and the player-side enter checks (057).
