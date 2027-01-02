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
  `GroupSeeds`, `snapshot_groups`, `load_instance_groups`, `reset_instance_groups`, `group_cleared`;
  events `ChallengeFinished { scene_id, group_id, index, challenge_id: ChallengeId, result, .. }`,
  `GroupMonstersCleared { scene_id, group_id, .. }`; `finish_scene_challenges(world, scene,
  result, FinishReason::DungeonSettled)`, `SceneDungeonType` on a scene (047, asked by this plan;
  world-group sits below this crate, so 047 cannot read `DungeonScene`),
  `challenge_timing(world, group, index) -> Option<(Duration, Duration)>`, `ChallengeId`,
  `ChallengeResult`.
- 048 and 049 world-gadget: `MonsterDied { scene, killer, monster_id, group_id, config_id, kind,
  .. }` (049; a `monster_type` field is asked of 049 if `KILL_TYPE_MONSTER` needs more than
  `kind`), `SceneReviseLevel` on a tower level's scene, `Gadget.kind == GadgetType::RewardStatue`, `Chest {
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
  enter.rs      EnterPlan, DungeonTeam, check_enter(), enter(), quit(), restart(),
                check_restart(), ReturnPoint
  candidate.rs  CandidateTeam, CandidateMember, slot_count(), the candidate team handlers
  combat_end.rs CombatEnd, trigger(): the unfinished combat end list
  data.rs       DungeonDataNotify, DungeonReviseLevelNotify, relax_time()
  entry.rs      dungeons_at(), recommend(), daily_entrances(): what entrances list, for 032
  restart.rs    RestartInvite, request(), reply(): the co-op restart invite
  revive.rs     ReviveState, ReviveRule, DungeonDeath, on_all_dead(), die_option()
  settle.rs     settle(), SettleResult, DungeonOutcome, FailReason, PlayerSettle, PlayerStats
  statue.rs     StatuePlan, StatueKind, ResinChoice, plan(), apply()
  points.rs     way points and slip revive points
  persistent.rs PersistentDungeons, PERSISTENT_ENTRY
  tower.rs      TowerLevelPlan, TowerRun, StarCond, TowerOutcome, enter_level(), surrender(),
                star logic, hurt marks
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
    EndMultistagePlay { group: GroupId, play_index: u32, force_success: bool },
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
    MultistageEnded { group: GroupId, play_index: u32, success: bool },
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
- `EndMultistagePlay` reads the row's params as group, play index and force success (7.2 rows
  name play index 999). Official `DungeonCondEndMultistagePlay::onMultistagePlayEnd`: an end of
  that group and index meets it on success or force success and turns it unmet otherwise, so a
  failed end fails an `And` rule (`Failed(TimeOut)` stands in, official settles with no reason).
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
    pub way_stamp: u64,                     // Unix seconds of each list's newest activation
    pub slip_stamp: u64,
    pub timers: InstanceTimers,             // time limit and countdown TimerIds
    pub tower: Option<TowerRun>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonPhase { Created, Running, Settled(DungeonOutcome), Closing(DungeonOutcome) }
```

The entity is the scene entity 039's `get_or_spawn_scene(scene_id)` returns; this crate inserts
`DungeonScene` on it. 039 keeps one scene entity per `SceneId` per world, so a world holds at most
one instance of a dungeon scene, and `DungeonScene` is found by its scene entity. In co-op every
member of the candidate team enters together (below), so they share the one instance. The one
exception is a tower retry into the scene the player stands in: 039's `retire_scene` takes the old
entity off the index, the entry spawns a fresh one, and the old goes once its player has left it
(tower runtime below).

State machine:

```
Created  --the creating enter, once its requester is moving--> Running   emit DungeonStarted
Running  --PassTracker Passed or CauseDungeonSuccess-------> Settled(Success)
Running  --Failed, CauseDungeonFail, a lone player giving up-----> Settled(Fail)
Running  --a lone player quitting or logging out----------------> Settled(Cancel)
Settled  --countdown timer (success, fail or quit length)-> Closing  quit every player
Running | Settled --restart---------------------------------> Running (reset on its scene, emit DungeonStarted)
any      --no players left (LeftScene)---------------------> destroy: drop groups, despawn scene
```

`reset` (restart): 046's `reset_instance_groups` empties the scene's seeds, unloads every group
without a save (will-unload Lua runs) so the reload around the players loads it fresh, and drops
the scene's dead groups (official keeps the dead set on the scene, and a restart is a new
scene); quest-held dynamic group registrations stay, as official re-applies them to a new scene.
`create` runs the same call, so dead groups never reach a later instance. Then `DungeonScene` is
replaced with a fresh one from the same entry point, and every player of the instance moves
through a transfer (`TransferDest::Dungeon`, `DungeonEnter`). The scene entity stays, so 039's
one-entity rule holds. A persistent dungeon (slice B) will load its stored seeds instead.

A client keeps a team entity whose id it knows, with its ability values and modifiers, so a retry
in the same scene started with the lost run's (The Knave's red sky). `DieRetry` and `DailyRestart`
therefore move with `begin_transfer_anew`: the player leaves the scene and comes back with
`ENTER_DUNGEON`, new avatar and team entities and the whole init burst. The scene carries
046's `AwaitsArrival` until the first of them joins: no group loads before, as a `GROUP_LOAD` that
acts on the team would reach the old one, and that join's `joining` hook makes the mp level entity
anew and drops the scene root's values and modifiers. Not earlier, as the lost run's client goes on
sending until it leaves. The instance's scene tags go before the transfers begin, as the client
loads the scene by its entry notify and the groups that put them back load too late for it. A
member who gives the entry up on the way (039's `EntryDropped`: a logout, a relogin elsewhere) goes
off the instance, on a first entry too. Only the kinds of
`DungeonKind::retries_anew` do this (fight, daily, boss, quest, Dreamland): an activity's run ends
as its player leaves the scene. `Reenter` stays a same-scene transfer.

- `Settled` is entered once; `settle()` checks the phase first, so a script failing a dungeon
  while the pass condition completes in the same settle settles once (Grasscutter guards the same
  re-entry with its `ended` flag).
- A lone player who quits or logs out while `Running` settles it as `Cancel` first (official
  `handlePlayerQuitDungeon(PLAYER_EXIT, 3)`, `trySettleCurDungeonBeforeTransfer` and
  `DungeonScene::playerLeave` all settle `DUNGEON_RESULT_CANCEL`); only the all-dead prompt's give
  up (`handlePlayerQuitDungeon(DIE_OPTION, 2)`) settles `Fail(Quit)`.
- Destroying an instance with `Persistent` saves its groups first (below), after the cancel
  settle of a run still `Running`, so the save holds what the groups did on hearing it.
- Script-facing state, all official `DungeonScene` fields:
  - `transaction: String`, made by `create` as official `createTransaction`:
    `"<dungeon id>-<world owner uid>-<wall clock seconds>-<counter>"`, the counter one process-wide
    increment per instance. A reset keeps it.
  - `team: BTreeSet<Uid>` (`team_uid_set_`): the plan's players when `create` ran; a player who
    leaves stays in it, and a reset keeps it. `players` stays the live list.
  - `reset_ban: bool` (`is_reset_ban_`): set by `reset`, cleared by the next arrival; a way point
    activation is refused while it is set, from the client (`DungeonWayPointActivateReq`, `FAIL`)
    and from a script alike, as official `activateWayPoint` checks it for both.
  - `tower_time: TowerTime { last_ms, total_ms }` (`tower_last_count_time_ms_`,
    `tower_total_count_time_ms_`), on the scene clock, 0 meaning unset as official; a reset clears
    it with the rest of the instance.

### Entering, quitting, restarting (`enter.rs`)

```rust
pub struct EnterPlan {
    pub dungeon_id: DungeonId,
    pub entry_point: Option<(SceneId, PointId)>,   // where quit returns to
    pub arrival: Option<(Vec3, Vec3)>,             // official EnterDungeonOption pos and rot
    pub team: Option<DungeonTeam>,                 // None: the player's own ActiveTeam
    pub players: Vec<Entity>,                      // first is the creator
}
pub struct DungeonTeam { pub per_player: Vec<(Uid, Vec<Entity>)> }

/// World-side checks only: def exists, every player can transfer, involve type allows the count.
pub fn check_enter(world: &World, plan: &EnterPlan) -> Result<(), DungeonError>;
pub fn enter(world: &mut World, plan: EnterPlan) -> Result<Entity, DungeonError>;   // the scene
/// Off the instance the player stands in and into `dungeon_id`, whose every quit comes back.
pub fn enter_from(world: &mut World, player: Entity, dungeon_id: DungeonId)
    -> Result<Entity, DungeonError>;
pub fn enter_again(world: &mut World, player: Entity) -> Result<Entity, DungeonError>;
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
rules of `DUNGEON_EFFIGY` and `DUNGEON_CHAR_AMUSEMENT`) and 049's `SceneReviseLevel` with the
row's `levelRevise` (official `DungeonScene` adds it to every group member's level), start its groups
over (046 `reset_instance_groups`; slice B's persistent dungeons then `load_instance_groups` with
the stored seeds),
`set_team_override` per player when a `DungeonTeam` is given, store `ReturnPoint` on each player
(its current scene position, or `ScenePoints::way_out` of the entry point when given: the
`DungeonExit` that names it, else its own `tranPos`, or `pos` when that lies in the room, then also
`set_return_location` so a logout returns there; not for a guest, whose saved spot stays the one
in its own world, as official `recordMySceneInfo` records only the player's own scene), then
`begin_transfer(TransferDest::Dungeon { .. }, DungeonEnter)` for each player, the requester first:
its refusal fails the request at once and drops a scene this call created (official
`enterDungeon`), a later member's is logged and skipped. The player-side half (enter counts, tickets, level limits,
quest-gated entry) is the seam's check; `PlayerEnterDungeonReq` is a 032 transaction whose world
check is `check_enter`.

Co-op, as official `PlayerDungeonComp::enterDungeon`: `DUNGEON_PLOT` and `DUNGEON_DREAMLAND`
dungeons are refused by type while the world has more than one player
(`RETCODE_DUNGEON_CANNOT_ENTER_PLOT_IN_MP`); the plan's first player must be the world owner
(`isInMyPlayerWorld`, `RETCODE_MP_IN_MP_MODE`; the 7.2 client never asks for a guest, since it
offers a domain entrance in co-op only to the scene owner); a plan of several players needs
`isCanMulEnter` (`SingleMultiple`), else `RETCODE_FAIL`; one player may enter any involve type
(`isCanSingleEnter`). Then official `checkEnterSpecialDungeon`: for a kind that
`runs_candidate_activity_check`, every planned player passes `CandidateChecks::activity` (062's
`check_enter_activity_dungeon` through the seam; a lone entry checks its one player, a candidate
team each member), its refusal the answer. Refusing `OnlySingle` to a host with guests is stricter than official and
sits behind `[game.dungeon] single_only_in_co_op`, off by default (`DungeonConfig`); so does the
7.2 `forbidMpType` column, which 3.4 lacks: with the switch on a co-op world refuses a
`DUNGEON_FORBID_MP_ACTIVITY` dungeon with `RETCODE_MP_IN_MP_MODE` and a `DUNGEON_FORBID_MP_PLOT`
one with `RETCODE_DUNGEON_CANNOT_ENTER_PLOT_IN_MP` (082 open questions 18 and 20). An existing
instance takes a new entry only while `Created` or `Running`. A `SingleMultiple` dungeon in co-op
is entered through the world's candidate team (below): the leader's `PlayerEnterDungeonReq` takes
every member in.

A card game seat is the one entry past the owner check: official `createAndEnterGCGDungeon`
enters each seat of a duel through the scene-pointer `enterDungeon`, which runs none of the
request's MP checks, so a co-op guest accepting a duel invite sits at the table too.
`check_enter_led` and `enter_led` take `EntryLead::Owner` (what `check_enter` and `enter` pass)
or `EntryLead::AnyPlayer`, which skips only the `MP_IN_MP_MODE` check. Official gives each seat
its own copy, owned by the scene owner; this world holds one copy per scene, so the second seat
joins the copy the first created. The game seam's `EnterDungeon` intent picks `AnyPlayer` only
for a `DUNGEON_GCG` row (`DungeonKind::is_card_game`); `PlayerEnterDungeonReq`, the GM entry and
activity starts keep `Owner`, so a guest asking on its own still gets `MP_IN_MP_MODE`.

`quit`: `clear_team_override`, transfer to `ReturnPoint` with `TransferDest::Pos` (or
`TransferDest::Born { scene_id: 3 }` when absent, with a `warn!`) and `DungeonQuit`, remove
`ReturnPoint`, emit `DungeonLeft`. A quit from a dungeon scene with no run on it (a GM teleport
into a dungeon scene) still sends the player to `ReturnPoint` or that born point; outside every
dungeon scene it is `NotInDungeon`. `restart` refuses as official `handlePlayerReplayDungeon` and
`checkRestartDungeon` do: a replay (`DieRetry`) in an `isSpecialReplayDungeon` type
`RETCODE_FAIL`, a replay of a multi-player instance with revives left
`RETCODE_DUNGEON_REPLAY_HAS_REVIVE_COUNT` (1115), a replay before every player's team is dead
`RETCODE_DUNGEON_REPLAY_NEED_ALL_PLAYER_DIE`. The row's `forbiddenRestart`, which the 3.4 server
never reads, refuses a daily restart only with `[game.dungeon] forbid_restart` (off by default).
Every member must be free to transfer before anything resets. Then it runs `reset` on the instance
(same entry point and team); group state of the run is dropped, which is how scripts reset.

`DungeonRestartReq` goes through `restart.rs` (official `onDungeonRestartReq`): `check_restart`
(the checks above for `DailyRestart`) first, then a run with one player restarts at once, as
official, and a run with several asks everyone (official `startRestartInviteFlow`):

```rust
#[derive(Component)]   // on the dungeon scene, official `RestartInviteInfo`
pub struct RestartInvite { pub dungeon_id: DungeonId, pub deadline_s: u32,
    pub players: Vec<Uid>, pub agreed: Vec<Uid> }
```

`DungeonRestartInviteNotify { player_uid: owner, point_id: entry point, dungeon_id, cd }` goes to
every player, `cd` from `CONST_VALUE_DUNGEON_RESTART_INVITE_VAILD_TIME_SEC`, the deadline `cd + 5`
seconds on; the owner has agreed and the others get its `DungeonRestartInviteReplyNotify`. A
guest's `DungeonRestartInviteReplyReq` (official `onRestartGuestReply`) is refused for the owner,
another run, a player not asked, a late or a second answer. Each answer is told to everyone else;
a no sends `DungeonRestartResultNotify { is_add_accept: false }` and drops the invite; the last
yes sends it with the owner's `check_restart` result and restarts the run when that passed. A
player leaving the scene ends the invite as a no (`LeftScene`), which is not official: official
waits for the deadline, the human steering asks for a cancel.

Logging out inside a dungeon: nothing here. 041 never resumes a dungeon: the next login's
`Resume` goes to `SavedPresence.prev_*`, which `join_scene` wrote on the way in (or
`set_return_location` from an entry point), so the player starts at the entrance (official
`quit_scene_id`). Dungeons are not resumed after a logout, as the official server: the logout
leaves the instance like a quit, so a single-player instance still `Running` settles as
`Cancel` first.

### Revive (`revive.rs`)

```rust
pub struct ReviveState { pub used: u32, pub dead_since: Option<UnixMillis> }
/// From 043's `AllAvatarsDead`; named apart from 042's `DieInfo`.
pub struct DungeonDeath {
    pub die_type: PlayerDieType,
    pub murderer: Option<EntityId>,
    pub killer: Option<Killer>,
}
pub enum Killer { Monster(MonsterId), Gadget(GadgetId) }
pub fn on_all_dead(world: &mut World, scene: Entity, uid: Uid, death: DungeonDeath);
pub fn revive_by_slip(world: &mut World, player: Entity, die_type: PlayerDieType)
    -> Result<(), DungeonError>;
pub fn die_option(world: &mut World, player: Entity, option: DieOption) -> Result<(), DungeonError>;
pub enum DieOption { Revive, Replay, Cancel(Departure) }   // PlayerDieOption 3, 1, 2
```

- `AllAvatarsDead` in a `Running` instance (a repeat while `dead_since` is set is ignored; a
  player joining the instance again starts with it cleared, `used` kept):
  record `dead_since`, raise `GroupEvent::DungeonAllAvatarDie` (89 trigger uses in the 7.1
  scripts), send `DungeonPlayerDieNotify { revive_count, wait_time, dungeon_id, die_type,
  murderer_entity_id, monster_id | gadget_id }` to the player (the killer's config id, as official
  `setMurdererEntityProtoInfo`), where `revive_count` is the revives used by every player
  (official `getAllPlayerReviveCount`) and `wait_time` is `CONST_VALUE_DUNGEON_REVIVE_WAIT_TIME`
  (30 in 7.2, and when the row is missing); `DungeonDieOptionRsp.revive_count` is the same count.
  Nothing settles on an all-dead team (official `onAllAvatarDie` only records and notifies): the
  run ends by replay, give up, script or time.
- A team that still has HP (043's `revivable_after_all_dead`: a field avatar above the no-hurt
  cut, so a fall into the void or water) gets no prompt (official `procAfterAvatarDie` calls
  `reviveBySlip`, settled or not): the seam calls `revive_by_slip`, which raises
  `DungeonAvatarSlipDie { uid, source_name: dungeon id, param1: the player's index in the
  instance's players, param2: the point or 0, param3: the die type }` and transfers with
  `Revival` to the newest point across both lists (official `findLastestActivatedWayPoint` and
  `findLastestActivatedSlipRevivePoint` compared by activation second, the slip point on a tie),
  else the scene's born point. No revive is spent and no HP restored here: 043's entry revive
  takes the no-hurt cut on arrival. Each list keeps the second of its newest activation
  (`way_stamp`, `slip_stamp`; a client activation stamps a new point, a script one stamps every
  time); a save keeps neither, so a restored persistent dungeon treats both as a tie. Before the
  event and the transfer, official `getAndProcDungeonRevivePoint` refreshes each group the point
  lists (the scene point's `groupIds`, `ScenePoint::group_ids`) that is loaded and still holds a
  monster, at its current suite with its chest records kept (official `Group::refresh(suite,
  false, true)`); a group not loaded is skipped, and a multi-player run (official
  `isMpDungeonMode`, here `multi_player`) refreshes none. Not built: the rogue diary revive point.
- A team with no HP left once the run is settled (`Settled` or `Closing`, official
  `isDungeonSceneUnSettled` false) gets no prompt: `on_all_dead` quits the player with
  `QuitReason::AllDied` (official `procAfterAvatarDie`'s `quitCurDungeon(ALL_DIED)`). A `Created`
  run is still ignored.
- `Revive`: refused first with `RETCODE_CUR_DUNGEON_SETTLED` once the run is settled (`Settled`
  or `Closing`) when the row sets `isBanDieOptionReviveAfterSettle` (official
  `handlePlayerReviveInDungeon`; 27 rows in 7.2, none with a time limit), then with
  `RETCODE_DUNGEON_REVIVE_EXCEED_MAX_COUNT` when none left,
  `RETCODE_FAIL` unless the player's team is all dead (official `isAllAvatarDead`), a transfer
  refusal before anything is spent, or
  `RETCODE_DUNGEON_REVIVE_FAIL` inside the interval; otherwise `used += 1`, revive every avatar of
  that player with `revive(world, avatar, ReviveHp::Ratio(p), HpReason::AddRevive)` where `p` is
  the official `PlayerDungeonComp::getReviveHpPercent` over 100: 100 in a trial avatar activity
  dungeon, else `CONST_VALUE_HURT_REVIVE_HP_PERCENT` (35 in 7.2; the official 3.4 value when the
  row is missing), then transfer to the newest activated way point (its groups refreshed first,
  as for the slip revive) or the scene born point (`DungeonReviveOnWaypoint`), raise
  `DungeonRevive`.
- `Replay` is `restart(DieRetry)`; `Cancel` is the give up, official
  `handlePlayerQuitDungeon(DIE_OPTION, 2, is_quit_immediately)`: `quit_request` with the
  request's `Departure` and `QuitReason::DieOption`, so a lone running run settles
  `Fail(Quit)` and the quit countdown moves the player unless the flag is set. The tower's
  leave-at-once applies only to `QuitReason::Client` (official reads `is_temp_leave_tower` only
  for `dungeon_result` 3).

A dungeon sets no 041 `ReviveOverride`: its revives are the die option above, and the official
`findRebornPositionRotation` has no dungeon branch. The `BeforeLastValid` slot belongs to the
transfer guard and multistage positions, the `AfterLastValid` slot to plays and galleries (051).

### Way points (`points.rs`)

`DungeonWayPointActivateReq { way_point_id }`: the point must exist in the scene's points and be a
dungeon way point, and none is taken while `reset_ban` is set (`FAIL`); append it, broadcast
`DungeonWayPointNotify { active_way_point_list, is_add }` to the instance, respond.
`DungeonSlipRevivePointActivateReq` the same for slip points. Each arrival's `SceneInitFinished`
sends the whole list (`is_add` false) between the end time and the data notify (`data.rs`).
Persistent dungeons keep the list per owner (below).

A quest can name the spot instead, which `revive_dest` puts before any point for the die option's
revive and the slip; then no group is refreshed and the slip event's `param2` is 0. Two sources, the
first that answers wins:

1. `StepReviveHook(Option<fn(&World, player, DungeonId) -> Option<StoryRevive>>)`, set by the game
   seam over `QuestScripts::revive_spot`: the rewind avatar of the running step (058). It is asked at
   the fall, so it needs no transmit and no point reached since changes it.
2. `DungeonScene::story_revive`, the last point with `set_revive_point` the player was sent to.
   `set_story_revive(world, scene_id, story)` is called by the game seam after a
   `PlayerEnterDungeonReq` that moved the player onto such a point, and as the transfer of a
   `QuestTransmitReq` to one finishes; a scene with no instance ignores it. A point newly reached, or
   activated again by a script, clears it, so the later of the two always wins. It is not saved: the
   exit ends it, a persistent dungeon's too, and a reset drops it with the way points.

`activate_check_point(world, scene, point_id) -> Result<(), DungeonError>` is the scene-keyed
activation Lua `ActivateDungeonCheckPoint` runs (official `activateWayPoint` and
`activateSlipRevivePoint` with repeats allowed): a `DungeonWayPoint` of the scene is refused while
`reset_ban` is set, appended and announced to the instance when new, and moved to newest with no
notify when known (official stamps it again); else a `DungeonSlipRevivePoint` is appended or moved
to newest; any other point is `BadPoint`, and a scene without an instance `NotInDungeon`.

### Dungeon data, the revise level and the time relax (`data.rs`)

Official `DungeonScene::notifyDungeonData`, `notifyReviseLevel` and `relaxTimeRestriction`.

```rust
pub fn relax_time(world: &mut World, player: Entity, play_type: u32, seconds: u32)
    -> Result<(), DungeonError>;
```

The map keys are base `DungeonDataType` (1 end time, 2 kill count, 4 and 5 the tower's level
config ids); the 7.2 dump has no such enum, so the 3.4 numbers are assumed (081).

- On `SceneInitFinished` into a scene with an instance (official `notifySceneAndHostData` ends
  with `notifyDungeonData`), the arriving player gets, before its `EnterSceneDoneRsp`: the end
  time notify `{1: end}` when its rule has an `InTime` (official asks each condition first), the
  whole way point list (official `notifyActivatedWayPoints`, `points.rs`), then the data notify
  (official sends it even when empty): `{2: kills}` in a `DUNGEON_PLAY_TYPE_FOGGY_MAZE` run, and
  the instance's `level_config_ids`.
- The end time is in scene seconds: the scene clock second the run started plus the `InTime`
  seconds and every relax (official `start_time_ + param + relax_secs_`). Official sets
  `start_time_` when the instance is made and again on a reset (`DungeonCondition::clear`), so
  the run starts in `enter` once the creating requester is moving, and at the end of `reset`;
  the first arrival's init already carries the end time. The start itself sends nothing
  (official `notifyEndTime` runs only from the init's data and a relax). Before L13-2 the run
  started on the first arrival's `TransferFinished`, after its `EnterSceneDoneRsp`, and the
  7.2 client drew no countdown from the later end time notify.
- A kill counted in a running foggy maze run sends `{2: kills}` to every player in the scene
  (official `onMonsterDie`).
- `level_config_ids: BTreeMap<u32, u32>` on `DungeonScene` (official `level_config_id_map_`,
  which only the tower fills): `tower::enter_level` puts `{4: monthly, 5: floor}` from
  `TowerLevelPlan.monthly_level_config_id` and `floor_level_config_id`, which 032 reads from the
  player's schedule row (`monthlyLevelConfigId`, 0 without a schedule) and the floor row
  (`floorLevelConfigId`), both read by 017. A reset keeps the map, as official's restart passes
  it on.
- `DungeonReviseLevelNotify` on each `TransferFinished` (official `onPlayerPostEnterScene`) to the
  arriving player: `dungeon_id`, `revise_level` the scene's `SceneReviseLevel` (the row's
  `levelRevise`, a tower level's `monsterLevel`), `scene_level` official
  `AbilityComp::getDungeonReviseLevel`: that revise plus 1, through world-combat's
  `adjust_monster_level` at the `DungeonWorldLevel` of a dynamic level dungeon. The 7.2 message
  carries all three (009, PRO-310).
- `relax_time` (official `useItemAddDungeonCondTime` past its item checks, then
  `relaxTimeRestriction`): the player's instance (`NotInDungeon` without one), `play_type` 0 or
  the row's play type code (official `DungeonPlayType`: none 0, foggy maze 1, trial avatar 2,
  mist trial 3; else `Refused` `FAIL`), 0 seconds changes nothing. `PassTracker::relax` adds the
  seconds to every `InTime` and answers whether one took it; then a running run's time limit
  timer is moved to the new end and the scene's players get the end time notify. A reset clears
  the relax with the rest of the instance, as official `DungeonCondInTime::clear`.
- 032 runs `relax_time` on player-core's `ItemUsed` of an item whose `itemUse` has
  `ITEM_USE_ADD_DUNGEON_COND_TIME` (017's `ItemUseOp::AddDungeonCondTime`, params play type then
  seconds, the seconds times the count). 7.2's only such items, 2026 and 2027 (foggy maze, 20
  and 15 s), are `useOnGain`, so player-core lists the op among its used on gain ops and the
  grant itself fires `ItemUsed`.
- Tests: the data notify before `EnterSceneDoneReq` is played, a timed first arrival's init
  sending the end time (the creation second plus the limit), the way points and the data in that
  order, the end time on a later arrival and after a restart, a foggy maze kill, a tower level's ids; the revise notify of a revised domain;
  `PassTracker::relax` (pure), a relaxed run failing only at the new end, a play type refused;
  032's param reading (pure); player-core's classify. The client side (the 7.2 client's
  countdown and kill counter, the revise level display) is in-game only.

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
}
#[derive(Clone, Debug)]
pub struct PlayerSettle { pub uid: Uid, pub stats: PlayerStats }
#[derive(Clone, Debug, Default)]
pub struct PlayerStats {
    pub avatars_by_element: BTreeMap<ElementType, u32>,
    pub settle_show: Vec<(SettleShowType, u32)>,   // time cost, chests, kills per settleShows
    pub revives_used: u32,
}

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

