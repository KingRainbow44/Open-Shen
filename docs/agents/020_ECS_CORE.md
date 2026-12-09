# Human - ECS Core

"ECS everywhere. Write your own Open Shen-specific ECS or use Bevy. If you choose to use Bevy,
ensure you are pulling the latest documentation from crates.io or the internet. Do not trust your
own memory."

"bevy_ecs, pinned subset"

"One entity, components from both sides"

"Pure logic, outbox + events"

"Packets + timers + slow tick"

"Compose-your-own server"

---

# Agent - ECS Core

## Scope

Builds `crates/open-shen-ecs`: the allowed `bevy_ecs` subset as a prelude, stable Open Shen ids as
components with lookup resources, the `Outbox`, the ordered signal queue for events and intents
with its settle loop, pausable game-time and wall-time clocks, the timer set, the world RNG, the
shared seam components, and the plugin registration contract every logic crate implements.

Left to other plans: the persistence registry, dirty tracking and moving players between worlds
(021_ECS_PERSIST_MOVE, same crate, `src/persist/`); world tasks, inbound routing and outbox flush
(030_GAME_RUNTIME); which events cross the seam and the bridge systems (032_GAME_SEAM); the save
envelope wire format (015_SAVE_FORMAT); game time semantics such as `PlayerTimeNotify`
(054_PLAYER_BASIC).

## Depends on

- 003_TYPES: `Uid(u32)`, `Guid(u64)`, `AvatarId(u32)`, `ItemId(u32)`, `FightProp` (enum),
  `AbilityHash(u32)`, `UnixMillis(u64)`, `ClientSeq` (0 = none; transport re-exports it),
  `Vec3`, `EntityId`.
- 007_PROTOBUF_COMPILER and 008_PROTO_REPO: `open_shen_proto::{Packet, MessageKind, Command}`
  (`Command: Message + Into<Packet> + TryFrom<Packet, Error = Packet>` with `const KIND`; 007
  emits the `TryFrom<Packet>` per command that handler dispatch uses), `Packet::kind`, base types
  `open_shen_proto::game::{OnlinePlayerInfo, SceneAvatarInfo, Vector}`.
- 016_RESOURCES_READER: `open_shen_resources::ResourcePack`, shared as `Arc<ResourcePack>`.
- 031_GAME_LOGIN_SAVE: owns the login burst rank table (`RANK_*` constants) and the semantics of
  `LoginRank`, `login_notify`, `run_login_burst` and `Outbox::truncate` defined here.
- Crates: `bevy_ecs =0.20.1` (std only), `rand_core 0.10.1`, `rand_pcg 0.10.2`, `thiserror 2`,
  `tracing 0.1`. Versions checked on crates.io on 2026-11-16.

## Design

### Crate layout

```
crates/open-shen-ecs/
  Cargo.toml
  src/lib.rs        module list and re-exports
  src/prelude.rs    the allowed bevy subset plus this crate's public names
  src/ids.rs        PlayerUid, ObjectGuid, PlayerIndex, GuidIndex, spawn helpers
  src/outbox.rs     Outbox, Outbound, Recipient
  src/signal.rs     Event, Intent, SignalQueue, Routes, settle
  src/clock.rs      WallClock, PausableClock, advance_clocks
  src/timer.rs      Timers, TimerSpec, Fired, schedule, fire_due, next_deadline
  src/rng.rs        WorldRng
  src/seam.rs       shared seam components
  src/convert.rs    Vec3 to and from the protocol Vector
  src/world.rs      WorldKind, WorldOwner, GameData, WorldInit, WorldParts
  src/plugin.rs     Plugin, Registrar, Registry, Phase, PlayerPhase, HandlerCtx, RegistryError
  src/persist/      see 021_ECS_PERSIST_MOVE
```

Workspace `Cargo.toml` gains, in sorted position:

```toml
bevy_ecs = { version = "=0.20.1", default-features = false, features = ["std"] }
rand_core = "0.10.1"
rand_pcg = "0.10.2"
```

### The bevy subset

Verified in the 0.20.1 source: `#[derive(Component)]` and `#[derive(Resource)]` expand to a path
found by reading the *using* crate's `Cargo.toml` for a `bevy_ecs` or `bevy` dependency
(`bevy_macro_utils` 0.20.1, `src/bevy_manifest.rs`). A re-export alone does not work. So every
logic crate lists `bevy_ecs = { workspace = true }` as a direct dependency, and imports names only
through `open_shen_ecs::prelude` (agent).

`prelude.rs` re-exports exactly this, and nothing else from bevy (agent; check each path against
the 0.20.1 docs when writing it):

```rust
pub use bevy_ecs::{
    change_detection::{DetectChanges, DetectChangesMut, Mut, Ref, Tick},
    component::Component,
    entity::Entity,
    entity_disabling::Disabled,
    hierarchy::{ChildOf, Children},
    query::{Added, Allow, AnyOf, Changed, Has, Or, With, Without},
    resource::Resource,
    schedule::{IntoScheduleConfigs, Schedule, ScheduleLabel, SystemSet},
    system::{Commands, In, Local, Query, Res, ResMut, Single, SystemId},
    world::{EntityRef, EntityWorldMut, World},
};
```

Enforcement: a root `clippy.toml` with `disallowed-types` and `disallowed-methods` for
`bevy_ecs::message::*`, `bevy_ecs::observer::*`, `World::add_observer`, `World::trigger`,
`World::write_message`, `Commands::trigger` and anything under `bevy_ecs::reflect` (agent). The ban
covers every crate in the workspace, `src/open-shen-game` included (human): its bridges are
change-detection systems in the react schedule (032), so the game never needs an observer, and one
rule is easier to lint than two. Clippy cannot flag the derive macros `Message` and `Event` (task
below), so review enforces those two (human). Component hooks are allowed only when they touch the
defining crate's own types (001 section 4); this crate's index hooks are the model. A crate that
writes a hook imports `HookContext` and `DeferredWorld` from `bevy_ecs` directly; they stay out of
the prelude (human).

Rules every crate follows (agent):

- `ChildOf` means lifetime ownership only: an owned avatar, weapon or relic is `ChildOf(player)`;
  a weapon gadget is `ChildOf(avatar)`. Despawning the parent despawns the tree. Scene membership
  is world-scene's own component, never `ChildOf`.
