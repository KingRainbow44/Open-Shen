# Human - World Group Challenge

"World first"

"Official model"

"mlua, official split"

"In the host's world task"

"Drain to fixpoint after each handler"

---

# Agent - World Group Challenge

## Scope

Builds `crates/open-shen-world-group/src/challenge/`: challenges started from group scripts
(`ActiveChallenge`, father and child challenges), the 25 official challenge condition kinds and
how each `ChallengeType` composes them, progress counters and their inputs, success, failure and
pause, challenge timers on the scene clock, the client notifies and best-value records. Dungeon
pass conditions are 050's (its `PassTracker` reads this module's `ChallengeFinished` and 046's
`group_cleared`).

Left to other plans: the trigger machinery, `raise` and `GroupError` (`046_WORLD_GROUP`); dungeon
pass logic, settle, revive and the dungeon timer UI (`050_WORLD_DUNGEON`); the `ScriptLib`
bindings that call this module (`053_SCRIPT_LIB`); platforms and routes, which are gadget
components (`048_WORLD_GADGET`); tower floor stars (`070_FEATURE_TOWER`); rewards for finishing a
challenge (none in the open world; dungeon rewards are 050 and the seam).

## Depends on

- `046_WORLD_GROUP`: `Group`, `GroupKey`, `GroupMembers`, `GroupViewers`, `FromGroup`,
  `MemberKind`, `raise`, `GroupEvent`, `GroupTarget`, `EventType`, `TriggerSlot`, `GroupError`,
  `GroupRecords`; 046's view hooks call `on_group_enter_player_view` on a player's first sight
  of a group and `on_group_exit_player_view` on its last.
- `020_ECS_CORE`: `Timers`, `TimerSpec`, `Clock::Game`, `Fired`, `Outbox`, `Recipient`, `emit`,
  `Event`, `PausableClock`, `Registrar::persist`.
- `021_ECS_PERSIST_MOVE`: `PersistEntry`, `PersistScope::Group`.
- `017_RESOURCES_TABLES`: a `DungeonChallengeRow` in the `Dungeon` area (added by this plan).
- `003_TYPES`: `GroupId`, `ConfigId`, `MonsterId`, `Uid`, `SceneId`.
- `039_WORLD_SCENE_CORE`: `players_in_scene(&World, Entity) -> Vec<Uid>`, the scene's
  `PausableClock`, and `ViewHooks`, which `reset_view` (a teleport, leaving a scene) runs too.
  041: `CurrentAvatar` and the player's `Entering` destination.
- `050_WORLD_DUNGEON` inserts this crate's `SceneDungeonType` (below) on a dungeon scene at
  `enter`. world-dungeon sits above world-group, so this crate defines the component and reads
  nothing of 050.
- world-combat (042): `LifeStateChanged` (avatar deaths, gadget deaths) and `HpRatioChanged`
  (gadget HP), the stand-ins until 043 lands. The damage type reads 043's `CreatureDamaged`;
  the reaction, freeze-enemy, crystal and swirl types read 043's `ElementReactionTriggered`; the
  shield type reads 043's `ShieldAbsorbed`.
- `044_WORLD_ABILITY_RUNTIME`: `AbilityStateChanged { entity, state, change }`; `ElementFrozen`
  added on an avatar is the `FrozenLess` input.
- world-gadget's `kill_monster` (049's death pipeline) calls `challenge::on_monster_died(world,
  FromGroup)` before the despawn, as official `Monster::onDie` counts the kill first.

## Design

### As built: official 3.4 corrections

Read from hk4e-sources `challenge_comp.cpp`, `challenge_condition.cpp` and `script_lib.cpp`.
Where this list and the sketches below disagree, this list is what the code does.

- Layout: `kind.rs`, `cond.rs`, `mod.rs` (lifecycle, inputs, notifies, the timer),
  `father.rs`, `record.rs`. No `notify.rs` or `timer.rs`.
- `Cond` keeps official's four states (`NONE`, `MEET`, `MEET_FINISHED`, `NOT_MEET`) instead of
  roles: `setMeet` finishes the challenge with success once every condition `isMeet`, and
  `setNotMeet` fails it. Which conditions start `MEET` is per class, as official inits them.
- One repeating 200 ms scene-clock timer per group (`GAME_TIMER_INTERVAL`) runs every
  condition's `onTimer`, children first; `InTime` breaks once `now + 200 ms` passes its end.
- `ChallengeDataNotify` values are official's per class: `InTime`, `AllTime` and `KillFast` send
  the scene-clock second their time runs out, counters send their count, `GuardHp` its percent.
  Begin, data and finish notifies go to `GroupViewers`, filtered by a child's uid list.
- `finish` removes the slot first (official), so a trigger on the success event cannot query
  it. Only a finish by conditions records; `StopChallenge` never does. A record value is
  `InTime`'s elapsed milliseconds.
- `finishChallenge` skips the success, fail and pause events for finish reason 2, not stat 2:
  `finishChallengeByClient` passes reason 0 and stat 2 (`FinishStat::ClientInterrupt`), so a
  client interrupt raises its fail event. World-group handles `DungeonInterruptChallengeReq`
  (`challenge/interrupt.rs`), as it reads only the sender's scene and the group.
- A father's finish drops its children with no event. `EndFatherChallenge` is a script fail.
  `ModifyFatherChallengeProperty` runs the father's conditions' `onModifyProperty`; `SUM_*`
  checks the points only when the limit bottoms out at 1, as official does.
- Monster deaths reach only the monster's own group's challenges, counted before the despawn so
  a last member leaving sight cannot fail the challenge first. Avatar deaths reach the groups
  whose challenges hold the player in `viewers` (`PlayerSceneComp::foreachChallenge`); freezes
  reach the groups the player sees (`group_wtr_set_`). Gadget HP comes from world-combat's
  `HpRatioChanged` and `LifeStateChanged`.
- A player's first sight of a group (`notifyOnGuestEnter`) sends each started challenge shown to
  it its begin and data notifies, adds it to `viewers`, then sends it every record of the group.
  A guest leaving view leaves `viewers`. A new record goes to the world owner alone, holding only
  that index's record.
- A child `InTime` with limit 0 keeps its own start and copies the father's limit, relax and
  reduce on every timer and left-time read (`getFatherTimeInfo`), so the child times out first,
  with its own events and settle. A father without `InTime` lends zeros: the child times out at
  once, as official. Its record value is the father's progress.
- A teleport or leaving a scene resets the view, which runs the view exit hooks, so the last
  viewer teleporting away fails the group's challenges.
- No unload gate: official has none, since the last viewer leaving already fails a group's
  challenges. A suite clean (`cleanSuite`, refreshes) fails them too, with events muted.
- `ActiveChallenge` and `StartChallenge` first run `finish_players_challenges` (official
  `finishAllPlayersChallengesInGroup`): every group a viewer of this group sees fails its
  challenges, so a running index is failed and begun again; `start_father` runs it after its
  conditions, sparing the father and its children.
- `SetChallengeEventMark` stores the mark and raises `mark::ChallengeMarked` (official
  `LuaMarkedChallengeEvent`), as do every finish but `Stop` and each counted trigger.
- A running challenge holds its row's `teamAbilityGroupList` as world-ability team groups for the
  group's viewers it is shown to (`challenge/team_ability.rs`). The 3.4 `abilityGroupName` has no
  7.2 column and is not read.
- The reaction, freeze, crystal and swirl types count `ElementReactionTriggered` on a monster of
  the challenge's own group (official `metaHandleUpdateElementReaction`); see the 11-27-2026
  (14:04:12) Progress entry for their rules.
- `Trigger2AvoidTrigger1` never succeeds by its conditions while param 6 stays 0 (the padded
  default every 7.2 caller leaves; a 1 there makes both triggers goals): official
  `initChallengeCond` of `ChallengeCondTrigger` sets no state, so the avoid trigger stays `NONE`
  and `onConditionMeet`'s every-`isMeet` check fails after the goal's `setMeet`. The group Lua
  wins it with `StopChallenge(..., 1)` on its goal trigger; the avoid trigger at its limit fails
  it.
- Not built: `ElementTrial` (refused by official too). The shield type reads 043's
  `ShieldAbsorbed` (DUN-79, 11-30 entry).

### Module layout

```
crates/open-shen-world-group/src/challenge/
  mod.rs       ChallengeSlots, Challenge, ChallengeState, SceneDungeonType, begin, finish,
               can_unload, api fns
  kind.rs      ChallengeType, CondKind, compose (type -> conditions with their params)
  cond.rs      Cond, CondRole, CondInput, Cond::apply (pure), Cond::progress
  timer.rs     challenge timers on the scene clock
  father.rs    father and child challenges
  record.rs    ChallengeRecords, CHALLENGE_RECORDS persist entry
  notify.rs    begin, data and finish notifies
```

### Types and conditions (`kind.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ChallengeType {   // official data::ChallengeType, excel string names
    KillCount = 1, KillCountInTime = 2, Survive = 3, TimeFly = 4, KillCountFast = 5,
    KillCountFrozenLess = 6, KillMonsterInTime = 7, TriggerInTime = 8, GuardHp = 9,
    KillCountGuardHp = 10, TriggerInTimeFly = 11, Trigger2AvoidTrigger1 = 12,
    FatherSuccInTime = 13, MonsterDamageCount = 14, ElementReactionCount = 15,
    FreezeEnemyInTime = 16, CrystalElementReactionCount = 17, ShieldAbsorbDamageCount = 18,
    ElementTrial = 19, SwirlElementReactionCount = 20, DieLessInTime = 21, SurviveInTime = 22,
    TriggerCount = 23, LuaCount = 24, LuaInTime = 25,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CondKind {        // official data::ChallengeCondType
    InTime = 1, AllTime = 2, KillCount = 3, Survive = 4, TimeInc = 5, KillFast = 6,
    DownLess = 7, BeatenLess = 8, UnnaturalCount = 9, FrozenLess = 10, KillMonster = 11,
    Trigger = 12, GuardHp = 13, TimeDec = 14, ChildSucc = 15, ChildFail = 16,
    FlightGetBadge = 17, MonsterDamageCount = 18, ElementReactionCount = 19,
    FreezeEnemyInTime = 20, CrystalElementReactionCount = 21, ShieldAbsorbDamageCount = 22,
    SwirlElementReactionCount = 23, DieLess = 24, Lua = 25,
}

/// `param_index` is the official per-condition index `ChallengeDataNotify` carries; 0 sends none.
pub struct CondSpec { pub kind: CondKind, pub role: CondRole, pub param_index: u32,
                      pub params: Vec<u32> }

/// Splits the script's param list over the type's conditions; None for an unbuilt type.
pub fn compose(kind: ChallengeType, params: &[u32]) -> Option<Vec<CondSpec>>;
```

Composition, from official `ChallengeComp::buildConditionAndParams`: the condition list and each
condition's `param_index` per type are read directly from it, and the script-parameter index
lists are copied into `compose` as data from the same function; each type is pinned by a test
against a real script call. The number after each condition is its `param_index`:

| Type | Conditions |
|---|---|
| `KillCount` | `KillCount` 1 |
| `KillCountInTime` | `InTime` 2, `KillCount` 1 |
| `Survive` | `AllTime` 1, `Survive` 0, `TimeDec` 0 |
| `TimeFly` | `InTime` 2, `KillCount` 1, `TimeInc` 0 |
| `KillCountFast` | `KillFast` 2, `KillCount` 1 |
| `KillCountFrozenLess` | `KillCount` 1, `FrozenLess` 2 |
| `KillMonsterInTime` | `InTime` 1, `KillMonster` 0 |
| `TriggerInTime` | `InTime` 1, `Trigger` 2 (params padded with defaults to 7) |
| `GuardHp` | `AllTime` 2, `GuardHp` 1, `TimeDec` 0 |
| `KillCountGuardHp` | `KillCount` 1, `GuardHp` 2 |
| `TriggerInTimeFly` | `InTime` 2, `Trigger` 0, `TimeInc` 1 |
| `Trigger2AvoidTrigger1` | `Trigger` (avoid, `is_succ` param 6) 1, `Trigger` (goal, param 7) 0 |
| `FatherSuccInTime` | `ChildSucc` 1, `ChildFail` 2, `InTime` 3 |
| `MonsterDamageCount` .. `SwirlElementReactionCount` | the one condition of the same name, 1 |
| `DieLessInTime` | `AllTime` 1, `DieLess` 2 |
| `SurviveInTime` | `InTime` 1, `Survive` 0 |
| `TriggerCount` | `Trigger` 1 |
| `LuaCount` | `Lua` 1 |
| `LuaInTime` | `InTime` 1, `Lua` 2 |
| `ElementTrial` | none in official; `compose` returns `None` |

Worked example from AstaPS-Resource: `ActiveChallenge(context, 1, 1002, 300, 230102003, 25, 0)`
with challenge 1002 of type `KillCountInTime` gives `InTime { limit: 300 s }` and
`KillCount { group: 230102003, count: 25 }`.

### Conditions (`cond.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondRole {
    Goal,       // the challenge succeeds when every goal is met
    Limit,      // breaking one fails the challenge
    Display,    // progress shown to the client only (TimeDec, TimeInc's display)
}