1. Phase guard (`Created` or `Running`, as official settles any instance without a result, so a
   script settle before the first arrival counts); set
   `Settled(outcome)`; cancel the time limit timer.
2. On success only, revive every dead avatar in the instance (official `settle` calls
   `reviveAllDeathPlayer` in the success branch).
3. `finish_scene_challenges(world, scene, result, FinishReason::DungeonSettled)`: 047 sends
   `DungeonChallengeFinishNotify`.
4. Build `PlayerSettle` per player (element counts from the dungeon team, settle shows from the
   instance counters) and `emit(DungeonSettled)`.
5. `raise(world, GroupEvent { kind: EventType::DungeonSettle, target: GroupTarget::Scene(scene),
   evt })` with `param1` the success flag. Official `DungeonScene::settle` runs `playerSettle`
   (records and `DungeonSettleNotify`) for each player before `broadcastGroupLuaEvent`, so the
   emit goes first and 046's queued `GroupDispatch` runs after step 4's subscribers (020 FIFO).
   The cancel settle of a scene despawning mid-run (a teleport or logout) raises it with 046's
   `raise_now` from a despawning hook ahead of 046's, so the groups hear it before they are
   dropped, as official `playerLeave` settles with the scene intact; there the Lua side effects
   come before step 4's subscribers.
6. Schedule the countdown timer (`Clock::Wall`, success, fail or quit length) whose callback
   moves to `Closing` and quits every player with `CountdownElapsed`.
7. `pass_jump`, official `PlayerDungeonComp::quitToOtherScene`: any quit (the countdown's or
   the client's) of an `INVOLVE_ONLY_SINGLE` run whose result is success enters the row's
   `passJumpDungeon` instead of going back. `Closing` keeps the outcome so the countdown's quit
   still sees it. The player leaves the old instance first (official `delPlayerFromDungeon`), then
   `enter` takes them in with the old instance's entry point, no arrival (the born point) and
   `DungeonEnter`; the old `ReturnPoint` is put back, so the jump dungeon's quit and a logout land
   at the first entrance (official passes `quit_scene_id_` and `enter_point_id_` on). `DungeonLeft`
   is emitted as for any quit. A refused entry is the quit's error and the player stays in the old
   scene, as official returns `enterDungeon`'s retcode with no fall back; unlike official, they go
   back on the old instance's player list, so the countdown still sends them on. The first settle
   is shown as for any settle (the row's `settleUIType` decides on the client). `check_enter`'s
   "already in a dungeon" asks the instance's player list; that is stricter than official, whose
   `isDestSceneDungeon` only turns away a second entry into the same dungeon. Known gap: the jump
   calls `enter` directly, so the seam's player-side checks, official `enterDungeon`'s
   `limitLevel` among them, do not run for it; every jump target in the 7.2 pack has `limitLevel`
   1.
8. `enter_from(world, player, dungeon_id)`, not official, for a seam whose dungeon is entered from
   inside another (082's Theater act from its lounge): the pass jump's step 7 run on request, then
   the new instance's `quit_to` names the dungeon left, and every quit of it (step 6's countdown,
   the client's, the give up) jumps back there as step 7 does. It refuses with `NotInDungeon` when
   the player stands in no instance, and a refused entry keeps them on the old one. Tests:
   `a_dungeon_entered_from_another_comes_back_to_it_on_quit`,
   `a_refused_entry_from_a_dungeon_keeps_the_player_on_it`,
   `entering_from_a_dungeon_needs_one_to_stand_in`.

The seam's `dungeon::on_settled` grants rewards and sends `DungeonSettleNotify` (032); this crate
never sends it. First-pass and other settle rewards go through 055's `grant_or_mail`; only statue
and boss chest drops use `check_loose` (below). `settle_show` keys are the base `SettleShowType`
values, filled only for the dungeon's `settleShows`.

### Statue and boss chest (`statue.rs`)

The claim is 032's "chest with a cost" transaction, official `StatueComp`. World-gadget sits below
this crate and never calls it: the seam (032's interact handler) checks `is_statue` (the gadget's
`Gadget.kind == GadgetType::RewardStatue`) and calls `statue::plan`.

`StatueClaims` lives in world-gadget, whose appear content sends it for every `RewardStatue` as
`statue_gadget.opened_statue_uid_list`, empty before any claim (official `StatueComp::toClient`).
`DungeonScene` answers 041's `InfoHooks::dungeon_id`, so every `PlayerEnterSceneNotify` into the
scene names the dungeon, a teleport inside it included; without it the 7.2 client opens no dialog.

```rust
#[derive(Component, Default)]   // world-gadget, on the statue gadget, official `opened_statue_uid_set_`
pub struct StatueClaims(pub BTreeSet<Uid>);
pub struct StatuePlan {
    pub gadget: Entity,
    pub scene: Entity,
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub cost: ClaimCost,   // world-gadget: Items, or Primogems the seam prices
    pub drop: DropId,
    pub drop_count: u32,
}
pub fn is_statue(world: &World, gadget: Entity) -> bool;
pub fn plan(world: &World, player: Entity, gadget: Entity, cost_type: ResinCostType)
    -> Result<StatuePlan, Retcode>;
pub fn apply(world: &mut World, plan: &StatuePlan);
```

- `plan` refuses unless the statue gadget is in state 401 (`GADGET_STATUE_NOT_ACTIVE`), the
  player has not claimed (`GADGET_STATUE_OPENED`), and the statue def exists. `NORMAL` pays the
  row's statue cost for one roll; `CONDENSE` pays one
  `CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT` item for three rolls, only where the cost is
  exactly that many original resin (`INVALID_REPLACE_RESIN_COUNT`). Official 3.4 rolls two; the
  7.2 client's statue dialog promises three times the rewards and its condensed resin recipe
  (`CombineExcelConfigData` 22007) takes 60 original resin, three 20-resin claims, so the 7.2
  value is used. World-gadget's blossom chest follows the same rule (069). The 7.2 client's other
  stand-ins (`ResinCostType` 6 `FRAGILE`, 7 `TIMING`, 8 `HCOIN`, numbered in the
  maintainer-supplied 7.2 version dump; 3.4 has none) take the same rule through world-gadget's
  `stand_in_cost`: Fragile and Transient Resin pay one item from `CONST_VALUE_FRAGILE_RESIN_PARAM`
  and `CONST_VALUE_TIMING_RESIN_PARAM` (each `[item, 20]`), Primogems pay the day's `BuyResinReq`
  price where one purchase (`CONST_VALUE_RESIN_PARAM` slot 3, 60) is three claims of the cost,
  and count as that day's purchase (055's `resin::purchase_price`, `count_purchase`).
  `REUNION_PRIVILEGE` asks world-gadget's `reunion_privilege_valid` with the dungeon's type before
  the cost (official `isReunionPrivilegeValid`, kind 1; `FAIL` when it says no, nothing is
  installed or the dungeon row is missing), then prices the row's cost for two rolls; the seam spends the use with FUT-13's
  `use_privilege` after the grant. `OP_ACTIVITY` prices the row's original resin cost; once the seam's
  cost check passes, 062's `pick_op_bonus` (official `tryGetMaxDropCountInDungeon`) gives the
  rolls and the seam spends the bonus with `use_op_bonus` after the grant (062 "Operation
  activities"). 7.2's
  `SOURCE_TYPE_RELIQUARY_DUNGEON` rows (artifact domains, newer than 3.4) count as
  `SOURCE_TYPE_DUNGEON` ones.
- The seam answers a claim with `GadgetAutoPickDropInfoNotify` of what it granted (official
  `ACTION_REASON_DUNGEON_STATUE_DROP` sets `is_show_gadget_auto_pick_drop_info_notify`), which the
  7.2 client's reward panel is believed to wait on (runtime check pending).
- The weekly boss discount never prices a statue: official applies 057's `weekly_boss_cost` only
  in `BossChestComp` (048).
- The seam rolls `drop` `drop_count` times, checks the items with 055's `check_loose` before
  paying, pays, calls `apply` and grants them.
- `apply` inserts the uid into `StatueClaims`, raises `GroupEvent::DungeonRewardGet` with the uid,
  and emits `DungeonStatueClaimed { uid, dungeon_id }`.

#### Boss chests in dungeon scenes (DUN-44)

A weekly boss domain's reward is no statue but its group script's `boss_chest` gadget (Childe's
220034001 config 1032: `resin = 60, life_time = 1800, take_num = 1`, `drop_tag = "公子"` at the
boss's level). Official 3.4 makes it the same `BossChestComp` as outside dungeons (048 "World
boss chests"): the same `start`, `onBossMonsterDie`, `interact` and drop at the dead level. Only
these parts read the dungeon, so they are all this section builds:

- `interactCheck` skips the guest world level refusal in a `SCENE_DUNGEON` scene; the rest of its
  order holds (lock, life, qualification, taken, then the take count). Here "in a dungeon" has
  one source, `chest_dungeon`: official's every dungeon scene is a `DungeonScene` with an id, so
  a dungeon kind scene no dungeon runs in (a GM scene jump) refuses with
  `BOSS_CHEST_WEEK_NUM_LIMIT` after the taken check, as official's `findDungeonExcelConfig(0)`
  fails, and never falls back to the open-world count per chest.
- `isTakeNumValid` and `updateTakeNum` count per dungeon serial, not per chest: official
  `PlayerDungeonComp::refreshAndGetBossChestTakeNum(dungeon)` reads the dungeon row's `serialId`,
  restarts that serial's `take_num` once its `take_time` is in an earlier week, and the claim is
  refused with `BOSS_CHEST_WEEK_NUM_LIMIT` at or above the serial row's `maxTakeNum` (or with no
  dungeon or serial row). `addBossChestTakeNum` adds one and stamps now; it raises no watcher
  event and no all-time total, unlike the open-world count.
- `isWeeklyBossChest` asks 057 with `Some(dungeon)` (a trial entry's dungeon), for the cost and
  for the appear's `uid_discount_map`. The cost is the script's `resin`, not the serial's
  `takeCost`, which only the entry panel shows.
- Not built: official's `isDungeonClosed` feature switch (`-1`), as nothing here closes a dungeon.

```rust
// world-gadget boss_chest.rs: the chest's scene's dungeon, through 041's `InfoHooks::dungeon_id`.
pub struct BossChestClaim { /* as 048 */ pub dungeon: Option<DungeonId> }
pub fn chest_dungeon(world: &World, gadget: Entity) -> Option<DungeonId>;
// player-core dungeon_records: official `serial_boss_chest_map_`, saved in the records part.
pub struct SerialBossChest { pub takes: u32, pub last_take: UnixMillis }
pub fn dungeon_boss_chest_full(world: &World, player: Entity, dungeon: DungeonId) -> bool;
pub fn count_dungeon_boss_chest_take(world: &mut World, player: Entity, dungeon: DungeonId);
```

The seam's boss chest claim (032 `interact.rs`) takes the serial branch when `claim.dungeon` is
set. World-gadget's `prepare` no longer leaves a dungeon group's chest without its component.

- Tests (`todo!()` first): world-gadget, a chest in a dungeon group activates on its boss's death,
  names its dungeon and lets a qualified guest below the host's world level claim, and a dungeon
  scene without a dungeon refuses with the week limit; player-core, a serial's takes, a new week
  and a dungeon with no serial, the save field; game, a qualified dungeon claim pays the
  discounted resin, grants the roll and counts the serial and the discount, then a second is
  refused with the week limit before the resin check and charges the resin held nothing; on the
  7.2 pack through world-dungeon's own hook, the chest's appear carries the owner's discount and
  the interact handler's claim fills Childe's serial.
- In-game: DUN-44.

### Persistent dungeons (`persistent.rs`)

A persistent dungeon keeps its group state and activated points per world owner, so re-entering
continues where the owner left (official `PersistentDungeonScene`, `persistent_dungeon_scene_bin`
on the owner's scene bin).

```rust
#[derive(Component, Default)]   // on the owner's player entity
pub struct PersistentDungeons(BTreeMap<DungeonId, PersistentState>);
pub struct PersistentState { pub groups: GroupSeeds, pub way_points: Vec<PointId>,
                             pub slip_points: Vec<PointId>, pub dead_groups: BTreeSet<GroupId> }
```

- `PERSISTENT_ENTRY`: tag `world-dungeon/persistent`, scope `WorldOwner` (dormant while the owner
  is a guest), schema 1, message `PersistentDungeonsCompBin`; `changed_on_root`.
- On destroy of a persistent instance: `snapshot_groups` and the owner's dead groups of the scene
  (official `Scene::toBin` writes `SceneBlockGroupComp`'s `dead_group_list`) into the owner's
  entry. On create: `load_instance_groups` with the stored seeds, then `set_group_dead` for each
  stored dead group, since `reset_instance_groups` clears the scene's dead set.
- Before each save of the world owner (official `PlayerSceneComp::toBin` writes a live
  `PersistentDungeonScene` into the bin): `snapshot_live(world, player)` stores every live
  persistent instance the same way, only when the state differs from the held one, so a save does
  not leave the owner dirty for the next. A guest's save changes nothing. The game's save calls it
  as `save::before_save` from `save_now` (explicit, held-disconnect and born saves) and from the
  cadence `check` before its dirty test, when world-dungeon is registered. Tests: a live instance
  reaches the owner's saved entry, a guest's save leaves it alone, and an unchanged instance
  leaves the owner clean after a save. The crash-time keep is an in-game check.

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

The gallery and activity checks live in crates above this one, so they come in as hooks, the
`InfoHooks` pattern; with none registered nothing refuses:

```rust
/// Crates above this one register in their `init_world`.
#[derive(Resource, Default)]
pub struct CandidateChecks {
    /// Official `isAnyGalleryStarted` on a scene: 051 pushes `gallery::any_running`.
    pub gallery_started: Vec<fn(&World, Entity) -> bool>,
    /// Official `checkEnterActivityDungeon` for a player, asked by the candidate team and by
    /// `check_enter_led`: the seam pushes 062's `check_enter_activity_dungeon` when the game is
    /// built with `feature-activity`.
    pub activity: Vec<fn(&World, Entity, DungeonId) -> Result<(), Retcode>>,
}

impl DungeonKind {
    /// Official's candidate create and invite run the activity check only for these kinds.
    pub fn runs_candidate_activity_check(&self) -> bool;
}
```

The kinds are `DUNGEON_FLEUR_FAIR`, `DUNGEON_CHANNELLER_SLAB_LOOP`, `DUNGEON_BLITZ_RUSH`,
`DUNGEON_CHESS`, `DUNGEON_HACHI`, `DUNGEON_SUMMER_V2`, `DUNGEON_WIND_FIELD` and
`DUNGEON_EFFIGY_CHALLENGE_V2`. Not built: the invite's `DUNGEON_THEATRE_MECHANICUS` check
(`PlayerMechanicusComp::checkEnterDungeon` on the dungeon's difficulty), as no plan holds the
Theatre Mechanicus player state.

- `DungeonCandidateTeamCreateReq { point_id, dungeon_id }`: the sender is the host in its own
  world, the world is multiplayer (official `isInMpMode`: `WorldState.mode`, which counts no
  players, so a held guest or a host left alone in it passes; invite and kick check the same),
  the dungeon allows co-op (`isCanMulEnter`: `SingleMultiple`), `point_id` is a dungeon entry
  of the sender's scene, the activity check passes for the sender (below; its refusal is the
  answer), and no gallery runs in the sender's scene (`RETCODE_ANY_GALLERY_STARTED`). The team
  is reset with `player_limit` 4, or 2 for `DUNGEON_CHESS` and `DUNGEON_WIND_FIELD` dungeons, and
  the leader joins ready.
- `DungeonCandidateTeamInviteReq { player_uids }`: leader only; a full team
  `RETCODE_DUNGEON_CANDIDATE_TEAM_IS_FULL`. Each invitee must be in the world, not in a dungeon,
  have a living avatar (else `RETCODE_DUNGEON_BE_INVITE_PLAYER_AVATAR_ALL_DIE`) and pass the
  activity check (else its refusal); a refused invitee gets no invite and the last refusal is the
  answer, and a `DUNGEON_HACHI` refusal also lists the invitee in `invalid_player_uids`, as
  official lists only that kind's; the invite expires after
  `CONST_VALUE_DUNGEON_CANDIDATE_INVITE_VAILD_TIME_SEC` (10 s in 7.2; 10 when the row is missing,
  as the official `resetAll`), and
  `DungeonCandidateTeamInviteNotify` goes to the invitee. When the request succeeds, emit
  `CandidateTeamStarted { host }`, which 032 routes to 071's `match_state::on_team_started`: a
  leader still matching is taken out with `Interrupted` (official
  `DungeonHandler::onDungeonCandidateTeamInviteReq` sends `MATCH_UNIT_REMOVE_OP_INTERRUPTED` for
  the sender after a successful invite).
- `DungeonCandidateTeamReplyInviteReq { is_accept }`: an expired invite `RETCODE_MP_REPLY_TIMEOUT`,
  no team `RETCODE_DUNGEON_CANDIDATE_TEAM_IS_DISMISS`, full `..._IS_FULL`, no avatar that can join
  `RETCODE_MP_REPLY_NO_VALID_AVATAR`. Accepting adds the member, then (official
  `onDungeonCandidateTeamReplyInviteReq`) moves it to the team's entry point when it stands in
  another scene or its current avatar is more than `CONST_VALUE_DUNGEON_INVITE_NEED_TRANS_DISTANCE`
  (10 in 7.2; 10 when the row is missing) from the point's `tranPos` (its `pos` when that is
  zero): 041 `begin_transfer` with `TransferDest::Pos` and `TransferReason::DungeonInviteAccept`
  (`ENTER_REASON_DUNGEON_INVITE_ACCEPT`, 55), queued as `InviteAcceptMove` so it follows the
  seam's info notify as official sends it, and the Rsp sets `is_trans_point`. A point missing
  from the scene, no current avatar or a member already in a transfer stays where it stands, still
  a member, as official. Refusing sends `DungeonCandidateTeamRefuseNotify` to the leader.
- `DungeonCandidateTeamKickReq { player_uid }`: leader only; the kicked member gets
  `DungeonCandidateTeamPlayerLeaveNotify`.
- `DungeonCandidateTeamLeaveReq`, and a member who leaves the world scene, leaves the world from
  any scene (`PlayerPhase::Leaving`), disconnects (`on_disconnect`, which the game calls on every
  disconnect, held or not) or whose current avatar dies (`handlePlayerLeave`): the leader leaving dismisses
  the team (`DungeonCandidateTeamDismissNotify`, `TPDR_DISCONNECT` on a disconnect), any other
  member leaves it (`DungeonCandidateTeamInfoNotify`, then `DungeonCandidateTeamPlayerLeaveNotify`,
  `TPLR_DISCONNECT` on a disconnect).
- Stand-in for the leave request the 7.2 client cannot send (no cmd id): a member leaving that
  leaves only the leader dismisses the team (the leave notify, then `TPDR_NORMAL`), and the
  leader's entry into a dungeon other than the team's is not refused: `team_players` treats it as
  no team, the leader enters alone, and leaving the world scene dismisses the team. Official
  refuses that entry with `RETCODE_FAIL` and relies on the client's leave request.
- `DungeonCandidateTeamSetReadyReq { is_ready }`, `DungeonCandidateTeamChangeAvatarReq
  { avatar_guid_list }` (at most the member's `slots`, its own avatars only) and
  `DungeonCandidateTeamSetChangingAvatarReq { is_changing_avatar }` update the member. Slots are
  recomputed with `slot_count` whenever the member count changes.
- Entering: the leader's `PlayerEnterDungeonReq` for the team's dungeon is checked by
  `check_enter`: the seam first runs `check_enter` on the lone sender, ahead of the team, so a
  guest gets `DUNGEON_CANNOT_ENTER_PLOT_IN_MP` for a plot dungeon, then `RETCODE_MP_IN_MP_MODE`,
  as official `enterDungeon`; a member who is not the leader `RETCODE_FAIL` (members gone from the world drop out
  first), anyone not
  ready `RETCODE_DUNGEON_CANDIDATE_TEAM_NOT_ALL_READY`, an avatar chosen twice
  `..._HAS_REPEAT_AVATAR`, a member below the dungeon's `limitLevel` `..._SOMEONE_LEVEL_LIMIT`.
  Then `enter` runs with every member, and the team is reset. Official hands the chosen avatars
  to the multi-player scene team (`getPlayerChooseAvatarMap`, `setCandidateTeamPlayerMap`); 041
  has no team override, so the seam takes `chosen_avatars` before the reset and locks each
  member now on its way into the dungeon to them through 057's quest team lock, the stand-in the
  tower uses. A member already holding a quest lock keeps it, and `DungeonLeft` drops the
  seam's lock alone (057's `unlock_without_sync`, no preset sync), so the co-op team held before
  the entry fields again, as official's dungeon scene team never touches the world's.

```rust
/// Official `getPlayerChooseAvatarMap`: each member's filled slots whose avatar still exists, in
/// slot order; a member with none is left out.
pub fn chosen_avatars(world: &World) -> BTreeMap<Uid, Vec<Guid>>;
```

### Tower runtime (`tower.rs`)

070 owns schedules, records, floor unlocks, team and buff choices, and the
`TowerEnterLevelReq` checks: 032 answers the request, maps 070's `EnterTowerLevel` to a
`TowerLevelPlan` and calls `enter_level` before the Rsp, which carries a refusal's retcode. 070's
`SurrenderTowerLevel` is executed by 032 into `surrender`, its `SelectTowerBuff` into `add_buff`.
Built shape, from official 3.4 `PlayerTowerComp`:

```rust
pub struct TowerLevelPlan {
    pub attempt: u32,                       // 070's counter, echoed back on settle
    pub dungeon_id: DungeonId,              // every 7.2 tower level has its own dungeon and scene
    pub floor_id: u32,
    pub level_index: u32,
    pub entry_point: Option<(SceneId, PointId)>,
    pub buffs: Vec<BuffId>,                 // team buffs applied on each arrival
    pub stars: Vec<StarCond>,               // TowerLevelExcelConfigData.conds, in order
    pub monster_level: u32,                 // the level row's monsterLevel
}
pub enum StarCond {
    LeftTime { lower: ChallengeIndex, upper: ChallengeIndex, seconds: u32 },
    GadgetHp { group: GroupId, config: ConfigId, percent: u32 },
    Never,                                  // a type official does not evaluate
}
pub enum Moment { Live, Settle }
#[derive(Component)] pub struct TowerRun { .. }   // on the level's scene entity
pub struct TowerOutcome { pub uid: Uid, pub attempt: u32, pub finished_conds: Vec<u32> }
pub struct TowerEnterFailed { pub uid: Uid, pub attempt: u32, pub live: Option<u32> }   // for 070

pub fn star_met(cond: &StarCond, moment: Moment, left_time: impl Fn(ChallengeIndex) -> Option<u32>,
    gadget_hp: impl Fn(GroupId, ConfigId) -> Option<f32>) -> bool;   // pure, tested
pub fn enter_level(world: &mut World, player: Entity, plan: TowerLevelPlan)
    -> Result<Entity, DungeonError>;
pub fn surrender(world: &mut World, player: Entity) -> Result<(), DungeonError>;
pub fn add_buff(world: &mut World, player: Entity, buff: BuffId, lasting: bool)
    -> Result<(), DungeonError>;
pub fn outcome(world: &World, scene: Entity) -> Option<TowerOutcome>;
```

- `enter_level` (official `enterTowerLevelDungeon` and `enterDungeon`): a player standing in a
  tower level keeps that level's `ReturnPoint`, so the next level and a retry both still return
  to the spire. A player in a transfer is refused `FAIL` up front (official
  `isDestSceneDungeon`, -1). The old instance is
  taken off its scene for `check_enter`, which refuses a player already in a dungeon, and put
  back if the entry is refused. A retry into the scene the player stands in retires that scene
  first, as official `enterDungeon` makes a new `DungeonScene`: the entry spawns a fresh instance
  and the player moves with `ENTER_DUNGEON`, a new transaction and begin time and the full scene
  init; a refused retry reinstates the old scene with its level still running. Once in, the old
  one settles `Cancel` (official settles it when its result is still none) and its timers and
  countdown stop, and its scene goes when the player leaves it at `EnterSceneReadyReq`. Then
  043's `del_all_buffs` clears the team (official `delAllBuffs` runs before the entry; after it
  here, so a refused entry keeps the live level's buffs). After the entry, the scene's 049
  `SceneReviseLevel` becomes the level row's `monsterLevel` in place of the dungeon row's
  `levelRevise`, before its groups load: official `setReviseLevel` overrides it, and the floor's
  `overrideMonsterLevel` equals chamber 1's `monsterLevel` + 1 and the server never reads it. An
  `Err` emits `TowerEnterFailed` with `live`, the attempt of a `TowerRun` not yet settled
  (instance `Created` or `Running`) on the scene the player heads to or stands in.
- On each arrival while the instance is `Created` or `Running` (official checks its result is
  still none): `del_all_buffs`, then the run's team buffs and any immediate pick made on the way
  through 043's `add_team_buff` (official `onPostEnterSceneEvent`), a forced
  `TowerLevelStarCondNotify`, and a 1 s game clock timer that re-evaluates live conditions and
  sends the notify when the failed set changes (official `checkStarCondFailAndNotify`, not
  sticky). `cond_data_list` holds each condition's 1-based `star_cond_index` and `is_fail`.
- `LeftTime`: official `getChallengeLeftTime` over the scene's groups, the smallest left time of
  a challenge at that index. Live reads `lower`, else `upper`, else counts as met; at settle only
  `lower`, else 0. Met when `left >= seconds`. Left times come from 047's `InTime` condition,
  cloned at `ChallengeStarted` and on each tick, and frozen at `ChallengeFinished`.
- `GadgetHp`: met when the gadget's HP ratio minus `percent / 100` is above -1.19e-7; a gadget
  that is not there fails it.
- `surrender` settles the running level `Cancel` (official `surrenderTowerProgress`), not
  `Fail(Quit)`.
- `add_buff` (official `addTowerTeamBuff`) takes a level not yet settled, the player in it or on
  the way: a lasting buff joins `TowerRun.buffs` and goes on now only once arrived, else at the
  arrival; an immediate one (`TOWER_BUFF_LASTING_IMMEDIATE`) goes on once, now or at the arrival,
  as official `getCurrentTowerBuffs` leaves it out of every later arrival.
- On `DungeonSettled` the star timer stops and `del_all_buffs` clears the team, as official
  `onDungeonSettle` starts.
- `outcome` evaluates the conditions at settle for 032, which reads it on `DungeonSettled` and
  hands 070 the met ones; a fail or cancel ignores them. It and the settle hook skip a scene whose
  instance is not `Settled`: a retry's cancel of the old instance arrives after the new run took
  the scene.
- `count_time(world, scene, stop) -> Result<(), DungeonError>` (Lua `TowerCountTimeStatus` past
  its dungeon check): the world owner must be in the world; a start needs `tower_time.last_ms` 0
  and sets it to the scene clock, a stop needs it set and not past the clock, adds the span to
  `total_ms` and clears it. Official then notifies the level's `TOWER_COND_FINISH_TIME_LESS_THAN`
  conditions only; no 7.2 level has one (its 1305 conditions are left time and left HP), so the
  notify is not built and `StarCond` keeps such a row `Never`.
- `TowerLevelPlan.teams: Vec<Vec<Guid>>` carries 070's chosen teams into `TowerRun.teams`, with
  `TowerRun.team` (official `cur_tower_team_id`, 1 at entry) and `TowerRun.immediate`, the last
  `TOWER_BUFF_LASTING_IMMEDIATE` pick.
- `set_up_team(world, scene, tower_team_id) -> Result<(), DungeonError>` (official
  `forceSetUpTowerTeam`, Lua `TowerMirrorTeamSetUp`): refused without a `TowerRun` of the world
  owner on the scene, for team 0 or one past `teams`, an empty team, a scene without a
  `SceneLayout`, or an owner with no current avatar. Else `TowerMiddleLevelChangeTeamNotify`
  goes to the owner, the immediate pick is armed again for a team past 1 (official
  `delTowerTeamBuff` then `addTowerTeamBuff`), `team` is set, and `TowerTeamSetUp { uid, guids }`
  tells 032, which locks the team through 057's quest lock as at entry and then calls one of:
  - `field_team(world, player)`: the team was locked, so the current avatar's `Transform` and the
    owner's `PlayerLocation` go to the scene's born pos and rot before the field sync, the new
    avatars join there, and the armed pick goes on at `SceneTeamChanged`.
  - `keep_team(world, player)`: a quest lock was held, the lock failed or the team is already on
    the field, so no avatar is re-added; the player stays put (ours: official moves and re-adds
    its mirror avatars, and an unannounced move would split server and client) and the armed
    pick goes on at once, as official's synchronous re-add.
- The rest of `forceSetUpTowerTeam`: `set_up_team` drops the owner's world-scene `SpeedSamples`
  after the notify (official `resetAllMoveSpeedCheck`), and the seam bans skills once the team is
  fielded or kept (world-ability's `set_allow_use_skill(false)`, official
  `setIsAllowUseSkill(false)`); every 7.2 level script calling `TowerMirrorTeamSetUp` allows them
  again with `SetIsAllowUseSkill(1)`. Official `resetCurClimateMeter` has nothing to reset here:
  no climate meter is kept (player-core never moves `CUR_CLIMATE_METER`). Mirror avatars are
  070's state on the real avatars (070's `mirror.rs`, the seam's `tower.rs`).
- Hurt marks (official `PlayerTowerComp::is_hurt_` and `gadget_hurt_set_`, cleared by every
  entry): while the instance is `Created` or `Running`, world-combat's `AvatarBeaten` (a damaging
  hit, official `onDoHurt`) of the run's player marks `TowerRun` hurt, and every `CreatureHurt` on
  a gadget of the level's scene, damage or not, adds its gadget id (official `onGadgetHurt`).
  `TowerOutcome` gains `hurt: bool`, `hurt_gadgets: BTreeSet<GadgetId>` and
  `fight: DungeonFightStatistic` (below); 032 copies them into 070's `TowerSettle`.
- Combat ends (`combat_end.rs`, official `PlayerAvatarComp`'s unfinished combat end list):
  `UnfinishedCombatEnds` is runtime state on the player, as official's set on the team entity.
  `trigger(world, player, CombatEnd)` (official `triggerCombatEnd`) adds the end and sends the
  whole list in `ServerCombatEndNotify`; `TransferFinished` resends a non-empty list (official
  `postEnterScene`'s `tryNotifyUnfinishedCombatEndList`), and the client's
  `ClientRemoveCombatEndModifierNotify` drops the ends it lists (official
  `onClientFinishedCombatEndList`). `CombatEnd` holds the 7.2 client's values the server sends:
  `TowerHalfLevelEnd` 1 from `set_up_team` before `TowerMiddleLevelChangeTeamNotify` (official
  `forceSetUpTowerTeam`), `TowerLevelEnd` 2 from the tower settle after the buffs go (official
  `onDungeonSettle`), and `DungeonSettle` 3 from 032's settle seam to each player after their
  `DungeonSettleNotify` (official `settle`'s player pass after `playerSettle`).
- Not built: 070's `is_upper_part` still reads true after a team change; the immediate check on
  the guarded gadget's damage (the 1 s tick covers it); the cap at the highest monster curve
  level; the revise level on client gadgets whose config `levelOption` is 1 (official
  `AbilityComp::getDungeonReviseLevel`).

### Fight statistics

Official `DungeonFightStatistic`, which the tower enables past the entrance. World-combat's
`statistic.rs` keeps it as a component on a scene entity and counts while one is there:

```rust
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DungeonFightStatistic {
    pub kills: BTreeMap<AvatarId, u32>,
    pub highest_hit: (AvatarId, u32),            // official max_single_damage_pair, truncated
    pub damage_taken: BTreeMap<AvatarId, f32>,
    pub normal_skills: BTreeMap<AvatarId, u32>,  // the depot's skills[1], official SKILL_SMALL
    pub bursts: BTreeMap<AvatarId, u32>,         // the depot's energy skill, SKILL_ENERGY
}
```

- Hurt (official `DungeonScene::onCreatureHurt`, after each queued hit's `doHurt`, damage or
  not): only reasons `SubAvatar` and `SubMonster` count. An avatar defender adds the damage to
  its `damage_taken`; a monster defender hit by an avatar, or by a gadget whose top owner is one,
  takes `highest_hit` when the damage is above the kept one.
- Kill (official `onMonsterDie`): a monster killed by an avatar, or a gadget it tops, adds a kill.
- Skill (official `onSkillEvent`): an avatar's `EvtDoSkillSuccNotify` adds a burst for its
  depot's `energySkill` and a normal skill for `skills[1]` (official `initSkillDepot` types;
  the normal attack counts nothing); the depot is the avatar's appear info's.
- `enter_level` puts a fresh one on the level's scene with each `TowerRun`, on every floor:
  official enables it past the entrance only, and 070 merges it past the entrance only, so the
  result is the same. `outcome` hands it over; 032 converts it to 070's `FightStatistic`, damage
  taken truncated per avatar as official `updateFightStatistic` does.
- Mist trial fight statistics (official `enableMistTrialStat`) are world-combat's
  `mist_trial.rs`, designed in 062 under "Mist trial fight statistics".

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
  bytes), `way_points = 3`, `slip_points = 4`, `dead_groups = 5`.
- Instance state and `ReturnPoint` are never saved: an instance does not outlive the world task
  or its players, and the saved return is 041's `SavedPresence`.

## Events and intents

Published (mechanism 1, routed by 032): `DungeonStarted { scene, dungeon_id, players }` (quest
`EnterDungeon` content, watcher), `DungeonSettled` (032 `dungeon::on_settled`, then tower and
activity; 032 reads `tower::outcome` for 070), `DungeonLeft { uid, dungeon_id, reason }`,
`DungeonStatueClaimed { uid, dungeon_id }` (no consumer yet), `TowerEnterFailed { uid,
attempt, live }` (070, when `enter_level` fails), `CandidateTeamStarted { host: Uid }` (071
`match_state::on_team_started`, after every successful `DungeonCandidateTeamInviteReq`).

Consumed, same side: `EnteredScene`, `LeftScene`, `AllAvatarsDead`, `ChallengeFinished`,
`GroupMonstersCleared`, `MonsterDied`.

Consumed through the seam, which calls this crate's functions: quest finished (player-quest
`QuestStateChanged` to `pass_input(world, player, PassInput::QuestFinished)`), `EnterDungeon {
uid, dungeon_id, point_id }` intent to `enter`, 070's `EnterTowerLevel` (mapped to `TowerLevelPlan`
by 032's `TowerEnterLevelReq` handler) to `enter_level` and `SurrenderTowerLevel` to `surrender`,
player-core's `ItemUsed` of an `ITEM_USE_ADD_DUNGEON_COND_TIME` item to `relax_time(world,
player, play_type, seconds)` (moves the time limit end, official `relaxTimeRestriction`; design
under `data.rs`), the statue claim to `statue::plan` and `apply`.

```rust
pub fn pass_input(world: &mut World, player: Entity, input: PassInput);
/// The scene's own way in: 051's mechanicus play end feeds `MultistageEnded` through it.
pub fn apply_input(world: &mut World, scene: Entity, input: &PassInput);
pub fn relax_time(world: &mut World, player: Entity, play_type: u32, seconds: u32)
    -> Result<(), DungeonError>;
```

## Packets

Handled here (world only): `PlayerQuitDungeonReq`, `DungeonDieOptionReq`,
`DungeonWayPointActivateReq`, `DungeonSlipRevivePointActivateReq`, `DungeonRestartReq` (alone at
once, with others the invite flow), `DungeonRestartInviteReplyReq` (`DungeonInterruptChallengeReq` is world-group's, 047), and
the candidate team requests: `DungeonCandidateTeamCreateReq`, `DungeonCandidateTeamInviteReq`,
`DungeonCandidateTeamReplyInviteReq`, `DungeonCandidateTeamKickReq`,
`DungeonCandidateTeamLeaveReq`, `DungeonCandidateTeamSetReadyReq`,
`DungeonCandidateTeamChangeAvatarReq`, `DungeonCandidateTeamSetChangingAvatarReq`, and
`DungeonPlayerDieReq` (official `onDungeonPlayerDieReq`, the 7.2 client's void-out report: during
a transfer `RETCODE_PLAYER_IS_ENTER_SCENE`, a die type other than `PLAYER_DIE_ABYSS` `FAIL`,
else 043's `all_avatar_die` under `SubAbyss` and its retcode; `dungeon_id` is not read, and the
player need not be in a dungeon, as official). The notify `ClientRemoveCombatEndModifierNotify`
(21875, its list at 14) clears ends from the combat end list, and `ServerCombatEndNotify` (25135,
its list at 9) sends it (see Tower runtime).

Handled by 032 with this crate's checks: `DungeonEntryInfoReq` (world part, below),
`PlayerEnterDungeonReq`, `GadgetInteractReq` on statues. `TowerEnterLevelReq` is 070's.

The world part of `DungeonEntryInfoReq` is official `getDungeonEntryPointInfo`'s point list,
pure over the pack:

```rust
/// None when no `DungeonEntry` point stands at the scene and point (official `NOT_FOUND_CONFIG`).
pub fn dungeons_at(data: &ResourcePack, scene_id: SceneId, point_id: PointId, week_day: u32,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>) -> Option<Vec<DungeonId>>;
/// The player side of a listing: the level and the dungeons passed (official `isDungeonPassed`).
pub struct Progress<'a> { pub level: u32, pub passed: &'a BTreeSet<DungeonId> }
/// Official `getLevelDungeonRecommendDungeonId`.
pub fn recommend(data: &ResourcePack, dungeons: &[DungeonId], player_level: u32)
    -> Option<DungeonId>;
```

- `dungeons_at` keeps the point's `dungeonIds` order and drops an id with no
  `DungeonExcelConfigData` row, as official logs and skips it. `DungeonEntryExcelConfigData` is
  not consulted, as official.
- The `prevDungeonId` gate: `entrance_list` and `daily_entrances` take the player's
  `Progress { level, passed }` (`passed` is 057's `DungeonRecords::passed`) in place of the bare
  level, and skip a dungeon whose row names a `prevDungeonId` not in `passed`. Official
  `getDungeonEntryPointInfo` gates the `dungeonIds` part only (the live quest dungeons, the random
  and the roster part list ungated); `onGetDailyDungeonEntryInfoReq` gates the random and
  `dungeonIds` parts before `recommend`, so the handbook's recommendation skips them. The
  handbook's `dungeons` (7.2 `dungeon_id_list`, the reward previews) stay unfiltered: official 3.4
  sends no such list, and the only client use found is the reward preview merge (11-23 entry),
  no evidence the 7.2 client expects it filtered. Official `checkDungeonExists` and `enterDungeon`
  read no `prevDungeonId`, so `dungeon_exists` and the enter path refuse nothing for it. 017's
  `DungeonRow` reads `prevDungeonId` (absent is 0, no gate), and the pack load refuses one that
  names no dungeon row, as official `checkDungeonExcelConfigMap`. It is server-only
  (`079#dungeon-previous-difficulty-gates`): official 3.4 sets it on no dungeon, and the 7.2
  pack names no such column (the obfuscated `DGINDCCGHIM` on 5 rows is an unconfirmed
  candidate, not read), so no pack dungeon is gated until a row carries it. Tests: a gated
  `dungeonIds` dungeon is left off the panel and its recommendation until its previous one is
  passed while gated daily and roster dungeons stay; the handbook's recommendation skips a gated
  daily dungeon while its list keeps it; `dungeon_exists` still finds a gated dungeon; the row
  reads the field and the load refuses a missing previous dungeon. The listing itself is
  checked in game (DUN-21).
- After the `dungeonIds` part come the daily domains (official `getRandomDungeonList` through
  `checkRandomDungeonRefresh`): for each id of the point's `dungeonRandomList`, in order, the
  `DailyDungeonConfigData` row's dungeons for the weekday, in id order (official's `std::set`).
  `week_day` is official `getTimeWeekDay` at the daily reset, Monday 1 to Sunday 7: the seam
  takes it from 057's `dungeon_records::week_day` with `DailyRules`. Official keeps a per-player
  random record refreshed on the first request of each day to the same list. Its start and end
  times feed only fields 7.2's `DungeonEntryInfo` lacks, and its list is read again only by
  official `checkDungeonExists` (`isDungeonInRandomList`) at `PlayerEnterDungeonReq`, which the
  enter task below recomputes, so nothing is stored. An id with no
  row, or no dungeon that day, ends the random part, as official's refresh fails there on the
  day's first request. These dungeons join the list `recommend` reads. All 16 7.2 random-list
  points are in scene 3 and carry no `dungeonIds`.
- Client recovery, 7.2's Saturday: `DailyDungeonConfigData` names six weekday keys, while
  Saturday hides among four obfuscated keys. `CHGDPBMNDEF` equals `wednesday` on all 64 rows and
  `BKPGBKOFMOJ`, `BMAGHBNPNNM` and `JAENLHGBHJO` equal `sunday` on all 64, so `CHGDPBMNDEF` is the
  only one with the weekday lists' shape (Monday and Thursday, Tuesday and Friday, Wednesday and
  Saturday pair up on every row); 017 reads it as `saturday` through a serde alias.