- Resources, registered systems and the bevy internals are entities too; a query that wants "all
  entities" filters with `With<...>`.
- Handlers and timer callbacks take `&mut World` and use direct access (`get`, `get_mut`,
  `entity_mut`); systems are for schedules only. Never `run_system_once` on a hot path.
- Direct writes are stamped with the current world tick, and every schedule or registered system
  run advances it, so handlers need no tick bookkeeping. Only the save path (021) calls
  `World::increment_change_tick` itself.

### Stable ids (`ids.rs`)

`Entity` never leaves a `World` (001 section 4). Player and owned-object identity are immutable
components with an index resource kept by component hooks.

```rust
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(immutable, on_insert = index_player, on_discard = unindex_player)]
pub struct PlayerUid(pub Uid);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(immutable, on_insert = index_guid, on_discard = unindex_guid)]
pub struct ObjectGuid(pub Guid);

#[derive(Resource, Default, Debug)]
pub struct PlayerIndex(HashMap<Uid, Entity>);

#[derive(Resource, Default, Debug)]
pub struct GuidIndex(HashMap<Guid, Entity>);

impl PlayerIndex {
    pub fn get(&self, uid: Uid) -> Option<Entity>;
    pub fn iter(&self) -> impl Iterator<Item = (Uid, Entity)> + '_;
    pub fn len(&self) -> usize;
}
impl GuidIndex {
    pub fn get(&self, guid: Guid) -> Option<Entity>;
}

pub fn spawn_player(world: &mut World, uid: Uid) -> Result<Entity, IdError>;
pub fn spawn_object(world: &mut World, owner: Entity, guid: Guid) -> Result<Entity, IdError>;
/// Walks `ChildOf` up to the nearest `PlayerUid`.
pub fn owner_of(world: &World, entity: Entity) -> Option<(Entity, Uid)>;

#[derive(Debug, thiserror::Error)]
pub enum IdError {
    #[error("uid {0} already has an entity in this world")]
    DuplicateUid(Uid),
    #[error("guid {0} already has an entity in this world")]
    DuplicateGuid(Guid),
    #[error("owner {0} is not a player entity")]
    NotAPlayer(Entity),
}
```

`spawn_*` check the index before inserting, so the hooks never see a duplicate; a hook that does
(someone inserted the component by hand) logs `error!` and keeps the first mapping. `on_discard`
fires on removal, replacement and despawn (verify in `lifecycle.rs` 0.20.1); it removes the
mapping only if it still points at that entity. The client-visible runtime id is 003's
version-neutral `EntityId`, the category at bit 27 (`EntityId::NEUTRAL_SHIFT`) above the
index; world-scene (039) allocates it. The wire layout differs per client version and is applied
by each version's serializer at the gate (008), so nothing in this crate or any logic crate
shifts an id.

### Outbox (`outbox.rs`)

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recipient {
    Player(Uid),
    Players(Vec<Uid>),
    /// Every player whose current scene is this entity when the outbox is flushed.
    Scene { scene: Entity, except: Option<Uid> },
    /// Every player in this world task when the outbox is flushed.
    World { except: Option<Uid> },
}

#[derive(Debug)]
pub struct Outbound {
    pub to: Recipient,
    pub packet: Packet,
    /// Set on responses only: by the runtime for `on_request`, or by `Outbox::respond`.
    pub client_seq: Option<ClientSeq>,
}

#[derive(Resource, Default, Debug)]
pub struct Outbox(Vec<Outbound>);

impl Outbox {
    pub fn send<M: Command>(&mut self, to: Recipient, message: M);
    pub fn send_packet(&mut self, to: Recipient, packet: Packet);
    /// For a handler registered with `on_notify` that must place its response itself.
    pub fn respond<M: Command>(&mut self, ctx: &HandlerCtx, message: M);
    /// Same, for a response another server built (074's duels from multi).
    pub fn respond_packet(&mut self, ctx: &HandlerCtx, packet: Packet);
    pub fn take(&mut self) -> Vec<Outbound>;
    pub fn len(&self) -> usize;
    /// Drops every entry pushed after the first `len`; 031 rolls back a failed login with it.
    pub fn truncate(&mut self, len: usize);
}
pub fn send<M: Command>(world: &mut World, to: Recipient, message: M);
```

Ordering: entries keep push order; nothing is coalesced or reordered here (agent). `Scene` and
`World` resolve at flush time (030); a crate whose recipient set changes inside the same handler
(entity appear and disappear around an AOI change) resolves at push time and uses `Players`. Only
client messages go through the outbox. Anything for another server is an intent the game executes.

### Events, intents and settle (`signal.rs`)

One FIFO for every event and intent type, so nested pushes flatten in push order, as the official
`EventCenter` does (agent; hk4e-sources `gameserver/src/player/event/event_center.cpp`). Typing
comes from the push and subscribe signatures.

```rust
/// A fact; any number of subscribers, run in registration order.
pub trait Event: fmt::Debug + Send + Sync + 'static {
    /// False only for an event whose subscriber caps its own loops, as world-group does per group.
    const COUNTS_TOWARD_CAP: bool = true;
    /// The entity the fact is about; settle skips it for every subscriber once that entity is gone.
    fn subject(&self) -> Option<Entity> {
        None
    }
}
/// A request for exactly one executor, usually across the seam.
pub trait Intent: fmt::Debug + Send + Sync + 'static {}

#[derive(Resource, Default)]
pub struct SignalQueue {
    pending: VecDeque<Signal>,
    rerun_react: bool,
}