#[derive(Clone, Debug)]
pub enum Cond {
    InTime { limit: Duration, deadline_ms: u64 },
    AllTime { duration: Duration, deadline_ms: u64 },
    KillCount { group: GroupId, goal: u32, count: u32 },
    KillMonster { group: GroupId, config: ConfigId, done: bool },
    KillFast { window: Duration, last_kill_ms: u64 },
    Survive,
    TimeInc { per_kill: Duration },
    TimeDec,
    CountLess { kind: CondKind, max: u32, count: u32 },  // Down, Beaten, Frozen, DieLess
    Trigger { tag: String, goal: u32, count: u32 },
    GuardHp { group: GroupId, config: ConfigId, min_percent: u32, percent: u32 },
    Child { kind: CondKind, goal: u32, count: u32 },        // ChildSucc, ChildFail
    Counter { kind: CondKind, goal: u32, count: u32 },      // damage, reactions, shield, Lua
}

#[derive(Clone, Debug)]
pub enum CondInput<'a> {
    MonsterDied { group: GroupId, config: ConfigId, at_ms: u64 },
    AvatarDied, AvatarBeaten, AvatarFrozen,
    TriggerFired { group: GroupId, tag: &'a str },
    GuardHp { group: GroupId, config: ConfigId, percent: u32 },
    Damage { amount: u32 }, Reaction { kind: ReactionClass }, ShieldAbsorb { amount: u32 },
    ChildSettled { result: ChallengeResult },
    LuaProgress { delta: u32 },
    Clock { now_ms: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionClass { Crystallize, Swirl, Other }
/// By the client's `ElementReactionType` names: the crystallize rows, the swirl rows, the rest.
pub fn reaction_class(reaction: ReactionType) -> ReactionClass;   // pure

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondOutcome { Unchanged, Progress(u32), Met, Broken }

impl Cond {
    pub fn from_spec(spec: &CondSpec, now_ms: u64) -> Result<Self, ChallengeError>;
    pub fn apply(&mut self, input: &CondInput) -> CondOutcome;    // pure, unit tested
    pub fn progress(&self) -> u32;                                 // value for ChallengeDataNotify
}
```

Rules per condition (agent unless marked official; each is one `apply` arm):

- `InTime`: a `Clock` input at or past the deadline is `Broken` (Limit). Its progress is the
  seconds left. Extending it (`TimeInc`, `AddChallengeDuration`, relax) moves the deadline.
- `AllTime`: reaching the deadline is `Met` (Goal); used by survive and guard challenges.
- `KillCount`: a `MonsterDied` of `group` counts; `Met` at `goal`. A group of 0 counts every
  monster in the scene.
- `KillMonster`: the named config id dying is `Met`.
- `KillFast`: a kill later than `window` after the previous one (or the start) is `Broken`.
- `TimeInc` (display role, applied by the challenge): each kill adds `per_kill` to the `InTime`.
- `Survive`: `Broken` when the dying avatar's own player has no living field avatar left
  (official `isAllAvatarDead`, 043's `all_avatars_dead`: any life state but alive counts as
  dead), so in co-op one player's wipe breaks it.
- `CountLess` kinds: each matching input counts; `Broken` when `count > max`. `DieLess` counts
  `AvatarDied`, `FrozenLess` counts `AvatarFrozen`.
- `DownLess` (official `ChallengeCondDownLess`): param 0 the limit; starts `Meet`, each
  `onAvatarDown` adds one, sends the count and breaks at the limit. `BeatenLess` (official
  `ChallengeCondBeatenLess`): official init stores param 0 as the starting count and leaves the
  limit 0, so it starts `Meet` showing the param and the first `onAvatarBeaten` breaks it. Neither
  is fed: no 3.4 code calls `ChallengeComp::onAvatarDown`, and `onAvatarBeaten` runs only from
  `Avatar::doHurt` on the hurt avatar's own group, which an avatar never has. No 3.4 or 7.2 type
  composes either; both are built so one that does works.
- Reaction counters (official): `ElementReactionCount` counts its one reaction type,
  `CrystalElementReactionCount` its included `Crystallize*`, `SwirlElementReactionCount` its
  included `Swirl*`; `FreezeEnemyInTime` meets on enough `Freeze` reactions inside its window.
  Only an avatar's reaction counts, but swirl counts any trigger's.
- `Trigger`: `TriggerFired` with an equal tag counts; `Met` at `goal` (official
  `ChallengeCondTrigger::isTriggerTagMatch`). In `Trigger2AvoidTrigger1` the first is the avoid
  trigger: at its limit it is `Broken`. Both start `NONE`, so the goal meeting alone never
  finishes the challenge; the group's `StopChallenge` wins it (see the 12-02-2026 entry).
- `GuardHp`: `Broken` when the guarded gadget's percent drops below `min_percent`, or the gadget
  dies.
- `Child`: counts settled children of the matching result; `ChildSucc` is a Goal, `ChildFail` a
  Limit broken at `goal`.
- `Counter`: count; `Met` at `goal`.
- `UnnaturalCount` (official `ChallengeCondUnnaturalCount`): params `[group, limit]`. It starts
  `MeetFinished` (official `setMeet` at init, while the challenge is not in the map yet, so
  nothing finishes), sends its count (0) at begin, and as a `KillCount` counts every monster
  death of its group (0: any) with no cause check and meets at its limit. Being finished from
  init, official `foreachUnfinishedChallengeCondition` never hands it a death, and neither does
  `for_conds`, so in a challenge it only ever counts as met. No 3.4 or 7.2 type composes it; it
  is built so one that does works.
- `FlightGetBadge` (17) has no official 3.4 class: `createChallengeCond` logs it as not
  implemented and builds nothing, so it is not built here either.

### Challenges (`mod.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChallengeIndex(pub u32);   // the script's first argument, unique per group
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChallengeId(pub u32);      // DungeonChallengeConfigData id

#[derive(Component, Default)]
pub struct ChallengeSlots(BTreeMap<ChallengeIndex, Challenge>);

/// On a dungeon scene: the dungeon row's `type` (`DUNGEON_EFFIGY`, ...); 050 inserts it at `enter`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SceneDungeonType(pub Arc<str>);

pub struct Challenge {
    pub index: ChallengeIndex,
    pub id: ChallengeId,
    pub kind: ChallengeType,
    pub group: Entity,
    pub scene: Entity,
    pub params: Vec<u32>,
    pub conds: Vec<(CondRole, Cond)>,
    pub state: ChallengeState,
    pub begin_ms: u64,
    pub viewers: BTreeSet<Uid>,
    pub father: Option<ChallengeIndex>,
    pub children: Vec<ChallengeIndex>,
    pub child_goals: Option<ChildGoals>,
    pub timer: Option<TimerId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeState { Created, Running, Paused, Finished(ChallengeResult) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeResult { Success, Fail }

pub struct ChildGoals { pub success: u32, pub fail: u32 }

pub fn begin(world: &mut World, group: Entity, index: ChallengeIndex, id: ChallengeId,
    params: Vec<u32>) -> Result<(), ChallengeError>;
pub fn finish(world: &mut World, group: Entity, index: ChallengeIndex, result: ChallengeResult,
    reason: FinishReason) -> Result<(), ChallengeError>;
/// Every running challenge of the scene, in group id then index order (050's settle).
pub fn finish_scene_challenges(world: &mut World, scene: Entity, result: ChallengeResult,
    reason: FinishReason);
/// (limit, elapsed) of a running or just finished challenge with a time limit (050's tower stars).
pub fn challenge_timing(world: &World, group: Entity, index: ChallengeIndex)
    -> Option<(Duration, Duration)>;
pub fn pause(world: &mut World, group: Entity, index: ChallengeIndex) -> Result<(), ChallengeError>;
pub fn add_progress(world: &mut World, group: Entity, index: ChallengeIndex, delta: u32)
    -> Result<(), ChallengeError>;
pub fn add_duration(world: &mut World, group: Entity, index: ChallengeIndex, seconds: i32)
    -> Result<(), ChallengeError>;
pub fn relax_time(world: &mut World, scene: Entity, seconds: u32);   // 050, item use
pub fn can_unload(world: &World, group: Entity) -> bool;              // 046's unload gate

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishReason { Conditions, Script, AllViewersLeft, GroupUnloaded, DungeonSettled, Gm }
```

`begin(group, index, id, params)`:

1. `id` must exist in `DungeonChallengeConfigData` (`ChallengeError::UnknownId`); `index` must not
   be running in the group (`AlreadyRunning`; the official server refuses a duplicate).
2. `compose(kind, params)`; `None` is `ChallengeError::Unsupported(kind)`.
3. Viewers are the group's `GroupViewers` at begin that the challenge is shown to: an empty
   `uid_set` shows it to all (046; official `recordToViewingPlayersOnChallengeBegin` through
   `foreachViewingChallengePlayers`).
4. Build the conditions at the scene's game time; schedule one game timer on the scene clock for
   the earliest deadline (`InTime`, `AllTime`, `KillFast`), payload = slot key.
5. State `Running`; send `DungeonChallengeBeginNotify` to viewers; emit `ChallengeStarted`.

Input routing: each input goes to every `Running` challenge of the scene, in group id then index
order. After each `apply`:

- `Progress(v)`: when the condition's `param_index` is not 0, send `ChallengeDataNotify {
  challenge_index, param_index, value: v }` to viewers (official
  `ChallengeCondition::internalNotifyChallengeData`); `v` is the class's own value, ported per
  condition class from `challenge_condition.cpp`.
- `Broken` on a Limit: finish `Fail`. `Met` on a Goal: when every Goal is met, finish `Success`.
  `Met` on `AllTime` makes every remaining goal count as met (survive style).
- A finished challenge ignores input. One input never finishes a challenge twice.

`finish`:

1. State `Finished(result)`; cancel its timer.
2. Time cost `now - begin` in seconds. Record the best value for the challenge's
   `recordType` (`CHALLENGE_RECORD_TYPE_IN_TIME`: smaller time is better) in `ChallengeRecords`;
   `is_new_record` when it improved.
3. Send `DungeonChallengeFinishNotify { challenge_index, is_success, finish_type, time_cost,
   current_value, is_new_record, challenge_record_type }` to viewers; send `ChallengeRecordNotify`
   when a record changed.
4. Raise `CHALLENGE_SUCCESS` or `CHALLENGE_FAIL` to the group, filled as official
   `ChallengeComp::finishChallenge` fills it: `source_name = index.to_string()` (scripts use the
   index as source, checked in AstaPS-Resource), `param1 = id`, `param2` = the seconds left on the
   challenge's time limit (official `checkAndGetChallengeLeftTime`; 0 without a limit),
   `param_str1` = the challenge's transaction number, `source_eid` = the current avatar of the
   group's owner player (`CurrentAvatar`, 041). The transaction number is made at begin as
   `"{owner_uid}-{begin_ms}"` (agent: official takes the owner's next log transaction number,
   `PlayerBasicComp::getNextTransNo`).
5. A child reports to its father (`ChildSettled`). Emit `ChallengeFinished`.
6. Remove the slot first (official `finishChallenge` erases it before anything else), so a
   script cannot query it in the success trigger.

Pause (`EVENT_CHALLENGE_PAUSE`, official `pauseChallengeByScript`): finish type `PAUSE`, state
`Paused`, timers stop, and `CHALLENGE_PAUSE` is raised with the same fields as step 4; there is no
resume in official.

Viewers leaving, as official `ChallengeComp::onGroupExitPlayerView`. 046 calls

```rust
pub fn on_group_exit_player_view(world: &mut World, group: Entity, uid: Uid, remaining: usize);
```

when a player stops viewing every member of the group (a teleport, walking out of range, leaving
the scene or the world):

- `remaining == 0`, the group's last viewer left: every challenge of the group finishes `Fail` with
  `AllViewersLeft`, except when the scene's `SceneDungeonType` is `DUNGEON_EFFIGY` or
  `DUNGEON_CHAR_AMUSEMENT` and the player is not transferring to another scene; there nothing
  finishes. A scene without `SceneDungeonType` (the open world) takes the first rule.
- Otherwise each running child challenge whose row sets
  `isSettleWhenAllRelatedPlayerExitSightAsChild`, and for which `uid` is the last of its begin-time
  viewers still viewing the group, finishes `Fail`; every other challenge keeps running.
- In both cases the leaving player gets `DungeonChallengeFinishNotify { challenge_index,
  is_success: false }` for the group's challenges it was shown (official `notifyOnGuestExit`), so
  its banner goes.

There is no unload gate (official has none): the last viewer leaving fails the group's
challenges first, and a suite clean fails them with events muted.

### Father and child challenges (`father.rs`)

```rust
pub fn create_father(world: &mut World, group: Entity, index: ChallengeIndex, id: ChallengeId,
    duration_s: u32, goals: ChildGoals) -> Result<(), ChallengeError>;
pub fn attach_child(world: &mut World, group: Entity, father: ChallengeIndex,
    child: ChallengeIndex, id: ChallengeId, params: Vec<u32>, goals: ChildGoals)
    -> Result<(), ChallengeError>;
pub fn start_father(world: &mut World, group: Entity, father: ChallengeIndex)
    -> Result<(), ChallengeError>;
```

A father is `FatherSuccInTime` built from `duration_s` and `goals`; children are `Created` until
`start_father` begins the father and then each child in attach order. The begin notify of a child
carries `father_index`. A father that finishes removes its children (official
`finishChallenge`: a running child gets a `STOP` stat log and no notify, event or settle).
7.2 `isSuccessWhenNotSettled` (best guess, see Open questions): a running child whose row sets
it settles as a success instead: its `DungeonChallengeFinishNotify` (`is_success`, `SUCC`) goes
to the viewers after the father's own finish, and that is all. No `CHALLENGE_SUCCESS` is raised
(agent: official raises none for an unsettled child, and the sandworm script spawns its chest on
the live child's success, which would pay out a failed dodge). No `ChallengeFinished` is emitted
either (orchestrator pick: official raises no event for an unsettled child, and world-dungeon's
`PassCond::FinishChallenge` and the daily `DAILY_FINISH_CHALLENGE` would count it as a success),
and nothing reaches the father's points, which are already settled. Unflagged children go as
official. The father's end touches a slot only while it holds that father's own child, so a
challenge a script began at a settled child's freed index stays. The flag covers only children
still running when the father settles: `clear` (official `finishUnfinishedChallenges`) and a
wipe walk the slots in ascending index order, so children below the father are walked first;
one whose fail breaks the father's `ChildFail` limit ends the father, and only the flagged
children still running then get the success (group 220136007, fail limit 1: on a wipe 261
fails and 260 gets the success, on a clear 260 fails and 261 gets it; the sandworm's father 666
sits below 667 and 668). The timer runs children before fathers, so a child with its own time
limit runs out first. `clear` keeps official's order. A finish raises its `CHALLENGE_SUCCESS` or
`CHALLENGE_FAIL` at once unless a Lua call is running or the group is still handling an event,
which then queues it (official `finishChallenge` calls `Group::handleEvent`, which caches the
event while the group's `processCachedEvent` runs). The event comes before the father counts the
child's points: the sandworm's survive child 667 fails at its 30 s, its trigger stops father 666
as a success, and the child's fail points then find no father. Official `finishChallenge` order,
kept: the event, the marked event (its time left read after the event, so a child whose trigger
stopped its father gets the no-father time, as official `getFatherTimeInfo` returns zeros), the
child's settle on its father, then the father's children. So a father's own fail trigger that
re-creates the father and attaches its children at the same indices finds the old children still
held (`AlreadyExists`), as official, and `clear` wipes a challenge a fail trigger began, as
official's `clear` empties the map after `finishUnfinishedChallenges`. A condition step or effect
left over from a finished run never reaches a challenge begun at the same index (official walks
the run's own conditions through weak pointers); the run is told apart by its `trans_no`. A
child's settle finds its father by index, as official `onChildSettle` does, so a father re-created
by the child's own trigger counts it.

### Trigger hook

046 calls `on_trigger_fired(world, group, slot, kind)` after every fired action; it routes
`CondInput::TriggerFired { group, tag: slot.script.tag }` when the trigger has a tag.

### Monster deaths

```rust
pub struct MonsterDeath { pub scene: Entity, pub group: GroupId, pub config: ConfigId,
                          pub monster: MonsterId, pub killer: Option<Uid> }
pub fn on_monster_died(world: &mut World, death: &MonsterDeath);
```

Called by 049's death pipeline before the group's `ANY_MONSTER_DIE` is raised, so a challenge
finished by the kill raises its success event first (official order: `ChallengeComp::onMonsterDie`
runs inside the die handling, before the group trigger queue drains; agent on the exact order).


### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum ChallengeError {
    #[error("challenge id {0} is not in DungeonChallengeConfigData")]
    UnknownId(u32),
    #[error("challenge type {0:?} is not supported")]
    Unsupported(ChallengeType),
    #[error("challenge index {0:?} is already running in this group")]
    AlreadyRunning(ChallengeIndex),
    #[error("challenge index {0:?} is not in this group")]
    NoSuchChallenge(ChallengeIndex),
    #[error("challenge {index:?}: {reason}")]
    BadParams { index: ChallengeIndex, reason: &'static str },
    #[error(transparent)]
    Group(#[from] GroupError),
}
```

### Functions for 053

`active_challenge` (`begin`), `create_father_challenge`, `attach_child_challenge`,
`start_father_challenge`, `stop_challenge(world, group, index, ChallengeResult)` (`finish` with
`Script`), `pause_challenge`, `add_challenge_progress`, `add_challenge_duration`,
`challenge_state(world, group, index) -> Option<ChallengeState>`. Each `ScriptLib` wrapper returns
0 on `Ok` and `-1` on `Err`, as the scripts test (`if 0 ~= ScriptLib.ActiveChallenge(...)`).

## Persistence

Tag `world-group/challenge-records`, scope `Group`, schema 1, on the group root (official
`GroupBin.challenge_record_list`):

```proto
message ChallengeRecordsCompBin { repeated ChallengeRecordBin records = 1; }
message ChallengeRecordBin {
  uint32 challenge_index = 1;
  uint32 challenge_id = 2;
  uint32 record_type = 3;
  uint32 best_value = 4;
}
```

Running challenges are runtime only; a group cannot unload while one runs, and a logout or world
shutdown fails them (agent: official also does not resume a challenge after a restart).

## Events and intents

Published (mechanism 1), types in this crate:

- `ChallengeStarted { scene_id, group_id, index: ChallengeIndex, challenge_id: ChallengeId,
  trans_no: String, uids: Vec<Uid> }`.
- `ChallengeFinished { scene_id, group_id, index, challenge_id: ChallengeId, trans_no: String,
  result: ChallengeResult, time_cost_s: u32, uids: Vec<Uid> }`: 050 (pass conditions and
  settle), watcher and quest through the seam (official `ChallengeFinishEvent`). `trans_no` is the
  run's own, so 053's exhibition writes held on one run are told from the next at the same index.

Consumed: 043's avatar and damage events and 044's `AbilityStateChanged` (listed in Depends
on), group trigger fires and group view exits (direct calls from 046), monster deaths (direct
call from 049). Script (mechanism 7): 053 calls the functions above.

## Packets

All sent to the challenge's viewers, from the settle that caused them:

- `DungeonChallengeBeginNotify { challenge_id, challenge_index, group_id, uid_list, param_list,
  father_index }`, before any `ChallengeDataNotify` for that challenge.
- `ChallengeDataNotify { challenge_index, param_index, value }` on every progress change.
- `DungeonChallengeFinishNotify`, then `ChallengeRecordNotify { group_id, challenge_record_list }`
  when a record changed, then the group's success or fail trigger effects. The trigger runs
  later in the same settle, so its notifies follow the finish notify in the batch.

No request is handled here.

## Data

- `DungeonChallengeConfigData` (7.2: 963 rows; `id`, `challengeType`, `recordType`,
  `interruptButtonType`, `isSuccessWhenNotSettled`, `teamAbilityGroupList`, text hashes): new
  `DungeonChallengeRow` in 017's `Dungeon` area, fields `id`, `challenge_type`, `record_type`,
  `is_success_when_not_settled`, `team_ability_group_list`, `interrupt_button_type`,
  `is_trans_back_when_interrupt`, `is_settle_when_all_related_player_exit_sight_as_child`. That last field is the 3.4 name; the
  7.2 data has no such column, so the resource pack seeds it from the official 3.4 server values
  (pack format 2.14: true on challenges 235 and 236, the temari ball rounds) and an older pack
  reads false.
- `DungeonPassExcelConfigData` (7.2: 405 rows): read by 050, not here.
- Types present in 7.2 data, by row count: `TriggerInTime` 314, `TriggerCount` 207,
  `KillCountInTime` 134, `FatherSuccInTime` 116; every type above appears except `ElementTrial`.
- `teamAbilityGroupList` (32 rows) grants team ability groups during a challenge;
  `interruptButtonType` (299 rows) and `isTransBackWhenInterrupt` (94) drive
  `DungeonInterruptChallengeReq`.

## Tests

Unit tests (as built):

- `kind.rs`: `kill_count_in_time_splits_time_group_and_count`,
  `param_index_matches_the_official_table_for_every_type`,
  `every_challenge_type_in_the_7_2_table_composes_or_is_refused_by_name`,
  `trigger_in_time_pads_missing_params_with_defaults`,
  `trigger_in_time_fly_pads_its_time_group_with_the_own_group`,
  `guard_hp_adds_its_time_dec_only_past_four_params`,
  `a_condition_reading_past_the_params_is_refused`, `element_trial_is_unsupported`.
- `cond.rs`: one test per condition rule, among them `in_time_breaks_at_its_deadline`,
  `kill_count_counts_only_its_group`, `kill_fast_breaks_when_a_kill_is_too_slow`,
  `die_less_breaks_on_one_more_than_allowed`, `a_trigger_condition_counts_only_its_tag`,
  `guard_hp_breaks_below_its_percent`, `cur_succ_sets_points_and_sum_succ_only_lowers_to_one`,
  `an_inherited_in_time_runs_the_father_limit_from_its_own_start`,
  `an_inherited_in_time_without_a_father_window_times_out_at_once` and
  `child_points_saturate_instead_of_overflowing`,
  `unnatural_count_starts_met_and_counts_its_group_to_its_limit`.
- `mod.rs` (lifecycle, father and record tests share its harness):
  `a_timed_kill_challenge_succeeds_on_its_last_kill`,
  `a_challenge_fails_once_when_its_time_runs_out`,
  `starting_an_index_already_in_the_group_is_refused`,
  `unknown_ids_and_unsupported_types_are_refused`, `a_better_time_updates_the_record`,
  `a_script_stop_raises_its_event_but_sets_no_record`,
  `pause_finishes_with_a_pause_banner_and_event`,
  `a_trigger_count_challenge_counts_its_tagged_trigger`,
  `an_avoid_trigger_challenge_meeting_its_goal_waits_for_its_script_to_win`,
  `an_avoid_trigger_challenge_fails_when_its_avoid_trigger_reaches_its_limit`,
  `lua_progress_completes_a_lua_count_challenge`,
  `add_duration_moves_the_deadline_and_set_duration_replaces_it`,
  `the_last_viewer_leaving_fails_the_challenge`,
  `a_guest_leaving_view_keeps_the_challenge_and_gets_a_finish_notify`,
  `a_suite_change_fails_the_running_challenges_while_events_are_muted`,
  `a_challenge_only_counts_deaths_of_its_own_group`, `records_round_trip_with_their_group`,
  `children_start_with_their_father`, `enough_child_successes_complete_the_father`,
  `cur_succ_completes_a_father_and_drops_its_children`,
  `a_flagged_child_fails_when_its_last_related_player_leaves`,
  `an_inherited_child_times_out_before_its_father`,
  `a_guest_walking_into_a_running_challenge_gets_its_banner_each_time`,
  `a_new_record_goes_to_the_owner_alone_and_a_guest_gets_them_all_on_sight`,
  `a_view_reset_fails_the_challenges_of_the_last_viewer`,
  `a_survive_challenge_fails_only_once_the_whole_team_is_dead`,
  `each_death_counts_toward_die_less_and_one_past_its_limit_fails`,
  `only_an_avatar_turning_frozen_counts_toward_frozen_less`,
  `a_player_away_from_the_group_neither_dies_nor_freezes_into_its_challenges`,
  `a_guest_near_the_group_dies_and_freezes_into_its_challenges`,
  `a_wipe_fails_a_fail_on_wipe_father_before_its_survive_child`,
  `a_guarded_gadget_falling_below_its_limit_fails_the_challenge`,
  `a_guarded_gadget_dying_fails_the_challenge`,
  `a_flagged_child_still_running_when_its_father_ends_settles_as_success`,
  `a_father_end_leaves_a_challenge_begun_at_its_settled_child_index`,
  `a_host_interrupt_fails_the_challenge_with_its_event`,
  `a_host_button_refuses_a_guest_and_a_row_without_one_refuses_everyone`,
  `an_interrupt_needs_a_known_row_a_loaded_group_and_a_running_index`,
  `a_trans_back_row_moves_the_interrupter_to_the_group_entry`,
  `a_running_challenge_holds_its_team_ability_groups_until_it_ends`,
  `a_guest_gets_the_team_ability_groups_on_sight_and_loses_them_out_of_view`,
  `a_child_dropped_at_its_father_end_gives_back_its_team_ability_groups`,
  `finishing_the_players_challenges_fails_every_group_its_viewers_see`,
  `a_father_start_fails_the_rest_but_keeps_itself_and_its_children`,
  `a_time_mark_waits_for_the_finish_and_carries_the_seconds_left`,
  `a_gather_mark_is_raised_at_once_on_each_counted_trigger_and_at_the_finish`.
- `interrupt.rs`: `a_button_lets_through_everyone_but_a_host_button_only_the_world_owner`.
- `mark.rs`: `marks_match_the_lua_table_codes`, `a_time_mark_carries_the_seconds_left_and_no_limit`,
  `a_gather_mark_carries_the_last_gadget_die_trigger_count_and_limit`; `cond.rs`:
  `only_a_trigger_of_its_event_reports_a_fire_count_and_limit`.
- world-gadget `monster/death.rs`: `a_challenge_counts_the_kill_of_the_last_member_in_sight`.
- world-scene `aoi/system.rs`: `a_view_reset_misses_the_whole_view_then_runs_the_exit_hooks`.
- `open-shen-script` `fns/challenge.rs`: `active_challenge_starts_once_per_index`,
  `stop_and_pause_answer_minus_one_once_the_challenge_is_gone`,
  `start_challenge_reads_its_params_and_lua_progress_finishes_it`,
  `durations_and_marks_need_a_running_challenge`, `a_father_completes_through_cur_succ`,
  `active_challenge_restarts_a_running_index_its_viewers_see`.
- Not built: the plan's unload, effigy and 050 timing tests, whose code official does not have
  or 050 owns.

In-game checks live in `docs/CATALOGUE.md` (8, the DUN challenge features) under the feature
each proves:

- `mod.rs`: DUN-1 (the timed kill banner and the Kairagi challenge 180), DUN-2 (time out),
  DUN-4 (teleport away and the co-op view exits and joins), DUN-9 (`CHALLENGE_GUARD_HP`),
  DUN-10 (`CHALLENGE_MONSTER_DAMAGE_COUNT`), DUN-14 (the sandworm father and children), DUN-7
  (`CHALLENGE_SURVIVE`, `CHALLENGE_KILL_COUNT_FROZEN_LESS`), DUN-8 (`CHALLENGE_DIE_LESS_IN_TIME`).
- `record.rs`: DUN-16.

## References

- hk4e-sources: `gameserver/src/dungeon/challenge_comp.cpp` (`beginChallenge`,
  `buildConditionAndParams`, `finishChallenge`, `onMonsterDie`, `onTriggerFired`,
  `createFatherChallenge`, `attachChildChallenge`, `startFatherChallenge`,
  `onGroupExitPlayerView`, `notifyOnGuestExit`, `checkAndGetChallengeLeftTime`,
  `delFinishedChallengeInScene`, `Challenge::isLastViewingRelatedPlayer`),
  `gameserver/src/dungeon/challenge_condition.cpp`
  (one class per condition kind), `gameserver/src/dungeon/dungeon_condition.cpp`
  (`DungeonCondKillGroupMonster` and the other kinds),
  `hk4e_data/src/txt_data_auto/DungeonExcelConfig.gen.cpp` (`ChallengeType`, `ChallengeCondType`,
  `ChallengeRecordType`, `DungeonCondType` names and values),
  `hk4e_proto/src/server_only/bin.block.pb.cc` (`ChallengeRecordBin`).
- Grasscutter: `src/main/java/emu/grasscutter/game/dungeons/challenge/WorldChallenge.java`,
  `game/dungeons/challenge/factory/ChallengeFactory.java`,
  `game/dungeons/challenge/trigger/InTimeTrigger.java`, `trigger/GuardTrigger.java`,
  `game/dungeons/challenge/enums/ChallengeCondType.java`.
- AstaPS: `src/main/java/emu/grasscutter/game/dungeons/challenge/WorldChallenge.java`.
- AstaPS-Resource: group scripts calling `ScriptLib.ActiveChallenge`, `CreateFatherChallenge`,
  `AttachChildChallenge`, `StartFatherChallenge` (argument shapes).
- animegamedata2: `ExcelBinOutput/DungeonChallengeConfigData.json`,
  `ExcelBinOutput/DungeonPassExcelConfigData.json`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_dungeon.proto`.

## Tasks

- [x] `DungeonChallengeRow` in 017's dungeon area, with a parse test on an inline row.
- [x] `kind.rs`: composition tests red, then `compose` with the index lists from the official
  function.
- [x] `cond.rs`: one test per rule, then `Cond::apply`.
- [x] `mod.rs`: lifecycle tests with a fake scene clock, then `begin`, input routing, `finish`,
  `on_group_exit_player_view`.
- [x] Identify which official finish stat reason skips the success or fail event in
  `finishChallenge` (the branch on value 2) and copy it.
- [x] `notify.rs`: begin, data and finish notify builders (in `mod.rs`).
- [x] `father.rs`: tests, then father and child functions.
- [x] `record.rs` with its persist entry and proto.
- [x] Stand-ins until 043: `LifeStateChanged`, `AbilityStateChanged`, `HpRatioChanged`;
  `Depends on` updated.
- [x] Subscribe to 043's events once 043 is on main, and build the types that wait on them. Built:
  `crates/open-shen-world-group/src/challenge/mod.rs` takes world-combat's `LifeStateChanged`,
  `HpRatioChanged` and `CreatureDamaged`; the types still refused wait on recovery, not on 043.
- [x] `INDEX.md` with the in-game items.
- [x] The 16 Challenge `ScriptLib` functions in `open-shen-script` (`fns/challenge.rs`).
- [x] v72 `ChallengeRecord.challenge_record_type` (7) and `best_value` (12) recovered.
- [x] `DungeonInterruptChallengeReq` (`challenge/interrupt.rs`, DUN-5).
- [x] `teamAbilityGroupList` on the viewers while a challenge runs (`challenge/team_ability.rs`,
  DUN-74).
- [x] `finish_players_challenges` before `ActiveChallenge`, `StartChallenge` and `start_father`
  (DUN-75).
- [x] `ChallengeMarked` from the mark, counted triggers and finishes (`challenge/mark.rs`, DUN-76).

## Open questions

- Which official `ChallengeFinishReason` is 2, the reason `finishChallenge` raises no success,
  fail or pause event for: `CLIENT` (the activities' client stops) or `EXIT_VIEW` (`clear` on the
  last viewer leaving). The names are known (`NONE`, `SCRIPT` = 1, `EXIT_VIEW`, `CLIENT`), the
  order of the last two is not. Built as if `EXIT_VIEW` raises its events (the view-exit fail
  keeps raising `CHALLENGE_FAIL`); settle with the 3.4 server binary's enum, or server-only data of
  a walk-out fail and whether the group's fail trigger runs. Answered (human, 11-28-2026): keep
  it, only `Stop` skips the event and a client interrupt raises the fail, as built.

- The 7.2 `DungeonChallengeConfigData` flags 42 rows `isSuccessWhenNotSettled` (the sandworm's
  2012002 and 2012003, `DIE_LESS_IN_TIME` 110154 and 110179), a column 3.4 lacks. Answered
  (human, 11-21-2026), built as a best guess while the client reader is recovered:
  a flagged child still running when its father ends settles
  as a success, without a script event or `ChallengeFinished` (Father and child challenges). What
  supports it: in official 3.4 a child settles (`onChildSettle`) on every finish, a timeout
  included, and only a child still running when its father ends goes unsettled (`STOP` stat log;
  official `fillChildChallengeBrief` reports it with the live `is_success`, false); the flagged
  rows are mostly constraint types (`DIE_LESS_IN_TIME` 16, `TRIGGER_COUNT` 9, `TRIGGER_IN_TIME` 9,
  `KILL_COUNT_FAST` 5, `SURVIVE_IN_TIME` 2, `SURVIVE` 1), and none has a record type.
  Client reader, static evidence: the 7.2 challenge row class is `CIKKHCBLBDC`, its reader
  `CNLIBMNOALB` (RVA `0xA2D4CD0`). Its eight bools (`isBlockTopTimer`, `isForwardTiming`,
  `isSuccessWhenNotSettled`, `isTransBackWhenInterrupt`, the four `no*Hint`) are separate bytes at
  0x3C to 0x3F and 0x58 to 0x5B, each behind its own presence bit of the row's mask (0x4000,
  0x40000000, 0x10, 0x20000; 0x2000000, 0x200000, 0x100, 0x1000000), not a packed bit mask as
  earlier noted. Settled by the live trace of 11-28-2026 (Progress): `isSuccessWhenNotSettled` is
  byte 0x59 (`MOBCJOBPEDF`), every other flag has its own byte, and the client holds the pack's
  values, so the pack's keys and the server's reads stand. Still open: what the client shows when
  a father ends over a running flagged child (DUN-15's in-game check, or a trace of the byte's
  users `AFHGCLFGNOM` and `CHGOOIEBJNI`), and what the official 7.2 server sends then (079).

## Progress

- [11-19-2026] (01:15:23) Human answer, "Catalogue wins": 053's catalogue tags the challenge
  functions M2, so this plan's slice for them moves into M2 (002): `DungeonChallengeRow`,
  `kind.rs`, the lifecycle in `mod.rs` and `timer.rs`, `father.rs`, `notify.rs`, `record.rs`, the
  trigger hook, 049's monster deaths and the conditions with M2 inputs (`InTime`, `AllTime`,
  `KillCount`, `KillMonster`, `KillFast`, `TimeInc`, `TimeDec`, `Trigger`, `ChildSucc`,
  `ChildFail`, `Unnatural`, `Lua`). M3 keeps the conditions fed by 042, 043 and 044 (`Survive`,
  `DownLess`, `BeatenLess`, `DieLess`, `FrozenLess`, `GuardHp`, the damage, reaction and shield
  counters), the 043 subscription and `teamAbilityGroupList`.
- [11-19-2026] (03:28:24) Review fixes: an inherited child `InTime` times out by itself; a
  player's first sight of a group shows its running challenges and records; a new record goes to
  the owner alone; freezes route by the groups in sight; the kill counts before the despawn; a
  view reset runs the exit hooks; child points saturate. Merge after `feat/world-ability-actions`
  (the protocol pointer carries its ability mappings).
- [11-19-2026] (03:39:23) Second review fix: a challenge's `viewers` and `ChallengeStarted` hold
  only the group viewers it is shown to, so a child with a `uid_set` leaves other players out.
- [11-19-2026] (04:23:29) Design, `feat/world-group-challenge-combat`: `MONSTER_DAMAGE_COUNT` (type
  14) as official `ChallengeCondMonsterDamageCount`. `compose` gives one `MonsterDamageCount`
  condition, `param_index` 1, reading script param 0 (the target), display `[0]`. The condition
  starts `NONE`; each hurt adds `(int)final_damage` when it is above 0, sends the total and meets
  at the target. Input: world-combat's `CreatureDamaged`, routed as `Creature::doHurt` does, to
  the hurt monster's own group (`FromGroup`) only, and counted only when the attacker is an
  avatar (`findTopOwnerOrSelf` is an `Avatar`; client gadgets are not in the world, so a summon's
  hit never reaches here). Unit tests: the composition, the condition rule, and the routing (an
  avatar's hit on a group monster counts, a monster's hit or a hit outside the group does not).
  In-game check on `challenge/mod.rs`. Not built, with reasons: the reaction counters and
  `FREEZE_ENEMY_IN_TIME` (official feeds them from `META_TRIGGER_ELEMENT_REACTION`, whose
  `element_reaction_type`, `element_source_type` and `element_reactor_type` are not recovered in
  any supported client version; 7.2 knows only `hit_index`, 6.5 to 7.0 also
  `trigger_entity_id`), `SHEILD_ABSORB_DAMAGE_COUNT` (official
  raises `onShieldAbsorbDamage` only from the server-computed `onBeingHit` of
  `GlobalMainShieldMixin` and `EliteShieldMixin`, which needs 045's S4 recompute and the 7.2
  `AbilityMixinGlobalShield.max_shield`, not recovered), and `teamAbilityGroupList` (official
  `PlayerAbilityGroupComp` team groups need 044's ability group runtime, unbuilt, and
  `BinOutput/AbilityGroup` loading). Those types stay refused at begin.
- [11-19-2026] (04:34:45) Built as designed: `CondKind::MonsterDamageCount`, its `compose` row and
  `Cond::on_creature_hurt`, `challenge::on_creature_damaged` on world-combat's `CreatureDamaged`.
  Tests `monster_damage_count_reads_and_shows_its_target`,
  `monster_damage_count_adds_whole_damage_and_meets_at_its_target`,
  `an_avatar_hitting_a_group_monster_counts_toward_its_damage_challenge`,
  `a_damage_challenge_ignores_monster_hits_avatar_hurts_and_other_groups`; in-game check on
  `challenge/INDEX.md`, unticked. One order differs from official: `CreatureDamaged` is emitted
  before the hit's HP change, so a killing hit counts its damage before the kill; no type mixes
  the two conditions, so no challenge can tell.
- [11-19-2026] (05:09:16) Review fixes: the Depends text names `CreatureDamaged` as the damage
  type's input, and the reaction counters' blocker is the unrecovered reaction, source and reactor
  types (`trigger_entity_id` is known in 6.5 to 7.0). 043 carries the forwarding fixes.
- [11-19-2026] (10:39:42) Routing tests, `test/world-group-challenge-routing`: avatar deaths
  (`Survive`, `DieLess`), freezes (`FrozenLess`) and gadget HP and death (`GuardHp`) reach the
  challenge inputs as official routes them, near players count and far ones do not, and a wipe
  fails a `fail_on_wipe` father before its `SURVIVE_IN_TIME` child, which goes without its own
  fail. No routing bug found. In-game checks on `challenge/INDEX.md`, unticked; the
  `DIE_LESS_IN_TIME` one waits on `EVENT_SELECT_DIFFICULTY`, which nothing raises yet.
  `isSuccessWhenNotSettled` added to the open questions.
- [11-19-2026] (10:47:35) Review fixes: the sandworm wipe check keeps under 5 hits and reloads
  the group before the next run, the die-less check names child 110154 (index 110254), the
  scene 40021 check waits on `ScriptLib.AutoMonsterTide` and the frozen-less one on a way to add
  a suite, and the `isSuccessWhenNotSettled` question notes the field is already parsed.
- [11-19-2026] (11:11:54) `ScriptLib.AutoMonsterTide` is bound (046), so the scene 40021 check
  is runnable. The die-less check stays blocked: official 3.4 raises `EVENT_SELECT_DIFFICULTY`
  only from activity handlers (Aster's `selectAsterMidDifficulty`, `DuelHeartActivity`,
  Electrohercules, the arena challenge and the Irodori gallery), none of which owns group
  133001575, and the maintainer-supplied 7.2 version dump has no command carrying a difficulty
  (its command list lacks even `SelectAsterMidDifficultyReq`), so the request the 7.2 client
  sends at gadget 575010 cannot be recovered.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#challenge-settle-and-counting`.
- [11-19-2026] (22:36:17) Client recovery, kept out of 079: the exit-sight settle rule is official
  3.4 (`challenge_comp.cpp` reads `is_settle_when_all_related_player_exit_sight_as_child` from
  `DungeonExcelConfig`), so only its 7.2 `DungeonChallengeConfigData` column is missing, to locate
  through the 3.4 name in 018's name map.
- [11-20-2026] (11:36:24) `UnnaturalCount` traced, human answer "KEEP, find its source": the
  roadmap's `Unnatural` is official `ChallengeCondUnnaturalCount` (`ChallengeCondType` 9,
  `challenge_condition.cpp`). Official `buildConditionAndParams` and `startFatherChallenge` never
  create it, and the 7.2 client knows the same 25 challenge types, so no row reaches it. It counts
  every monster death of its group (0: any) with no cause check, meets at its limit and calls
  `setMeet` already at init. Not built (unreachable); the design's `DeathCause` is dropped as
  non-official, and the rule text says so.
- [11-20-2026] (11:36:24) `isSuccessWhenNotSettled`, human answer "verify via 7.2 client, then
  build": not settled by static recovery, so nothing built; the open question records what was
  found and why the timed-out-child-succeeds pick is not supported.
- [11-21-2026] (00:36:08) `SceneDungeonType` built in `challenge/mod.rs`, inserted by 050's
  `enter`: when the last viewer of a group in a `DUNGEON_EFFIGY` or `DUNGEON_CHAR_AMUSEMENT`
  dungeon looks away, the challenge stays unless that player is transferring to another scene
  (official `ChallengeComp::onGroupExitPlayerView`).
- [11-21-2026] (19:39:47) Design, `feat/world-group-challenge-7x-flags`, from the human answers
  "build the best guess now and keep trying to recover the client reader" and "build it anyway":
  `isSuccessWhenNotSettled` settles a flagged child still running when its father ends as a
  success (notify and `ChallengeFinished`, no script event, no father points), per Father and
  child challenges; `UnnaturalCount` as official `ChallengeCondUnnaturalCount`, per Conditions,
  reusing `KillCount`'s state with its own start. Unit tests: the condition rule in `cond.rs`,
  the father end in `mod.rs` with a flagged and an unflagged child. In-game check on
  `challenge/INDEX.md`, unticked.
- [11-21-2026] (19:47:08) Built as designed: `CondKind::UnnaturalCount` shares
  `KillCount`'s state and starts `MeetFinished`; `Challenge::success_when_not_settled` from the
  row, and a father's finish settles each flagged running child through `finish` with
  `FinishStat::Stop`, which now skips the script event as `ClientInterrupt` does. Tests
  `unnatural_count_starts_met_and_counts_its_group_to_its_limit` and
  `a_flagged_child_still_running_when_its_father_ends_settles_as_success`; the sandworm wipe
  check now expects both flagged children's success finishes, and a new unticked check covers
  the dodge failure over the live child. Client reader traced to `CIKKHCBLBDC::CNLIBMNOALB`;
  the byte of the flag is still unknown (Open questions).
- [11-21-2026] (15:12:40) Review fixes: an unsettled flagged child sends only its finish notify,
  no `ChallengeFinished` (orchestrator pick), and a father's end settles or drops a slot only
  while it holds its own child (tests
  `a_flagged_child_still_running_when_its_father_ends_settles_as_success`,
  `a_father_end_leaves_a_challenge_begun_at_its_settled_child_index`). Father and child
  challenges states that a child indexed below its father fails before the flag applies; the
  sandworm timeout check expects 2012002's success finish; 079's entry has a dated line.
- [11-21-2026] (15:40:00) Orchestrator fix from the second review: the 15:12:40 line's "a child
  indexed below its father fails before the flag applies" overstated it; only children walked
  before the father's `ChildFail` limit breaks fail first, the rest still running get the
  success (220136007 on a clear: 260 fails, 261 succeeds).
- [11-22-2026] (11:08:19) Task boxes synced with main: the 043 subscription ticked
  (`crates/open-shen-world-group/src/challenge/mod.rs`, with `Survive`, `FrozenLess`, `GuardHp`,
  `DieLess` and `MonsterDamageCount` built). Left open: "Full gate green", since no gate was run for
  this sync. Docs only.
- [11-23-2026] (16:10:12) Lead in-game R01.48: Valley of Remembrance I's (5008) timed challenge
  ran out with `DungeonChallengeFinishNotify` `{challenge_index 1, finish_type FAIL, time_cost
  300}`, field for field official 3.4 `finishChallenge` (no record type or value on a fail), and
  the group's Lua reset the device, but the 7.2 client showed no "Challenge Failed" banner. The
  7.2 numbering matches the dump and AstaPS (which also sends `challenge_record_type` 2 and
  `current_value` on a fail, not official). What the 7.2 client needs to show the banner is a
  client recovery question; nothing built (`fix/game-ingame-r01-r03-fails`).
- [11-26-2026] (00:02:32) Design, `feat/world-group-challenge-interrupt-and-team-abilities`, the
  four open DUN 8.1 items, from hk4e-sources `dungeon_handler.cpp`, `challenge_comp.cpp`,
  `challenge_condition.cpp`, `group.cpp` and `player_avatar_comp.cpp`:
  - Correction: `finishChallenge`'s event skip tests its `reason` argument against 2, not the
    stat (the decompiled `HIDWORD(stat_reasona)` is the `reason` slot of the frame), and
    `finishChallengeByClient` passes reason 0 (`NONE`) with stat 2. A client interrupt raises the
    fail event like any other fail. `FinishStat::ClientInterrupt` no longer skips it; only the
    agent-picked `Stop` does. Which `ChallengeFinishReason` is 2 (`CLIENT` or `EXIT_VIEW`) is not
    recovered (Open questions).
  - DUN-5, `challenge/interrupt.rs`, world-group's request handler (not 050's, as the handler
    reads only the scene's active group): the request's `challenge_id` row must exist and carry an
    `interruptButtonType`; `INTERRUPT_BUTTON_TYPE_HOST` needs the sender in its own world. The
    group is the active one of the sender's scene, the index must be running, then `finish` with
    `Fail`, `FinishReason::None`, `FinishStat::ClientInterrupt`. When the running challenge's own
    row sets `isTransBackWhenInterrupt`, the sender moves to the group's block entry `pos` with
    its last valid rotation, `TransferReason::ChallengeInterruptBack`
    (`ENTER_REASON_CHALLENGE_INTERRUPT_BACK`, 81). Any refusal answers `FAIL` (-1); success
    echoes the request's three ids. Unit tests: the button rule (pure), a host interrupt ending
    the challenge with its fail event, a guest refused on a host button, an unknown index
    refused, the trans back.
  - DUN-74, `challenge/team_ability.rs`: official `operatePlayerAbilityGroup` with the row's
    `teamAbilityGroupList` as world-ability team groups. Granted at begin to the group's viewers
    the challenge is shown to, taken at every finish from the group's viewers it is shown to and
    from a child dropped at its father's end, granted to a player on first sight of the group and
    taken on its view exit. The 3.4 single `abilityGroupName` (none-filter) has no 7.2 column and
    is not read. Unit tests: begin grants and finish takes; a guest gets them on sight and loses
    them on leaving view.
  - DUN-75: `finish_players_challenges(world, group, exclude_father)`, official
    `Group::finishAllPlayersChallengesInGroup`: for every viewer of the group, every group that
    viewer sees fails its challenges (`FinishReason::None`, `FinishStat::ExitSight`), except the
    excluded father and its children. `ActiveChallenge` and `StartChallenge` call it before
    `begin` (so a running index is failed and begun again, as official), `start_father` after
    its conditions are built, excluding itself. Unit tests: a second group's challenge fails when
    another starts; a father start keeps itself and its children; the script restart.
  - DUN-76, `challenge/mark.rs`: official `tryTriggerMarkedEvent` as the `ChallengeMarked`
    event (group id, `EventMark`, value, limit, success, reason, the world owner's uid). Raised by
    `set_event_mark` (marks 2 and 4 only, as official skips the time marks on init), by every
    `finish` except `Stop` and by each counted trigger before its verdict. The time marks (1, 3)
    carry the seconds left; the gather marks (2, 4) the fire count and limit of the last trigger
    condition counting `EVENT_ANY_GADGET_DIE`; mark 0 and unknown marks raise nothing. No 7.2
    activity listens yet (flight and sprint boat are not built), so there is no in-game check.
    Unit tests: the value rules per mark (pure), init skips the time marks, a counted trigger
    and a finish raise it.
  - In-game checks on DUN-5 and DUN-74 in `docs/CATALOGUE.md`, unticked.
- [11-26-2026] (00:25:56) Built as designed: `challenge/interrupt.rs` (world-group's
  `DungeonInterruptChallengeReq` handler, with world-scene's new
  `TransferReason::ChallengeInterruptBack`), `challenge/team_ability.rs`,
  `finish_players_challenges` (called by the script's `ActiveChallenge` and `StartChallenge` and by
  `start_father`), `challenge/mark.rs` with `Effect::Marked` from a counted trigger;
  `DungeonChallengeRow` reads `interruptButtonType`, `isTransBackWhenInterrupt` and
  `teamAbilityGroupList`. Tests in the Tests list. In-game checks on DUN-5 (group 133106541's
  challenge 259, and a co-op guest refused) and DUN-74 (dungeon 7703's challenge 2010037),
  unticked; none for DUN-75 (no 7.2 spot found where a player starts a second challenge with
  one running in view) or DUN-76 (no 7.2 activity listens to the event yet).
- [11-26-2026] (06:45:12) on `fix/world-gadget-blossom-claims-and-difficulty` (DUN-8): the 11-19
  note was wrong that no activity owns group 133001575. Official 3.4 raises its
  `EVENT_SELECT_DIFFICULTY` from `StartArenaChallengeLevelReq` (`ArenaChallengeActivity::
  startArenaChallengeLevel`, then `ArenaChallengeGallery::notifySelectDifficultyEvent`: `param1`
  the gadget's config id, `param2` the level, `param3` the arena challenge id, as the group's
  conditions read 575010, the difficulty and 1). The 7.2 data keeps the whole selector: the
  group's Lua, `ActivityArenaChallengeExcelConfigData` arena challenge 1 on gallery 5001 under
  schedule 5019001, its preview row centred on gadget 575010, and cond 5019001, whose meet exec
  loads 133001575 and 133001576 (062's cond execs run it once the operator calendar opens
  activity 5019, `NEW_ACTIVITY_ARENA_CHALLENGE`). Not built: 081 pairs no 7.2 type with
  `StartArenaChallengeLevelReq`, so no client request can reach the raise. Once it is recovered,
  the build is official's checks in order (the activity open, else `ACTIVITY_CLOSE`; own world,
  else `NOT_IN_SELF_SCENE`; not co-op, else `MP_IN_MP_MODE`; the arena row by schedule, id and
  level and its gallery row, else `NOT_FOUND_CONFIG`; the level's open time and an extra level's
  normal watchers, else `FAIL`; no arena gallery running, else
  `ARENA_ACTIVITY_ALREADY_STARTED`; the gadget, else `ENTITY_NOT_EXIST`), gallery 5001 started,
  then the event on the gallery's group. DUN-8's check stays unticked, not run.
- [11-26-2026] (08:30:00) On `feat/resources-named-key-readers`: the exit-sight settle flag is
  server data after all (the 7.2 table has no column for it, see 018), so the resource pack seeds
  `isSettleWhenAllRelatedPlayerExitSightAsChild` on every `DungeonChallengeConfigData` row from
  the official 3.4 values, true on 235 and 236 (`TemariChallenge.lua`'s hide and find ball
  children), pack format 2.14. The settle rule already read the row; resources test
  `a_challenge_row_reads_the_exit_sight_settle_flag_under_its_3_4_name`. In-game check under
  DUN-14, unticked.
- [11-26-2026] (09:10:55) Client recovery on `fix/proto-v72-recovery-batch-1` (009): the 7.2 client has no `StartArenaChallengeLevelReq`
  or `Rsp` (7.1's 26836 and 21838 are gone; the arena levels start on a newer unmapped pair), so
  the arena path official 3.4 raises `EVENT_SELECT_DIFFICULTY` from does not exist on 7.2 either.
  `ArenaChallengeMonsterLevel` maps `arena_challenge_id` 1 and `arena_challenge_level` 2.
  DUN-8 stays blocked as before.
- [11-26-2026] (19:33:49) Design, `feat/world-group-challenge-down-beaten-flight-conds` (DUN-80),
  from hk4e-sources `challenge_condition.cpp`, `challenge_comp.cpp`, `avatar.cpp` and
  `group.cpp`: `CondKind::DownLess` (7) and `CondKind::BeatenLess` (8) as official
  `ChallengeCondDownLess` and `ChallengeCondBeatenLess`, per Conditions, with
  `Cond::on_avatar_down` and `Cond::on_avatar_beaten`. `BeatenLess` keeps official's init (param
  0 is the starting count, the limit stays 0, so the first hit fails it). Nothing feeds them, as
  in official: `ChallengeComp::onAvatarDown` has no caller, and `Avatar::doHurt` hands
  `onAvatarBeaten` only to the avatar's own group (`Entity::getGroup`, set only by
  `Group::addEntity`, which never takes an avatar). The 043 note that `DownLess` counts
  `AvatarDied` is a plan guess official does not follow. `compose` is unchanged: no 3.4 type
  composes conditions 7, 8 or 17, and the 7.2 `DungeonChallengeConfigData` uses only the same 25
  types. `FlightGetBadge` (17) stays unbuilt: official 3.4 has no class for it. Unit tests in
  `cond.rs`, one per condition; no in-game check, since no 7.2 challenge can reach them.
- [11-26-2026] (19:41:08) Built as designed: `CondKind::DownLess` and `CondKind::BeatenLess` in
  `kind.rs`, their states and `Cond::on_avatar_down` and `Cond::on_avatar_beaten` in `cond.rs`.
  Tests `down_less_breaks_at_its_limit`,
  `beaten_less_starts_at_its_param_and_breaks_on_the_first_hit` and
  `down_and_beaten_less_need_their_param`, seen failing first on the `todo!()` stubs. DUN-80 is
  done; no in-game check, as no 7.2 challenge composes the conditions.
- [11-27-2026] (02:55:37) Client recovery on `fix/proto-v72-undecided-cmd-ids` (009): the 7.2
  arena level start is two requests, 21238 (answered on 8517) and then 1151 (answered on 28646)
  with the same arena id and level, and neither is 3.4's `StartArenaChallengeLevelReq` with its
  gadget entity. Which one, if either, takes the base name is a question for a human; DUN-8 stays
  blocked.
- [11-27-2026] (03:17:34) Design, `feat/world-group-arena-two-step-start`, from the assumed human
  answer to the 02:55:37 question (base gains the 7.2-only pair, the second request carrying the
  3.4 level start) and hk4e-sources `activity_handler.cpp` (`onStartArenaChallengeLevelReq`),
  `arena_challenge_activity.cpp` (`startArenaChallengeLevel`, `getLevelOpenTime`),
  `arena_challenge_gallery.cpp` (`notifySelectDifficultyEvent`), `base_gallery.cpp`
  (`notifyGroupEvent`) and `ActivityArenaChallengeExcelConfig.cpp` (the normal level watchers):
  - Base commands 1862 to 1865: `CheckArenaChallengeLevelReq` (21238) and its `Rsp` (8517),
    `EnterArenaChallengeLevelReq` (1151) and its `Rsp` (28646); each request carries
    `arena_challenge_id` and `arena_challenge_level`, each reply `retcode` and the same pair
    echoed (009).
  - 062: `ArenaChallengeRow` (`ActivityArenaChallengeExcelConfigData`: schedule, arena id, level,
    gallery, watcher, `isExtraLevel`) in `ActivityTables::arena_challenges`, and
    `ArenaChallengePreviewRow` (`ActivityArenaChallengePreviewExcelConfigData`: schedule and
    `centerPosList`, `center` only from three numbers) in `arena_challenge_previews`; feature-activity's
    `arena_challenge.rs` with `ArenaLevel`, `opening_arena` (the opening `ARENA_CHALLENGE`
    record, else `ACTIVITY_CLOSE`) and `level_gallery` (the row by schedule, id and level and its
    gallery row, else `NOT_FOUND_CONFIG`; before the schedule's begin by open day, the open day
    being the arena id, `FAIL`; an extra level needs every normal level watcher of its arena
    finished, else `FAIL`, and `NOT_FOUND_CONFIG` when the arena has no normal level).
  - The game seam's `arena_challenge.rs` answers both requests. `check_start` runs official's
    order: `opening_arena`, the requester owns the world (`NOT_IN_SELF_SCENE`), the world is not
    co-op (`MP_IN_MP_MODE`), `level_gallery`, the owner's main world scene (`FAIL`), no arena
    gallery this player started still held by world-play (`ARENA_ACTIVITY_ALREADY_STARTED`).
    `CheckArenaChallengeLevelReq` is answered after `check_start` alone, the readiness check.
    `EnterArenaChallengeLevelReq` goes on with the arena gadget (no entity is sent: the group
    gadget of that scene closest to the schedule's preview centre, within a metre, else
    `ENTITY_NOT_EXIST`), world-play's `start_for` with the scene's players (`FAIL`), keeps the
    gallery as the player's arena gallery, and raises `EVENT_SELECT_DIFFICULTY` through
    world-play's `raise_on_control_group`, now public (official `notifyGroupEvent`: source the
    gadget, `param1` its config id, `param2` the level, `param3` the arena id, the player's uid).
    `ARENA_ACTIVITY_ALREADY_STARTED` (900) joins the types' retcodes.
  - Not official 3.4 here: the gadget pick (official takes the client's entity). The preview
    centres sit on the arena selector gadgets (70360146) the 3.4 client sent: 575010 of group
    133001575 for schedule 5019001, 29001 of group 133209029 for 5034001 (0.1 m off); schedules
    5085001 and 5151001 have no preview row, so their levels answer `ENTITY_NOT_EXIST`. Gallery 5001
    (schedule 5019001) has no control group in the 3.4 or 7.2 gallery table, so official raises
    the event on no group and group 133001575 never hears it: DUN-8 stays unreachable this way.
    A player away from the selector, whose group is not loaded, gets `ENTITY_NOT_EXIST`.
    Schedule 5034001's galleries name group 133209014, whose triggers read `param2` and `param3`.
  - Not built: the rest of official `ArenaChallengeActivity` (the detail, the finish and its
    notify, the watcher finish, the gallery drop on finish or login, `is_finish_any_level`).
  - Unit tests: resources `an_arena_challenge_row_reads_its_gallery_watcher_and_extra_flag`,
    `an_arena_challenge_preview_row_reads_its_center_only_from_three_numbers` and the real pack
    rows; feature-activity, one per check of `opening_arena` and `level_gallery`; the seam's
    `nearest_within` (the gadget pick); golden tests for the four messages. The seam's world
    checks, the gallery and the event are an in-game check (DUN-113).
- [11-27-2026] (03:48:46) Built as designed on `feat/world-group-arena-two-step-start`: the
  feature-activity, game seam and resources tests named in DUN-113, each seen failing first on
  its `todo!()` stub (the rows' parse tests excepted), and feature-activity's stub coverage test
  counts the two arena requests as the seam's. DUN-113's in-game check is recorded, not run.
- [11-27-2026] (04:14:48) Review fixes on `feat/world-group-arena-two-step-start`, from
  hk4e-sources `arena_challenge_activity.cpp` (`onChallengeFinishEvent`, `onLogin`, `onSettle`,
  `tryDestroyGalleryOnChallengeFinishOrLogin`), `ActivityArenaChallengeExcelConfig.cpp`
  (`findLevelByChallengeIndex`) and `scene_gallery_comp.cpp` (`forceStopAndClearGallery`):
  - The gallery drop is built. Feature-activity's `level_of_challenge` maps a challenge's scene,
    group and index to its schedule and level through each level watcher's
    `TRIGGER_FINISH_CHALLENGE` place (no dungeon, no challenge id, as official's config check), and
    `ends_opening_level` keeps a level of the opening arena's schedule. The game seam stops the
    player's arena gallery (world-play's `stop`, reason none, no interrupt) on such a level's
    `ChallengeFinished`, success or fail, on the arena's `ActivitySettled` and at login with the
    arena opening. 7.2's arena galleries have no duration and its arena Lua never stops them, so
    before this a second level answered `ARENA_ACTIVITY_ALREADY_STARTED` until a scene change.
  - A home world answers `NOT_IN_SELF_SCENE` (official `isInMyPlayerWorld` is false there).
  - The check answers `ENTITY_NOT_EXIST` for a schedule without a preview centre (5085001, 5151001,
    and 5214001's empty one), as the enter's gadget lookup always would, so the client never opens
    a loading screen the enter cannot finish.
  - Not official: a level whose gallery has no control group (schedule 5019001's 5001) answers
    `FAIL` on both requests, logged, and starts nothing; 3.4 starts the gallery and raises
    `EVENT_SELECT_DIFFICULTY` on no group, so the level never begins.
  - Kept: the main world scene. The reviewers read official as `getCurScene<PlayerWorldScene>`
    from a log string; both `startArenaChallengeLevel` and the drop call
    `PlayerSceneComp::getMainWorldScene`, the owner's scene 3, as built.
  - Not built: `is_finish_any_level` (no record field, no detail and no cond 53 reads it yet) and
    `ArenaChallengeFinishNotify` (unmapped), both FEA-285.
  - Unit tests: feature-activity `a_challenge_maps_to_the_level_whose_watcher_finishes_it` and
    `only_a_level_of_the_opening_arenas_schedule_ends_it`; the seam's
    `only_the_requesters_own_big_world_out_of_co_op_starts_a_level`,
    `a_schedule_without_a_preview_center_refuses_as_a_missing_gadget`,
    `a_gallery_without_a_control_group_refuses_the_level` and
    `dropping_the_arena_gallery_lets_go_of_one_already_gone`, each seen failing first on its
    `todo!()` stub. The stop itself is DUN-113's new in-game check, recorded, not run.
- [11-27-2026] (13:09:20) On `feat/proto-v72-combat-field-recovery`, 009 recovers the 7.2 reaction
  meta's `element_reaction_type` (11), `element_source_type` (15) and `element_reactor_type`
  (13), so the reaction counters and `FREEZE_ENEMY_IN_TIME` no longer wait on the client: 043's
  `record_reaction` already raises `ElementReactionTriggered` with the reaction for a 7.2 report.
  Their counting is not built (DUN-77, DUN-78, refused at begin by DUN-73).
- [11-27-2026] (14:04:12) Design, `feat/world-group-reaction-challenges`: the reaction counters
  and `FREEZE_ENEMY_IN_TIME` as official 3.4 (`ChallengeCondElementReactionCount`,
  `ChallengeCondFreezeEnemyInTime`, `ChallengeCondCrystalElementReactionCount`,
  `ChallengeCondSwirlElementReactionCount`).
  - `compose`: one condition each, `param_index` 1. `ELEMENT_REACTION_COUNT` reads params 0 and 1
    (the reaction, the count) and shows 1; `FREEZE_ENEMY_IN_TIME` reads 0 and 1 (the window in
    seconds, the count) and shows nothing; `CRYSTAL_` and `SWIRL_ELEMENT_REACTION_COUNT` read 0 to
    4 (fire, water, electric, ice, each included when 1, then the count) and show 4. The
    `CondKind` codes are official's: 19, 20, 21 and 23.
  - Conditions, all starting `NONE`: `ElementReactionCount` takes any reaction type at init
    (official's `enumValToStr` check never fails: an unknown type gets a default name, not null), so
    a type 3.4 cannot name starts and only counts that exact type; it counts a reaction of exactly
    its type, sends the count and meets at the limit. `CrystalElementReactionCount` counts an
    included `Crystallize*` (27 to 30) and `SwirlElementReactionCount` an included `Swirl*` (17
    to 20), each sending the count; any reaction of the four, included or not, then meets once
    the count reaches the limit. `FreezeEnemyInTime` keeps the scene-clock times of its freezes
    (`Freeze`, 8): each one drops those older than the window (now minus the window, 0 at the
    clock's start) and adds now, and meets once it holds the count. It sends no data.
  - Who counts: official requires the reaction's trigger, up its gadget owners
    (`findTopOwnerOrSelf`), to be an avatar for every type but swirl, which takes any trigger.
  - Routing: official `metaHandleUpdateElementReaction` hands the reaction to the reacting
    monster's own group's `ChallengeComp` only, so "near the group" is the monster being a member
    of the challenge's group; `on_element_reaction` reads world-combat's `ElementReactionTriggered`
    the same way.
  - Tests: `kind.rs` compositions and the refused list; `cond.rs` each counting rule and the
    freeze window as a plain function; `mod.rs` routing (an avatar's reaction on a group monster
    counts, a monster's or one on another group's monster does not, a swirl from a monster counts,
    freezes outside the window do not win). In-game checks under DUN-77 and DUN-78 name the
    element challenge dungeons 4027 (freeze, reaction count), 4028 (crystal) and 4029 (swirl).
- [11-27-2026] (14:24:24) Built as designed: `CondKind` 19, 20, 21 and 23, their `compose` rows,
  `Cond::on_element_reaction` with `record_freeze`, and `challenge::on_element_reaction` on
  world-combat's `ElementReactionTriggered`; only the shield count stays refused at begin. The
  avatar check reads the top owner's `EntityKind`, as the damage count does. Tests
  `the_reaction_types_read_their_params_and_show_their_count`,
  `element_reaction_count_counts_only_its_reaction_by_an_avatar`,
  `element_reaction_count_accepts_a_reaction_3_4_cannot_name` (first built as a refusal, fixed),
  `crystal_counts_its_included_crystallize_reactions_by_an_avatar_only`,
  `swirl_counts_its_included_swirls_from_any_trigger`,
  `an_excluded_reaction_of_the_set_meets_a_zero_limit_as_official`,
  `the_freeze_window_keeps_only_freezes_inside_the_interval`,
  `freeze_enemy_in_time_meets_on_enough_avatar_freezes_inside_its_window`,
  `an_avatar_reaction_on_a_group_monster_counts_toward_its_reaction_challenge`,
  `reaction_challenges_ignore_monster_triggers_and_other_groups_but_swirl_takes_any` and
  `freezes_spread_past_the_window_do_not_win_the_freeze_challenge`, each seen failing first on
  its `todo!()` stub. In-game checks under DUN-77 and DUN-78, unticked. Dungeon 4028's father
  also attaches the shield child 110125, which stays refused (DUN-79), so that father cannot
  reach its three successes; its crystal children still count and settle.
- [11-27-2026] (15:12:30) Review fixes on `fix/world-combat-72-reaction-types`:
  - `ElementReactionCount` takes any type at init, as official (above); test
    `element_reaction_count_accepts_a_reaction_3_4_cannot_name`, seen failing first.
  - Who counts is decided when world-combat reports the reaction: `ElementReactionTriggered`
    carries `by_avatar` (043), so a gadget despawned before the event queue drains still counts
    for its avatar, and a chain past ten gadget owners falls back to the trigger itself as
    official `findTopOwnerOrSelf` does (this module's own walk returned the tenth owner and is
    gone). The routing tests now report through `record_reaction`, with the test world's gadget
    owner hook installed: `an_avatar_s_gadget_counts_its_reaction_even_once_the_gadget_is_gone`
    and `a_crystal_challenge_counts_an_avatar_s_crystallize_but_not_a_monster_s`, seen failing
    first on a `todo!()` stub; `reaction_challenges_ignore_monster_triggers_and_other_groups_but_swirl_takes_any`
    now tells its two challenges apart by index. New unticked in-game check under DUN-77 (a skill
    gadget's freeze).
  - The 7.2 reactions past 37 (`MoonCrystallizeWater` 42, `StarSwirlIce` 47 and `StarSwirlWind`
    48 in the 7.0 and 7.1 dumps) are not added to the crystal or swirl sets: the 7.2 numbering and
    how the 7.2 client groups them were not confirmed, so the sets stay official 3.4's four each.
- [11-27-2026] (19:47:57) On `fix/world-combat-72-reaction-numbers`: world-combat now names the
  7.2 Moon and Star reactions (043), `MoonCrystallizeWater` 42, `StarSwirlIce` 47 and
  `StarSwirlWind` 48 among them. The crystal and swirl sets still leave them out: official 3.4
  has none, and nothing in the 7.2 client groups them with the 3.4 kinds (its bonus getter reads
  each from its own property, apart from `SwirlIce`'s, and `CrystallizeWater` has none), so how
  the official 7.2 server counts them stays unknown. The include params have no wind slot for
  `StarSwirlWind` either. `ELEMENT_REACTION_COUNT` already takes any code, so a 7.2 row naming
  one of them counts it.
- [11-28-2026] (09:05:00) Coverage sweep of the open items against main
  (`docs/plan-sweep-049-047-039-027-024-059`). No GAP, so no code changed.
  - STALE, the 14 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under DUN-1, DUN-2, DUN-4, DUN-7, DUN-8, DUN-9, DUN-10, DUN-14 and DUN-16, where their
    state lives (DUN-4's are ticked there; none was run here). The list now names the catalogue
    features per file.
  - STALE, removed: "Full gate green". The world-ability test it waited on is gone from main
    (`a_7_2_added_ability_is_relayed_and_its_id_fails_nothing` no longer exists), and every later
    branch of this plan ran the gate before its merge.
- [11-28-2026] (16:40:00) DUN-15 on `feat/world-ability-client-recovery`, static only. The row
  reader (`CIKKHCBLBDC.CNLIBMNOALB`, 0x14A2D4CD0) reads its presence mask as the stored word
  plus a constant, so the bit order says nothing about the field order, and the stream order is
  not the pack's (sorted) key order either: no static read ties a pack name to a byte. The pack
  also carries a ninth flag, `isSettleWhenAllRelatedPlayerExitSightAsChild` (true on 2 rows,
  written false on the other 961). Nothing changed; the best guess stays.
  Live trace wanted: read the bytes 0x3C to 0x3F and 0x58 to 0x5B of the loaded `CIKKHCBLBDC`
  rows 236, 2018, 4005019, 6000011 and 10003002 (find them through the static table's lookup
  `DIELFCLGHPF` by id). Those five rows set the nine flags in nine different patterns (236
  `noFailHint` and `isSettleWhenAllRelatedPlayerExitSightAsChild`; 2018 `isForwardTiming`,
  `noFailHint`, `noSuccessHint`; 4005019 `isBlockTopTimer`, `isSuccessWhenNotSettled`,
  `noSuccessHint`; 6000011 `isBlockTopTimer`, `isTransBackWhenInterrupt`, `noBeginHint`,
  `noSuccessHint`; 10003002 `isTransBackWhenInterrupt`, `noPauseHint`), so the set bytes name
  each flag's byte. Then hook the readers of `isSuccessWhenNotSettled`'s byte in `AFHGCLFGNOM`
  and `CHGOOIEBJNI` while a father ends over its running flagged child (the sandworm's 2012002
  or 2012003) to see what the client shows for it.
- [11-28-2026] (18:10:00) Live trace result, DUN-15 (a runtime trace of the 7.2 client on
  MAIN101-OPT): looked rows 236, 2018, 4005019, 6000011 and 10003002 up through the static lookup
  `KBCNEGKAIME.DIELFCLGHPF` and read their bytes 0x3C to 0x3F and 0x58 to 0x5B. Seen, in that order:
  236 `0000 1000`, 2018 `0000 1011`, 4005019 `0001 0110`, 6000011 `1101 0010`, 10003002 `1010 0000`.
  Against the pack's flags each byte has exactly one name: 0x3C `isTransBackWhenInterrupt`
  (`CELIIDMOBDK`), 0x3D `noBeginHint`, 0x3E `noPauseHint`, 0x3F `isBlockTopTimer`, 0x58
  `noFailHint`, 0x59 `isSuccessWhenNotSettled` (`MOBCJOBPEDF`), 0x5A `noSuccessHint`, 0x5B
  `isForwardTiming`. `CIKKHCBLBDC` has no ninth flag, so the client does not load
  `isSettleWhenAllRelatedPlayerExitSightAsChild`. Conclusion: the flag is byte 0x59 and the client
  holds the pack's values; what the client shows when a father ends over a running flagged child was
  not traced. Log (session scratch `agents/trace632/`): dun15-rows.txt.
- [11-28-2026] (19:32:36) DUN-15 on `feat/world-group-challenge-flag-bytes`, from the live trace
  above. The pack's keys hold the trace: the 7.2 table's keys are plain names (no name map
  entry), and on the five traced rows every set byte matches the flag the pack names, so the
  server's reads of `isSuccessWhenNotSettled` and `isTransBackWhenInterrupt` stand and nothing
  changes in resources or the pack. Official 3.4 has no `isSuccessWhenNotSettled` (no column, no
  reader), so its rule for a child still running at its father's end (dropped, `STOP` stat log,
  no notify) is what unflagged children already get, and the flagged child's success stays the
  human-answered best guess. The ninth flag's server use (official `onGroupExitPlayerView`: a
  flagged child fails once its last related player looks away) is built (DUN-111). No code
  changed; DUN-15's row byte half is closed and its client half is an unticked in-game check.
- [11-29-2026] `ChallengeSettleHook` (`feat/feature-activity-effigy-slab-settle`, designed in 062
  "Effigy and slab loop settles"): official `ChallengeComp::finishChallenge` runs the dungeon's
  challenge settle callback per group viewer and sends each its own `DungeonChallengeFinishNotify`.
  The hook is a resource the game seam sets; when it fills no viewer's detail, the one notify
  goes to all as before. Tests `a_settle_hook_fills_each_viewers_own_finish_notify` and
  `a_settle_hook_filling_no_viewer_keeps_one_notify_to_all` were seen failing on `todo!()` first.
- [11-30-2026] (10:40:00) DUN-79 on `feat/combat-damage-shields-zones`, official 3.4
  `ChallengeCondSheildAbsorbDamageCount` and `ChallengeComp::onShieldAbsorbDamage`.
  `CHALLENGE_SHEILD_ABSORB_DAMAGE_COUNT` composes as official case 18: condition
  `SheildAbsorbDamageCount` (22) at slot 1 on param 0, display param 0. The condition starts
  `NONE`, adds `(int)` of each absorb above 0, sends the total and meets at its target.
  `on_shield_absorbed` routes 043's `ShieldAbsorbed` (045 emits it only under
  `recompute_damage`, CMB-32) to the group of the attacker's top owner when that is a group
  monster, and counts it only when the defender is an avatar. Tests
  `shield_absorb_damage_count_reads_and_shows_its_target`,
  `shield_absorb_damage_count_adds_whole_absorbs_and_meets_at_its_target` and
  `a_group_monster_hit_an_avatar_shield_absorbs_counts_toward_its_shield_challenge`, seen failing
  on `todo!()` first. In-game check on DUN-79, unticked.
- [11-30-2026] (14:00:00) Review fix for DUN-79: with `recompute_damage` off nothing emits
  `ShieldAbsorbed`, so a `SHEILD_ABSORB_DAMAGE_COUNT` start (or child) is refused as before the
  build instead of showing a counter that never moves. Test
  `a_shield_absorb_challenge_is_refused_while_recompute_damage_is_off`, seen failing first; the
  absorb test now also feeds an absorb on a non-avatar defender, which counts nothing.
- [11-30-2026] (06:08:19) Design, `feat/activity-kinds-c` (DUN-8, build-first sprint fallback):
  an arena level whose gallery names no control group raises `EVENT_SELECT_DIFFICULTY` on the
  selector gadget's own group instead of refusing the level (the game seam's
  `arena_challenge.rs`, `difficulty_listener`). Gallery 5001 has no control group in the 3.4
  server table or the 7.2 client table, yet group 133001575, which holds selector 575010, listens
  for the event itself; official 3.4 raises it on no group. Not official: it replaces DUN-113's
  `FAIL` for such a gallery. Test
  `a_gallery_without_a_control_group_is_heard_by_its_selectors_group`, in place of
  `a_gallery_without_a_control_group_refuses_the_level`.
- [11-30-2026] (06:21:14) Built as designed above (DUN-8): `difficulty_listener` picks the
  control group, else the selector gadget's own group (`ArenaGadget` keeps it), and the check no
  longer refuses such a level. The test was seen failing on a `todo!()` stub, then passing.
  DUN-8's in-game check now starts arena 1 level 2 from the 7.2 arena page, unticked, not run.
- [11-30-2026] (08:02:06) Review fix (DUN-8): a level whose gallery has no row answers `FAIL` at
  the readiness check again, as before DUN-8; `difficulty_listener` refuses it and the check
  carries the listener to the entry. Test `a_gallery_without_a_row_refuses_the_level`, seen
  failing on the old body first.
- [12-02-2026] (06:34:00) Design, `feat/feature-challenge-count-table` (DUN-12): what raises a
  7.2 challenge's count when its group's Lua (or the controller Lua behind it) is missing,
  079#challenge-settle-and-counting.
  - Resources: the optional `Server/ChallengeCount.json` as `DungeonTables::challenge_counts`,
    one `ChallengeCountRow` per challenge id: `{"challengeId": 202, "counts": [{"event":
    "GADGET_STATE", "param": 70211111, "state": 102}]}`. `event` is `MONSTER_DIE`, `GADGET_DIE`
    or `GADGET_STATE`; `param` the monster id of `MONSTER_DIE`, else the gadget id; `state` the
    new state, required on `GADGET_STATE` and refused elsewhere; `otherGroup` (default false)
    counts a member of a group other than the challenge's own, never its own. An empty `counts`,
    a misplaced or missing `state`, a repeated id or an unknown field fails the load.
  - World-group (`challenge/count.rs`): every die or state event a group handles (`dispatch`,
    after its triggers) is resolved to the member's monster or gadget id through the group
    script (`config_id` in `param1`, a state change's in `param2`). Each running challenge of
    that group with a matching own-group count, and of every other group of the scene with a
    matching `otherGroup` count, gets one count on its first `Trigger` or `Lua` condition: a
    counted trigger (its notify, `Marked`, its verdict) or one Lua progress.
  - Guard: a `Trigger` condition is fed only while its group holds no trigger it counts (event
    and tag as `on_trigger`), so a group whose Lua counts it is never counted twice. A `Lua`
    condition is always fed; no shipped Lua starts a challenge the table names with one.
  - Tests (world-group): the matching rule as a pure function (event, id, state, own or other
    group); `Cond::on_table_count` on trigger and Lua conditions; a stub group's challenge
    counted by its gadget's death and state; another group's member counted only by an
    `otherGroup` count; a group with the counting trigger counted once. Resources: the loader's
    accepts and refusals. In-game: DUN-12's checks, waiting on a pack that carries the table.
- [12-02-2026] (06:44:22) Built as designed above (DUN-12): `Server/ChallengeCount.json` read as
  `DungeonTables::challenge_counts`; `challenge/count.rs` runs from `dispatch` after each group
  event, and `Cond::on_table_count` and `Cond::counts_trigger` share `on_trigger`'s count and
  match. Every test above was seen failing on `todo!()` stubs first, then passing. The table's
  rows come with the pack, not this branch. DUN-12's barrel check and a new check on challenge
  282 wait on that pack, the second also on its group's Lua (079 "Server group, block and scene
  Lua"); neither was run.
- [12-02-2026] (07:05:29) Review fixes (DUN-12), replacing the design above where they differ:
  - Each count names its condition: `paramIndex`, the `param_index` of a `Trigger` or `Lua`
    condition of the challenge (unique per type). On `TRIGGER2_AVOID_TRIGGER1` 1 is the avoid
    counter (cond 0, official `is_succ` 0) and 0 the success counter; a count naming no such
    condition is skipped. Required, so a row cannot fall back to the first condition.
  - `otherGroup` is the member's group id, not a flag: a count matches a member of that group
    only, so a shared gadget id in any other loaded group never counts.
  - Order: `raised_by` runs before the group's triggers and takes the counts of challenges
    already running, with each condition's value; `feed` runs after and counts only those whose
    challenge is the same run (`trans_no`) and whose condition did not move meanwhile. So the
    event that starts a challenge never counts toward it, and a trigger that fired or a Lua
    `AddChallengeProgress` on that event stands in for the row. A trigger whose condition
    refuses the member does not fire, so the row counts it.
  - Guard kept for a group trigger counting the condition on another event than the member's
    (a variable change its Lua raises later): the row stands down for it. Lua progress added on
    such a later event is not seen and would count twice; no pack Lua calls
    `ScriptLib.AddChallengeProgress`.
  - `raised_by` checks for an empty table and for a row naming the member's (event, id, state)
    before it walks the scene's groups.
  - Tests (world-group): the matching rule for a named other group; a trigger condition refusing
    a member; a trigger counting on another event; Lua progress on the same event; the starting
    event; a finished challenge; the avoid and success conditions of `TRIGGER2_AVOID_TRIGGER1`.
    Resources: a count without `paramIndex`, an unknown event, the absent file.
  - DUN-12's barrel check runs today through its group's own trigger (group 133001565, tag
    874) and moved to the group challenge test batch; the challenge 282 check waits on the pack
    and its group Lua.
- [12-02-2026] (07:30:59) `CHALLENGE_TRIGGER2_AVOID_TRIGGER1` (DUN-11) checked against official
  3.4: its avoid `Trigger` starting `NONE` is official, not a bug. The base `ChallengeCondition`
  constructor sets `CHALLENGE_COND_STATE_NONE`, `ChallengeCondTrigger::initChallengeCond` sets no
  state, no `onChallengeBegin` override changes it, and `ChallengeComp::onConditionMeet` finishes
  with success only when every condition `isMeet`. So the goal trigger at its limit meets but
  leaves the challenge running, and the avoid trigger at its limit fails it. Every 7.2 group that
  starts one (challenge 203, as `StartChallenge(context, 666, 203, ...)`) wins it itself with
  `StopChallenge(context, 666, 1)` on the goal trigger's event. No code change; two challenge
  tests pin it, and the composition table and `Trigger` rule above now name the first condition
  (param 6, padded 0) as the avoid trigger and the second (param 7, padded 1) as the goal.
- [12-03-2026] (06:48:14) On `fix/world-group-survive-all-dead`: the `Survive` condition's
  all-dead check counted only `LifeState::Dead` over the active team; it now calls 043's
  `all_avatars_dead` over the field avatars, as official `onAvatarDie` calls `isAllAvatarDead`
  (every life state but alive is dead). The world-group test harness's `team` puts each member
  on the field in slot order. Test
  `a_survive_challenge_counts_an_avatar_neither_alive_nor_dead_as_dead`, seen failing first.
- [12-04-2026] (10:05:00) A-20, why F on the arena selector opens no page. The 7.2 selector
  70360146 (`SceneObj_Area_Md_Property_Prop_NoChestChallenge_01`) opens interaction
  `UI/open_activity_arena_challenge_page`, a `UI_TRIGGER` for `ArenaChallengePageContext` (the
  `ClientLockGameTimeNotify` on F is that trigger). In the 7.2 client that context is the V5 arena
  page: its constructor takes the `ArenaChallengeV5` module (131) and `SetupView` (0x14C686F90)
  asks for the activity of type `NEW_ACTIVITY_ARENA_CHALLENGE_V5` (5102) and returns with nothing
  shown when there is none. Schedules 5019001, 5034001, 5085001 and 5151001 are type 1402, so no
  detail of theirs is read, whatever the server fills; only 5214 is a V5 activity. Not fixed: the
  old arenas need a 7.2 page the client lacks, and the V5 arena (its detail, 5214) is not built.
  The arena in-game checks of DUN-8 and DUN-113 are blocked on it; KNOWN_ISSUES has the entry.
- [12-04-2026] (09:06:37) `fix/script-player-quest-quest-state-entity-zero`, C-18 (DUN-7) and A-23
  (DUN-11): no banner over correct packets at groups 133004441 (challenge 6) and 133108125
  (111168). Not the server's:
  - The begin notify carries what official `fillBeginNotify` fills. The 7.2 client's handler
    (module `CHGOOIEBJNI`, `AKCPKJAEMFB`) reads no group state: it takes a slot, looks the row
    up and raises its UI event; nothing there needs the group loaded or a data notify first.
  - Order: the three A-23 runs `tp`'d into the region, so the begin went out between
    `EnterSceneDoneRsp` and `PostEnterSceneReq`. Official 3.4 does the same
    (`Scene::entityAppear` runs `checkRegion` at scene entry), so nothing to change. C-18's
    begins came minutes after the scene load, from the worktop option.
  - The same 12-04 log has a banner shown for trigger-count challenge 2010064 in group 133003050,
    also `dynamic_load` with `business` type 4, so neither the type nor `dynamic_load` hides
    it. That group is in bundle 20160107, which the client knew from `GroupLinkAllNotify`.
  - Official 3.4 never loads either group: no group link bundle, region, quest, activity or cond
    in the 3.4 or 7.2 data names them, so only `dynamicgroup reg` loads
    them and there is no official run to compare. What else the client's UI wants for them was not
    traced.
  DUN-7's frozen check moves to dungeon 4011's challenge 6 (group 240014003); DUN-11's and DUN-3's
  133108125 checks read the packets only.
- [12-04-2026] (18:50:00) C-27 (DUN-14, DUN-15): sandworm worktop 102001 of group 133314102
  (gadget 70350082) shows no interaction prompt on the 7.2 client. Server side checked: the group
  loads, its `GROUP_LOAD` gives the worktop state 0 and option 177, and the appear carries
  `is_enable_interact` and option 177, the same shape as the 70360001 worktops that show a prompt;
  option 177 exists in the client's option table. The 7.2 gadget rows differ: 70350082 alone of
  the `SceneObj_Property_Stages_Prop_Challengestarter_01` worktops sets the row flag at offset
  0x68 (`AEJOIFBFFLF`), and its gadget config's field is `CircleR1.5` over `AllAvatars` where the
  working worktops use `CircleR2H2` over `LocalAvatar`. Not settled statically; client recovery
  (runtime read) recorded in `docs/CHECKLIST.md`, DUN-14 and DUN-15 wait on it.
- [12-05-2026] (06:56:46) Lane B fail B-51 (DUN-14's sandworm survive run): the father ended as a
  fail where official ends it as a success. `finish` queued the script event, so child 667's fail
  points broke father 666 (`ChildFail` limit 5) before the trigger's `StopChallenge(666, 1)` ran.
  The event now runs at once as official `Group::handleEvent` does (`raise_now`); test
  `a_child_fail_trigger_stopping_its_father_wins_before_the_fail_points_count`. A static read of
  the 7.2 client found nothing in the begin, data or finish notifies that differs from official
  `fillBeginNotify`: the father's begin raises the client's `ChallengeBegin` (root, countdown from
  param 3), each child its `ChallengeAddSub`, and the father's finish its `ChallengeCompleted`,
  whose banner the root row's `noSuccessHint`/`noFailHint` gate. Why the 7.2 client showed no side
  panel during the run stays open (DUN-14's in-game item).
- [12-05-2026] (07:46:13) Review of the B-51 fix: running every finish event at once also ran a
  trigger-count challenge's finish trigger inside the trigger loop that counted it, before that
  trigger's own count moved and ahead of the event's remaining triggers. Official
  `Group::handleEvent` caches an event while the group's `processCachedEvent` runs, so the finish
  now queues while the group handles an event (test
  `a_finish_inside_a_trigger_loop_waits_for_the_loop_to_end`). A challenge its own finish trigger
  began again at the same index took the old run's remaining condition steps; those now stop at
  the run's `trans_no` (test
  `a_challenge_restarted_by_its_finish_trigger_misses_the_old_run_s_kill`). The rest of
  `finishChallenge`'s order (marked event, `onChildSettle`, the father's children) and `clear`
  were read from official 3.4 and already match.
- [12-06-2026] (02:55:00) Client recovery, DUN-14's side panel (A-38's live read showed the child
  text resolving, the side module holding root 666, and nothing built), static read and a
  passive runtime read of the 7.2 client. No server change.
  - The challenge row (`CIKKHCBLBDC`) keeps its text hashes at 0x24 `subTargetTextTemplate`, 0x2C
    `targetTextTemplate`, 0x34 `subProgressTextTemplate` and 0x40 `progressTextTemplate`, read
    from the live rows of 2012002 to 2012004 against the pack's values. The child slot's text
    (row 0x40, else 0x34) is the progress template, then the sub progress one: 2012003's is
    "Time Remaining: #1#s".
  - The child build (event 150) loads through `DBNPCIDONFA`+0x298, and only
    `DBNPCIDONFA.SetupView` (0x1365EA00) writes it: the `MonoPrefabPlugin` component of the
    context's view (+0x10), with another component at +0x290. A null +0x298 means `SetupView`
    never ran for that context, or its view lacks the component. On a client in the world and in
    a domain the HUD page `BFIFKIIDFKN` held no context at all (+0x378 null), so the context is
    made on demand. Runtime read left: during a sandworm run, trace `SetupView` and read the
    context's +0x10, +0x290 and +0x298.
- [12-06-2026] (13:05:00) C-27 (DUN-14, DUN-15) after lane A24's runtime read (no interaction
  component on any 70350082 gadget, even within 1 m): static read of the 7.2 client. No server
  change.
  - The interaction component of a gadget is a logic component whose type id is 0x100F002; its
    own interact check reads no gadget row, and the server already sends every appear field a
    working worktop carries.
  - The 0x68 row flag (`AEJOIFBFFLF`) does not decide it: chest 70211102 carries the flag and
    builds the component. 70350082 shares its gadget config with 70350092 and its prefab hash
    with operators such as 70291141; the client read compares the components built for those.
  - No field the server sends was found to add it. The checks start the challenge with
    `worktop 102001 177 @<uid>` (ACC-328); the client read that names the deciding data stays in
    `docs/CHECKLIST.md`, and `docs/release/KNOWN_ISSUES.md` gives players the workaround.
- [12-27-2026] (07:15:00) On `feat/server-0116`, DUN-4: a race is won by its last orb though nothing
  else of the group is in sight. A dying gadget or monster leaves the world ahead of its
  `ANY_GADGET_DIE` or `ANY_MONSTER_DIE`, as scripts expect it gone, and that leaving cleared the
  challenge as lost before the event could count. Groups 133503223, 133401632, 133401513, 133314286
  and 133301543 were lost that way.
  - A member gone from its group, not one its player walked away from, now queues `LastSightGone`
    behind the die event. Until then the player stays in `GroupViewers` with a count of 0 and gets
    the win. Seeing a member again before it runs keeps them there.
  - Leaving by teleport, on foot or by logout ends the challenge at once, as before. An unload runs
    the queued exits itself before the group goes, and `finish_dropped_exits` those whose event a
    clear of the signal queue dropped.
  - `LastSightGone` carries the `trans_no`s there were at the loss, so a challenge the death's own
    action begins runs on. Its viewer to be, whose exit is queued, gets the banner with the next
    member in sight.
  - A gather point and a monster without HP report their death before they leave, as chests do.
  - A win that needs a second event of the group's own after the die event, such as a changed
    variable, still comes too late when nothing else is in sight.
- [01-01-2027] (23:20:00) DUN-79 no longer needs `recompute_damage`, which is off by default, so
  the Crystallize trial 4028 could not be won: its third child, 1500 damage absorbed, was refused.
  - `DamageHooks::counts_absorbs` tells world-combat which monster's hits a running
    `SHEILD_ABSORB_DAMAGE_COUNT` challenge counts. With the switch off such a hit still goes through
    `server_damage` for its absorb, and the client's damage stands. The shield loses what it absorbs, but
    its heal is left out.
  - A global main shield takes the capacity of its client's invoke, as official, since a crystallize
    shield's own number comes from an override the server reads only under
    `use_server_override_map`. A `max_shield` of 0 is skipped, which official does not do.