- `recommend` sorts the list by `limitLevel`, keeping the list order among equal levels (the
  official multimap): the last dungeon at or below the level, else the first one. An empty list
  recommends nothing.
- After the random part come the roster dungeons (official `getDungeonRosterSet`): the union of
  `roster(id)` over the point's `dungeonRosterList`, ascending (official's `std::set`), each with
  a row. `roster` is 057's `dungeon_records::roster_dungeons` at the wall clock with
  `DailyRules` (official `getDungeonSetByRosterID`), passed in by the seam as `started` is, so
  this crate needs no player-core; `entrance_list`, `daily_entrances` and `dungeon_exists` take
  the same `roster` last and hand it on. 017's `ScenePoint` reads `dungeonRosterList`; one 7.2 point
  carries one: scene 3 point 271 (a weekly trial entrance, handbook config 1023) with
  roster 1, whose seven weekly pools list 110-113, 114-117, 118-121, 122-125 and then nothing
  three times. Official appends the roster part even after a failed random part, and lists a
  roster dungeon that is also in `dungeonIds` twice; ours does the same (no 7.2 point has both).
  `entrance_list` drops the live quest dungeons from the `dungeonIds` part only, as official: a
  live quest's daily or roster dungeon is listed a second time there (the quest pick still wins).
- Tests: `dungeons_at` on fixture points (order, a missing row, a point that is not an entrance,
  an unknown scene, a daily domain's day in id order after its `dungeonIds`, the random part
  ending at a missing row or an empty day); `recommend` at, between, above and below the levels
  and among equal levels; `tests/pack.rs` on the 7.2 pack (scene 3 point 42 lists 5008 to 5012;
  point 131 lists 5254 to 5257 on Monday, 5262 to 5265 on Saturday and twelve on Sunday). The
  handler is 032's and checked in game.

The world part of `GetDailyDungeonEntryInfoReq` (the Adventurer's Handbook Domains tab) is
official `onGetDailyDungeonEntryInfoReq`'s config walk, pure over the pack:

```rust
pub struct DailyEntrance {
    pub config_id: u32,                // the `DungeonEntryExcelConfigData` id
    pub point_id: PointId,             // its `dungeonEntryId`
    pub recommend: Option<DungeonId>,
    pub explorable: bool,              // 7.2 `is_explorable`
    pub dungeons: Vec<DungeonId>,      // 7.2 `dungeon_id_list`, `dungeons_at` of the day
}

/// Err names a point that is no `DungeonEntry` of the scene (official `NOT_FOUND_CONFIG`).
pub fn daily_entrances(
    data: &ResourcePack,
    scene_id: SceneId,
    week_day: u32,
    progress: Progress<'_>,
    unlocked: impl Fn(PointId) -> bool,
    finished: impl Fn(QuestId) -> bool,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>,
) -> Result<Vec<DailyEntrance>, PointId>;

/// Official `checkDungeonEntryCanBeExplore`: `isDefaultOpen`, else `satisfiedCond` by `condComb`.
pub fn is_explorable(row: &DungeonEntryRow, player_level: u32, finished: impl Fn(QuestId) -> bool)
    -> bool;
```

- Official walks every `DungeonEntryExcelConfigData` row with `isShowInAdvHandbook` (017's
  `is_show_in_adv_handbook`; its config check holds those to the main world scene) and skips one
  whose point the player has not unlocked in the main world scene. 7.2 marks 51 rows, all in
  scene 3: talent, weapon and artifact domains and the trial (weekly boss) entrances. The rows go
  in config id order; official's `unordered_map` has none.
- Each point's list is `dungeons_at` with the weekday, and `recommend` picks from it by the
  player's level. Official puts the random part before `dungeonIds` here (after it in
  `getDungeonEntryPointInfo`), which changes only `recommend`'s order among equal levels at a
  point with both; no 7.2 handbook point has both. The roster part follows as in `dungeons_at` (official adds
  `getDungeonRosterSet` to the recommendation here too), so point 271 recommends from roster 1's
  open pool. The `prevDungeonId` gate applies to the recommendation's random and `dungeonIds`
  parts; `dungeons` stays unfiltered (see above).
- A point that is no `DungeonEntry` of the scene ends the walk as `Err` (official returns
  `NOT_FOUND_CONFIG` there); official's `getRandomDungeonList` failure (`FAIL` on the day's
  first request for a random id with no row or no dungeon that day) has no stateless
  counterpart, so `dungeons_at` ends the random part instead, as for the entrance panel.
- `explorable` is official 3.4's `checkDungeonEntryCanBeExplore` (its login point refresh), which
  3.4 never sends: `isDefaultOpen`, else the conditions (`DUNGEON_ENTRY_CONDITION_LEVEL`: player
  level at least `param1`; `_QUEST`: quest `param1` finished; any other type fails) combined by
  `condComb` (`LOGIC_NONE` the first only, none failing; `LOGIC_OR` any; `LOGIC_AND` all; any
  other comb fails). Official's loader drops trailing empty conditions, so the 7.2 `{}` padding
  at the end is dropped. The 7.2 Domains page lists an entry as open only when the flag or the
  row's `isDefaultOpen` is set and files the rest apart, so without it the page stays blank.
- Tests: fixture entrances (only handbook rows, only unlocked points, config id order, the day's
  recommendation by level, a point off the scene as `Err`); `is_explorable` per comb and
  condition type, padding included; `tests/pack.rs` on the 7.2 pack
  (51 handbook entrances in scene 3; config 11 at point 131 recommends 5256 at level 40 on
  Monday). The handler is 032's and checked in game.

The explore state of official 3.4's main world scene (`unlock_info_.not_explored_set`) holds the
explore entrances (3.4 types 1 to 6, `isExploreDungeonEntry`) the owner cannot explore yet, pure
over the pack here and kept by player-core:

```rust
/// Official `updateDungeonEntryExploreStateOnLogin`: the scene's explore entrances `explorable` refuses.
pub fn unexplorable(data: &ResourcePack, scene_id: SceneId,
    explorable: impl Fn(&DungeonEntryRow) -> bool) -> BTreeSet<PointId>;

/// An entrance that turned explorable: official `DungeonEntryToBeExploreNotify`'s ids.
pub struct ToBeExplored { pub config_id: u32, pub point_id: PointId }

/// Official `onTriggerDungeonEntryEvent`: the held entrances of the scene `explorable` now passes.
pub fn newly_explorable(data: &ResourcePack, scene_id: SceneId, held: &BTreeSet<PointId>,
    explorable: impl Fn(&DungeonEntryRow) -> bool) -> Vec<ToBeExplored>;
```