struct Signal {
    kind: SignalKind,
    type_id: TypeId,
    type_name: &'static str,
    payload: Box<dyn Any + Send + Sync>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignalKind { Event, Intent }

impl SignalQueue {
    pub fn event<E: Event>(&mut self, event: E);
    pub fn intent<I: Intent>(&mut self, intent: I);
    /// Asks settle for one more react pass even if no signal is pending.
    pub fn rerun_react(&mut self);
    pub fn is_empty(&self) -> bool;
    pub fn clear(&mut self) -> usize;
}
pub fn emit<E: Event>(world: &mut World, event: E);
pub fn request<I: Intent>(world: &mut World, intent: I);

pub struct Routes { by_type: HashMap<TypeId, Route> }
enum Route {
    Event { subscribers: Vec<Box<dyn Fn(&mut World, &dyn Any) + Send + Sync>> },
    Intent { executor: Box<dyn Fn(&mut World, Box<dyn Any + Send + Sync>) + Send + Sync> },
}

#[derive(Clone, Copy, Debug)]
pub struct SettleLimits { pub max_signals: u32, pub max_rounds: u32 }
impl Default for SettleLimits { /* 800 and 16 */ }

#[derive(Debug, Default)]
pub struct SettleReport { pub signals: u32, pub rounds: u32, pub tripped: Option<GuardTrip> }

#[derive(Debug)]
pub enum GuardTrip {
    Signals { dropped: usize, sample: Vec<&'static str> },
    Rounds { dropped: usize, sample: Vec<&'static str> },
}

pub fn settle(world: &mut World, routes: &Routes, react: &mut Schedule, limits: SettleLimits)
    -> SettleReport;
```

`settle` algorithm:

1. Pop the front signal. Count it unless its event type sets `COUNTS_TOWARD_CAP` to false; past
   `max_signals` counted ones clear the queue, record `GuardTrip::Signals` with the first ten type
   names, stop. `SettleReport::signals` still counts every delivered signal.
2. Event: call each subscriber with `&payload`. Intent: move the payload into the executor. No
   route: an event is dropped at `trace!`; an intent is dropped with a throttled `warn!`, since an
   intent nobody executes is a wiring bug. A kind mismatch (pushed as intent, routed as event) is
   dropped with `error!`.
3. Repeat until the queue is empty, then run the react schedule once, `rounds += 1`.
4. If the queue is non-empty or `rerun_react` was set, clear the flag and go to 1, unless `rounds`
   reached `max_rounds`: then clear, record `GuardTrip::Rounds`, stop.

800 is the official cap (`EventCenter::Context::process` gives up after 0x31F items with "maybe
endless loop, clean pending_que_"), but official counts per `process` call, and an event notified
while nothing is processing runs at once (`tryProcess`), so the cap bounds one root event's
cascade. A settle drains a whole wake, every root at once: a fresh login's accept pass on the 7.2.0
pack with official 3.4's accept rows pushes about 860 capped signals, a finish of 99902 1,079. The
default is therefore 4096 (agent, 080). The rounds cap is (agent). Official group events never went
through that center: each group caps its own loop (046), so world-group's `GroupDispatch` and
`GroupTriggerFired` stay out of the count, else a busy scene entry drops group events official
handles. Subscribers may push; pushes land at
the back. A panic propagates to the runtime, which clears the queue (030).

### Clocks (`clock.rs`)

```rust
#[derive(Resource, Clone, Copy, Debug)]
pub struct WallClock { now: UnixMillis }
impl WallClock {
    pub fn now(&self) -> UnixMillis;
    /// Ignores a value earlier than the current one.
    pub fn set(&mut self, now: UnixMillis);
}

#[derive(Component, Clone, Copy, Debug)]
pub struct PausableClock { game_ms: u64, state: ClockState, last_wall: UnixMillis }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockState { Running, Paused }

impl PausableClock {
    pub fn new(game_ms: u64, now: UnixMillis) -> Self;
    pub fn now_ms(&self) -> u64;
    pub fn state(&self) -> ClockState;
    pub fn pause(&mut self, now: UnixMillis);
    pub fn resume(&mut self, now: UnixMillis);
}
/// Brings every running clock up to `WallClock::now`.
pub fn advance_clocks(world: &mut World);
/// Moves the wall clock back to `now`, wall timers and clock anchors with it; returns how far.
pub fn rewind_wall_clock(world: &mut World, now: UnixMillis) -> Duration;
/// Emitted by `rewind_wall_clock`, for state stamped in wall time that a timer delay can't carry.
#[derive(Debug)]
pub struct WallClockRewound;
```

A running clock adds `now - last_wall`; a paused one only moves `last_wall`, so a pause never
counts. This is the official `PausableTimerMgr::update` (hk4e-sources
`gameserver/src/misc/game_timer.cpp`). Players and scenes own a `PausableClock`; who pauses it and
how it is saved belongs to 054_PLAYER_BASIC and 039_WORLD_SCENE_CORE. The runtime sets `WallClock`
from a monotonic source plus the region's admin offset (030). `set` ignores an earlier value; only
a lowered offset takes the clock back, through `rewind_wall_clock`, which moves every wall timer
deadline and every `PausableClock`'s `last_wall` back by the same amount, so wall timers keep
their remaining delay and game clocks keep counting. A rewind that moved the clock queues the
`WallClockRewound` event (when the world has a `SignalQueue`), so a module holding an absolute
wall deadline, like 054's resin regen, can recompute it at the next settle.

### Timers (`timer.rs`)

The "timer wheel" is two ordered maps (agent: worlds hold tens of timers, a hashed wheel buys
nothing until profiling says so).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock { Wall, Game(Entity) }   // Game names the entity holding the PausableClock

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat { Once, Every(Duration) }

pub type TimerFn = fn(&mut World, Fired);

#[derive(Clone, Copy, Debug)]
pub struct TimerSpec {
    pub clock: Clock,
    pub delay: Duration,
    pub repeat: Repeat,
    pub owner: Entity,
    pub callback: TimerFn,
    pub payload: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Fired { pub id: TimerId, pub owner: Entity, pub payload: u64, pub late: Duration }

#[derive(Resource, Default)]
pub struct Timers {
    next_id: u64,
    wall: BTreeMap<(UnixMillis, TimerId), TimerSpec>,
    game: HashMap<Entity, BTreeMap<(u64, TimerId), TimerSpec>>,
    index: HashMap<TimerId, Due>,
}

#[derive(Clone, Copy, Debug)]
enum Due { Wall(UnixMillis), Game { clock: Entity, at_ms: u64 } }

pub fn schedule(world: &mut World, spec: TimerSpec) -> Result<TimerId, TimerError>;
pub fn cancel(world: &mut World, id: TimerId) -> bool;
/// Wall time of the earliest due timer; paused clocks contribute nothing.
pub fn next_deadline(world: &World) -> Option<UnixMillis>;
/// Fires every timer due at `WallClock::now`, earliest first, calling `after_each` after each one.
pub fn fire_due(world: &mut World, after_each: &mut dyn FnMut(&mut World)) -> u32;

#[derive(Debug, thiserror::Error)]
pub enum TimerError {
    #[error("{0} has no PausableClock")]
    NoClock(Entity),
    #[error("a repeating timer needs a non-zero period")]
    ZeroPeriod,
}
```

Rules:

- Order: by due wall time, then `TimerId` (schedule order). A game timer's wall deadline is
  `now + (at_ms - clock.now_ms())` while its clock runs.
- `fire_due` takes a watermark `TimerId` at entry and fires only ids below it, so a zero-delay
  timer scheduled by a callback waits for the next pass (agent).
- A timer whose owner no longer exists is dropped unfired; despawn needs no cleanup call.
- A paused clock fires nothing, not even a timer that came due before the pause; it fires on
  resume. The official `PausableTimerMgr::update` runs `TimerMgr::update` only while unpaused.
- `Repeat::Every(Duration::ZERO)` is refused at `schedule` with `TimerError::ZeroPeriod` (human).
- `Repeat::Every(p)`: next due is `due + p`; if that is already past, the first future multiple,
  so a sleeping world fires once on wake, not in a burst (agent).
- Timers are runtime state. A crate that needs one across a save stores the end time in its own
  persisted component and schedules again on `PlayerPhase::Spawned`.

### RNG (`rng.rs`)

```rust
#[derive(Resource, Debug)]
pub struct WorldRng(rand_pcg::Pcg64Mcg);
impl WorldRng {
    pub fn from_seed(seed: u64) -> Self;
    pub fn next_u32(&mut self) -> u32;
    pub fn next_u64(&mut self) -> u64;
    /// Unbiased value in `0..bound` (widening multiply with rejection); 0 when `bound` is 0.
    pub fn below(&mut self, bound: u32) -> u32;
    /// Panics when `start > end`, like `rand`'s `random_range` (human).
    pub fn range(&mut self, range: RangeInclusive<u32>) -> u32;
    pub fn chance(&mut self, numerator: u32, denominator: u32) -> bool;
    pub fn pick_weighted<'a, T>(&mut self, items: &'a [(T, u32)]) -> Option<&'a T>;
}
```

The runtime seeds each world from `RandomState::new().hash_one(world key)` and logs the seed at
`debug!` so a bug report can replay it (agent). Tests use fixed seeds.

### Shared seam components (`seam.rs`)

Mechanism 3 of 001 section 5. Each has exactly one writer side; the other side only reads.

Each item: component, the entity it sits on, writer, reader, purpose.

- `PlayerLevel(pub u32)`: player; player-core writes, world reads; level-gated world logic.
- `ProtocolVersion(pub String)`: player; the game's login, world; the session's manifest version
  name from the gate ("v72", empty when unknown), for 048's per-sender client mark.
- `WorldLevel(pub u32)`: player; player-core, world; monster and drop level.
- `LastPing(pub UnixMillis)`: player; the game's login and rebind, and its dispatch on every
  client packet, world; runtime only, the ping timeout and 039's stale-ping rank in an
  authority re-pick.
- `Disconnected`: player; the game's mp listing (session detached for a hold), world; runtime
  only, official `isConnected` false, skipped by 039's authority re-pick.
- `PlayerCard(pub OnlinePlayerInfo)`: player; player-core, world; world and scene player lists.
- `Avatar { pub avatar_id: AvatarId }`: avatar; player-core, both; marks the shared avatar entity.
- `AvatarSceneInfo(pub SceneAvatarInfo)`: avatar; player-core, world; the player-owned fields of
  an avatar's appear info, including the 7.2 trace effect id and weapon skin id fields of base
  `SceneAvatarInfo` that 056's `skin.rs` writes and world-scene copies into the appear info.
- `ActiveTeam { pub avatars: Vec<Entity>, pub current: Entity }`: player; player-core, world; the
  team to put on the field.
- `Equipment { pub weapon: Option<Entity>, pub relics: [Option<Entity>; 5] }`: avatar;
  player-core, world; weapon gadget and equip notify.
- `EquippedBy(pub Entity)`: item; player-core, world; reverse of `Equipment`.
- `EquipSummary { pub item_id: ItemId, pub level: u32, pub promote_level: u32, pub refinement:
  u32, pub affixes: Vec<(u32, u32)> }`: item; player-core, world; weapon and relic scene info.
- `PropSources`: avatar, monster, gadget; both sides, each its own sources (only world crates
  write it on monsters and gadgets, 042); world-combat reads; fight property inputs.
- `GrantedAbilities`: avatar and player; both sides, each its own sources; world-ability reads;
  abilities to add. player-core puts talent `AddAbility` hashes here itself (056), so
  world-ability never expands them again.
- `GrantedTalents`: avatar and player; player-core writes (056, 057), world-ability reads (044);
  talent open configs with their params, for the parameter mixins. `GrantedAbilities` holds
  hashes only and these two are the only grant types: 056 and 057 write them, 044 reads them, and
  no plan defines another `Grant` type.
- `Stamina`: player; world-combat writes, player-core reads; current stamina. The one persisted
  shared component: world-combat drains it and saves it in its own player-scope tag (042), and
  player-core inserts a missing one at the limit on `Spawned` (054, agent). The
  limit is not shared: player-core keeps it as a player prop and sends it to world-combat as
  `PlayerEventKind::StaminaLimitChanged { limit }` (054, routed by 032); 032 has no stamina
  bridge.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PropSource {
    Base,     // player-core: level and promote curves
    Equip,    // player-core
    Talent,   // player-core
    Extra,    // player-core
    Team,     // player-core: resonance
    Ability,  // world-ability
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropMap(pub Vec<(FightProp, f32)>);

#[derive(Component, Clone, Debug, Default)]
pub struct PropSources(BTreeMap<PropSource, PropMap>);
impl PropSources {
    pub fn set(this: &mut Mut<Self>, source: PropSource, props: PropMap);
    pub fn get(&self, source: PropSource) -> Option<&PropMap>;
    pub fn iter(&self) -> impl Iterator<Item = (PropSource, &PropMap)>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilitySource { SkillDepot, Talent, EquipAffix, TeamResonance, Trial, Watcher }

#[derive(Component, Clone, Debug, Default)]
pub struct GrantedAbilities(BTreeMap<AbilitySource, Vec<AbilityHash>>);
impl GrantedAbilities {
    pub fn set(this: &mut Mut<Self>, source: AbilitySource, abilities: Vec<AbilityHash>);
    pub fn all(&self) -> impl Iterator<Item = AbilityHash> + '_;
}

#[derive(Clone, Debug, PartialEq)]
pub struct GrantedTalent { pub open_config: String, pub params: Vec<f32> }

#[derive(Component, Clone, Debug, Default)]
pub struct GrantedTalents(BTreeMap<AbilitySource, Vec<GrantedTalent>>);
impl GrantedTalents {
    pub fn set(this: &mut Mut<Self>, source: AbilitySource, talents: Vec<GrantedTalent>);
    pub fn iter(&self) -> impl Iterator<Item = (AbilitySource, &GrantedTalent)> + '_;
}

/// Hundredths of a stamina point, the unit of every `PROP_*_STAMINA` value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct StaminaValue(pub u32);

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamina { pub cur_persist: StaminaValue, pub cur_temporary: StaminaValue }
```

`PlayerCard` and `AvatarSceneInfo` hold base proto types directly (human): logic crates already
build base messages for the outbox, so world crates build appear and player-list packets from
player-written fields without a second struct. Open Shen's own structs converted at the edge would
only add a copy.

`set` compares through `Deref` and takes `DerefMut` only when the value differs, so an unchanged
write does not trip `Changed<_>` (agent). Except `Stamina`, none of these are persisted: the writer
rebuilds them from its own saved tags on `PlayerPhase::Spawned` (021). A new shared component
needs an entry here first; adding one to save a seam event is the wrong trade (001 section 2).

`convert.rs` holds `pub fn to_vector(v: Vec3) -> game::Vector` and
`pub fn from_vector(v: &game::Vector) -> Vec3`: plain functions, since the orphan rule forbids a
`From` impl between two foreign types here.

### World setup (`world.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorldKind { Big, Home }

#[derive(Resource, Clone, Copy, Debug)]
pub struct WorldOwner { pub uid: Uid, pub kind: WorldKind }

#[derive(Resource, Clone)]
pub struct GameData(pub Arc<ResourcePack>);

/// Lets world code reach the `PersistRegistry` (046, 052) without a global.
#[derive(Resource, Clone)]
pub struct RegistryRef(pub Arc<Registry>);

pub struct WorldInit {
    pub owner: Uid,
    pub kind: WorldKind,
    pub seed: u64,
    pub data: Arc<ResourcePack>,
    pub now: UnixMillis,
}

pub struct WorldParts { pub world: World, pub tick: Schedule, pub react: Schedule }
```

`Registry::new_world` inserts `WorldOwner`, `GameData`, `RegistryRef`, `WallClock`, `WorldRng`,
`Outbox`, `SignalQueue`, `Timers`, `PlayerIndex`, `GuidIndex`, then runs `preset`, then every
plugin's `init_world` in registration order, then builds both schedules. `preset` is how the game
inserts its process-wide and config resources (030) before any plugin's `init_world` reads them;
logic crates never read config themselves. It takes `self: &Arc<Self>` so it can clone the `Arc`
into `RegistryRef`.

### Plugin contract (`plugin.rs`)

A plugin is a plain value holding a function pointer, not a trait (agent). Both are legal since
dozens of crates implement it; the struct wins because a plugin never needs state, can be a
`const`, and the builder keeps a `Vec<Plugin>` without boxing.

The plugin contract is formally versioned from the first commit (human). `PLUGIN_API` is the version
of everything a plugin author touches: `Plugin`, every `Registrar` method, `HandlerCtx`, `Phase`,
`PlayerPhase`, `LoginRank`, `PersistEntry` (021), and the game builder's extension types that 022
lists with it (034's `CommandSpec` and `SpecKind`, 062's `ActivityKind`). A plugin states the
version it was written against as a literal, never as `PLUGIN_API`, so a plugin written for an older
contract stops the server at `finish` instead of compiling into a silent misbehaviour. Any breaking
change to those items bumps `PLUGIN_API` and gets an entry in the facade's `CHANGELOG.md` (022);
additions that break no existing plugin keep the number and still get an entry.

```rust
/// Bumped on every breaking change to the plugin contract; 022's CHANGELOG.md names each bump.
pub const PLUGIN_API: u16 = 1;

#[derive(Clone, Copy, Debug)]
pub struct Plugin {
    pub name: &'static str,
    /// The `PLUGIN_API` this plugin was written for, as a literal.
    pub api: u16,
    pub build: fn(&mut Registrar),
}

// in each logic crate's lib.rs
pub const PLUGIN: Plugin = Plugin { name: "player-quest", api: 1, build };
fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.init_world(init);
    r.react(react_systems);
    r.on_request::<QuestListReq, QuestListRsp>(handle_quest_list);
    r.on_event::<ItemObtained>(on_item_obtained);
    r.persist(QUEST_PROGRESS);   // a PersistEntry const, 021
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, SystemSet)]
pub enum Phase { World, Bridge, Player, Feature }   // chained in this order in both schedules

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TickSchedule;
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReactSchedule;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerPhase { Spawned, FirstLogin, Login, Leaving }   // 031 may add phases

#[derive(Clone, Copy, Debug)]
pub struct HandlerCtx { pub uid: Uid, pub player: Entity, pub client_seq: ClientSeq }

/// Position of a plugin's full-state notifies in the login burst; 031 owns the rank table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoginRank(pub u16);

pub struct Registrar { /* plugins seen, build stack, collected parts, errors */ }
impl Registrar {
    pub fn new() -> Self;
    /// Depth first and idempotent by name: a plugin adds its dependencies first.
    pub fn add(&mut self, plugin: Plugin) -> &mut Self;
    pub fn has(&self, name: &str) -> bool;
    pub fn init_world(&mut self, init: fn(&mut World, &WorldInit));
    pub fn tick(&mut self, add: fn(&mut Schedule));
    pub fn react(&mut self, add: fn(&mut Schedule));
    pub fn on_notify<M: Command + TryFrom<Packet>>(
        &mut self,
        handler: fn(&mut World, &HandlerCtx, M),
    );
    pub fn on_request<Q: Command + TryFrom<Packet>, P: Command>(
        &mut self,
        handler: fn(&mut World, &HandlerCtx, Q) -> P,
    );
    /// Answers `Q` only when no plugin registered a handler for it (062's activity stubs).
    pub fn on_request_fallback<Q: Command + TryFrom<Packet>, P: Command>(
        &mut self,
        handler: fn(&mut World, &HandlerCtx, Q) -> P,
    );
    pub fn on_event<E: Event>(&mut self, subscriber: fn(&mut World, &E));
    pub fn on_intent<I: Intent>(&mut self, executor: fn(&mut World, I));
    pub fn on_player(&mut self, phase: PlayerPhase, hook: fn(&mut World, Entity));
    pub fn login_notify(&mut self, rank: LoginRank, hook: fn(&mut World, Entity));
    pub fn persist(&mut self, entry: PersistEntry);   // 021
    pub fn finish(self) -> Result<Registry, RegistryError>;
}

pub enum Handler {
    Notify(Box<dyn Fn(&mut World, &HandlerCtx, Packet) + Send + Sync>),
    Request(Box<dyn Fn(&mut World, &HandlerCtx, Packet) -> Packet + Send + Sync>),
}

pub struct Registry { /* immutable, shared as Arc by every world task */ }
impl Registry {
    pub fn plugins(&self) -> &[&'static str];
    pub fn new_world(self: &Arc<Self>, init: &WorldInit, preset: &dyn Fn(&mut World))
        -> WorldParts;
    pub fn build_tick(&self) -> Schedule;
    pub fn build_react(&self) -> Schedule;
    pub fn handler(&self, kind: MessageKind) -> Option<&Handler>;
    pub fn routes(&self) -> &Routes;
    pub fn run_player_hooks(&self, world: &mut World, phase: PlayerPhase, player: Entity);
    /// Login notifies by ascending rank, ties in registration order (031).
    pub fn run_login_burst(&self, world: &mut World, player: Entity);
    pub fn persist(&self) -> &PersistRegistry;   // 021
    // restore_player, snapshot_player, extract_player: 021
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("plugin cycle: {0:?}")]
    PluginCycle(Vec<&'static str>),
    #[error("plugin {plugin} was written for plugin API {built_for}, this build is {current}")]
    PluginApi { plugin: &'static str, built_for: u16, current: u16 },
    #[error("two handlers for {0:?}")]
    DuplicateHandler(MessageKind),
    #[error("two executors for intent {0}")]
    DuplicateExecutor(&'static str),
    #[error("{0} is routed both as an event and as an intent")]
    RouteKindConflict(&'static str),
    #[error(transparent)]
    Persist(#[from] PersistRegistryError),   // 021
}
```

Rules (agent):

- Registration order is dependency first, then the order `add` was called. It fixes the order of
  `init_world`, subscribers and player hooks. Systems inside one `Phase` have no guaranteed order
  unless one names the other. The game crate's own plugin is added last, so its cross-seam routes
  run after same-side subscribers.
- Each schedule uses `SingleThreadedExecutor`, with the four `Phase` sets chained. A crate puts
  every system `in_set` its layer's phase and orders against another crate's system by naming it.
  Bridges run between the world and player phases (032_GAME_SEAM).
- `Request` handlers return the response; the runtime pushes it after settle, so every notify a
  handler causes reaches the client before its response. This is the official order: the
  `addPacketFuncToMap` lambda sends the Rsp after `on*Req` returns (hk4e-sources
  `gameserver/src/handler/item_handler.cpp`).
- `on_request_fallback` registers a handler that `finish` keeps only for a kind no plugin gave
  a handler through `on_notify` or `on_request`, whatever the registration order, so a kind a
  plugin registers later (062's builder-registered activity kinds) overrides the stub with no
  change to it. Two fallbacks for one kind are `DuplicateHandler`.
- Registration methods never fail; problems are collected and `finish` returns the first. A
  plugin whose `api` is not `PLUGIN_API` is `RegistryError::PluginApi`, checked when `add` first
  sees it.
- A logic crate may register handlers for messages that touch only its side and crates below it.
  Messages that cross the seam are handled by the game crate (032).

## Persistence

None here. Shared components are rebuilt by their writer on `PlayerPhase::Spawned`; the
persistence registry is 021_ECS_PERSIST_MOVE.

## Events and intents

Defines the mechanism only (`Event`, `Intent`, `SignalQueue`, `Routes`, `settle`). It publishes and
consumes nothing.

## Packets

None. The outbox carries base `Packet` values; which messages are sent is each feature plan's.

## Data

None. `GameData` carries the pack handle; the tables are 017_RESOURCES_TABLES.

## Tests

Unit tests, in the file they cover:

- `ids.rs`: `player_index_tracks_spawn_and_despawn`,
  `spawning_a_second_player_with_the_same_uid_fails`,
  `despawning_a_player_removes_its_objects_from_the_guid_index`,
  `owner_of_walks_up_to_the_player`.
- `outbox.rs`: `outbox_keeps_push_order_across_recipients`, `take_leaves_the_outbox_empty`,
  `truncate_drops_only_entries_pushed_after_the_mark`,
  `respond_packet_carries_the_request_client_seq`.
- `signal.rs`: `events_of_different_types_are_delivered_in_push_order`,
  `events_pushed_by_a_subscriber_run_after_the_pending_ones`,
  `every_subscriber_sees_an_event_in_registration_order`,
  `an_intent_is_moved_into_its_single_executor`,
  `an_unrouted_intent_is_dropped_without_stopping_settle`,
  `settle_trips_after_800_signals_and_clears_the_queue`,
  `settle_runs_react_again_while_react_pushes_signals`,
  `settle_runs_react_again_when_rerun_is_requested`,
  `settle_stops_after_the_round_limit`.
- `clock.rs`: `a_paused_clock_does_not_count_the_pause`,
  `wall_clock_ignores_a_time_in_the_past`.
- `timer.rs`: `wall_timers_fire_in_deadline_order`,
  `timers_with_equal_deadlines_fire_in_schedule_order`,
  `game_timers_wait_while_their_clock_is_paused`,
  `a_paused_clock_fires_nothing_until_it_resumes`,
  `a_timer_scheduled_during_fire_due_waits_for_the_next_pass`,
  `a_repeating_timer_fires_once_after_a_long_sleep`,
  `a_timer_whose_owner_was_despawned_never_fires`, `a_cancelled_timer_never_fires`,
  `next_deadline_ignores_paused_clocks`, `scheduling_on_an_entity_without_a_clock_fails`,
  `a_zero_period_repeating_timer_is_refused`.
- `rng.rs`: `the_same_seed_repeats_the_same_sequence`,
  `below_stays_under_its_bound_and_reaches_every_value`,
  `pick_weighted_never_returns_a_zero_weight_item`, `range_panics_on_an_empty_range`.
- `seam.rs`: `setting_an_equal_prop_map_does_not_mark_the_component_changed`.
- `convert.rs`: `vec3_round_trips_through_the_protocol_vector`.
- `plugin.rs`: `a_plugin_written_for_another_api_version_fails_finish`,
  `adding_a_plugin_twice_registers_it_once`,
  `dependencies_register_before_their_dependents`, `a_plugin_cycle_is_reported_by_finish`,
  `two_handlers_for_one_message_fail_finish`, `two_executors_for_one_intent_fail_finish`,
  `a_registered_handler_overrides_a_fallback_registered_before_or_after_it`,
  `a_fallback_answers_a_message_no_plugin_handles`, `two_fallbacks_for_one_message_fail_finish`,
  `new_world_holds_every_core_resource_and_plugin_resource`,
  `a_plugin_init_world_sees_the_resources_preset_inserted`,
  `login_burst_runs_hooks_by_ascending_rank_ties_in_registration_order`,
  `react_schedule_runs_phases_in_order`.
- `tests/subset.rs`: `clippy_config_bans_messages_and_observers` (asserts the root `clippy.toml`
  names the banned paths).

In-game checks: none. Everything here is in-process logic; the runtime and feature plans carry the
client-visible checks.

## References

- hk4e-sources: `gameserver/src/misc/comp_base.h` (component tables per owner),
  `gameserver/src/player/event/event_center.cpp` (flattened FIFO, 800 item guard),
  `gameserver/src/misc/game_timer.cpp` (`PausableTimerMgr`, player, scene and home timer managers),
  `gameserver/src/handler/item_handler.cpp` (Rsp sent after the handler returns),
  `gameserver/src/creature/fight_prop_comp.cpp` (`FightPropGuard`, batched recalculation),
  `gameserver/src/network/player_send_packet_controller.cpp` (per-receiver invoke batching, not
  copied here).
- Grasscutter: `src/main/java/emu/grasscutter/server/game/GameServerPacketHandler.java`
  (handler registry by opcode),
  `src/main/java/emu/grasscutter/server/scheduler/ServerTaskScheduler.java`.
- Starlight: `Libraries/Starlight.Rpc.Tunnel/RpcTunnel.cs` (id-keyed subscribe on one channel).
- `bevy_ecs` 0.20.1 source: `world/mod.rs` (change ticks), `change_detection/tick.rs`,
  `lifecycle.rs`, `hierarchy.rs`, `schedule/executor/single_threaded.rs`; `bevy_macro_utils`
  0.20.1 `src/bevy_manifest.rs`.

## Tasks

- [x] Create `crates/open-shen-ecs` (Cargo.toml, `src/lib.rs`) and add the three workspace
  dependencies in sorted position.
- [x] Create `crates/INDEX.md` listing every crate in `crates/` (human), this one included.
- [x] `prelude.rs`: write the re-export list, checking every path against the 0.20.1 docs.
- [x] Root `clippy.toml` with the banned bevy paths; write
  `clippy_config_bans_messages_and_observers`; check whether `#[derive(Message)]` in a scratch
  crate is flagged and record the answer here. Answer: no. Neither `#[derive(Message)]` nor
  `#[derive(Event)]` is flagged, even with the `Message` and `Event` traits listed in
  `disallowed-types`; review has to catch them. Clippy also has no glob paths, so the config
  lists each banned type and method, every entry `allow-invalid` (crates without `bevy_ecs`
  cannot resolve them).
- [x] `ids.rs`: tests first, then components, hooks, indexes, `spawn_*`, `owner_of`.
- [x] `outbox.rs`: tests, then implementation.
- [x] `signal.rs`: tests for ordering, routing and both guards, then `SignalQueue`, `Routes`,
  `settle`.
- [x] `clock.rs`: tests, then implementation.
- [x] `timer.rs`: tests, then implementation.
- [x] `rng.rs`: tests, then implementation.
- [x] Human answers: tests, then `TimerError::ZeroPeriod` at `schedule` and a panicking
  `WorldRng::range` on an empty range.
- [x] `seam.rs`: the change-detection test, then the components; `convert.rs` with its test.
- [x] `world.rs` and `plugin.rs`: tests, then `PLUGIN_API`, `Registrar` (with
  `on_request_fallback`), `Registry`, `new_world`, schedules, `login_notify` and
  `run_login_burst`.
- [x] Run the full gate from `rust.md`.

## Open questions

None.

## Progress

- [11-16-2026] (09:29:24) M1 slice built: every task above. Left to 021 and not built here:
  `Registrar::persist`, `Registry::persist` and the player restore, snapshot and extract calls,
  `RegistryError::Persist`, `PersistEntry`. `crates/` has no `INDEX.md`, so the crate carries its
  own `INDEX.md` and `src/INDEX.md` instead of a line in a parent index. Choices the design left
  open: `WallClock::new` exists so `new_world` can seed it; timers read a game clock's projected
  time, so `fire_due` and `next_deadline` do not need `advance_clocks` to run first; timers on a
  despawned clock entity are dropped at the next `fire_due`; `Repeat::Every` with a zero period
  repeats every millisecond; `WorldRng::range` returns the start of an empty range; the hooks
  skip indexing when the index resource is missing (`spawn_*` initialise it); `settle` counts only
  delivered signals, so the trip drops the 801st and everything after it; `on_notify` and
  `on_request` take `M: Command + 'static`, and a handler given a packet of another kind panics
  (the runtime routes by `MessageKind`). The `reflect` bans are inert while `bevy_ecs` builds
  without `bevy_reflect`, since the module does not exist.
- [11-16-2026] (09:42:48) Review fixes. `Registrar` now holds each plugin's `init_world`, `tick`,
  `react`, subscribers, executors, player hooks and login hooks until its `build` returns, so a
  dependency's registrations always come first, even when the dependent registers before calling
  `add`; registrations made outside any plugin commit at `finish`. A game timer due before its
  clock paused now fires, and `next_deadline` reports it. `clippy.toml` gained
  `EntityWorldMut::trigger`, `World::trigger_ref_with`, `DeferredWorld::write_message_batch`,
  `DeferredWorld::write_message_default` and the free commands `system::command::{trigger,
  trigger_with, write_message}` and `system::entity_command::observe`; a scratch crate on
  `bevy_ecs =0.20.1` with `allow-invalid` removed flags every one of them, and every
  non-`reflect` entry resolves. The settle kind-mismatch and duplicate-id `error!` lines are
  throttled; `rng.rs` has no narrowing `as` casts left. The packet-kind `expect` in handler decode
  stays: the plan's `Handler` signatures have no error path, and a mismatch is a runtime routing
  bug, not client input.
- [11-16-2026] (10:13:45) Cross-branch review fix. The paused-clock rule from the last entry is
  reverted: hk4e-sources `PausableTimerMgr::update` stores the time and notifies on a pause and
  never fires, so a paused clock again fires nothing, a zero-delay timer scheduled on it included.
  `a_paused_clock_fires_nothing_until_it_resumes` replaces the test that pinned the old rule.
- [11-16-2026] (12:46:56) Human answers built. `schedule` refuses `Repeat::Every(Duration::ZERO)`
  with `TimerError::ZeroPeriod`; a sub-millisecond period is still accepted and repeats every
  millisecond. `WorldRng::range` panics on an empty range. `crates/INDEX.md` lists every crate.
  The prelude doc says hooks import `HookContext` and `DeferredWorld` from `bevy_ecs` directly;
  review stays the only check on `#[derive(Message)]` and `#[derive(Event)]`.
- [11-18-2026] (01:38:15) Noted for 031: `LoginRank`, `Registrar::login_notify`, `Registry::run_login_burst` and
  `Outbox::truncate` exist in `open-shen-ecs` with their tests
  (`login_burst_runs_hooks_by_ascending_rank_ties_in_registration_order`,
  `truncate_drops_only_entries_pushed_after_the_mark`); 031's login uses them.
- [11-18-2026] (19:34:41) From 030: the runtime seeds each world from
  `RandomState::new().hash_one(world key)` and logs the key and seed at `debug!`, as the design
  says; it used `rand::random()` until now.
- [11-18-2026] (21:09:09) From 054 on `fix/player-core-cur-stamina`: player-core inserts a
  missing `Stamina` at the stamina limit on `Spawned`, a temporary second writer of that seam
  component until 042's `world-combat/stamina` part lands and takes the fill over.
- [11-18-2026] (23:14:50) From 031's ping checks: `HandlerCtx` gains `sent_ms: Option<UnixMillis>`,
  the client head's `sent_ms` as the gate forwards it (013's `SENT_MS`), `None` when it had none;
  the API block above still shows the three older fields. Every literal sets it.
- [11-19-2026] (02:12:00) From 042 on `fix/world-combat-login-props`: player-core's `Spawned`
  fill of a missing `Stamina` stays for good (agent): official keeps current stamina in
  `PlayerBasicComp` and fills it in `onFirstLogin`, so world-combat never takes the fill over.
- [11-21-2026] (13:50:00) From 048's per-sender client mark: `ProtocolVersion` joins the seam
  components, written by the game's login (031), read by world-gadget.
- [11-23-2026] (16:12:55) on `fix/game-integration-r-review`: `rewind_wall_clock` takes a world's clock back for a
  lowered admin offset (030), moving wall timers and `PausableClock` anchors with it; `WallClock::set`
  still ignores an earlier value. Tests written before the code; failed first and passed the gate.
- [11-23-2026] (22:30:05) on `fix/game-ingame-r12-fails`: `Event::COUNTS_TOWARD_CAP` keeps
  world-group's group events out of the 800 signal cap (the in-game run dropped up to 197
  `GroupDispatch` on scene entries); 046's per group loop cap bounds them instead. Tests written
  before the code and seen failing.
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: `WallClockRewound` carries `back: Duration`, how far the clock
  went (the API block above still shows the unit struct), and `back_secs` rounds it down for
  seconds stamps, so a stamp moved back by it never ends early. 056, 068, 069, 072, 075, 052 and
  051 answer it as resin does. Tests written before the code and seen failing.
- [11-25-2026] (19:40:00) on `fix/game-clock-shift-time-notify` (L11-9): `clock.rs` gains `WallClockShifted`, a unit
  event 030's runtime queues when the region's admin offset moved since the world's last wake,
  either way (`WallClockRewound` only covers a lowered one, and only when the clock went back).
  054 answers it with the login time notifies. No ecs logic changes, so no ecs test.
- [11-29-2026] (21:23:11) on `fix/game-drop-events-of-despawned-players`: `Event` gains
  `fn subject(&self) -> Option<Entity>` (default `None`); each subscriber call in settle drops an
  event whose subject is no longer spawned, at `trace!`. `PlayerEvent` names its `player`, so an
  event queued at spawn (054's `DailyRefresh` among the login hooks) no longer reaches handlers
  after 031's `leave_world` despawned the player and settled: a kick that lands during entry
  (`attach` leaves at once) or a close with zero reconnect grace. 069's hunting `try_refresh`
  panicked the world task on it. Server-only, no in-game check. Other events naming a player or
  avatar (world-combat's `AvatarMotionChanged`, `AvatarSatDown`, `AvatarFellHurt`,
  `AvatarSatiationFull`, `ElementEnergyItemUsed`, `AiSyncAlerts`, world-ability's
  `AvatarSkillStarted`) keep `None`: packet-driven, they settle in their own wake. Tests written
  before the code and seen failing.
- [12-09-2026] (10:18:56) on `refactor/game-remove-old-parsers` (plan 088): `CommandSpec`,
  `SpecKind` and `GameBuilder::command` are removed, so they leave the contract that `PLUGIN_API`
  versions; a plugin registers its commands through `Registrar::command` and its other permission
  nodes through `Registrar::permission`. `PLUGIN_API` stays 1, as nothing was released: every change
  sits under `[Unreleased]` in 022's `CHANGELOG.md`. The contract now also depends on `WorldCommand`
  and `WorldExec`, and on `open-shen-commands`' `CommandDef`, `Args`, `Reply` and `Failure`, which
  count as contract types.