- Player-core's `ScenePoints` gains `not_explored` (runtime, never saved: official rebuilds the
  set at each login, relogin included). `hold_unexplored(world, player, scene, points)` replaces
  it and drops each point's unlock record (official erases it from `unlocked_point_set`, no
  notify: the client asks for the points after login); `release_unexplored` takes one point out.
  `unlock_point` refuses a held point (official `isPointCanBeUnlocked`'s
  `isDungeonEntryCanBeUnlocked`), so the client, script, quest and activity unlocks all do, and
  `unlock_all` skips it as official `unlockAllPointByGm` does. Official's only forced unlock is
  the GM `unlockAllDailyDungeonEntryByGm`, which Open Shen has no command for.
- The seam's dungeon entry crossing holds `unexplorable` of the main world scene on
  `PlayerPhase::Login`, and on player-core's `LevelUp` and player-quest's finished
  `QuestStateChanged` releases each `newly_explorable` entrance, then sends the owner
  `DungeonEntryToBeExploreNotify` (scene, config id, point; 7.2 26153, named by the
  maintainer-supplied 7.2 version dump, fields as AstaPS) and feeds 061's
  `DUNGEON_ENTRY_TO_BE_EXPLORED`, in official order.
- The rest reaches the 7.2 client (DUN-110; 009 mapped `GetScenePointRsp` 3, 5 and 10,
  `InteractDailyDungeonInfoNotify` 23788 and `GetDungeonEntryExploreConditionReq` 22287):

```rust
/// Official login's other set: the explore entrances `explorable` passes, still locked.
pub fn to_be_explored_at_login(data: &ResourcePack, scene_id: SceneId,
    explorable: impl Fn(&DungeonEntryRow) -> bool, unlocked: impl Fn(PointId) -> bool)
    -> BTreeSet<PointId>;

/// Official `onGetDungeonEntryExploreConditionReq`'s `DungeonEntryCond`.
pub enum ExploreHint { Unnamed, Level(u32), Quest, Several }

/// None is official's `FAIL`: no condition left under `LOGIC_NONE`, or a comb past `LOGIC_OR`.
pub fn explore_hint(row: &DungeonEntryRow) -> Option<ExploreHint>;
```

- `to_be_explored_at_login` is the other half of official's login walk; `explore_hint` follows
  the comb: `LOGIC_OR` names its first level condition (`Level(param1)`) or nothing, `LOGIC_AND`
  is `Several` (`MULIPLE`), `LOGIC_NONE` names its first condition (level with its `param1`,
  quest without) and fails with none. The trailing padding drops as in `is_explorable`.
- Resources' `DungeonTables::entry_at(scene, point)` is official `findDungeonEntryConfig`.
- Player-core's `ScenePoints` gains `to_be_explored` (official `to_be_explored_set`, runtime like
  `not_explored`) and `interacted` (official `interacted_to_be_explored_dungeon_entry_config_id_set_`,
  config ids, saved as `ScenePointsBin` field 9). `set_to_be_explored` replaces the first at
  login, `release_unexplored` moves its point there, and any unlock takes the point out (official
  `Scene::unlockPoint`). `interact_to_be_explored` adds each to-be-explored entrance's config id
  to `interacted` (official `clientInteractsDailyDungeonInfo`). `fill_scene_point_rsp` lists the
  held entrances' config ids as `not_explored_dungeon_entry_list`, the to-be-explored ones as
  `to_be_explore_dungeon_entry_list` and those of them not interacted as
  `not_interact_dungeon_entry_list`; a point with no entry row is left out, as official.
- The seam holds both sets on login. `InteractDailyDungeonInfoNotify` runs
  `interact_to_be_explored` on the main world scene when the sender owns the world it is in
  (official checks the owner of the sender's main world scene). `GetDungeonEntryExploreConditionReq`
  answers `FAIL` unless `scene_id`'s `dungeon_entry_scene_point_id` is a `DungeonEntry` point the
  sender holds, still locked, with an entry row and an `explore_hint`; official never reads
  `dungeon_entry_config_id`.
- Tests: world-dungeon `unexplorable` and `newly_explorable` on fixture rows (explore types only,
  the scene only, the default open and the reached ones out, a held entrance's config id);
  `to_be_explored_at_login` (explorable and locked only) and `explore_hint` per comb, condition
  type and padding; player-core holding (relock, refused unlock, skipped by `unlock_all`,
  release) and the held set never saved, a released entrance to be explored until it unlocks,
  the three point answer lists, the interaction, and `interacted` saved while `to_be_explored`
  is not. The login hold, the notify, and both handlers are the seam's and checked in game.

`PlayerEnterDungeonReq` first runs official `checkDungeonExists` on the requester's current
scene, pure over the pack:

```rust
/// Official `checkDungeonExists`; `started` as in `entrance_list`, `roster` as in `dungeons_at`.
pub fn dungeon_exists(data: &ResourcePack, scene_id: SceneId, point_id: PointId,
    dungeon_id: DungeonId, week_day: u32, started: impl Fn(QuestId) -> Option<u32>,
    roster: impl Fn(u32) -> BTreeSet<DungeonId>) -> bool;
```

- True when a live quest's `ENTER_DUNGEON` content names the dungeon at the point
  (`quest_dungeons`, checked before the point, as official), else when `dungeons_at` with the
  weekday lists it. Official reads the random part from the per-player record stored at the day's
  first entry info request; recomputing it differs only across the daily reset. Official's
  roster leg (`getDungeonRosterSet`) is `dungeons_at`'s roster part: at scene 3 point 271 the
  open pool of roster 1 is admitted, and nothing there while pools 4-6 are open.
- The seam (032's `dungeon.rs`) calls it before `dungeon_records::check_enter`, with the
  requester's own `QuestBook` (official `this->player_`, not the world owner), its
  `ScenePresence` scene and 057's `dungeon_records::week_day`; false is
  `RETCODE_NOT_FOUND_CONFIG`, as official. Before it, as official `onPlayerEnterDungeonReq`: no
  `ScenePresence` is `RETCODE_NOT_IN_SELF_SCENE` (a null current scene), a dungeon without a
  row `RETCODE_FAIL` (`findDungeonExcelConfig`). Official's `isBanGeneralEnterDungeon` refusal
  between the two is not built. Only the request runs it: the `EnterDungeon` intent and
  activity starts enter as before, as official's other callers of `enterDungeon` skip it.
- Tests: fixture entrances (a listed dungeon, an unlisted one, a dungeon without a row, a daily
  domain on and off its day, a live and a finished quest's dungeon, a live quest at a non-entrance
  point, point 0, another scene, a roster pool's dungeon admitted only while its pool is open);
  `tests/pack.rs` (scene 3 point 42 takes 5008 and refuses 5256; point 20 takes 1001 only while
  quest 30602 is started; point 271 takes 110 only while roster 1 opens it). The seam's glue is
  checked in game.
- Roster tests: `dungeons_at` with a fixture roster point (two roster ids unioned ascending after
  the random part, a dungeon without a row dropped, an empty pool listing nothing, the roster
  part kept after a failed random part); `entrance_list` keeping a live quest's dungeon in the
  roster part, the live quest's dungeon recommended; `daily_entrances` recommending from the roster
  part; `tests/pack.rs` (point 271 lists roster 1's pool in ascending order, given a stand-in
  roster, and nothing for an empty one); 017's `scene_point.rs` reading `dungeonRosterList`.

Handled by 032 with this crate's checks: `DungeonEntryInfoReq` (world part:
`entry::dungeons_at(data, scene_id, point_id) -> Vec<DungeonId>` from the scene point's
`dungeonIds`), `PlayerEnterDungeonReq`, `GadgetInteractReq` on statues, and
`TowerEnterLevelReq` with 070's checks.

Sent here: `DungeonDataNotify` (end time, monster count, level config ids; on
`SceneInitFinished`, before `EnterSceneDoneRsp`, on a foggy maze kill and on a relax; `data.rs`),
`DungeonPlayerDieNotify`, `DungeonWayPointNotify`, `DungeonReviseLevelNotify`,
`TowerLevelStarCondNotify`, `TowerMiddleLevelChangeTeamNotify`, `DungeonShowReminderNotify`,
`DungeonCandidateTeamInfoNotify`, `DungeonCandidateTeamInviteNotify`,
`DungeonCandidateTeamRefuseNotify`, `DungeonCandidateTeamPlayerLeaveNotify`,
`DungeonCandidateTeamDismissNotify`.

Orderings:

- Settle: `DungeonChallengeFinishNotify`, quest and watcher updates, the seam's reward and
  `DungeonSettleNotify` (032), then the Lua side effects of `EVENT_DUNGEON_SETTLE` (official
  `settle`).
- Revive: life state and HP notifies from world-combat, the transfer notifies, then
  `DungeonDieOptionRsp`.
- Way point: `DungeonWayPointNotify` before `DungeonWayPointActivateRsp`.
- Candidate team: `DungeonCandidateTeamInfoNotify` before the request's response.

## Data

| Table | Use | 7.2 |
|---|---|---|
| `DungeonExcelConfigData` | defs (2,426 rows) | present; some fields still obfuscated |
| `DungeonPassExcelConfigData` | pass rules (405 rows) | present |
| `DungeonEntryExcelConfigData`, `BinOutput/Scene/Point` | entry points; a point's `dungeonIds` and `dungeonRandomList` for `entry.rs` | present |
| `DailyDungeonConfigData` | a daily domain's dungeons by weekday, for `entry.rs` | present, 64 rows; Saturday under `CHGDPBMNDEF` |
| `DungeonChallengeConfigData` | 047 | present |
| `TowerLevelExcelConfigData`, `TowerFloorExcelConfigData` | tower levels | present |
| `TowerBuffExcelConfigData` | tower buffs | present |
| `RewardPreviewExcelConfigData` | statue previews | present |
| drop overlay | statue drops | fan-made overlay (018) |
| `ConstValueExcelConfigData` | `CONST_VALUE_HURT_REVIVE_HP_PERCENT` (revive), `CONST_VALUE_DUNGEON_REVIVE_WAIT_TIME` (die prompt wait), `CONST_VALUE_DUNGEON_CANDIDATE_INVITE_VAILD_TIME_SEC` (invite expiry), `CONST_VALUE_DUNGEON_INVITE_NEED_TRANS_DISTANCE` (accept move) | present, 35, 30, 10 and 10 |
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
  `apply_after_a_final_state_changes_nothing`, `unmet_lists_the_indices_of_unmet_conditions`,
  `an_end_multistage_play_condition_needs_its_group_and_play_index`,
  `a_pass_row_reads_the_end_multistage_play_params`.
- `def.rs`: `an_absent_revive_count_allows_no_revive`, `an_absent_countdown_is_zero`,
  `an_unknown_dungeon_type_resolves_to_other`.
- `instance.rs` (world tests with stub scenes): `settle_runs_once_when_pass_and_fail_race`,
  `the_last_player_leaving_destroys_the_instance`,
  `quitting_a_running_single_player_instance_settles_it_as_cancelled`,
  `logging_out_of_a_running_single_player_instance_settles_it_as_cancelled`,
  `a_two_player_plan_shares_one_instance`,
  `restart_resets_in_place_and_keeps_the_scene_entity`, `restart_starts_the_groups_over`,
  `an_arrival_into_a_closing_instance_is_sent_back_out`.
- `enter.rs`: `an_entry_point_with_tran_pos_sets_the_return_location`,
  `only_a_plot_dungeon_is_refused_to_the_host_in_co_op`,
  `the_co_op_switch_refuses_a_single_player_dungeon`, `a_guest_cannot_enter_from_the_host_world`,
  `a_single_player_dungeon_takes_no_second_player`, `a_settled_instance_takes_no_new_entry`,
  `replay_is_refused_while_a_co_op_run_has_revives_left`,
  `forbidden_restart_is_refused_only_with_the_switch`,
  `a_restart_with_a_member_in_transfer_changes_nothing`,
  `a_won_run_with_a_pass_jump_moves_on_to_the_jump_dungeon`,
  `a_failed_run_with_a_pass_jump_returns_to_the_entrance`,
  `a_client_quit_after_a_win_moves_on_to_the_jump_dungeon`,
  `a_multi_player_row_with_a_pass_jump_returns_to_the_entrance`,
  `a_jump_without_an_entry_point_keeps_the_first_return_point`,
  `a_refused_jump_keeps_the_player_on_the_old_instance`;
  `enter_puts_the_dungeon_type_on_the_scene` waits on 047's `SceneDungeonType`.
- `def.rs`: `special_replay_dungeons_are_tower_mist_trial_and_duel_heart`.
- `settle.rs`: `settle_emits_dungeon_settled_before_raising_the_lua_event`,
  `settled_players_keep_entry_order`, `element_counts_come_from_the_team`.
- `revive.rs`: `revive_is_refused_inside_the_interval`, `revive_is_refused_when_none_are_left`,
  `everyone_dead_without_revives_leaves_the_dungeon_running`,
  `revive_restores_the_hurt_revive_percent_at_the_newest_way_point`,
  `a_trial_avatar_dungeon_revives_at_full_hp`,
  `the_die_notify_and_option_count_the_revives_used_and_wait_the_const_time`,
  `a_repeated_all_dead_report_is_ignored`, `revive_is_refused_once_the_team_lives_again`,
  `a_refused_transfer_spends_no_revive`, `giving_up_fails_the_dungeon_and_quits`.
- `candidate.rs`: `two_players_get_two_slots_each`, `three_players_give_the_leader_two_slots`,
  `only_the_host_in_mp_can_create_a_team`, `a_chess_dungeon_limits_the_team_to_two`,
  `an_invite_to_a_full_team_is_refused`, `an_expired_invite_reply_is_a_timeout`,
  `the_leader_leaving_dismisses_the_team`, `entering_needs_every_member_ready`,
  `an_avatar_chosen_twice_blocks_entry`, `a_member_below_the_level_limit_blocks_entry`,
  `entering_takes_every_member_leader_first`,
  `a_member_gone_from_the_world_is_left_out_of_the_entry`,
  `the_leader_entering_another_dungeon_leaves_the_team_behind`,
  `a_member_leaving_the_lone_leader_behind_dismisses_the_team`,
  `a_disconnected_leader_dismisses_the_team_as_a_disconnect`,
  `a_member_leaving_the_world_from_a_pair_dismisses_the_team`,
  `a_member_leaving_the_world_leaves_a_team_of_three_standing`,
  `a_kick_sends_the_team_info_before_the_leave_notify`,
  `a_successful_invite_emits_candidate_team_started`,
  `a_refused_invite_emits_no_candidate_team_started`,
  `accepting_away_from_the_entrance_moves_the_guest_there_after_the_team_info`,
  `accepting_within_the_distance_of_the_entrance_moves_nobody`,
  `chosen_avatars_keep_each_members_filled_slots_that_still_exist`,
  `a_running_gallery_in_the_scene_refuses_the_create`,
  `an_activity_kind_create_answers_the_activity_refusal`,
  `a_dungeon_of_no_activity_kind_skips_the_activity_check`,
  `an_invitee_refused_by_the_activity_check_gets_no_invite`,
  `a_refused_hachi_invitee_is_listed_invalid`. The seam's team lock and the hook registrations
  are wiring, checked in game.
- `statue.rs`: `a_statue_cannot_be_claimed_before_success`,
  `a_statue_cannot_be_claimed_twice_by_one_player`,
  `condensed_resin_is_refused_when_the_base_cost_is_not_twenty`.
- `tower.rs`: `a_live_left_time_reads_the_lower_index_first`,
  `a_live_left_time_falls_back_to_the_upper_index_then_counts_as_met`,
  `a_settle_left_time_reads_only_the_lower_index`, `a_gadget_at_exactly_the_percent_still_meets_it`,
  `never_is_never_met`, `rows_read_their_arguments_by_cond_kind`,
  `a_level_group_monster_spawns_at_its_script_level_plus_the_monster_level`,
  `the_arrival_replaces_the_team_buffs_with_the_runs`, `the_team_buffs_go_at_the_settle`,
  `entering_the_next_level_clears_the_team_buffs`,
  `a_buff_picked_before_the_arrival_is_put_on_at_it`,
  `an_immediate_pick_after_the_arrival_goes_on_only_once`,
  `an_immediate_pick_before_the_arrival_goes_on_at_it_once`,
  `a_transfer_after_the_settle_puts_nothing_back`,
  `the_arrival_sends_every_condition_then_the_tick_only_changes`,
  `the_notify_numbers_conditions_from_one`,
  `the_next_level_keeps_the_spire_return_point_and_cancels_the_old_run`,
  `a_retry_in_the_same_scene_enters_a_fresh_dungeon_scene`,
  `a_retry_of_a_running_level_settles_the_old_one_as_a_cancel`,
  `a_refused_entry_tells_070_and_leaves_the_old_run_running`,
  `an_entry_during_the_transfer_names_the_level_on_the_way`,
  `a_refused_retry_leaves_the_old_level_running_in_its_scene`,
  `surrender_settles_the_level_as_a_cancel`, `surrender_off_a_tower_level_is_refused`,
  `a_finished_challenge_freezes_its_left_time_for_the_settle`, `outcome_is_none_off_a_tower_level`,
  `a_damaging_hit_on_the_runs_avatar_marks_the_run_hurt`,
  `a_hurt_gadget_is_kept_and_a_retry_starts_clean`,
  `outcome_carries_the_hurt_marks_and_the_fight_statistic`,
  `set_up_team_restarts_the_speed_check`.
- world-combat `statistic.rs`: `only_avatar_and_monster_hits_count`,
  `the_highest_hit_takes_a_bigger_hit_truncated`,
  `the_burst_and_the_second_skill_count_and_the_normal_attack_does_not`,
  `hits_in_a_counting_scene_reach_the_statistic`, `a_monster_killed_by_an_avatar_counts_a_kill`.
- 032 `seam/tower.rs`: `the_level_fight_truncates_the_damage_taken_per_avatar`.
- `persistent.rs`: `persistent_state_round_trips_through_its_entry`,
  `a_guest_keeps_persistent_dungeons_dormant` (scope check),
  `a_persistent_subtype_scene_makes_a_persistent_dungeon`,
  `a_dead_group_stays_dead_across_a_persistent_reentry`.

In-game checks live in `docs/CATALOGUE.md` (8, the DUN features) under the feature each proves:

- `enter.rs`: DUN-23, DUN-25, DUN-27, DUN-28.
- `settle.rs`: DUN-30, DUN-39.
- `statue.rs`: DUN-42; the weekly boss chest is DUN-44 (newer bosses blocked there on server
  data) with ACC-205's discount.
- `revive.rs`: DUN-34.
- `candidate.rs`: DUN-45, DUN-46, DUN-47, DUN-48.
- `persistent.rs`: DUN-51.
- `tower.rs`: DUN-61, DUN-64, DUN-68 (with 070).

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
- [x] `statue.rs` plan and apply (official `StatueComp`); 032's `interact.rs` takes the statue
  path ahead of 048's interact plan.
- [x] `persistent.rs` entries and round-trip tests.
- [x] `tower.rs` star logic tests, then `enter_level`, `surrender`, `add_buff` and `outcome`.
- [x] `tower.rs`: `count_time` and `set_up_team` (the team change of a mirror level, with
  `TowerMiddleLevelChangeTeamNotify`); `instance.rs`: `transaction`, `team`, `reset_ban`;
  `points.rs`: `activate_check_point`; `EnterPlan.arrival`.
- [x] `tower.rs`: mirror avatars (official `MirrorAvatar`, built as 070 state), the rest of
  `forceSetUpTowerTeam` (skill ban and move speed reset; no climate meter to reset), the hurt
  marks, and tower fight statistics (world-combat's `statistic.rs`).
- [x] `combat_end.rs`: the combat end list, then its ends from `forceSetUpTowerTeam`
  (`COMBAT_END_TOWER_HALF_LEVEL_END`), the tower settle and the dungeon settle.
- [x] Tell 070 about `surrender`, `TowerEnterFailed` and `tower::outcome`, and 032 about the
  statue check on `GadgetType::RewardStatue` and the `EnterTowerLevel` mapping.
- [x] `candidate.rs`: `slot_count` and flow tests, then `CandidateTeam` and its eight handlers;
  the leader's entry check (`team_players`, called by 032's `dungeon.rs`) and the member-leave
  hooks on `LeftScene` of a world scene, `PlayerPhase::Leaving`, the game's leave on a disconnect
  (`on_disconnect`) and 043's `AvatarDied` for the current avatar.
- [x] `persistent.rs`: snapshot a live persistent instance into the owner's entry before each
  periodic or crash-time save (official `PlayerSceneComp::toBin`). Built as `snapshot_live`,
  called by the game's `save::before_save` (`src/open-shen-game/src/save/mod.rs`, `cadence.rs`).
- [x] `candidate.rs`: the chosen avatars as each member's dungeon team (`chosen_avatars`, the
  seam's quest team lock, dropped without a preset sync on `DungeonLeft`), the move to the
  entrance on accept (`TransferReason::DungeonInviteAccept`); 032 routes `CandidateTeamStarted`
  to 071.
- [x] `candidate.rs`: the activity and gallery checks (`CandidateChecks`, 051's
  `any_running`, 062's `check_enter_activity_dungeon` through the seam); the Theatre
  Mechanicus invite check is not built.
- [x] `enter.rs`: insert 047's `SceneDungeonType` once 047 defines it.
- [x] `entry.rs`: `dungeons_at` and `recommend` for 032's `DungeonEntryInfoReq`, with a 7.2 pack
  test.
- [x] `entry.rs`: the `dungeonRandomList` daily domains from `DailyDungeonConfigData` by weekday,
  with fixture and 7.2 pack tests.
- [x] `entry.rs`: `daily_entrances` for 032's `GetDailyDungeonEntryInfoReq`, with fixture and
  7.2 pack tests.
- [x] `entry.rs`: official's quest dungeons (after 058 exposes unfinished quests with their
  `QUEST_CONTENT_ENTER_DUNGEON` point) and `dungeonRosterList` (`DungeonRosterConfigData`),
  and `dungeon_exists`'s roster leg (official `getDungeonRosterSet`).
- [x] `entry.rs`: the explore state (`unexplorable`, `newly_explorable` over the held set),
  player-core's held entrances and the seam's login hold and `DungeonEntryToBeExploreNotify`.
- [x] `entry.rs`: the to-be-explored set, the interacted set, the three `GetScenePointRsp`
  explore lists, `InteractDailyDungeonInfoNotify` and `GetDungeonEntryExploreConditionReq`.
- [x] `entry.rs`: the `prevDungeonId` gate (`Progress`), on the panel's `dungeonIds` part and the
  handbook recommendation's random and `dungeonIds` parts; the values wait on
  `079#dungeon-previous-difficulty-gates`.
- [x] Enter path: official `checkDungeonExists` on `PlayerEnterDungeonReq`; the dungeon must be
  a quest dungeon of the point, in its `dungeonIds`, in the day's random list or in its roster
  set. Planned as a fresh `dungeons_at` at entry (differs from official's stored list only across
  the daily reset). Built as `entry.rs` `dungeon_exists`, called by 032's `dungeon.rs`, roster
  leg included.
- [x] `INDEX.md` with the in-game items; full gate.
- [x] `statue.rs`: condensed resin rolls the statue drop three times, the 7.2 client's promise.
- [x] `statue.rs`: the Fragile, Transient Resin and Primogem claims; the seam's auto pick notify.
- [x] `restart.rs`: the co-op restart invite, its reply and result.
- [x] `enter.rs`: a quit from a dungeon scene with no run.
- [x] `DungeonRestartReq`'s 7.2 cmd id, unknown to the maintainer-supplied 7.2 version dump's
  names: 7857, empty, mapped in the protocol's v72.
- [x] `data.rs`: `DungeonDataNotify` at the scene init, the start, a foggy maze kill and a relax;
  `DungeonReviseLevelNotify` on each arrival; `relax_time` and 032's `ItemUsed` route for
  `ITEM_USE_ADD_DUNGEON_COND_TIME`; the tower level config ids through `TowerLevelPlan`.
- [x] `revive.rs`: `isBanDieOptionReviveAfterSettle` refuses the revive after the settle.
- [x] `settle.rs`: settle a `Created` instance too (official settles any unsettled instance), so a
  script `CauseDungeonSuccess` or `CauseDungeonFail` before the first arrival takes effect; 053's
  `cause_dungeon_success_and_fail_leave_a_created_instance_unsettled` flips with it (now
  `cause_dungeon_success_settles_a_created_instance_once` in the script crate's `dungeon.rs`).

## Open questions

- Should a challengeless timed dungeon (7.2's test dungeons 1005, 3001 and 4012) start a
  server-made challenge so the 7.2 client draws its countdown? Official 3.4 sends only
  `DungeonDataNotify` key 1, which the 7.2 client no longer draws, and which challenge id (its
  type, time param and banner text) would stand in for it is not recovered (11-26 23:58 entry).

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
    the return location is written on the `DungeonEnter` `TransferFinished`, for the world owner
    only (`save_return_point`).
  - 043 has no `AllAvatarsDead`; the seam's all-dead branch of `AvatarDieAnimationEndReq` calls
    `revive_by_slip` for a revivable team, else `on_all_dead` with `LastDeath`.
  - 047 has no `finish_scene_challenges`, `FinishReason::DungeonSettled`, `SceneDungeonType` or
    `challenge_timing`: settle step 3 is skipped and the `SceneDungeonType` task stays open.
  - 049 has no `SpawnLevelOverride`; nothing is inserted for it.
  - The protocol has no `SettleShowType`: `def.rs` keeps its own `SettleShow`, whose `code` is
    the notify's `settle_show` key.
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
- [11-19-2026] (21:37:48) Review fixes on slice A; official 3.4 over this plan where they differ,
  the Design above corrected in place:
  - `reset` and `create` call 046's new `reset_instance_groups`: a restart no longer reloads the
    run's saved state for groups near the players, and the scene's dead groups recover. Dynamic
    group registrations stay (quest-held; official re-applies them to a new scene). This replaces
    the earlier pick of unloading as `Replaced` and wiping the seeds from a queued event.
  - Quitting or logging out of a running lone instance settles `Cancel`; only the die prompt's
    give up (`QuitReason::DieOption`) settles `Fail(Quit)`. The all-dead team no longer settles
    `Fail(AllDead)`. `settle` emits `DungeonSettled` before `EVENT_DUNGEON_SETTLE`.
  - The die notify and `DungeonDieOptionRsp` carry the revives used; the notify's wait is
    `CONST_VALUE_DUNGEON_REVIVE_WAIT_TIME`. A repeated all-dead report is ignored; a revive needs
    the whole team dead and a free transfer before it spends anything.
  - `check_enter` follows official `enterDungeon` (owner only, plot and dreamland by type,
    `isCanMulEnter` for a team, no entry into a settled or closing run); an arrival into a
    closing run is quit. Replay refuses special replay types and a multi-player run with revives
    left (1115, new `DUNGEON_REPLAY_HAS_REVIVE_COUNT`); a restart checks every member's transfer
    first. Agent: `multi_player` on `DungeonScene` (a plan of more than one player) stands for
    official `isMpDungeonMode` until the candidate team sets the allowed count.
  - Stricter than official, off by default in `[game.dungeon]` (`DungeonConfig`):
    `single_only_in_co_op`, `forbid_restart` and `refuse_unfinished_entry`.
  - The seam executes player-core's `EnterDungeon` intent through `enter` (nothing pushes it yet).
  - Left as is: a logout settles from 039's despawning hook after 046's hook has dropped the
    groups, so its `EVENT_DUNGEON_SETTLE` reaches no group (a client quit's does); 046 queues the
    event, so ordering the hooks would not change it.
  - Not built, owned by 053's binding stage: `CauseDungeonSuccess` and `CauseDungeonFail` in
    `open-shen-script-world-dungeon` (official: -1 outside a dungeon scene, 0 otherwise, `settle`
    with success or fail unless already settled). Until then the 1,204 rows without pass
    conditions settle only by give up or quit.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#server-group-block-and-scene-lua`, `079#common-lua-module-bodies`, `079#drop-trees`,
  `079#boss-and-blossom-chests`.
- [11-19-2026] (22:20:52) Second review fixes on slice A: a player joining a running instance
  again starts with `dead_since` cleared (`used` kept, the pool is shared), so a later team wipe
  sends the die prompt again; `multi_player` counts the players the creating `enter` actually
  joined, not the plan. 046 now lists `reset_instance_groups`. Tests
  `a_player_who_gave_up_and_came_back_gets_the_die_prompt_again` and
  `a_run_only_one_player_joined_is_single_player`, each seen failing first.
- [11-21-2026] (00:46:17) Slice B in part: `statue.rs` follows official `StatueComp` over the plan: the claim
  needs the statue gadget's state 401 (`GADGET_STATUE_NOT_ACTIVE`), not `Settled(Success)`;
  claims sit on the gadget (`StatueClaims`); condensed resin pays one
  `CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT` item for two rolls, only where the cost is
  exactly 20 original resin (`INVALID_REPLACE_RESIN_COUNT`); the weekly boss discount never
  prices a statue (only official `BossChestComp`, 048 M3). `persistent.rs` as planned, its
  despawning hook ahead of world-group's, which drops a dungeon's groups unsaved. `enter`
  inserts `SceneDungeonType`. `candidate.rs` follows official `DungeonCandidateTeam`: a
  resource, not a root component; member state is official's idle, changing or ready; an
  invite's error is the last refused invitee's, `invalid_player_uids` stays empty (official fills
  it only for an activity dungeon); the entry checks run level, dungeon, leader, ready, repeat
  avatar. Six of the eight requests have no 7.2 cmd id (invite, reply, kick, leave, change avatar,
  set changing avatar): built on base messages, unreachable from the 7.2 client until recovered.
- [11-21-2026] (02:01:25) Review fixes on slice B: a persistent dungeon saves the owner's dead
  groups of its scene (`dead_groups = 5`) and puts them back after `create` clears them. The
  candidate team leaves a member on disconnect (`TPLR_DISCONNECT`, or `TPDR_DISCONNECT` for the
  leader, from the game's reconnect hold) and on leaving the world from any scene, which the
  earlier progress text claimed but did not build; `team_players` skips members gone from the
  world; the leave notify now follows the info notify, as official. Stand-in for the 7.2 leave
  request (Design above): a leave that leaves only the leader dismisses the team, and the leader's
  entry into another dungeon goes alone. The seam refuses a guest's entry with `MP_IN_MP_MODE`
  before the team checks. A logout inside a persistent dungeon is saved: the `Leaving` hooks leave
  the scene and despawn it before `extract_player` snapshots. Periodic and crash-time saves still
  hold the state of the last teardown; the seam has no pre-save hook, so that stays an open task.
- [11-21-2026] (02:25:57) Second review fixes: the seam's lone `check_enter` keeps official's
  plot-in-MP before `MP_IN_MP_MODE` for a guest; the game calls `on_disconnect` on every
  disconnect, so a zero reconnect grace still sends the disconnect reasons; a three-player test
  covers the normal member leave.
- [11-21-2026] (03:05:43) `entry.rs` built: `dungeons_at` (the entrance point's `dungeonIds` with a row; 017's
  `ScenePoint` now reads `dungeonIds`) and `recommend` (official
  `getLevelDungeonRecommendDungeonId`), unit tests on fixture points and `tests/pack.rs` on the
  7.2 pack (scene 3 point 42 lists 5008 to 5012). No `prevDungeonId` filter: the column is
  server-only (see the review fixes below). Quest, random and roster dungeons stay an open task.
- [11-21-2026] (03:45:28) Review fixes on `entry.rs`: `dungeons_at` takes the weekday and lists a
  daily domain's `DailyDungeonConfigData` dungeons after the `dungeonIds` part, as official
  `checkRandomDungeonRefresh` (7.2's Saturday is `CHGDPBMNDEF`, recovered by shape from the
  client table). `prevDungeonId` is a server-only column, not an absent one: the filter waits on
  `079#dungeon-previous-difficulty-gates`. The daily domain restart check in the index no longer
  waits on an empty entry panel.
- [11-21-2026] (04:10:00) On `feat/game-dungeon-entry-info`: the `prevDungeonId` note names the
  candidate `DGINDCCGHIM` and 079's entry is unknown until settled; the stored random record's
  enter-time read is named and the `checkDungeonExists` enter check is an open task.
- [11-21-2026] (03:58:52) Open task from 053's dungeon binding review: `settle` should accept a
  `Created` instance, as official does for a script settle before the first arrival.
- [11-21-2026] (05:24:03) On `feat/game-daily-dungeon-entry`: `entry.rs` gains
  `daily_entrances` for 032's `GetDailyDungeonEntryInfoReq` (official
  `onGetDailyDungeonEntryInfoReq`), with fixture tests and a 7.2 pack test (16 daily entrances,
  point 131 recommends 5256 at level 40 on Monday). Agent picks: the 7.2 `isDailyRefresh` rows
  stand in for official's `isShowInAdvHandbook`, which 017 does not read; config id order; a
  refresh failure ends the random part as in `dungeons_at`.
- [11-21-2026] (05:40:18) Review fixes on `feat/game-daily-dungeon-entry`: `daily_entrances`
  walks official's `isShowInAdvHandbook` rows (017 reads the column), so the artifact domains and
  weekly boss entrances list too; the 7.2 pack test counts 51. The 7.2 `isDailyRefresh` stand-in
  pick is withdrawn.
- [11-21-2026] (03:21:29) Tower slice: `tower.rs` built from official 3.4 `PlayerTowerComp`
  (see the Tower runtime section). Corrections to the earlier design: each 7.2 tower level is its
  own dungeon and scene, so the next level and a retry are a new `enter_level` from inside the
  old one, which keeps the spire `ReturnPoint` and settles the old level as a cancel; the monster
  level is added through 049's `SceneReviseLevel`, not set; a surrender settles `Cancel`, not
  `Fail(Quit)`; the stars reach 070 through `tower::outcome`, not a `SettleResult.tower` field.
  Not built: mirror levels, `TowerCountTimeStatus` and tower fight statistics.
- [11-21-2026] (03:25:22) In-game fix (coordinator, 7.2 client): daily domain 5008 spawned its
  monsters at Lv. 1. `create` now puts 049's `SceneReviseLevel` with the row's `levelRevise` on
  every dungeon scene, as official `DungeonScene`, so 5008's script level 1 monsters spawn at 47;
  a tower level overrides it with its `monsterLevel`.
- [11-21-2026] (04:12:34) Tower review fixes, from official 3.4 `PlayerTowerComp`: 043's new
  `del_all_buffs` clears the team on a level's entry, on each arrival before the run's buffs go on
  again, and at settle, so a blessing no longer outlives the Abyss; `TowerEnterFailed` names the
  attempt still live and an entry during a transfer is refused `IN_TRANSFER`; `add_buff` keeps a
  pick made on the way for the arrival; a same-scene retry of a running level settles the old one
  `Cancel`, and one refused after the scene reset cancels it; `outcome` and the settle hook skip a
  scene no longer `Settled`. Plan text: fight statistics marked not built, the tower test list
  replaced with the built tests, the floor override worded as chamber 1's `monsterLevel` + 1.
- [11-21-2026] (04:46:56) Second tower review fixes, official 3.4: `add_buff` takes `lasting`,
  and an immediate pick goes on once instead of at every arrival; an arrival after the settle
  leaves the buffs and the star timer alone; an entry during a transfer is refused `FAIL`, not
  `IN_TRANSFER`.
- [11-21-2026] (21:01:49) Quest dungeons at an entrance (in-game blocker: Amber's door, scene 3
  point 20, listed only 4010 while quest 30602 waited on `QUEST_CONTENT_ENTER_DUNGEON` 1001 at
  that point). Design, from official 3.4 `getDungeonEntryPointInfo`,
  `getPlayerEnterDungeonQuestInfo` and `QuestExcelConfigMgr::rewriteEntryPointEnterDungeon`:
  - `entry::quest_dungeons(data, scene_id, point_id) -> BTreeMap<DungeonId, Vec<QuestId>>`:
    every sub quest's `ENTER_DUNGEON` finish content with `params[0]` the dungeon, `params[1]`
    the point and `param_str` the scene (empty is 0, any scene); a non-zero point only, an
    unparsable scene skipped, as official's load drops it.
  - `entry::entrance_list(data, scene_id, point_id, week_day, player_level, started) ->
    Option<EntranceList { dungeons, recommend }>`: None off an entrance (`dungeons_at`). The
    dungeons whose first quest `started` (the owner's start time of an unfinished quest) names
    come first, by start time then dungeon id (official's map into a multimap), and the first is
    recommended; then `dungeons_at`'s list without them, which `recommend` reads only when no
    quest dungeon is live. Quest dungeons skip the row check, as official.
  - The seam's `DungeonEntryInfoReq` passes the world owner's `QuestBook`. The plan's earlier
    "first by accept time" is official's `getStartTime`. Still not built: `prevDungeonId`, the
    roster set, and official `checkDungeonExists` at `PlayerEnterDungeonReq` (ours checks no
    point at all, so a listed quest dungeon enters as before).
  - Tests: `entrance_list` on fixture quests (a live quest's dungeon first and recommended, by
    start time, a finished or unaccepted quest lists nothing, the point's own list deduplicated,
    a quest at another scene's point or any scene); `quest_dungeons` on the scene parse;
    `tests/pack.rs`: 7.2's scene 3 point 20 maps 1001 to 30602. The listing is an in-game check.
- [11-21-2026] (21:27:31) Quest dungeon review fixes. Correction to the note above: official 3.4
  `rewriteEntryPointEnterDungeon` fails the whole quest config load on an unparsable scene;
  skipping that content is ours. `quest_dungeons` now also requires a non-zero point, so a
  pointless content lists nowhere. The "finished or unaccepted quest lists nothing" rule is the
  seam's `live_start` (only an `Unfinished` quest, by start time), tested there; the
  `entrance_list` tests take a fixture `started`. The point 42 and 131 in-game checks are
  unticked, as their handler now goes through `entrance_list`.
- [11-21-2026] (21:58:07) On `feat/script-dungeon-tower-bindings`, for 053's last seven dungeon
  names, all official 3.4: `DungeonScene` gains `transaction` (`createTransaction` at create, kept
  by a reset), the entry `team` (`team_uid_set_`), `reset_ban` (`is_reset_ban_`) and `TowerTime`;
  `EnterPlan.arrival` reaches `TransferDest::Dungeon.at`; `activate_check_point` is the
  scene-keyed activation (a known point made newest, as official's new stamp; way points held
  back after a reset until an arrival); `tower::count_time` and `tower::set_up_team` with
  `TowerTeamSetUp` for 032 and the immediate pick put on again once the later team is on the
  field. Pick (agent): the re-add waits for `SceneTeamChanged` because 043's team buffs attach to
  the field at add time. Not built: mirror avatars and the rest of `forceSetUpTowerTeam`; the
  `TowerCountTimeStatus` notify (no 7.2 level has a finish time condition). 16 tests seen failing
  on `todo!()` first. Not run in-game.
- [11-21-2026] (22:35:18) Review fixes on `feat/script-dungeon-tower-bindings`, official 3.4:
  `reset_ban` now refuses a client `DungeonWayPointActivateReq` too (`FAIL`), as official
  `activateWayPoint` checks it for both callers; test
  `a_client_way_point_after_a_reset_waits_for_an_arrival`. `set_up_team` no longer moves the
  player: 032 calls `field_team` (the born point) once it locked the next team, else
  `keep_team`, which leaves the player where the client has them and puts the armed immediate
  pick on at once; test `a_kept_team_stays_put_and_takes_the_immediate_pick_at_once`. Both seen
  failing first. Not run in-game.
- [11-22-2026] (11:18:08) From 051's review fixes on `feat/script-tower-defense-bindings`:
  `PassCond::EndMultistagePlay` carries the row's group, play index and force success, and
  `PassInput::MultistageEnded` the group, play index and success, as official
  `DungeonCondEndMultistagePlay`; `apply_input` is public, fed by 051's mechanicus play end.
  Tests `an_end_multistage_play_condition_needs_its_group_and_play_index` and
  `a_pass_row_reads_the_end_multistage_play_params`, seen failing first.
- [11-22-2026] (11:14:15) Task box sync with main, nothing ticked: the `entry.rs` quest dungeon and
  roster task stays open. Quest dungeons are built (`crates/open-shen-world-dungeon/src/entry.rs`
  `quest_dungeons`), but no scene point reads `dungeonRosterList` and `entrance_list` never calls
  player-core's `roster_dungeons` (`crates/open-shen-player-core/src/dungeon_records/roster.rs`), so
  a roster point lists no roster dungeons. Docs only.
- [11-22-2026] (13:03:23) On `fix/game-dungeon-quest-pass`, the quest route into `pass_input`,
  official 3.4 `PlayerQuestComp::triggerQuestFinishEvent`: each finished sub quest (not a failed
  one, not a parent) reaches the scene of the finishing player's current avatar, so only that
  player's own dungeon hears it. 032's `dungeon.rs` routes player-quest's `QuestStateChanged`
  with `Finished` to `pass_input(world, player, PassInput::QuestFinished(quest))`; outside a
  dungeon it feeds nothing. Every other condition kind already has a production input.
- [11-22-2026] (11:23:03) On `fix/world-dungeon-check-exists`: official `checkDungeonExists`
  built as `entry::dungeon_exists` (a live quest's dungeon at the point, else `dungeons_at`'s
  list with the weekday), run by the seam's `PlayerEnterDungeonReq` before
  `dungeon_records::check_enter` on the requester's scene and own quests; refused
  `NOT_FOUND_CONFIG`, no scene `FAIL`. No roster leg: no scene point reads `dungeonRosterList`
  yet, so the one 7.2 roster point (scene 3 point 271) lists and admits nothing, while official
  lists roster 1's weekly pool there (dungeons 110-125, empty only in pools 4-6). Tests in
  `entry.rs` and `tests/pack.rs`, seen failing first. Seam 101's quest domain check is unticked,
  as its entry now runs the new check. Not run in-game.
- [11-22-2026] (16:00:30) Review fixes on `fix/world-dungeon-check-exists`: the seam answers a
  request without a `ScenePresence` with `NOT_IN_SELF_SCENE` and a dungeon without a row with
  `FAIL` before `dungeon_exists`, as official `onPlayerEnterDungeonReq`; the roster point claim is
  corrected and the roster task names `dungeon_exists`'s roster leg; the seam's in-game check
  states adventure rank 25. Tests `an_entry_from_no_scene_is_not_in_self_scene` and
  `an_entry_to_a_dungeon_without_a_row_fails_before_the_existence_check`, seen failing first.
- [11-22-2026] (11:58:40) On `fix/world-dungeon-settle-created`: `settle` takes a `Created`
  instance as well as a `Running` one (official `CauseDungeonSuccess` and `CauseDungeonFail`
  check only that the scene has no result), so a script settle before the first arrival
  settles with a zero use time, and that arrival starts nothing. Test
  `a_created_instance_settles_and_its_first_arrival_does_not_start_it`, seen failing first; 053's
  test flips to `cause_dungeon_success_settles_a_created_instance_once`. A tower level still
  `Created` when left or retried now settles as a cancel too. Not run in-game.
- [11-22-2026] (12:07:15) On `feat/world-dungeon-persistent-presave`: `persistent::snapshot_live`
  stores each live persistent instance into the world owner's entry before a save of the owner,
  only on a change; the despawning hook shares its store. The game's `save::before_save` runs it
  in `save_now` and in the cadence check before the dirty test. Tests
  `a_live_persistent_dungeon_reaches_the_owners_save_before_it_closes`,
  `a_guests_save_leaves_the_owners_entry_alone` and
  `an_unchanged_live_dungeon_leaves_the_owner_clean_after_a_save`, seen failing first. Not run
  in-game.
- [11-22-2026] (16:06:19) Review fixes on `feat/world-dungeon-persistent-presave`:
  `a_guests_save_leaves_the_owners_entry_alone` also checks the guest holds no entry, seen
  failing with the owner guard removed; the `persistent.rs` box drops its stale pre-save hook
  clause.
- [11-22-2026] (16:17:30) On `fix/world-scene-dungeon-id-on-enter`: `StatueClaims` moved to
  world-gadget, and every `RewardStatue` appear carries `statue_gadget.opened_statue_uid_list`
  from it, empty before any claim; `instance::scene_dungeon_id` answers 041's
  `InfoHooks::dungeon_id` from `DungeonScene`. The statue paragraph above says so. Test
  `scene_gadget_info_lists_who_opened_a_reward_statue_and_none_before_a_claim`. Not run in-game.
- [11-22-2026] (16:42:03) On `fix/proto-v72-match-requests` (009): the six candidate team
  requests have 7.2 ids, so `candidate.rs`'s handlers are reachable from the 7.2 client: invite
  28226, reply 8475, kick 6833, leave 3442, change avatar 5316, set changing avatar 1274.
- [11-22-2026] (18:22:29) On `feat/world-dungeon-pass-jump`, `pass_jump`, official 3.4
  `PlayerDungeonComp::quitToOtherScene`: the jump happens at the quit, not at the pass, for every
  quit reason, only for an `INVOLVE_ONLY_SINGLE` row whose result is success (Design step 7 in
  `settle.rs` corrected in place). `DungeonPhase::Closing` now carries the outcome; `check_enter`
  refuses only a player on an instance's list. Test
  `a_won_run_with_a_pass_jump_moves_on_to_the_jump_dungeon` seen failing on `todo!()` first;
  `a_failed_run_with_a_pass_jump_returns_to_the_entrance` passed before the implementation (it
  guards the outcome check). Fixes archon quest 394's 2001 to 2002 move. Not run in-game.
- [11-22-2026] (19:05:47) Review fixes on `fix/world-dungeon-pass-jump-review`: a refused pass
  jump puts the player back on the old instance's list, so the countdown still moves them on
  (`a_refused_jump_keeps_the_player_on_the_old_instance`, seen failing first). New guards
  `a_client_quit_after_a_win_moves_on_to_the_jump_dungeon`,
  `a_multi_player_row_with_a_pass_jump_returns_to_the_entrance` and
  `a_jump_without_an_entry_point_keeps_the_first_return_point` (seen failing with the
  `ReturnPoint` put back removed). Design step 7 records the skipped `limitLevel` check and that
  `check_enter`'s in-dungeon refusal is stricter than official. Not run in-game.
- [11-22-2026] (19:58:06) Checked on `fix/world-dungeon-plot-entry-visibility` after `unlockmap`
  let a player into Eula's 1116 at scene 3 point 262 out of order: official 3.4
  `onPlayerEnterDungeonReq` refuses only a banned type, then `checkDungeonExists` passes a
  dungeon of the player's running `ENTER_DUNGEON` steps at that point or one the point's
  `dungeonIds` lists, and `PlayerDungeonComp::enterDungeon` checks neither the quest nor the
  point's lock. `seam/dungeon.rs` already does the same, so the enter path is unchanged; the door
  is kept shut by its lock instead (057's `unlock_all` now leaves plot doors out). Not built: a
  stricter check refusing a plot door the player has not unlocked and no running step names,
  which no plan asks for.

- [11-22-2026] (20:31:51) `DungeonPlayerDieReq` handled (official `onDungeonPlayerDieReq`): the 7.2 client sends
  it with `ABYSS` when it falls out of a domain, and unanswered the fall went on forever. Tests:
  abyss kills the field team, another die type fails, a transfer in progress is refused with
  `RETCODE_PLAYER_IS_ENTER_SCENE` (506, added to the retcode list). Still not built: official
  `procAfterAvatarDie`'s `reviveBySlip` for a revivable team (newest way or slip point, else the
  born point), so a void-out shows the die prompt. In-game check added on `handlers.rs`, not run.
- [11-22-2026] (20:38:33) From 058 (`fix/player-quest-rollback`, main 381's rollback on quit):
  `PlayerQuitDungeonReq` now follows official `handlePlayerQuitDungeon`. A lone player's running
  run settles as `Cancel`; without `is_quit_immediately` (the 7.2 client leaves it false) the
  request stops there and the existing quit countdown (`quitSettleCountdownTime`) moves the
  player; a settled run, a co-op run and a tower level (official `is_temp_leave_tower`) leave at
  once. `quit_request` with `Departure` in `enter.rs`; `quit` keeps its contract for the
  countdown, the give-up and the logout. Before this the scene change went out ahead of
  `DungeonSettleNotify` and the quest notifies its settle caused. Tests are named in 058's entry.
- [11-22-2026] (21:24:10) Risk on the quit countdown (review of `fix/player-quest-rollback`): the
  7.2 rows' `quitSettleCountdownTime` is 3 s for dungeon 10 and most tower, fight, activity and
  plot rows, but 30 s for `DUNGEON_DAILY_FIGHT` and `DUNGEON_BOSS` and 999 s for
  `DUNGEON_CHAR_MASTER` and `DUNGEON_MULTI_CHARACTER`. With `is_quit_immediately` false a
  pause-menu quit keeps a lone player inside for that long unless the client asks again; only
  dungeon 10 was seen. In-game check added on `handlers.rs`, not run.
- [11-22-2026] (22:04:30) Review fixes on `fix/world-dungeon-slip-revive` (human report: no death
  in Hidden Tears' void, quest 381 broke on leaving). `revive_by_slip` built (official
  `reviveBySlip`, design above), with the way and slip points' activation seconds; the seam
  calls it for a revivable team instead of the die prompt, so the fall in dungeon 10 no longer
  leads to the prompt's give up and 381's rollback. The die prompt's give up now goes through
  `quit_request` with `is_quit_immediately`. Tests: `slip_revive_point` across both lists with
  the tie, the slip point transfer with `EVENT_DUNGEON_AVATAR_SLIP_DIE` and no prompt or revive,
  the arrival a tenth of max HP down, the born point fallback, and a give up not at once leaving
  on the quit countdown (each seen failing first). In-game check on `handlers.rs` updated, not run.
- [11-22-2026] (23:27:22) On `feat/world-dungeon-roster-entry`, the roster leg of the entrance
  lists (official `getDungeonRosterSet`): 017's `ScenePoint` reads `dungeonRosterList`;
  `dungeons_at` appends the union of its rosters' open pools, ascending and with a row, after the
  random part, and `entrance_list`, `daily_entrances` and `dungeon_exists` take the same `roster`
  closure. The seam's `dungeon_entry.rs` and `dungeon.rs` pass player-core's `roster_dungeons`
  at the wall clock with `DailyRules`, as `started` is passed, so scene 3 point 271 lists,
  recommends and admits roster 1's open pool (110-113 from the 2026-11-30 reset, nothing in
  pools 4-6). The quest and roster task is ticked. Tests in `entry.rs` (seen failing against a
  `todo!()` stub) and `tests/pack.rs` (point 271 with a stand-in roster); two in-game checks on
  the seam index, not run.
- [11-22-2026] (23:36:15) On `feat/world-dungeon-candidate-team-entry`, official 3.4
  `onDungeonCandidateTeamReplyInviteReq` and `getPlayerChooseAvatarMap`: an accepted member
  jumps to the team's entry point (`TransferReason::DungeonInviteAccept`, 55) from another scene
  or from more than `CONST_VALUE_DUNGEON_INVITE_NEED_TRANS_DISTANCE` (10 m) away, queued after
  the info notify, with `is_trans_point` on the Rsp; the design above gains the distance rule
  official has and the plan lacked. `chosen_avatars` feeds the seam, which locks each member on
  its way in to its picks through 057's quest team lock and unlocks it on `DungeonLeft`. Tests
  seen failing on `todo!()` first. The world-dungeon index's `candidate.rs` entry no longer
  claims missing 7.2 ids. Full gate (fmt, workspace clippy, workspace tests) passed. In-game
  checks for the move and the picks added, not run. Not built: the activity and gallery checks
  (062, 051). Stale since 009 mapped the leave request (3442): the lone-leader dismiss and
  `team_players`' other-dungeon entry are stand-ins for a leave request the 7.2 client can now
  send; left as they are.
- [11-23-2026] (03:39:35) On `feat/world-dungeon-tower-fight-stats`, the rest of the `tower.rs` task from official
  3.4 `forceSetUpTowerTeam`, `onDoHurt`, `onGadgetHurt` and `DungeonScene`'s fight statistic:
  `set_up_team` drops the owner's `SpeedSamples`, the seam bans skills after the team change,
  `TowerRun` keeps the hurt mark and the hurt gadgets, and world-combat's new `statistic.rs`
  counts `DungeonFightStatistic` (hits by reason, kills, the depot's skill and burst) on each tower
  level's scene; `TowerOutcome` hands all three to 032. The climate meter has nothing to reset.
  Tests seen failing on `todo!()` and empty stubs first. Not built, new task box: the combat end
  (no combat end list, 7.2 `CombatEndType` values not recovered). Gate: fmt, workspace clippy and
  the touched crates' tests passed. In-game check for the second half's skill ban added, not run.
- [11-23-2026] (05:42:19) M7 exit run fixes (`fix/game-m6-m7-exit-findings`). The first start was
  refused 170: becoming match host sent A the jump in place, which the 7.2 client leaves
  unanswered while its domain panel is open. Official 3.4 `onPlayerEnterDungeonReq` and
  `enterDungeon` never check `isInTransfer`, and `beginEnterScene` replaces an unfinished entry
  with a warning, so `check_enter` now asks 041's `can_transfer_replacing` and `enter_one` uses
  `begin_transfer_replacing`: an entry still unanswered is replaced, one past `Ready` still
  refuses `IN_TRANSFER`. Quit and restart keep `can_transfer`; a won run's pass jump goes through
  `enter`, so it replaces too, as official `quitToOtherScene` (it skips only a timed-out quit
  mid-transfer), and `a_refused_jump_keeps_the_player_on_the_old_instance` now refuses through an
  answered entry. Tests against `todo!()` stubs:
  `an_unanswered_jump_in_place_does_not_hold_off_a_dungeon_entry`,
  `an_answered_jump_in_place_still_holds_off_a_dungeon_entry`. B's panel swap not carried into
  the second team is official: `setPlayerAvatarVec` changes only that team's slots, and a new
  team fills from the current avatar, the scene team and the personal team
  (`getPlayerCandidateAvatar`), so no change; with the first start passing, the swap is fielded
  through `lock_chosen`. In-game check for M7 step 8 added on `enter.rs`, not run.
- [11-23-2026] (08:45:27) Tester finding on `fix/game-tester3-findings`: after a matched domain
  run the guest came back to the host's world with its selected team's first avatars, not the
  co-op party it entered with. `DungeonLeft` ran 057's `unlock`, whose official quest unlock
  syncs the selected team into the co-op team led by its first switchable avatar. Official 3.4
  fields the picks on the dungeon's own `DungeonSceneTeam` (`setCandidateTeamPlayerMap`) and
  leaves the world's scene team alone, so the seam now drops its lock through 057's new
  `unlock_without_sync`. Test seen failing on a `todo!()` stub, then passing:
  `unlocking_without_sync_in_co_op_fields_the_co_op_team_held_before_the_lock`. Gate: fmt,
  workspace clippy, and the player-core, world-dungeon, feature-activity and game (all features)
  tests passed. In-game check on the seam's `dungeon.rs` entry, unticked, not run.
- [11-23-2026] (12:03:30) On `fix/world-dungeon-tester5-findings`, tester 5's findings on main
  2feed1376 against official 3.4. Condensed resin now rolls the statue drop three times (design
  above; test `condensed_resin_pays_one_condensed_resin_for_three_rolls`). No change for the
  rest, each matching official: dungeon 5008's challenge timing out settles nothing in official
  either (its pass row is `FINISH_CHALLENGE` only, `DungeonCondFinishChallenge` ignores a fail,
  and the group's `EVENT_CHALLENGE_FAIL` trigger resets the start device for a retry); the die
  prompt's give up with `is_quit_immediately` settles as failed and leaves at once, as official
  `handlePlayerQuitDungeon` does; a tower level's fail sends the empty end notify official sends
  (`is_success` false, `continue_state` 0). Why the 7.2 client shows no Abyss failure screen is
  open: official also fills `settle_show` (sent since the 12-04 audit below) and
  `strengthen_point_data_map`, the second from server-only base scores and with an unmapped 7.2
  `StrengthenPointData`. In-game checks on
  `settle.rs`, `revive.rs` and `statue.rs` reworded or unticked, not run.
- [11-23-2026] (14:15:39) Client recovery batch 7 (009): the 7.2 client shows the Abyss failure
  screen (its dungeon end dialog) only when `DungeonSettleNotify.strengthen_point_data_map` is not
  empty, the level was not surrendered and a successful `TowerEnterLevelRsp` came before; with an
  empty map a tower failure shows nothing, while a domain failure falls back to a generic dialog.
  Details in 070's progress. Showing it needs `StrengthenPointData`'s two 7.2 fields (1 and 4)
  told apart and the server-only base scores official fills it from; not built.
- [11-23-2026] (16:45:00) `fix/world-home-batch7-follow-ups`, the Abyss failure screen: not
  built. Official `getDungeonStrengthenPointData` fills `strengthen_point_data_map` from the
  dungeon's base scores and the team's strengthen points, and the 7.2 pack has neither (its
  `StrengthenBasePointExcelConfigData` rows carry no scores, the point table is absent):
  `079#dungeon-strengthen-points`. 7.2's `StrengthenPointData` fields 1 and 4 are also still not
  told apart (client recovery, 009). The map stays empty.
- [11-24-2026] (01:30:00) On `fix/feature-achievement-handbook-domains-training`, the blank handbook
  Domains tab: the 7.2 page lists an entry as open only when `DailyDungeonEntryInfo` field 13 is set
  or the row is `isDefaultOpen`, and filed 39 of the 51 entries apart (runtime trace). Field 13 is
  base `is_explorable` (009), set from official `checkDungeonEntryCanBeExplore`: `is_explorable` and
  `DailyEntrance.explorable` as in the design above, over 017's new `cond_comb` and
  `satisfied_cond`. Tests seen failing on a `todo!()` first; the 7.2 pack test lists all 51 as
  explorable at level 10 and 14 (config 1 and the trials) at level 9. The unmapped empty 23788 the
  Domains tab also sends still gets no answer; the trace shows the page's lists filled from the 6912
  answer alone, and 23788's response stays unidentified. In-game checks on the seam's
  `dungeon_entry.rs` stay unticked.
- [11-23-2026] (22:46:43) `fix/game-ingame-r12-fails`: the Domains rows showed "Potential
  Rewards" without icons. Static analysis of the 7.2 client: the row of an explorable entry looks
  up each id of `DailyDungeonEntryInfo` field 1 (`HLLBEDHPFDM`, repeated uint32) as a dungeon and
  merges those dungeons' reward previews into its icons; 3.4 has no such field. `DailyEntrance`
  gains `dungeons`, the point's `dungeons_at` list of the day the recommendation picks from (agent
  pick: official 7.2's exact list is unknown, the `prevDungeonId` filter waits as before), sent as
  base `dungeon_id_list` (6; 7.2 1). Test
  `each_entrance_lists_the_days_dungeons_for_its_reward_previews` written before the code and seen
  failing; the in-game check on the seam's `dungeon_entry.rs` is reworded, unticked.
- [11-24-2026] (03:50:00) `fix/world-dungeon-claim-and-rechallenge`, the domain finish flow.
  Claims: the 7.2 client sends `ResinCostType` 7 (Transient Resin) and 8 (Primogems), refused 830
  before; the dump numbers 6 `FRAGILE`, 7 `TIMING`, 8 `HCOIN`, now in base and v72. Statue and
  blossom chest claims share world-gadget's `stand_in_cost` (design above); agent picks: the
  Primogem price is the day's resin purchase and counts as one, and every stand-in pays three
  rolls only where the cost is 20 original resin, as condensed. The statue claim now answers with
  `GadgetAutoPickDropInfoNotify` (official statue drop reason); whether that is what the 7.2
  reward panel waits for is a runtime question. Restart: the co-op invite (`restart.rs`) maps
  `DungeonRestartInviteReplyReq` (27209, `is_accept` 13) and `DungeonRestartResultNotify.is_add_accept`
  (4) from the 7.2 client, both static and likely; `DungeonRestartReq`'s 7.2 id is not recovered.
  A domain entry refused with 170 left nothing pending: the stray instance came from a GM teleport
  into the dungeon scene, whose quit answered `NotInDungeon`; that quit now leaves. Tests seen
  failing on `todo!()` first. In-game checks on `statue.rs`, `restart.rs`, `enter.rs` and the
  seam's `interact.rs` unticked, not run.
- [11-24-2026] (05:46:09) `fix/world-dungeon-restart-and-claimed`, the L3-17 domain finish.
  Static analysis of the 7.2 client: Continue Challenge sends `DungeonRestartReq` on 7857 with no
  field (its only sender, from the reward panel's button when the run may restart), now mapped in
  the protocol's v72 with a golden test seen failing first. The `DungeonRestartRsp` (9666) handler
  reads only the retcode, and official `onDungeonRestartReq` sets only the retcode, so the reply
  drops `dungeon_id`. The co-op mapping holds: `DungeonRestartInviteNotify` (452) opens the invite
  dialog of the kind whose answer sends 27209 with its one bool at 13, and the 7794 handler reads
  its one bool (field 4). The exit warning after a claim: the client raises it from a flag it sets
  to the last `DungeonSettleNotify.is_success` and clears only on entering a dungeon
  (`PlayerEnterSceneNotify` of type dungeon); no claim packet writes it, and official 3.4's statue
  claim sends nothing beyond the items, so nothing is sent; a runtime trace is requested. Leave
  Domain from the reward panel and the exit icon both send an empty `PlayerQuitDungeonReq` and land
  on the stored return point, as official `quitToOtherScene` does; the beach was scene 3's born
  point, where a GM teleport into the dungeon scene's quit put the player before the next GM
  `dungeon` entry recorded it as the return point. No change there.
- [11-26-2026] (01:18:04) `feat/world-dungeon-data-revise-relax-and-revive`, DUN-89, DUN-90,
  DUN-91 and DUN-94, as the `data.rs` design above and the revive bullet, official 3.4 throughout:
  - `DungeonDataNotify` (29727, mapped) at `SceneInitFinished`, so before `EnterSceneDoneRsp`;
    the end time also at the run's start (agent pick: official's clock starts at the instance's
    creation, ours at the first arrival, whose init comes before it), on each relax, and the kill
    count on each counted foggy maze kill. Its keys follow 3.4's `DungeonDataType`; 7.2 has no
    such enum to check them against (081).
  - `DungeonReviseLevelNotify` (7864) on each arrival; 7.2 maps only `dungeon_id`, logged
    partial in 081, the protocol left as it is.
  - `relax_time` with the item's play type, routed by 032 from `ItemUsed`; 017 reads
    `ITEM_USE_ADD_DUNGEON_COND_TIME`, `monthlyLevelConfigId` and `floorLevelConfigId`; player-core
    uses the maze time items on gain. No server-only data is involved, so no 079 entry.
  - `RETCODE_CUR_DUNGEON_SETTLED` (1126) added to open-shen-types for DUN-94.
  - Tests seen failing on `todo!()` stubs first (world-dungeon, resources, player-core, game).
    In-game checks recorded unticked under DUN-89, DUN-90, DUN-91 and DUN-94, not run; DUN-94's
    is blocked: no 7.2 row with the flag can fail while a die prompt is up without a script.
- [11-26-2026] (03:04:36) L13-3 on `fix/world-dungeon-maze-born-point`, DUN-89 and DUN-91: dungeon
  3001 (scene 30001, the only foggy maze) dropped the team from (-4.706, 0.016, 4.189) into the
  abyss over and over. No server or pack change:
  - The born point is scene 30001's `born_pos`, which official `enterDungeon` takes when the
    entry has no `EnterDungeonOption` pos.
  - The maze floor is the scene's own level, not a gadget: none of the 21 groups has a gadget
    within 40 m of the born point, and group 230001019 (the nearest) holds only an NPC, chests
    and regions.
  - Client recovery: the 7.2 client draws only fog there, shows the open-world "Down" prompt
    instead of the dungeon one and no Leave Domain icon, so it does not treat 30001 as a
    dungeon. Its scene row (comment "test", `scriptData` `LevelTest_CurseMaze`) carries the
    usage enum value `NotUse` (Server, NotUse, Client), and the dungeon row is
    `DUNGEON_STATE_TEST` and in no entrance. Read as: 7.2 ships no level for 30001.
  - The drops already end as official: `reviveBySlip` with the 10 % no-hurt cut each time, the
    die prompt's 10 revives (`reviveMaxCount`), and the 240 s `DUNGEON_COND_IN_TIME` failing
    the run.
  - Both 3001 checks blocked as a prerequisite (a foggy maze the 7.2 client draws); maze time
    items 2026 and 2027 relax only play type 1, so DUN-91 has no other dungeon to run in.
- [11-26-2026] (03:11:51) `fix/world-dungeon-in-time-countdown`, L13-2 (DUN-89): dungeon 4012
  loaded with no countdown. The init's `DungeonDataNotify` was empty and `{1: 488}` came after
  `EnterSceneDoneRsp`, from a run started on the first arrival's `TransferFinished`. Official 3.4
  sets `DungeonCondInTime::start_time_` (scene seconds) when the instance is made and in
  `DungeonCondition::clear` on a reset, and `notifySceneAndHostData` sends each condition's end
  time, then `notifyActivatedWayPoints`, then the data notify, all before `EnterSceneDoneRsp`; no
  other notify (no challenge, no `DungeonShowReminderNotify`) draws a pass rule's countdown. Now:
  - `start` runs in `enter` once the creating requester is moving and at the end of `reset`, and
    sends nothing; `TransferFinished` no longer starts the run or sends the way points.
  - `SceneInitFinished` sends the end time, the way point list, then the data, so a timed
    first arrival's init carries key 1 at the creation second plus the limit. The settle's use
    time counts from the creation too, as official `dungeon_begin_time_`.
  - The 7.2 client's reading of key 1 (a scene second against `SceneTimeNotify`) is assumed from
    3.4; a client trace of its dungeon data handler and countdown init is requested.
  - Tests seen failing first: `a_timed_first_arrival_gets_the_end_time_the_way_points_then_the_data_at_its_init`,
    `a_restart_s_arrival_gets_the_end_time_from_the_reset`,
    `the_entry_starts_the_instance_before_any_arrival`, and the restart, replay and pre-arrival
    settle tests now reading `Running`. In-game checks under DUN-89 unticked, not run.
- [11-26-2026] (03:45:00) CAT-2 (DUN-85, Leave Domain in dungeon 10001 sends nothing) on
  `fix/world-dungeon-quit-countdown-leave`: no server change. The client run of 2026-11-24 saw
  the 7.2 client send only `PlayerSetPauseReq` after the confirm in console-entered
  `DUNGEON_CHAR_MASTER` 10001, while daily 4200 sent `PlayerQuitDungeonReq` with
  `is_quit_immediately` at once, so no request reaches the server. The handler already follows
  official 3.4 `handlePlayerQuitDungeon` (`is_quit_immediately`, then the quit countdown), and
  3.4 has no `DUNGEON_CHAR_MASTER` type. Client recovery: what the 7.2 client's Leave Domain checks
  before sending the request for a char master row (likely the 7.x char master feature's own
  state, which the server never sends). The 999 s check now runs on `DUNGEON_FIGHT` 2182; the
  char master check is blocked on that recovery.
- [11-26-2026] (05:45:00) On `feat/world-scene-open-leftovers`: 039's follow-up done. `enter`
  spawns the dungeon's scene through world-scene's `get_or_spawn_scene`, which reads the kind
  from the scene row, instead of picking `SceneKind::Dungeon` itself. `check_enter` already
  refuses a row that is not `SCENE_DUNGEON`, so nothing else changes (WLD-44).

- [11-26-2026] (05:20:00) L15-4 (DUN-89) on `fix/world-dungeon-countdown-data-notify`: the L13-2
  rerun still drew no countdown in dungeon 4012. No server change; the 7.2 client was read
  statically and both suspects are ruled out. Client recovery, replacing the 03:11:51 assumption:
  - `DungeonDataNotify` keeps `dungeon_data_map` at field 10 as the v72 proto says; 7.2 adds a
    oneof of per-play detail messages (fields 2424 to 17690) that a plain dungeon never needs.
  - The dungeon module's handler walks the map: key 1 goes into a field of its own and raises the
    `DungeonCountDownUpdate` event, key 2 is the kill count, and the lists keys 3 and 5, 6 and 7
    fill are emptied on every notify. A later notify without key 1, empty included, leaves the
    end time alone; only the module's full reset clears it.
  - The main page answers that event, and also checks the stored end time when it sets up its
    view; non-zero, it builds the dungeon countdown widget in level-time mode, sets the deadline
    and ticks it. Level time is the `SceneTimeNotify` clock in seconds, so key 1 is the scene
    second the run ends, as official 3.4; a deadline already behind the clock hides the widget.
  - Our order and values match official `notifySceneAndHostData`, and the burst's
    `SceneTimeNotify` carries the fresh dungeon clock, so the deadline sits about 480 s ahead.
  - Still open: whether the module's reset runs between the init's notify and the page set-up,
    and whether a hotfix patches the handler. Both need the running client: read the module's
    end time and the page's countdown widget once 4012 has loaded. Re-sending key 1 later would
    leave official order on a guess, so it is not built. DUN-89's checks stay unticked, not run.
- [11-26-2026] (06:26:35] on `fix/world-scene-m6-leftovers` (DUN-96): the statue's two unbuilt cost types
  now refuse as official 3.4 does with no reunion and no op activity open: `REUNION_PRIVILEGE`
  `FAIL` before the cost; `OP_ACTIVITY` priced as original resin, then after the seam's cost
  check `statue::op_activity_drop_count` answers `FAIL` or `OP_ACTIVITY_NOT_OPEN` by the new
  resources `OpActivityBonusRow` (`ActivityTables::op_activity_bonuses`, optional file). The
  claims themselves wait on 079's op activity schedules and FUT-13. The op activity and bonus
  row tests were seen failing first, the Reunion one pins the refusal kept; no in-game check, as no client offers either cost without an open bonus or privilege.
- [11-26-2026] (07:30:00) `feat/world-dungeon-entry-explore-state`, DUN-109, official 3.4's
  dungeon entry explore state as the design above (read in full: the login update,
  `checkDungeonEntryCanBeExplore`, `onTriggerDungeonEntryEvent`, `unlockPoint`,
  `isPointCanBeUnlocked`, `isDungeonEntryCanBeUnlocked`, the `GetScenePointRsp` fill,
  `onInteractDailyDungeonInfoNotify` and `onGetDungeonEntryExploreConditionReq`):
  - `newly_explorable` now reads the held set instead of comparing the conditions before and
    after the change, as official does, so only an entrance held since the login reaches the
    notify and the watcher; QST-262's world-dungeon test is replaced by the held-set tests.
  - `DungeonEntryToBeExploreNotify` was already mapped (26153; fields 15, 4 and 6), so no
    protocol change and no golden test.
  - Not built, client recovery (DUN-110): `to_be_explored_set`, the saved interacted set and
    the three `GetScenePointRsp` lists they feed, `InteractDailyDungeonInfoNotify` (possibly the
    unmapped empty 23788 the Domains tab sends; not checked) and
    `GetDungeonEntryExploreConditionReq`.
  - Official's `checkDungeonEntryCanBeExplore` also fails an entrance whose point is no
    `DungeonEntry` of the scene; `is_explorable` keeps leaving that to the point lookups, since
    all 39 explore rows of the 7.2 pack are scene 3 rows naming one of its entrance points.
  - Tests seen failing on `todo!()` stubs first (world-dungeon, player-core). In-game checks
    under DUN-109 unticked, not run. No server-only data, so no 079 entry.
- [11-26-2026] (09:10:55) Client recovery on `fix/proto-v72-recovery-batch-1` (009): the unmapped empty 23788 the Domains tab sends is
  `InteractDailyDungeonInfoNotify`, a notify needing no answer; official 3.4 runs
  `Scene::clientInteractsDailyDungeonInfo` on the owner's main world scene for it. The tab sends
  it as it clears the flag `GetScenePointRsp`'s `not_interact_dungeon_entry_list` (now 10)
  raises. `GetScenePointRsp` also maps `to_be_explore_dungeon_entry_list` 3 and
  `not_explored_dungeon_entry_list` 5, which the client keeps per scene, and
  `GetDungeonEntryExploreConditionReq` is 22287 (`scene_id` 1, `dungeon_entry_config_id` 4,
  `dungeon_entry_scene_point_id` 5), sent from the entrance popup for a not-explored entrance.
  Nothing here fills or handles them yet; the builder of the explore lists takes it from here.
- [11-26-2026] (14:00:00) L15-4 (DUN-89) on `fix/world-dungeon-end-time-in-scene-ms`: the runtime probe
  on dungeon 4012 showed the 7.2 countdown reads its level-time deadline in milliseconds. Key 1 of
  480 was already behind a level clock of about 6600 ms at load, so the page's first tick reset the
  widget. `end_time` now sends the run's scene ms plus the limit in ms, where official 3.4 sends
  seconds; the relax resend follows. The empty second notify is harmless, as the static read said.
- [11-26-2026] (10:20:00) L16-5 (ACC-233) on `fix/world-dungeon-2110-abyss-start`: `dungeon 2110`
  dropped the party into the abyss of scene 50055.
  - Official 3.4 `PlayerDungeonComp::enterDungeon` without an `EnterDungeonOption` goes through
    `jumpToSceneBornPosition`, the scene's virtual `getBornPoint`. `DungeonScene::getBornPoint`
    takes `born_point_list` from the scene script when it has one (index 0, or a turn through
    the list while `isInMpMode`), else `born_pos`. Scene 50055 lists none, so official lands at
    the same (103.6, 10.6, 149). No server divergence for 2110.
  - 2110 is `DUNGEON_STATE_TEST` in 3.4 and 7.2, the only row on scene 50055 (`TestLevel_Dq_Rouge`,
    a roguelike test grid), with no entrance and no quest. Its groups spawn traps, a box and
    operators, no floor. The state alone does not stop a dungeon loading (4012 is test-state and
    draws), so the floor is the 7.2 client's: whether it ships that test level is client
    recovery. Not server data, no 079 entry. ACC-233 now uses released daily domain 4200.
  - Same cause elsewhere: 222 dungeon rows are test-state, 197 of them on scenes no released row
    uses; which of those the 7.2 client draws is unknown without the client.
  - Found on the way and built: we ignored `born_point_list`. 472 dungeon scenes (702 rows) list
    some; 108 differ from `born_pos` by over 5 m and 52 by over 20 m (scene 36105 has born pos 0,
    0, 0 against a first point 15 km off), the same fall into the void. lua's `SceneScript`
    reads `born_points`, the game loads each scene's first into world-scene's `SceneBornPoints`,
    and `resolve` lands a dungeon scene's `Born` and arrival-less `Dungeon` there (DUN-112).
    Rooms and the big world keep `born_pos`, as official. The co-op turn is not built: the
    `isInMpMode` reading of the vtable slot is inferred, and co-op players share the first point.
    `reborn_point_list` is not read either.
  - The `Retcode(170)` 14 s after a `tp`: the client sent `EnterSceneDoneReq` 8 s after the tp
    and `PostEnterSceneReq` 1.6 s after the refusal. 041 refuses a dungeon entry while an entry
    past `Notified` is unfinished; official `enterDungeon` and `beginEnterScene` would replace it
    with a warning. Left as 041 decided; a rerun waits for the loading screen to clear.
- [11-26-2026] (15:32:49) On `feat/world-dungeon-candidate-activity-checks` (DUN-49, DUN-50):
  the candidate team's activity and gallery checks, as designed under "Candidate teams", against
  official 3.4 `onDungeonCandidateTeamCreateReq` and `onDungeonCandidateTeamInviteReq`:
  - `CandidateChecks` holds the hooks: 051 registers `any_running`, the seam 062's
    `check_enter_activity_dungeon`. The create asks both, the invite asks the activity check per
    invitee after the dead check; a refused invitee gets no invite, a refused Hachi invitee is
    listed invalid.
  - Not built: the Theatre Mechanicus invite check, and each activity kind's own state checks
    (062's progress says which).
  - DUN-50: the 7.2 client's `DungeonCandidateTeamInviteNotify` keeps `valid_deadline_time_sec`
    at field 14 (client recovery, static, recorded with the mapping in Open-Shen-Protocol's
    overrides). Its invite handler reads only the uid and the dungeon, so the deadline draws no
    countdown; the server's invite expiry is unchanged.
  - Tests seen failing on `todo!()` first, then passing; in-game checks unticked, not run.
- [11-26-2026] (15:37:45) `feat/world-dungeon-entry-explore-handlers`, DUN-110, the rest of
  official 3.4's explore state on 009's mapping, as the design above (read in full: the login
  walk, `Scene::unlockPoint`, `clientInteractsDailyDungeonInfo`, the `GetScenePointRsp` fill,
  `onInteractDailyDungeonInfoNotify` and `onGetDungeonEntryExploreConditionReq`):
  - Login now also holds the to-be-explored entrances (explorable, still locked); a release
    moves its entrance there and any unlock takes it out. `GetScenePointRsp` lists the three
    sets by config id; `InteractDailyDungeonInfoNotify` saves the to-be-explored ones as seen.
  - `GetDungeonEntryExploreConditionReq` answers its hint only for a held entrance still locked.
    Official leaves an empty `dungeon_entry_cond` on the two refusals after the row is found;
    ours carries none, which the in-game checks do not cover.
  - Tests seen failing on `todo!()` stubs first (world-dungeon, player-core). In-game checks
    under DUN-110 unticked, not run. No server-only data, so no 079 entry.
- [11-26-2026] (18:21:55) Client recovery (`fix/proto-v72-recover-fields-b`): the 7.2 client's `CombatEndType`
  declares `COMBAT_END_TOWER_HALF_LEVEL_END` 1, `COMBAT_END_TOWER_LEVEL_END` 2 and
  `COMBAT_END_DUNGEON_SETTLE` 3 (up to `COMBAT_END_LOLI_BATTLE_STAGE_END` 23);
  `ServerCombatEndNotify`'s list is mapped at 9. The combat end list and `forceSetUpTowerTeam`'s
  combat end are still not built (DUN-65).
- [11-26-2026] (19:32:41) On `feat/feature-widget-build-recovered-fields` (DUN-65): the combat end
  list built as designed under Tower runtime (`combat_end.rs`), with official 3.4's three ends:
  `set_up_team` (half level end, 1), the tower settle (level end, 2) and 032's settle seam (dungeon
  settle, 3, after each player's `DungeonSettleNotify`). The list is runtime only, resent after
  every entry and cleared by the client's removal notify. Tests seen failing against `todo!()`
  stubs first; in-game checks under DUN-65, not run.
- [11-26-2026] (23:30:00) L18-5 (DUN-89) on `fix/world-dungeon-countdown-and-suite-dynamic`: 4012
  sent `{1: 480000}` and the 7.2 label read 7999:53, frozen and undrawn. Client recovery (static,
  7.2), replacing the 14:00 conclusion:
  - In level-time mode the widget's clock is the level clock in ms divided by 1000, and the label
    shows the deadline minus that in minutes and seconds, so key 1 is the level second the run
    ends, as official 3.4. `end_time` sends the scene second plus the limit again; the relax
    resend follows. Tests back on seconds, seen failing on the ms build first.
  - The hiding is the main page's frame tick: unless a second countdown source (a module that
    can also drive the widget's deadline) is active, or a custom countdown (page event 454) runs,
    it resets the dungeon countdown on its first frame (deadline 0, widget hidden, label left at
    its first text). L15-4's reset 66 ms after `set_deadline` returns into that call, and L18-5's
    frozen label is the same reset, so no key 1 value draws on its own.
  - What activates that source in a 7.2 timed dungeon is open client recovery; both 4012 checks
    are blocked on it. The empty second notify stays: official sends it and the handler keeps key 1.
- [11-26-2026] (23:05:39) Client recovery (`fix/proto-v72-ida-queue-blocked-commands`), L18-5: the
  7.2 dungeon page draws its countdown only from the client's challenge module, never from
  `DungeonDataNotify`. Each frame it resets the widget unless the module holds a running
  challenge's time, so key 1's deadline is undone on the next tick, as the probe saw.
  - `DungeonChallengeBeginNotify` (5314: `challenge_index` 3, `father_index` 14, `challenge_id`
    12, `param_list` 15) makes the challenge current and stamps its begin time. A root
    (`father_index` 0 or its own index) first clears the module's countdown.
  - `ChallengeDataNotify` (3386: `challenge_index` 5, `param_index` 7, `value` 10) whose
    `param_index` is the challenge type's time param arms it, and `value` becomes the deadline.
    Time params by type: 2, 4, 5, 9 and 11 use param 2; 3, 7, 8 and 22 use param 1; 13 uses 3;
    6, 10 and 12 have none. The client counts `value` down against its server clock in seconds.
    A challenge whose config hides the time arms the module but draws nothing.
  - The countdown therefore shows once the domain's group starts its challenge (official
    `ActiveChallenge`, sent by world-group's `challenge` module), not when the scene loads.
    Both notifies were already mapped; 3386 is now pinned by a golden test. The rerun has to start
    the domain's challenge and read the gate trace for 5314 then 3386 (DUN-89).
- [11-26-2026] (23:58:00) DUN-89 on `feat/player-core-avatar-element-change`, after the 23:05
  recovery: no server change. Official 3.4 starts no challenge for dungeon 4012's
  `DUNGEON_COND_IN_TIME`: `DungeonCondInTime` only keeps its start second, sends the end time in
  `notifyDungeonData` and settles at the deadline, and neither 4012 group (240013001, 240013002)
  calls `ActiveChallenge`. In the 7.2 pack only test dungeons carry the pass condition (1005, 3001
  and 4012, all `DUNGEON_STATE_TEST`), and no group of theirs starts a challenge; 7.2's own
  domains time their runs with group challenges, which world-group already sends as
  `DungeonChallengeBeginNotify` then `ChallengeDataNotify` on the time param. So the 7.2 client
  draws no countdown for these three however key 1 is sent, and the 4012 and 3001 checks now read
  the gate trace instead of a drawn countdown; L15-4 and L18-5 are closed. Whether to stand a
  server-made challenge in for it is under Open questions.
- [11-27-2026] (13:09:20) DUN-38 on `feat/proto-v72-combat-field-recovery`: 009 recovers 7.2's
  `murderer_entity_id` at 4, and `DungeonPlayerDieNotify` now also names the killer's monster or
  gadget id, as official `setMurdererEntityProtoInfo` does. `DungeonDeath` gains `killer`, which
  the game seam fills from the murderer's `Monster` or `Gadget` (the lookup the world die notify
  already used, now shared). Test `the_die_notify_names_the_murderer_and_its_monster`, seen
  failing on a `todo!()` stub first. DUN-38's in-game check stays unticked.
- [11-27-2026] (14:17:21) L22-1 on `fix/game-gcg-coop-invite-duel-entry`: an accepted co-op
  card game duel invite seated only the host, as each seat's `EnterDungeon` ran the request's
  `MP_IN_MP_MODE` check and refused the guest. Official 3.4 seats each player through
  `createAndEnterGCGDungeon`, a fresh copy per seat entered by the scene-pointer `enterDungeon`
  with no MP check. `EntryLead` (`Owner`, `AnyPlayer`), `check_enter_led` and `enter_led` added
  (design under Entering); the game seam leads a `DUNGEON_GCG` intent entry with `AnyPlayer`, so
  the guest joins the host's copy (one copy per scene here). Tests
  `a_guest_seat_passes_the_own_world_check_only_with_any_player_leading`,
  `a_guest_seat_joins_the_copy_the_host_seat_created`,
  `only_the_duel_table_type_is_a_card_game_dungeon` and the game's
  `only_a_duel_table_entry_seats_a_guest_past_the_owner_check`, each seen failing on a `todo!()`
  stub first. In-game rerun under GCG-44, not run.
- [11-27-2026] (22:08:00) DUN-110 in-game report on `fix/dungeon-handbook-entry-and-born-flow`:
  at Adventure Rank 10 the Weapon Ascension page showed Cecilia Garden (config 2, point 50) as
  Unknown with no row mark. No server change: point 50 was still locked, and official 3.4's
  `onGetDailyDungeonEntryInfoReq` lists only entrances whose point is unlocked, so the answer was
  empty. Client recovery (static read of the 7.2 handbook page): after the answer's rows the page
  adds a bare placeholder row for each Daily entrance of the client's to-be-explored map (point
  to config id, filled from `GetScenePointRsp` field 3 and `DungeonEntryToBeExploreNotify`); that
  row is the Unknown one, and it fills once the entrance unlocks. The new mark is one client flag,
  not a per-row mark: `GetScenePointRsp` field 10 or `DungeonEntryToBeExploreNotify` raises it for
  any entrance but type 17, and the tab clears it with `InteractDailyDungeonInfoNotify`, which
  the run's client sent. The DUN-110 check is reworded to match; still unticked, not run.
- [11-28-2026] (08:02:22) Settles of a scene despawned mid-run, on `fix/game-settle-after-scene-despawn`:
  a teleport or logout despawns a running dungeon at once and `instance::on_scene_despawning`
  settles it as a cancel, but `DungeonSettled` is queued and reaches its subscribers after the
  scene entity is gone. Official 3.4 settles inside `playerLeave` with the scene intact, so every
  settle callback still reads it. Audit of every subscriber: the dungeon seam (records only on a
  success, the notify from the event itself), quest (event only), watcher and trial avatar (a
  success only) and Theater (dungeon row and creator only) lose nothing. Three lost their context:
  Stygian Onslaught (fixed earlier, 083), the mist trial (its level, so the try was not counted)
  and the Spiral Abyss (the run, so no `tower_level_end_notify`, no level combat end, no buff
  removal and the 070 run left in its level). Each keeps what its settle reads at the despawn,
  the ley line pattern copied rather than shared: the two activity seams read different context
  variants and the tower's outcome needs the live scene, so one keeper would need a cleanup event
  and be larger than the copies. The mist trial seam keeps the level id of a running mist trial
  scene in a hook ahead of this crate's; this crate keeps the tower outcome right after the
  despawn's cancel settle, `tower::on_settled` reads it and the seam takes it through
  `tower::settled_outcome`. Tests: a despawned mist trial still counts the try (game), a level
  left by logout still ends its combat, drops its buffs and hands its outcome over once
  (world-dungeon); seen failing first. On a quit by teleport official sends `DungeonSettleNotify`
  result 3 and, for the tower, `tower_level_end_notify` built by `onDungeonSettle` for a cancel;
  the mist trial counts a try and sends nothing of its own (its gallery goes with the scene).
- [11-28-2026] (08:35:10) Despawn settle heard by the groups, on
  `fix/world-dungeon-settle-before-groups-drop`: a teleport or logout's cancel settle raised
  `EVENT_DUNGEON_SETTLE` through 046's queue, after 046's despawning hook had dropped the groups,
  so no group heard it (the slice A "left as is"). Official `DungeonScene::playerLeave` settles
  `DUNGEON_RESULT_CANCEL` before the scene goes, and `broadcastGroupLuaEvent` hands it to each
  group's `handleEvent`. `instance::on_scene_despawning` now settles through `settle_with` with
  046's `raise_now`, and its hook is inserted first, ahead of the persistent save (which now holds
  what the groups did on hearing it) and world-group's drop; the game's mist trial, ley line and
  effigy hooks are inserted later, so they still run first. In this path the Lua side effects come
  before `DungeonSettled`'s subscribers, and a despawn from inside a running Lua call still queues
  the event. A tower outcome kept at the despawn is dropped by `tower::on_settled` when the settle
  reaches no players, since the seam takes it only from a settle it sends. Tests
  `a_dungeon_group_hears_the_cancel_settle_of_a_logout` and
  `a_level_despawned_with_no_players_left_keeps_no_outcome`, seen failing first. No visible
  behaviour change, so no new in-game check.
- [11-28-2026] (09:06:40) Coverage sweep of the 15 open items against main
  (`docs/plan-sweep-077-070-009-072-066-050`). No GAP, so no code changed.
  - BLOCKED, kept open, server data: the `prevDungeonId` filter (079 "Dungeon previous difficulty
    gates"; its candidate column is still unconfirmed).
  - STALE, the 14 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under DUN-23 to DUN-68, where their state lives (most are ticked there; DUN-44's boss
    chest waits on 079 "Boss and blossom chests"; none was run in this task). The list now names
    the catalogue features per file.
- [11-28-2026] (13:03:52) Boss chests in dungeon scenes, on
  `feat/world-dungeon-weekly-boss-chest`, as designed under "Boss chests in dungeon scenes": official
  3.4 shares `BossChestComp` with the open world, so the build is world-gadget's `boss_chest.rs`
  (no dungeon refusal at spawn, no guest world level check in a dungeon, the claim's dungeon from
  041's hook), player-core's per serial take count (saved as `serial_boss_chests`) and the seam's
  branch on the claim's dungeon. No world-dungeon code: nothing official keeps here is dungeon-only
  state. The 7.2 pack already holds the drop rows of the weekly bosses up to 3.4; the newer ones
  stay on 079 "Boss and blossom chests". Not built: `isDungeonClosed`. Tests seen failing on
  `todo!()` first. In-game: DUN-44, not run.
- [11-28-2026] (14:51:17) Review fixes for the dungeon boss chests: `chest_dungeon` is the one
  source of "in a dungeon" for the guest world level skip and the take count, and a dungeon scene
  no dungeon runs in refuses with `BOSS_CHEST_WEEK_NUM_LIMIT` instead of counting per chest. Tests
  added for a qualified low world level guest's claim, the charge-free second claim after a real
  first one, and, on the 7.2 pack with world-dungeon's own hook, the appear's discount and the
  handler's claim. Scene 20179 claims with Scaramouche's tag (079). Co-op qualification from the
  hate list stays a 048 open question. In-game: DUN-44, not run.
- [11-28-2026] (14:44:19) `prevDungeonId` gate, on `feat/world-dungeon-prev-difficulty-gate`:
  `entrance_list` and `daily_entrances` take `Progress { level, passed }` and skip a dungeon
  whose previous dungeon is not passed: the panel in its `dungeonIds` part, the handbook in its
  random and `dungeonIds` parts (official `getDungeonEntryPointInfo` and
  `onGetDailyDungeonEntryInfoReq`); `dungeon_exists` and the enter path stay ungated, as official
  `checkDungeonExists` and `enterDungeon` read no `prevDungeonId`. 017's `DungeonRow` reads the
  field. Official 3.4 sets it on no dungeon, so no seed is added and the stock pack gates
  nothing; the in-game check (DUN-21) uses a pack edit. The gate and row tests seen failing
  first; `a_gated_dungeon_is_still_admitted` is a regression guard that passes either way.
- [11-28-2026] (15:24:37) Review fixes on `feat/world-dungeon-prev-difficulty-gate`: the handbook's
  `dungeons` (7.2 `dungeon_id_list`) go back to unfiltered, since official 3.4 sends no such list
  and no client evidence asks for a filtered one; only its recommendation is gated. The pack load
  refuses a `prevDungeonId` naming no dungeon row (official `checkDungeonExcelConfigMap`).
  `has_unlocked` loses its unreachable no-row branch. The panel test now also pins the
  recommendation and the ungated roster part (it passed before, being existing behaviour); the
  handbook list test and the load test seen failing first. DUN-21's in-game check now passes 5008
  solo on an account that never passed it.
- [11-29-2026] (18:36:59) Design for the strengthen advice on a failed settle (DUN-41), on
  `feat/world-dungeon-strengthen-advice`, after official 3.4 `getDungeonStrengthenPointData` and
  `Avatar::getStrengthenPoint`. 017 reads `Server/StrengthenBasePoint.json` and
  `Server/StrengthenPoint.json` as two optional `DungeonTables` tables:
  `StrengthenBasePointRow { dungeon_id, base_scores: Vec<StrengthenBaseScore> }` by dungeon and
  `StrengthenPointRow { strengthen_point_type, rank_level, level, point }` by all three, with
  `StrengthenPointType` (`None` 0, `Avatar` 1, `Weapon` 2, `Reliquary` 3, `Talent` 4) and
  `DungeonTables::strengthen_point` (official `getStrengthenPoint`, 0 without a row);
  `QualityType::code` gives official's numbers (`QUALITY_ORANGE_SP` 105). Player-core's
  `avatar::strengthen_point(world, avatar, type)`: the avatar's quality and level, the weapon's
  rank and level, each worn artifact's rank and level summed, each current depot skill level
  summed at rank 0. `avatar::strengthen_point_data(world, dungeon_id, avatars)`: no base row, an
  empty map; else one `StrengthenPointData` per base score type, `base_point` the score and
  `cur_point` the team's sum. The seam fills `DungeonSettleNotify.strengthen_point_data_map` only
  on a failure of a lone player's run, with the run's `TowerRun` teams (both halves) in a tower
  level, nothing in co-op (official `isInMpMode`), else the active team. Tests: the row reads,
  the point lookup, one avatar's four points, a team's summed map and a dungeon without a base
  row (player-core), the settle filling the map only on a failure (seam). In-game: DUN-41.
- [11-29-2026] (18:49:24) Built as designed above. 7.2's `StrengthenPointData` is base at 1 and
  team points at 4: the client's parser reads tag 8 and tag 32 into 0x18 and 0x1C, and the dungeon
  end dialog's strengthen row fills its bar with 0x1C over 0x18, full once it reaches 0x18
  (protocol `7ff523e`, golden test). The seam's `strengthen_advice` covers `Cancel` too, as
  official tests `!isSettledAndSuccess`. The pause menu's quit settles a lone run as cancelled
  (result 3), which the 7.2 client may not answer with a result screen; the all-dead prompt's own
  map (`DungeonPlayerDieNotify`) and a failed challenge's (`DungeonChallengeFinishNotify`) are
  filled in official too but not here (world-dungeon and world-group send them and cannot read
  player-core's avatars). Tests seen failing on `todo!()` first. In-game: DUN-41's two checks,
  not run.
- [11-29-2026] (19:38:12) Review fixes and the two missing notifies for DUN-41. World-group's
  `challenge::StrengthenAdviceHook` holds `StrengthenAdvice`, `fn(&World, scene, Uid)` returning
  the map, and `challenge::strengthen_advice` calls it (empty with no hook), as
  `ChallengeSettleHook` already does for the finish detail. The game seam sets it to
  `scene_strengthen_points`: the scene's `DungeonScene` gives the dungeon, then the settle's own
  team choice (`TowerRun` teams, nothing when `WorldFacts::in_mp`, else the active team).
  `revive::on_all_dead` fills `DungeonPlayerDieNotify.strengthen_point_data_map` for the dead
  player, and a challenge `finish` not won fills `DungeonChallengeFinishNotify`'s for the world
  owner (official `getDungeonStrengthenDataOnChallengeFinish` on the group's owner player) before
  either copy goes out. Both fields were already mapped in v72 (9 and 12). Tests: the die notify
  and a failed challenge carrying the hook's map, a won challenge none (world-dungeon,
  world-group), the hook reading the dungeon off its scene, a lone settler in a multiplayer world
  and a tower level summing both halves (seam). Divergence kept: a chamber retry's `retire`
  removes the `TowerRun` before its cancel settle, and the despawn cancel is read once the scene
  is gone, so those maps fall back to the active team, one half (official still reads every tower
  team). Keeping the run through `retire`'s settle would also hand that cancel a
  `TowerLevelEndNotify`, so it is not a one-line reorder. In-game: DUN-41's all-dead prompt and
  failed challenge checks, not run.
- [11-29-2026] (20:23:51) Second review fixes for DUN-41. Fail-first, corrected: the 19:38:12
  entry recorded none. The seam's
  `a_lone_failed_settle_in_a_multiplayer_world_carries_no_strengthen_points` and
  `a_failed_tower_level_sums_both_halves_of_its_run` pin behaviour the settle route already had
  since its first commit and never failed. World-dungeon's
  `the_die_notify_carries_the_strengthen_advice_for_its_player` and world-group's
  `only_a_failed_challenge_carries_the_owners_strengthen_advice` fail without their map
  assignment, but were not recorded as seen failing;
  `the_strengthen_hook_reads_the_dungeon_off_its_scene` tests a function added with it. A lone
  player without an `ActiveTeam` now gets an empty map, as official returns one when
  `findSceneTeam` fails (it got the base rows with 0 before);
  `a_lone_failed_settle_without_a_team_carries_no_strengthen_points` seen failing first. The
  seam's settle function is now `settle_strengthen_points`, apart from world-group's
  `challenge::strengthen_advice`. DUN-34, DUN-35, DUN-38, DUN-40 and DUN-59's retry check are
  unticked, their packets now carrying the map. In-game: not run.
- [11-30-2026] (00:19:36) L34-1 (DUN-35) on `fix/dungeon-abyss-lead34-fails`: no server change.
  Since the die notify carries the strengthen advice (DUN-41), the 7.2 all-dead prompt offers
  "Leave Domain?" and "Revive", and Leave Domain sends `PlayerQuitDungeonReq` with
  `is_quit_immediately`, not `DungeonDieOptionReq`. Official 3.4 `onPlayerQuitDungeonReq` always
  calls `handlePlayerQuitDungeon(PLAYER_EXIT, 3, ...)`, a cancel, and neither it nor
  `settleCurDungeon` or `DungeonScene::settle` looks at the team, so result 3 is official. The
  give up still fails as before; the 7.2 client offers it ("Abandon Challenge") only on the
  prompt without the advice, a dungeon with no base row. Test
  `a_quit_request_with_the_whole_team_down_settles_as_cancelled` pins it (it passes on the code
  as it was, nothing changed). DUN-35's check reworded and a second one added, not run.
- [11-30-2026] (05:18:46) lead34's DUN-85 run in dungeon 2182 (the avatar fell through the floor
  and was put back every 17 s) on `fix/role-combat-principal-cast-and-2182-spawn`: no server
  change. The avatar was placed at scene 50100's own born point (3351.7, 429.6, 4683.95, the
  scene script's `born_pos`; the scene has no points) and fell straight down for 16 s with no
  collision anywhere under it. 2182 to 2184 are `DUNGEON_STATE_TEST` rows on test scenes
  (`SceneExcelConfigData` 50100 to 50102, comment "test"), with no floor under the born point in
  the 7.2 client. The put back is the slip revive (official `reviveBySlip`) after the client's
  abyss death below `die_y`, so it only follows a fall and cannot fight a spawn that lands. No
  released `DUNGEON_FIGHT` row has a 999 s quit countdown, so DUN-85's 999 s checks move to
  released `DUNGEON_STAMINA_FIGHT` 4069 (agent pick: its scene has a born point and points, its
  floor is unchecked). In-game: DUN-85, not run.
- [11-30-2026] (01:52:10) `fix/tower-retry-restart-floor`, DUN-59 (L34-2): a tower retry into the
  chamber the player stands in is a fresh dungeon scene instance. Evidence: the in-game lead's
  note of 2026-11-30 06:18:58Z (lead35, uid 12, floor 3 chamber 1, dungeon 3312): a fresh entry
  from the spire got `ENTER_DUNGEON` with a new transaction and the old pick showed Confirm and was
  taken again (buff 701024), while Challenge Again got `ENTER_GOTO` with the old transaction and
  no Confirm, as in L34-2. The coordinator took banked question q358 as yes on that evidence,
  scoped to the tower retry, so the one-instance-per-scene rule holds for every other entry.
  - 039: `retire_scene` drops the scene from the index (and a transient dungeon's tag ops),
    `reinstate_scene` puts it back, `is_retired` tells one; a transfer out of a retired scene is
    never same-scene, so into its own id it is `ENTER_DUNGEON`; `despawn_if_unused` drops a
    retired scene once its players are gone, whoever heads to its id; `despawn_scene` leaves the
    tag ops alone for a retired scene, as they are the fresh one's.
  - `tower::enter_level`: a retry retires the old scene before `enter`, which spawns and creates
    the fresh instance; a refusal reinstates the old one with its level running (no cancel any
    more, it was never reset); `retire` no longer swaps two instances on one entity.
    `instance::on_left_scene` skips a player heading into the id it left, so leaving the retired
    scene does not drop them from the fresh instance.
  - Tests: world-scene `an_entry_after_a_retire_makes_a_fresh_instance_and_drops_the_old_one`,
    `a_reinstated_scene_takes_its_id_back`; world-dungeon
    `a_retry_in_the_same_scene_enters_a_fresh_dungeon_scene` (was
    `a_retry_in_the_same_scene_starts_a_fresh_run`),
    `a_refused_retry_leaves_the_old_level_running_in_its_scene`
    (was `a_retry_refused_after_the_scene_reset_cancels_the_old_level`), and
    `a_retry_of_a_running_level_settles_the_old_one_as_a_cancel` and
    `a_hurt_gadget_is_kept_and_a_retry_starts_clean` read the fresh scene. Each seen failing on
    the old code or a `todo!()` stub first.
  - Known window: the retired scene's groups stay loaded from the retry until the player's
    `EnterSceneReadyReq` (its instance, run and timers are gone at once), as official keeps the
    old scene until the player leaves it. What is left after the 02:29:35 fixes: their Lua's
    `SetGroupDead` and scene tag calls land on the id, so on the fresh instance (no 3.4 tower
    script makes either); the `LeftScene` of the ready finds the fresh instance by id, where the
    restart, vehicle and gallery handlers find nothing of the leaver, who joins it only at
    `SceneInitFinishReq`.
  - In-game: DUN-59's retry check, fixed for rerun, not run.
- [11-30-2026] (02:29:35) Review fixes on `fix/tower-retry-restart-floor`:
  - `tower::surrender` finds its level as `add_buff` does (the one the player heads into, then the
    one it stands in) and needs it running, so a surrender between a retry's entry and its
    `EnterSceneReadyReq` cancels the fresh level, as official `surrenderTowerProgress` settles
    `getCurDungeonScene`, set at `enterTowerLevelDungeon`.
  - world-group raises no `ChallengeStarted`, `ChallengeFinished`, `ChallengeMarked` or
    `GroupMonstersCleared` from a retired scene (039), so the old chamber's challenge, cleared at
    the ready's exit view, no longer writes its left time or pass input into the fresh instance.
    Quests and watchers miss those events too, as they did when a retry reset the scene in place.
  - A refused retry gives the old level back its tag ops (039's `reinstate_scene`) and the owner's
    dead groups, which the fresh instance's `create` had forgotten for the id.
  - `instance::on_left_scene`'s heading-back skip also keeps a held relogin into the same dungeon
    on the player list (the leave at its ready used to drop the uid for good).
  - Tests: `a_surrender_during_the_retry_transfer_cancels_the_fresh_level`,
    `a_retired_levels_challenge_leaves_the_fresh_level_alone`, the tag and dead group checks
    added to `a_refused_retry_leaves_the_old_level_running_in_its_scene`, and
    `a_relogin_back_into_the_same_dungeon_keeps_the_player_on_its_list` (seen failing with the
    skip switched off); each seen failing first. The test pack gains challenge row 1.
  - Still open: `TowerEnterLevelReq.is_restart_floor` stays unread (official has none).
- [11-30-2026] (10:40:12) `check_enter_led` runs `CandidateChecks::activity` for every planned
  player of a kind that `runs_candidate_activity_check` (official
  `PlayerDungeonComp::checkEnterSpecialDungeon` in `enterDungeon`), so a lone entry into a fleur
  fair dungeon meets 062's gate too (FEA-279, `feat/activity-kinds-d`). Test
  `a_lone_entry_runs_the_activity_check_of_an_activity_kind_only`, seen failing first.
- [12-01-2026] (17:41:16) DUN-114 on `fix/world-dungeon-level-entity-configs` (build-first
  sprint): official `DungeonScene::init` rolls the row's `levelConfigMap`
  (`randDungeonLevelConfigId`, weighted) and `tryAddLevelConfigBeforeNotify` adds every
  `DungeonLevelEntityConfigData` row of the picked id to the scene entity (`addInitLevelConfig`),
  keeping the id in `level_config_id_map_` only when rows exist; effigy `initLevel` and slab
  `enterLoopDungeon` add their level config picks the same way without keeping an id. Built as
  `level_config.rs` (`add_rolled_level_config` at `create`, `add_level_config_set` for the
  tower's two ids, which are now kept only when their configs were added, `add_level_configs` for
  the game seam's picks), on world-scene's new `LevelConfigs`. Not built: official effigy
  `initLevel` and slab entry fail on a pick whose id has no rows, and effigy's also on a missing
  condition row (here the pick is skipped, with a warning when the id has no rows), and a restart
  keeps the configs and ids rather than rolling again. Tests seen failing first; in-game checks
  on DUN-114, DUN-89's Abyss check unticked.
- [12-01-2026] (18:29:35) DUN-114 review fixes on `fix/world-dungeon-level-entity-configs`: a
  refused entry's instance whose scene `drop_unused` keeps leaves its configs and ids there
  (`DroppedLevelConfigs`); a later `create` of the same dungeon on that scene keeps them instead
  of resetting and rolling again, so the scene's abilities keep the ids the client numbers. Not
  official, whose scene entity never outlives its instance. Another dungeon on that scene starts
  from the row's config as before. The game seam adds the effigy and slab picks only when the
  entry created the instance, never on a join. Tests
  `a_dungeon_created_again_on_its_kept_scene_keeps_its_level_configs` (seen failing first) and
  `another_dungeon_on_a_kept_scene_starts_from_the_rows_config`.
- [12-02-2026] (08:37:52) DUN-116 on `feat/world-dungeon-coop-level-option` (build-first sprint),
  for WLD-302's co-op `levelOption` check. Of the 7.2 configs whose `combat.property.levelOption` is
  `DungeonLevel`, only effigy V2's `BossChallengeV2__Rune_Fire` (gadget 44000543, made by room skill
  10's `ActivityAbility_BossChallenge_Ice_DestoryWall` on level 1) spawns in a dungeon open to a
  team (`INVOLVE_SINGLE_MULTIPLE`, 4048 and 4052). The roguelike runes (the three
  `SceneObj_RogueDungeon_Creature_*` configs among them), the Imaginarium Theater blessing and the
  Ptahur phantom's bullet spawn only in single-player or plot dungeons (the Ptahur one in plot
  dungeon 1252). `Activity_5_6_Flamingo_Attack` (`ConfigGadget_Activity_5_6_Vehicle_VS_Avatar`)
  never spawns: no gadget row uses that `jsonName`. Official `enterEffigyChallengeDungeon` takes the
  host's candidate team, but no 7.2 scene has an entry point for an effigy V2 dungeon and the 7.2
  client draws no 5107 page, so no team can form. Design: `candidate::form_by_gm(world, host,
  dungeon)` (GM stand-in, not official) runs `create`'s checks except the entrance, then adds every
  other world player an invite would reach (not in a dungeon, a living avatar, the activity check
  passed), each ready with its slots filled, with no entry point; official create ends with
  `notifyTeamInfo`, so this sends the team info notify too, and a later leave or dismiss notify
  names a team the clients have. A held (disconnected) player neither joins nor counts for the host
  being in co-op, and a guest under the dungeon's `limitLevel` is left out, since entry would refuse
  the whole team (`DUNGEON_CANDIDATE_TEAM_SOMEONE_LEVEL_LIMIT`); the console's `dungeonteam
  <dungeon_id>` calls it on the host, and the next `dungeon` or `actdungeon` entry of that dungeon
  takes the team as a client-made one. Unit tests: the team takes every world player ready and
  enters whole; alone, a guest or a single-player dungeon is refused; a player the activity check
  refuses, a held guest and a guest under the level limit are left out; a host whose only guest is
  held is refused; the team info goes out once. The console wiring and the level are in-game only
  (DUN-116, WLD-302).
- [12-02-2026] (09:20:00) The candidate team's host check matches official 3.4 `isInMpMode`
  (`fix/world-group-owner-and-mp-held`): create, invite and kick read the world's multiplayer flag
  instead of counting the world's players. A held guest never mattered to official, and still
  passes; a host left alone in its multiplayer world now creates a team, and a host whose first
  guest has not entered yet (the world still single) no longer does. `form_by_gm` keeps its own
  check. In-game: DUN-45.
- [12-03-2026] (00:07:00) The open question's known gap is closed on
  `fix/world-dungeon-entrance-quest-skip`: `entrance_list` skips a live quest's dungeon in the
  `dungeonIds` part only, as official 3.4 `getDungeonEntryPointInfo`, whose quest map (first live
  quest's start time per dungeon, `QUEST_STATE_UNFINISHED` only) is checked in that loop alone. Its
  daily and roster parts list the dungeon again after the quest part and feed the level
  recommendation; no part deduplicates. Tests `a_live_quests_daily_domain_stays_in_the_daily_part`
  and `a_trial_recommends_from_its_open_pool_by_level_after_a_live_quests_dungeon` (now listing
  the roster dungeon twice), both seen failing first;
  `a_point_dungeon_a_live_quest_names_is_listed_once` keeps the `dungeonIds` skip. In-game: DUN-18.
- [12-03-2026] (01:56:24) Re-checked on `feat/world-dungeon-live-quest-entrances` whether
  `entrance_list` should also drop a live quest's dungeon from the daily and roster parts. It
  should not: official 3.4 `getDungeonEntryPointInfo` looks a dungeon up in the quest map only in
  its `dungeonIds` loop, and fills the `getRandomDungeonList` and `getDungeonRosterSet` parts
  with no quest check. Main already does this (the 12-03 00:07 entry); no code change, DUN-18 as is.
- [12-03-2026] (02:30:00) On `feat/world-dungeon-revive-refresh`: a way or slip point revive
  refreshes each loaded group the point's `groupIds` list that still holds a monster, at its
  current suite with chest records kept, before the slip event and the transfer (official
  `getAndProcDungeonRevivePoint`; none in a multi-player run), and a team with no HP left after
  the settle quits with `QuitReason::AllDied` instead of getting the prompt (official
  `procAfterAvatarDie`). Resources reads the scene point's `groupIds`. Tests seen failing on the
  old code first. In-game: DUN-118, DUN-119.
- [12-03-2026] (03:40:00) Review fixes on `feat/world-dungeon-revive-refresh`: `multi_player`
  follows official `getAllowEnterPlayerCount` (`isMpDungeonMode` is a count above 1). A run the
  candidate team creates counts the team's members with a chosen avatar (official
  `getPlayerChooseAvatarMap`, copied at create), entered or not; any other entry counts 1. A
  restart keeps the flag (official copies the settle snapshot's map). Not built: the
  `CharAmusement` entry's `team_uid_set_` count. The revive refresh tests move the group to its
  second suite and keep an opened chest record, so a next or random pick or a cleared chest record
  fails them. Tests `a_plan_of_two_without_a_candidate_team_is_single_player`,
  `a_candidate_team_s_run_counts_every_member_with_a_chosen_avatar` and
  `a_candidate_team_for_another_dungeon_leaves_the_run_single_player`, seen failing first.
- [12-03-2026] (06:48:14) On `fix/world-group-survive-all-dead`: the revive and replay checks'
  `team_dead` counted only `LifeState::Dead` and an empty field as alive; both now call 043's
  `all_avatars_dead`, as official `handlePlayerReviveInDungeon` and `handlePlayerReplayDungeon`
  call `isAllAvatarDead` (every life state but alive is dead, no field avatar is all dead). Test
  `revive_counts_a_field_avatar_neither_alive_nor_dead_as_dead`, seen failing first.
- [12-03-2026] (12:20:00) On `fix/proto-v72-cmd-id-recovery`, static reading of the 7.2 client
  (009 12-03): the pause menu's Leave Domain sends `PlayerQuitDungeonReq` only while a level check
  is false; otherwise it opens a confirm dialog or sends the unmapped empty request 7067, which
  the revive dialogs send too. DUN-85's char master check waits on a runtime read of which path
  that row takes. No server change.
- [12-04-2026] (07:05:00) On `fix/world-dungeon-daily-domain-door`: the settle countdown follows
  official 3.4 `DungeonScene::settle` more closely. Official picks the quit countdown only when the
  lone player's quit reason is one of three (mask `0x2802`); the others, and no reason at all,
  wait the fail countdown. A die option give up (`Fail(Quit)`) and a tower surrender (official
  `surrenderTowerProgress` settles `CANCEL` with no quit reason) now wait the fail countdown; a
  lone player's own quit request keeps the quit countdown. The numeric value of
  `DUNGEON_QUIT_REASON_DIE_OPTION` is not in the 3.4 sources; it is read as outside the mask
  because the 7.2 client gives up on its own 22 ms after an Abyss death and then offers Challenge
  Again under an "Abandon in N second(s)" count, which a 3 s close would make unusable (B-41).
  The 7.2 surrender with `is_reconfigure_party` reopens the team page inside the chamber, which
  the 3 s close shut (B-40). Unit tests: world-dungeon
  `giving_up_not_at_once_fails_the_dungeon_and_leaves_on_the_fail_countdown`,
  `surrender_closes_the_level_on_the_fail_countdown`. In-game checks under DUN-60 and DUN-62, not
  run.
- [12-04-2026] (21:10:00) on `fix/game-quest-rewind-restore`, DUN-9 (lane B9 note): dungeon 5106
  (scene 40606) dropped the avatar from its born point (-0.295, -4.966, 64.873) into the abyss
  twice with no input. No server or pack change:
  - The born point is scene 40606's `born_pos`: its scene Lua has no `born_point_list`, and
    official `DungeonScene::getBornPoint` then takes `born_pos` and `born_rot`, as ours does. The
    scene has no scene tag in 7.2, and the dungeon's level entity (1120) is the element buff.
  - 40606's level `Level_CycleDungeon02_Normal` is none of the released `CycleDungeon02`
    levels (Morning, Dusk, Night): their born points sit near (0, 0, 15.4), its own near (-0.3,
    -5, 64.9), shared by every scene on it (40507, 40513, 40606, 40611, 50025 to 50027).
  - Every dungeon on that level (19, 20, 21, 5007, 5013, 5106, 5111) is `DUNGEON_STATE_TEST`, as
    5106 was in 3.4, and none is in a dungeon entry, daily dungeon or serial row; 40606's scene
    row is commented "test". Read as: the 7.2 client ships no floor for that level, like 3001
    (L13-3).
  - DUN-9's check stays open: group 240606011's challenge 187 cannot be its venue; group
    133210421 (scene 3, challenge 251, quest 72146) is the other 7.2 group that starts a
    `CHALLENGE_GUARD_HP` challenge.
- [12-04-2026] (23:30:00) On `fix/dungeon-release-audit`, the release audit of the domain flow
  against official 3.4: `DungeonSettleNotify` now carries `settle_show` as official
  `composeDungeonSettleNotify` fills it (key `SettleShow::code`, one value per show, a chest count
  followed by 0), so the 307 daily domains send their time cost; the deviation note above is
  reworded to match. DUN-39's check is reworded and unticked.
- [12-07-2026] (19:58:07) On `feat/game-answered-gameplay-decisions-2`: q188 answered (human,
  11-28-2026: official warning, strict refusal as an off-by-default switch). A dungeon entry now
  replaces any unfinished entry (041's `Replace::Unfinished`, official's warning logged);
  `[game.dungeon] refuse_unfinished_entry` (`DungeonConfig`, default false) keeps the old rule,
  replacing only an unanswered entry and refusing the rest `IN_TRANSFER`.
  `an_answered_jump_in_place_still_holds_off_a_dungeon_entry` became
  `an_unfinished_jump_in_place_is_replaced_by_a_dungeon_entry_as_official` and
  `the_strict_switch_refuses_a_dungeon_entry_past_an_answered_jump`;
  `a_refused_jump_keeps_the_player_on_the_old_instance` turns the switch on, as only it refuses a
  `Ready` entry now. DUN-45's two-client check is unticked for a rerun.
- [12-09-2026] (02:26:19) `feat/player-quest-unanswered-requests`, PRO-327's dungeon requests
  that a 7.2 client can send (design):
  - Since 12-29 `DungeonQuickOpenReq` is built in the game's seam (DUN-124).
  - `DungeonQuickOpenReq` (7.2 24777, reply 539) and `DungeonLowerDifficultyReq` (7120, reply
    3121) belong to features newer than 3.4 with no source for what they do, and the server keeps
    no lowered difficulty. Both answer `FEATURE_CLOSED` (142) with the request's ids echoed, from
    `handlers.rs`. Wiring with a fixed retcode: no unit tests, an in-game check each (PRO).
  - `DungeonTeamBuilderOperationReq` (29787) has no reply in base or 7.2; the co-op team builder
    answers through its notifies, and it is not built (083), so it is left.
  - `GetDungeonEntryFirstPassRewardStatusReq` has no 7.2 cmd id and is left.
- [12-23-2026] (22:55:00) On `fix/quest-dungeon-entry`, entrances inside a dungeon (DUN-120): the
  7.3 quests lead through several dungeons, and the client's quest scripts ask for the next one
  from the scene of the last (1367 to 1366 to 1361, 1355 to 1345). `check_enter` refused each with
  `DUNGEON_ENTER_FAIL`, since the player was still on the old run's list. Official 3.4
  `enterDungeon` refuses only the dungeon the player is already heading into, with `SUCC`.
  `enter_onward(world, player, Jump)` is the pass jump's step on request: off the old run, into the
  new one at the quest's point, `DungeonLeft` emitted. The way out is the entrance asked at when it
  is outside a dungeon, else the first one stays. A request that names a quest may name the
  entrance's scene too (`entry_scene_id`, newer than 3.4): 4025711 asks at scene 3's point 2295 from
  inside 1353. Without a quest the entrance is always one of the player's own scene. A deviation:
  official takes the new entrance, a point of the dungeon scene, as the way out, which would send
  the player back into a run that is gone (changed on 01-02-2027, below, for an entrance with an exit). Design first, tests
  `a_dungeon_entered_onward_lands_at_the_arrival_and_quits_to_the_first_entrance`,
  `an_entrance_outside_becomes_the_way_out_of_a_dungeon_entered_onward` and
  `a_request_into_the_dungeon_the_player_is_in_succeeds_and_moves_nobody`.
- [12-24-2026] (01:06:14) `fix/stygian-attack`: `enter_again` (`enter/fresh.rs`) enters the dungeon the
  player stands in as a new scene, for a play whose client must load the level (083). It shares the
  tower retry's way off the old instance, moved there from `tower.rs`; unlike the tower's, the old
  run is dropped unsettled. A run with more than one player is refused.
- [12-29-2026] (07:05:00) A waypoint picked on the map inside a dungeon (WLD-432): the 7.3 client sends
  `PlayerQuitDungeonReq` and `SceneTransToPointReq` in the same moment. Where the quit leaves at once (a run already
  settled, as the Theater's lounge) its transfer was running, and `leave_to` answered `IN_TRANSFER`, since it used the
  plain `begin_transfer`. A player already off the run it stands in (`is_on_the_way_out`) now has the quit's entry
  replaced by `begin_transfer_replacing`: no second settle or `DungeonLeft`, no `ReturnPoint` left, and out of the
  next dungeon's list when the quit was a pass jump or `quit_to`. A fallen team that quit goes too. Tests, each seen
  failing first: `a_point_chosen_with_the_quit_takes_over_its_transfer_and_the_run_ends_once`,
  `a_point_chosen_with_the_quit_of_a_won_run_skips_its_jump_dungeon` and the seam's
  `a_fallen_team_that_quits_for_a_waypoint_gets_there`. Not run in the game.
- [12-30-2026] (07:35:00) A run entered at a quest's spot kept nothing of it, so a retry, a revive before any way point
  and a fall before any point went to the dungeon's start, about 1,070 m up the train of dungeon 2222 for
  701248. `DungeonScene::arrival` holds the creating entry's place and a reset keeps it. The story may move on
  during the run (main 5028's fight in dungeon 158 goes on in another arena), so all three ask the game seam
  first where it stands by now (`StoryArrivalHook`). Two leftovers of the
  waypoint chosen with a quit: a quit that comes after the waypoint is refused with `IN_TRANSFER`, as it led
  a won run into its jump dungeon and told of its leaving twice, and an entry deeper into the next dungeon
  (`enter_from`) no longer counts as the way out. A quit asked again on the way to the run's own jump or
  lounge still sends that entry once more. Tests, each seen failing first:
  `a_retry_starts_over_where_the_run_was_entered`, `a_revive_before_any_way_point_is_where_the_run_was_entered`,
  `a_slip_before_any_point_goes_back_where_the_run_was_entered`,
  `a_retry_starts_over_where_the_story_stands_by_then`,
  `a_slip_before_any_point_goes_back_where_the_story_stands_by_then`, on the pack
  `a_retry_in_the_second_phase_of_a_fight_starts_over_in_that_phase`,
  `a_quit_that_comes_after_the_chosen_point_changes_nothing`,
  `a_quit_asked_again_sends_the_unanswered_way_back_once_more`,
  `a_point_chosen_on_the_way_deeper_does_not_drop_the_next_run`. Not run in the game (DUN-125).
- [12-30-2026] (06:45:00) Revive spots of the quests (DUN-126): the 7.3 mains in scene 20374 mark their spots with
  `set_revive_point`, which nothing read, so whoever fell there got up at the born point kilometres away, or at a way
  point outside the 500 m a flight step of main 7029 allows, which rolled the story back. `StepReviveHook` and
  `StoryRevive` hold the two sources ("Way points" above). The spot ends with the visit, as a fall after an entry
  without a quest would else lead to a main long over. The hook asks only steps that mark a point themselves, so the
  steps of other dungeons with a rewind avatar keep their way points. For the marked points of the five dungeons
  besides 1345 the rule is an assumption. Tests in `revive/mod.rs`, `persistent.rs`, player-quest's `scripts/mod.rs` and the game's pack tests, those of
  the behaviour seen failing first. Not run in the game.
- [01-02-2027] (00:40:00) An entrance inside a dungeon with a `DungeonExit` beside it leads back there (DUN-120).
  Quitting a minigame dungeon entered from scene 20303, such as 10811, sent the player to the big world, which
  also lost the festival's run.
  - `quit_to` is a `Jump` now, so it also holds where to arrive. `enter_onward` sets it to the dungeon left and the
    exit's place from `ScenePoints::exit_beside`. The dungeon is entered anew, as with `enter_from`, and the first
    entrance stays its way out.
  - As with `enter_from`, such an entry no longer counts as the way out, so a waypoint picked before the client has
    answered it is refused with `IN_TRANSFER`.
  - An entrance without an exit (20400's point 2 into 1366, 20319's point 4 into 1282) still quits to the first
    entrance, so leaving the festival doesn't lead back into the minigame it was entered from.
  - Test seen failing first: `a_dungeon_entered_at_an_inner_entrance_quits_to_the_exit_beside_it`. Not run in the
    game.
- [01-02-2027] (02:50:00) The bird pinball of a quest (DUN-128). From the 7.3 client: cmd 1782 is the only thing that
  opens the page `InLevelTablePinballPage`, and it asks for no scene or dungeon. The page sends one result (3128, reason
  1 time up, 2 interrupted, 3 all balls used) and waits for 25626 before its result page comes. That page's buttons are
  plain `PlayerEnterDungeonReq`s from point 1 of scene 51171, for 10811 and for 1282, never a quit.
  - `pinball.rs` opens the page at `TransferFinished`. The client takes it at any moment, so the moment is a choice. Only
    that page's result leads to the result page, so an arrival in a settled run, a relogin, resets the run and plays anew.
  - A dungeon with one level row plays it. 10810 has twelve, and the client asks for one with 24101 (`level_id`), whose
    answer is unknown, so that command stays unnamed and unhandled.
  - An interrupted game settles as a failure, by the client's `is_succ`. Whether the official server settles it at all is
    unknown. `is_new_record` stays false.
  - `enter_again` keeps `quit_to`, or a second game would lose the way back to scene 20303.
  - The booths 1294 to 1296 quit the same way, by an entry into 1282, so `way_back_into` answers for any dungeon with a
    `quit_to`: `enter_requested` lands such an entry at the exit beside the entrance. A quest's spot still wins.
  - A second press finds the old run gone and the new one not reached. `way_back_into` then reads the run on its way, and
    an entrance in a dungeon no longer replaces the way out the player has (`kept_way_out`).
  - Tests seen failing first. Not run in the game.
