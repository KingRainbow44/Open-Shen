# Human - Game Runtime

"One task per world"

"In the host's world task"

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"Packets + timers + slow tick"

"Gate decodes"

"Tunnel negotiated over broker"

---

# Agent - Game Runtime

## Scope

Builds the runtime half of `src/open-shen-game`: the world directory and world task lifecycle,
inbound routing from a tunnel session to its world task, packet dispatch through the registry's
handlers, the settle step after every input, the outbox flush as one ordered batch per receiver, the
10 Hz tick and timer wakes, sleeping and unloading idle worlds, panic isolation per world, the
tracing spans, counters and the runtime's Prometheus metrics, and the game crate's public surface:
`GameConfig` (every `[game.*]` section), `GameServer`, `GameError` and `load_config`.

Human decisions this plan follows, in the ledger's words: each world (host, guests and their
scenes) is one tokio task owning one ECS `World`, with synchronous `&mut` logic and I/O outside
via messages; dungeons, domains and tower floors run in the host's world task, homes get their
own; logic crates never see sessions, broker or database and push outbound messages to an outbox
and events and intents to queues the game drains to a fixpoint after each handler, then flushes
the outbox as one ordered batch; a world wakes on inbound messages and timers and runs one
fixed-rate schedule (10 Hz by default, configurable), idle worlds sleep; the gate decodes, so the
game is version-blind; client packets arrive on one tunnel per gate, tagged with the session id.

Left to other plans: the handler, event, intent and timer mechanisms themselves (020_ECS_CORE);
snapshots and moves (021_ECS_PERSIST_MOVE); the login sequence, first login, save cadence, kicks
and logout (031_GAME_LOGIN_SAVE); cross-seam routes, bridges and transactions (032_GAME_SEAM);
co-op and home transfer (033_GAME_COOP_TRANSFER); console commands (034_GAME_COMMANDS); the
tunnel's framing and negotiation (013_TRANSPORT_TUNNEL); config loading and process shutdown
(022_SERVER_FACADE).

## Depends on

- 020_ECS_CORE and 021_ECS_PERSIST_MOVE: `Registry`, `Handler`, `HandlerCtx`, `Outbox`,
  `Outbound`, `Recipient`, `SignalQueue`, `settle`, `SettleLimits`, `SettleReport`, `WallClock`,
  `advance_clocks`, `fire_due`, `next_deadline`, `PlayerIndex`, `WorldKind`, `WorldInit`,
  `WorldParts`, `GameData(Arc<ResourcePack>)`, `Registry::new_world(self: &Arc<Self>,
  &WorldInit)` (inserts `RegistryRef`), `Registry::restore_player`, `Registry::extract_player`.
- 013_TRANSPORT_TUNNEL: `Tunnel`, `TunnelRx`, `TunnelTx::send(OutboundBatch)`, `TunnelTx::close`,
  `OutboundBatch` (`frames`, `fanout`, `session_close`), `OutFrame::encode(&Packet, ClientSeq)`,
  `TunnelEvent` (`Opened`, `Frame`, `Closed`, `GoAway`, `Lost`), `TunnelSessionOpen`, `SessionId`,
  `SessionKey`, `ClientSeq`, `CloseReason`, `TunnelError`, `TunnelListener::accept`, and its
  ordering rules O1 to O6. `TunnelIdentity::generate()` and `TunnelListener::start(&Broker,
  &TunnelListenConfig, TunnelIdentity, CancellationToken)`. A `Frame` event always carries a
  message kind this build knows: 013 drops a `Data` or `DataFanout` frame whose kind the build
  lacks (`tunnel_unknown_kind_total`) before it reaches the reader.
- 011_TRANSPORT_BROKER: `ServerId` (the gate half of `SessionKey`).
- 007_PROTOBUF_COMPILER and 008_PROTO_REPO: `open_shen_proto::{Packet, MessageKind}`,
  `Packet::kind`, `Packet::decode_base(MessageKind, &[u8]) -> Result<Packet, DecodeError>`.
- 016_RESOURCES_READER: `open_shen_resources::{PackDir, PackError, ResourcePack,
  ResourcesConfig, LoadError}`, `PackDir::open`, `ResourcePack::load_from(&PackDir, &[Area])`,
  `PackDir::read_scripts() -> Result<Vec<(String, Vec<u8>)>, PackError>`; 017_RESOURCES_TABLES:
  `Area::ALL`.
- 019_LUA: `ScriptCache::preload(impl IntoIterator<Item = (String, Vec<u8>)>) ->
  Arc<ScriptCache>`, `LuaError`, `VmLimits` (`[game.lua]`; `Default` is 64 MiB and 5,000,000 instructions per call).
- 046_WORLD_GROUP: `open_shen_world_group::ScriptInputs { cache: Arc<ScriptCache>, limits:
  VmLimits }`, the world resource that carries both (019 has no `bevy_ecs`, so `VmLimits` is not
  a `Resource` itself).
- 015_SAVE_FORMAT: `OfflineOpKind`, `OfflineOpHandler`; 022 builds the `OfflineOpTable`.
- 039_WORLD_SCENE_CORE: `open_shen_world_scene::scene::players_in_scene(&World, Entity) ->
  Vec<Uid>`. 040_WORLD_SCENE_AOI: the `AoiStats` world resource, exported on `/metrics`.
- 059_QUEST_HANDLERS: `QuestExecFailures`, one per process, shared by every world.
  062_FEATURE_ACTIVITY: `ActivityKinds`, built by `GameBuilder::build` (022).
- The plans that own a `[game.*]` section's fields and defaults, each listed on its
  `GameConfig` field below.
- 031_GAME_LOGIN_SAVE: `LoginService`, `SaveQueue`, `LoginSaveConfig`,
  `login::on_session_open(&Arc<LoginService>, SessionRef, TunnelSessionOpen)`,
  `login::on_frame(&Arc<LoginService>, SessionKey, ClientSeq, Packet)` for sessions not yet in a
  world, `login::on_session_closed(&Arc<LoginService>, SessionKey, CloseReason)`,
  `save::leave_world(&mut WorldCx, uid, LeaveReason)` which extracts and queues the save.
- 034_GAME_COMMANDS: `CommandRegistry`, `ConsoleConfig`, `ConsoleHandle`; 036_MULTI_SERVICES:
  `ServerCalls` (lives in `src/multi/`).
- 022_SERVER_FACADE: `ConfigDoc`, `ConfigError`, the server shape (`load_config`, `run`),
  `BuildError`, `GameBuilder` (which calls `GameServer::new`), the process `CancellationToken`,
  the process metrics recorder and its naming rules.
- 011_TRANSPORT_BROKER: `Broker`, `BrokerError`. 013: `TunnelListenConfig`.
- Crates: `tokio` (rt, sync, time, macros), `tokio-util` (`CancellationToken`), `bytes`,
  `tracing`, `thiserror`, `metrics` 0.24.6 (workspace, 022), `reqwest` 0.13.5 (workspace, 023's
  features plus `json`) for 032's audit callout. The bootstrap's
  `metrics-exporter-prometheus` 0.18.3 is the current release built on that `metrics` 0.24 facade,
  so it exports what this crate, transport (011 to 013) and data (014) record.

## Design

### Module layout

```
src/open-shen-game/src/
  lib.rs              GameServer, GameError, load_config, used by main.rs and the facade
  main.rs             thin
  config.rs           GameConfig and the game-owned section structs
  preset.rs           ProcessResources, WorldPreset: resources every new world starts with
  runtime/mod.rs      re-exports
  runtime/config.rs   RuntimeConfig
  runtime/clock.rs    RuntimeClock: monotonic unix millis plus the region's admin offset
  runtime/directory.rs  WorldKey, WorldHandle, WorldDirectory, WorldError
  runtime/sessions.rs SessionTable, Route, SessionRef, the tunnel reader
  runtime/task.rs     WorldTask, TaskState, the select loop
  runtime/input.rs    WorldInput, InboundPacket, WorldCx
  runtime/dispatch.rs packet dispatch and response placement
  runtime/flush.rs    recipient resolution, grouping, encoding, sending
  runtime/guard.rs    panic catching, PanicWindow, schedule rebuild
  runtime/stats.rs    WorldStats
  runtime/testing.rs  test-only: RuntimeEnv builders, in-process gate tunnels
  login/ save/        031
  seam/               032
  coop/               033
  console/            034
  multi/              036 (ServerCalls, push subscriptions)
```

### Config

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeConfig {
    pub tick_hz: u32,              // 10
    pub inbox_capacity: usize,     // 1024
    pub max_signals: u32,          // 4096, above the official EventCenter cap (020)
    pub max_rounds: u32,           // 16
    pub idle_unload_ms: u64,       // 30000
    pub home_idle_unload_ms: u64,  // 600000, the official home_no_player_destroy_time
    pub slow_input_ms: u64,        // 50
    pub panic_limit: u32,          // 3
    pub panic_window_ms: u64,      // 60000
}

impl RuntimeConfig {
    /// `home_idle_unload` for a `Home` world, `idle_unload` for every other kind.
    pub fn idle_unload(&self, kind: WorldKind) -> Duration;   // and slow_input(), panic_window()
    pub fn tick_period(&self) -> Duration;                     // 1 s / tick_hz
    pub fn settle_limits(&self) -> SettleLimits;               // max_signals, max_rounds
}
```

Every value except `tick_hz` (human) and `home_idle_unload_ms` (official) is
(agent). `home_idle_unload_ms` is the official `home_no_player_destroy_time`: the 3.4 gameserver
stops a home that has had no player for 600 s (`Home::onTimer`), and 033 relies on a home
outliving its last player by that long. The TOML section is
`[game.runtime]`, overridable as `OPEN_SHEN__GAME__RUNTIME__TICK_HZ` and so on (022).

`GameConfig` holds the whole `[game]` table, one field per section, each with its owning plan,
and `[resources]` beside it. `ResourcesConfig` (016) has no `Default` and `[game.tunnel] listen`
(013) has no default, so `GameConfig` is not deserialized itself and `[game]` cannot be absent
(agent):

```rust
#[derive(Clone, Debug)]
pub struct GameConfig {
    pub game: GameSections,
    pub resources: ResourcesConfig,      // [resources], 016
}

/// Every field but `tunnel` is `#[serde(default)]`.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSections {
    pub region_id: u32,                  // [game] region_id -> RegionId 054
    pub runtime: RuntimeConfig,          // [game.runtime], this plan
    pub tunnel: TunnelListenConfig,      // [game.tunnel], 013, required
    pub login_save: LoginSaveConfig,     // [game.login_save], 031, added by 031
    pub console: ConsoleConfig,          // [game.console], 034, added by 034
    pub lua: VmLimits,                   // [game.lua], 019
    pub world: WorldSection,             // [game.world] and its subsections, 039 048 049
    pub combat: CombatSection,           // [game.combat] -> CombatLimits 043, 042's limbo switch
    pub ability: AbilitySection,         // [game.ability], 044
    pub groups: GroupsSection,           // [game.groups] -> GroupLoadConfig 046
    pub audit: AuditSection,             // [game.audit] -> AuditRules 054, 032's audit callout
    pub daily: DailySection,             // [game.daily] -> DailyRules, 054
    pub player: PlayerSection,           // [game.player.bag] -> BagLimits 055, .teams 057
    pub shop: ShopSection,               // [game.shop], 064
    pub gacha: GachaSection,             // [game.gacha] -> GachaRules, 063
    pub gcg: GcgSection,                 // [game.gcg], 074
    pub home: HomeSection,               // [game.home], 052 075
    pub coop: CoopSection,               // [game.coop], 033
    pub mail: MailSection,               // [game.mail] -> MailSettings, 065, added later
    pub debug: DebugSection,             // [game.debug] -> AutoBorn, 031
}

/// Reads `[game]` (needs `[game.tunnel]`) and `[resources]`; checks `tick_hz` in 1..=60, an
/// `inbox_capacity` in 1..=`Semaphore::MAX_PERMITS` (above it `mpsc::channel` panics) and a
/// non-zero `idle_unload_ms`, `home_idle_unload_ms`, `panic_limit`, `panic_window_ms`,
/// `max_signals` and `max_rounds`, and a non-zero `[game.lua]` `memory_bytes` and
/// `instructions_per_call` (human).
pub fn load_config(doc: &ConfigDoc) -> Result<GameConfig, ConfigError>;
```

`login_save` and `console` land with the plans that own their types (031, 034). `mail` waits on
065: its `overflow` key has no TOML form in 065, and `ActionReason` and `MailContent` are 065's.
Until then the three fields are an `UnbuiltSection`, an empty `deny_unknown_fields` struct, so
022's sample config with its empty `[game.login_save]`, `[game.console]` and `[game.mail]` tables
loads and any key in them is refused (agent).
049's `SpawnTableMode` is defined by no plan, so `[game.groups]` carries only `GroupLoadConfig`
until 049 defines it.

A section whose values end up in a logic crate's resource is a plain serde struct in `config.rs`
with that resource's fields and the owning plan's defaults; the world preset (below) builds the
resource from it, so logic crates take no serde dependency for config. The sections and keys, all
off or unset by default where they are stricter than the official server (001 principle 3):

| Section | Keys and defaults | Owner |
|---|---|---|
| `[game]` | `region_id = 0` (official `Config::getRegionId`, sent in `PlayerDataNotify`) | 054 |
| `[game.lua]` | `memory_bytes` 64 MiB, `instructions_per_call` 5,000,000 (019's `VmLimits`) | 019, read by 046 |
| `[game.world]` | `area_polygon_check = false`, `check_unexpected_pos = false` (039's safe point jump, official `is_check_unexpected_pos`), `strict_point_scene = false`, `strict_force_sync = false`, `strict_projector_owner = false` (048's `ProjectorRules`, stricter than official), `station_train_state = false` (045's `SnezhnayaTrainRules`: a placed station train spawns with its track's state, off until CMB-173's station check shows the client places it by that state), `world_spawns = false`, `climate_meter = true` (039's climate meter, official, on since 045 resists it), `keep_last_valid_across_console_tp = false` (041's placement, looser than official) | 039, 040, 041, 048, 049 |
| `[game.world.speed_check]` | `enforce = false`, `kick = false` | 039 |
| `[game.world.drop]` | `max_split_count = 30` (official `MAX_SPLIT_COUNT`, from 7.2 behaviour) | 048 |
| `[game.world.gather]` | `respawn_after_ms = 172800000` (48 h), `check_every_ms = 60000` (048's `GatherConfig`, the period of a gather row with no save type) | 048 |
| `[game.world.interact_log]` | `interval_ms = 60000`, `limit = 1`, `min_count = 1` (048's `InteractLogLimit`, no official values in 3.4) | 048 |
| `[game.combat]` | `check_hit_sender = false`, `max_hit_damage` unset, `recompute_damage = false`, `abyss_kill_limbo_monster = true`, `creature_buffs = false` (043's `CreatureBuffComp`, which official 3.4 never enables) | 043, 042 |
| `[game.ability]` | `max_instanced_modifier_id = 2000` (official `modifier_id_error_num`, on by default; `4294967295` lifts it), `use_server_override_map = false` | 044, 045 |
| `[game.groups]` | 046's `GroupLoadConfig`: `unload_delay_ms = 10000`, `max_unloads_per_pass = 50`, `pass_every_ms = 1000`, `half_remote_level = "VISION_LEVEL_NORMAL"` (stands in for a level name 040 lacks, none in 7.2 since `VISION_LEVEL_HALF_REMOTE` is 040's; read by 040's `VisionLevel::from_name` names), `unlisted_npc_born = false` (unlisted `SceneNpcBorn` groups at a guessed suite 1; off by default, human answer 2026-12-14), `mp_play_head_groups = false` (071's head groups: an open mp play also registers its entry's born, reborn and reward groups, beyond official 3.4; the seam's `MpPlayHeadGroups`); 019's idle script eviction `script_idle_ms = 300000` (official `lua_script_cache_map_clear_time`) and `script_evict_every_ms = 120000` (official `lua_gc_interval`, 0 refused); 049's `SpawnTableMode` once defined | 046, 019, 049 |
| `[game.audit]` | `url` unset (audit off), `timeout_ms = 5000`, `language = ""`, `nickname_monthly_limit = 5`, `signature_monthly_limit = 5`, `auto_pass_hours = 72` | 054, 032 |
| `[game.daily]` | `timezone = "UTC"` | 054 |
| `[game.player.bag]` | `weapons`, `relics`, `material_kinds`, `furniture_kinds`, each `{ soft, hard }`; unset takes the pack's 7.2 constants; `legendary_key_limit = 3` (`LegendaryKeyLimit`) | 055 |
| `[game.shop]` | `rotate_anchor` unset (RFC 3339) | 064 |
| `[game.gacha]` | `general_restrict = false` (063's `GachaRules`, official `isGeneralGachaRestrictEnabled`) | 063 |
| `[game.gcg]` | `match_punish_secs = []` | 074 |
| `[game.home]` | `limited_shop_pools` (the `level`, `pool_id`, `count` rows of `HomeWorldLeastShopExcelConfigData`; default: AstaPS-Resource's rows), read only when the rows are not recovered from the 7.2 client; `furniture_make_slots_fallback` unset (a count per trust level), read only when 018's name map lacks the field. `HomeSection` below carries both | 052, 075 |
| `[game.player.teams]` | `default_teams = 4`, `max_teams = 20` (the 7.x limit; official 3.4 holds 10), as player-core's `TeamLimits`; `default_teams` other than 4 (official `isFormalTeam`) or `max_teams` below it refuses the start | 057 |
| `[game.coop]` | `applying_window_ms = 10000`, `apply_ttl_ms = 15000` (5 s past the 7.2 client's 10 s prompt), `enter_ttl_ms = 60000` | 033 |
| `[game.mail]` | 065's `MailSettings` | 065 |
| `[game.debug]` | `auto_born = false` (developer switch: a login with no avatar is born as Aether, no born screen; 031's `AutoBorn`) | 031 |

```rust
/// `[game.home]`; `Default` ships AstaPS-Resource's pool rows and no slot fallback.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HomeSection {
    pub limited_shop_pools: Vec<LimitedShopPool>,         // 052, when the 7.2 client gives none
    pub furniture_make_slots_fallback: Option<Vec<u32>>,  // 075, index is trust level - 1
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitedShopPool {
    pub level: u32,
    pub pool_id: u32,
    pub count: u32,
}
```

```rust
/// Process-wide values shared by every world; `GameBuilder::build` (022) fills it.
#[derive(Clone, Default)]
pub struct ProcessResources {
    #[cfg(feature = "feature-activity")]
    pub activity_kinds: ActivityKinds,               // 062, from GameBuilder::activity_kind
    #[cfg(feature = "player-quest")]
    pub quest_exec_failures: QuestExecFailures,      // 059, one shared counter table
}

/// Every resource a new world starts with before any plugin's `init_world`; built once by `run`.
#[derive(Clone)]
pub struct WorldPreset { /* one cloneable value per resource below */ }

impl WorldPreset {
    pub fn new(config: &GameConfig, data: &ResourcePack, scripts: Arc<ScriptCache>,
        process: ProcessResources) -> Self;
    /// Passed to `Registry::new_world` as its `preset` (020).
    pub fn insert(&self, world: &mut World);
}
```

`ProcessResources` and `WorldPreset` wait for their first consumer: every resource listed below
belongs to a logic crate not built yet (039 to 075), so the M1 slice passes an empty preset to
`Registry::new_world` and builds neither type (agent). The first logic plan that needs a section
in its world adds both here.

`insert` clones in, for the crates compiled in: every section resource of the table above
(`CombatLimits`, `GroupLoadConfig`, `SpawnTableMode`, `AuditRules`, `DailyRules`, `BagLimits`,
`MailSettings` and the rest, each in its owner's type), with `world-group` compiled in 046's
`ScriptInputs { cache: Arc<ScriptCache>, limits: VmLimits }` (the shared cache and the
`[game.lua]` section), with `world-home` compiled in 052's `HomeWeekClock { timezone }`
from `[game.daily] timezone` (world crates cannot name 054's player-side `DailyRules`,
and 052's `check_refresh` runs on the home timer), and both process resources. Every world of the
process therefore shares one `ActivityKinds` map and one `QuestExecFailures` table.

### The game server

```rust
pub struct GameServer {
    registry: Arc<Registry>,
    commands: Arc<CommandRegistry>,     // 034 adds it
    offline_ops: Arc<OfflineOpTable>,   // 022 adds it, with GameBuilder
    process: ProcessResources,          // added with the preset
}

impl GameServer {
    /// Built by `GameBuilder::build` (022); M1 takes the registry alone.
    pub fn new(registry: Arc<Registry>) -> Self;
    pub fn console(&self) -> ConsoleHandle;                       // 034
    pub async fn run(self, config: GameConfig, broker: Broker, shutdown: CancellationToken)
        -> Result<(), GameError>;
}

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error(transparent)]
    Build(#[from] BuildError),          // 022 adds it, with GameBuilder
    #[error("resources: {0}")]
    Pack(#[from] PackError),
    #[error("resources: {0}")]
    Resources(#[from] LoadError),
    #[error("resource load task: {0}")]
    LoadTask(#[from] JoinError),        // the blocking pack load panicked
    #[error("tunnel: {0}")]
    Tunnel(#[from] TunnelError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
}
```

`preload` returns no `Result`, so `GameError::Scripts` is gone (agent).

Every server exposes `/metrics` through the bootstrap crate (human, this plan's question 1):
`main.rs` is `open_shen_bootstrap::main(ServiceKind::Game, load_config, run)`, which installs the
Prometheus recorder before `run`. Until 022's `GameBuilder` exists, its `run` builds
`GameServer::new` over an empty `Registrar`.

`run`: `broker.serve_ping` (first, by 022 rule 1: the ping answers while the pack loads, and a
failing load ends `run` with its error, which stops the ping); on `spawn_blocking`, `PackDir::open(&config.resources)` once (a
directory or a `.zip`, 016) and `ResourcePack::load_from(&pack, &Area::ALL)`, then
`open_shen_lua::ScriptCache::preload(pack.read_scripts()?)` on a second `spawn_blocking` (019;
one cache per process, shared by every world task); build the `WorldPreset` and `RuntimeEnv`
(031's `LoginService` and `SaveQueue` included); call
`TunnelIdentity::generate()` once and pass it to `TunnelListener::start` (013), which binds the
listener; then the accept loop
below until `shutdown`, then `Shutdown` to every world and 031's save drain. Every task it
spawns is owned by a `JoinSet` (022 rule 3).

The M1 slice loads the pack and skips the script preload: its only consumer is 046's
`ScriptInputs` in the preset, and compiling every script at startup for nobody is waste (agent).
On `shutdown`, or when the listener ends on its own, it drains the listener, cancels the worlds'
token (`RuntimeEnv::shutdown`, which every world task watches), waits for the directory's
`TaskTracker` for at most 031's `save_drain_timeout_ms` (60 s; `WorldDirectory::wait` returns
the listed worlds still running past it, and one `error!` names them, an empty list included,
before they are left behind, human, open question 2), then cancels the readers' token and joins
the readers. The save flush shares that deadline: `save::shutdown::drain` waits for the worlds,
then for dbgate's acks, within one `save_drain_timeout` (agent), so the all-in-one's world
reserve of one drain plus 10 s holds. A world wedged in a synchronous loop keeps its worker thread
forever, and dropping a runtime joins every worker, so bootstrap's `block_on_and_stop` (every
server binary and the all-in-one) stops the runtime with a 5 s `shutdown_timeout` and the
process exits without it. Both tokens are `run`'s own,
not children of the process token, so a signal cannot stop a world before the drain or a reader
before the worlds have queued their `ServerShutdown` kicks. A reader whose token is cancelled
calls `TunnelTx::close` and keeps reading until `Lost`: dropping its `TunnelRx` would end the
connection before the writer has sent those kicks (agent).

### Identity and the directory

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldKey { pub kind: WorldKind, pub owner: Uid }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldTaskId(u64);

#[derive(Clone)]
pub struct WorldHandle { key: WorldKey, id: WorldTaskId, tx: mpsc::Sender<WorldInput> }

impl WorldHandle {
    pub fn key(&self) -> WorldKey;
    pub fn id(&self) -> WorldTaskId;
    pub fn is_stopped(&self) -> bool;
    pub fn try_packet(&self, packet: InboundPacket) -> Result<(), InboundError>;
    /// Marks the world stopping, so `get_or_start` starts a fresh one, then sends
    /// `WorldInput::Shutdown`; a world that already stopped is left alone.
    pub async fn shutdown(&self);
    /// Runs `f` on the world task, then settles and flushes like any other input.
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut WorldCx) -> T + Send + 'static,
    ) -> Result<T, WorldError>;
}

pub struct WorldDirectory {
    worlds: Mutex<HashMap<WorldKey, WorldHandle>>,
    next_id: AtomicU64,
    tasks: TaskTracker,                  // tokio-util; `run` waits on it at shutdown
}

impl WorldDirectory {
    /// Returns the live task for `key`, or spawns one; a closed or stopping handle is replaced.
    /// Handing a world out restarts its idle window.
    pub fn get_or_start(&self, key: WorldKey, env: &RuntimeEnv) -> WorldHandle;
    pub fn get(&self, key: WorldKey) -> Option<WorldHandle>;
    pub fn len(&self) -> usize;
    /// Only while the entry still carries `id`.
    pub(crate) fn remove(&self, key: WorldKey, id: WorldTaskId);
    /// Waits up to `within` for every world task; past it, the listed worlds still running.
    pub(crate) async fn wait(&self, within: Duration) -> Result<(), Vec<WorldKey>>;
}

/// What every world task needs from the process.
#[derive(Clone)]
pub struct RuntimeEnv {
    pub registry: Arc<Registry>,
    pub data: Arc<ResourcePack>,
    pub config: RuntimeConfig,
    pub clock: RuntimeClock,
    pub directory: Arc<WorldDirectory>,
    pub sessions: Arc<SessionTable>,
    pub broker: Broker,                  // 031 adds it
    pub login: Arc<LoginService>,        // 031
    pub saves: SaveQueue,                // 031
    pub commands: Arc<CommandRegistry>,  // 034
    pub offline_ops: Arc<OfflineOpTable>, // 022, applied by 031
    pub scripts: Arc<ScriptCache>,       // 019, added with the preset
    pub preset: Arc<WorldPreset>,        // inserted into every new world, added with it
    pub http: reqwest::Client,           // 032's audit callout, built once by run, added by 032
    pub shutdown: CancellationToken,     // the worlds' token; `run` cancels it after the drain
}

#[derive(Debug, thiserror::Error)]
pub enum WorldError {
    #[error("world {0:?} has stopped")]
    Gone(WorldKey),
    #[error("world {0:?} panicked while running a call")]
    Panicked(WorldKey),
}

#[derive(Debug, thiserror::Error)]
pub enum InboundError {
    #[error("world inbox is full")]
    Full,
    #[error("world task has stopped")]
    Gone,
}
```

`get_or_start` only spawns the task and inserts its handle; the task builds its world on its
first poll, inside `supervise`'s guard, so a slow `init_world` holds no lock and a panicking one
stops only that world (agent). It builds it with `env.registry.new_world(&WorldInit { owner, kind,
seed, data: env.data.clone(), now }, &|w| env.preset.insert(w))` (020), which wraps the pack in
`GameData`, clones the registry `Arc` into `RegistryRef` and inserts the preset before any
plugin's `init_world`. The directory is a `std::sync::Mutex`, never held across an
await. Big worlds are keyed by their
host, homes by their owner; dungeons, domains and tower floors are scenes inside the host's world
and have no key of their own. The task removes its own entry on exit, only if the entry still
carries its `WorldTaskId`. The M1 `RuntimeEnv` holds `registry`, `data`, `config`, `clock`,
`directory`, `sessions` and `shutdown`; each other field arrives with the plan that owns it.

### Sessions and inbound routing

```rust
/// Std lock, never across an await. Each entry keeps the session's `SessionRef` (so a kick can
/// close it on its gate), which names the reader that opened it.
pub struct SessionTable { entries: RwLock<HashMap<SessionKey, Entry>>, next_reader: AtomicU64 }

impl SessionTable {
    pub fn route(&self, key: SessionKey) -> Option<Route>;
    /// Re-points an open session (031, 033); false once it has closed.
    pub fn set_route(&self, key: SessionKey, route: Route) -> bool;
    pub fn session(&self, key: SessionKey) -> Option<SessionRef>;
    /// Sends `session_close` and forgets the entry; the gate sends no `Closed` back.
    pub fn kick(&self, key: SessionKey, reason: CloseReason) -> Option<Route>;
    /// `kick`, only while the entry is still `session` (same key and reader).
    pub(crate) fn kick_session(&self, session: &SessionRef, reason: CloseReason) -> Option<Route>;
}

#[derive(Clone)]
pub enum Route {
    Login,
    InWorld { uid: Uid, world: WorldHandle },
    Transferring { uid: Uid },
}

/// `close(reason)`; `same_session` compares key and reader, since a restarted gate counts its
/// session ids from 1 again on a new tunnel.
#[derive(Clone)]
pub struct SessionRef { pub key: SessionKey, pub tunnel: TunnelTx, pub(crate) reader: ReaderId }

pub struct InboundPacket {
    pub uid: Uid,
    pub client_seq: ClientSeq,
    pub kind: MessageKind,
    pub body: Bytes,
    pub received: Instant,
}

/// One per accepted tunnel; ends with the tunnel, which `stop` closes once its queue is written.
pub async fn run_tunnel_reader(tunnel: Tunnel, env: RuntimeEnv, stop: CancellationToken);
```

The game's `TunnelListener::accept` loop (lib.rs) spawns one reader per tunnel and keeps its
`JoinHandle`. Keys are `SessionKey { gate: tunnel.peer's server id, session }`. For each event:

- `Opened { session, open }`: insert `Route::Login`, call 031's
  `login::on_session_open(&env.login, SessionRef { key, tunnel }, open)`.
- `Frame`: its kind is one this build knows (013 dropped any other). By route. `InWorld` goes
  to `world.try_packet` undecoded; the world task decodes with
  `Packet::decode_base`, so one reader never decodes for every world (013). `Login` is decoded here
  and goes to 031's `login::on_frame(&env.login, key, client_seq, packet)`. `Transferring` is
  dropped at `debug!` (033 re-points the session when the transfer finishes). No route: throttled
  `debug!` (O5 in 013: a close can cross in flight).
- `try_packet` returning `Full`: close the session with `CloseReason::ServerKick` through
  `OutboundBatch::session_close` and run 031's leave path, as 013's backpressure rule requires. A
  dropped message would desync the client; holding the reader would stall every session on the
  gate. `Gone`: drop; the logout path cleans the route.
- `Closed`: remove the route; for `Login`, call 031's
  `login::on_session_closed(&env.login, key, reason)`; for `InWorld`, ask the world to run 031's
  `save::leave_world(cx, uid, LeaveReason::Disconnect)`.
- `Lost(_)`: every session whose key names this gate is handled as `Closed` (013, "When an end
  dies"). `GoAway`: nothing; the gate closes its sessions itself.

M1, before 031 (agent): `Opened` inserts `Route::Login` and stops there, and a `Login` frame is
dropped at `debug!`; 031 adds its three calls. The leave path is a `WorldHandle::run` that
detaches the uid, only while the world still holds that same session (key and reader) for it (a
newer session of the player stays), spawned on a `JoinSet` the reader owns so the reader never
awaits it; 031 swaps the body for `save::leave_world`. An entry belongs to the reader that
opened it: `Frame`, `Closed` and `Lost` act only on this reader's entries, so a replacement
tunnel from the same gate keeps its own sessions. An `Opened` for a key still in the table, from
any reader, treats the stale entry as closed first. `WorldCx::kick` and the full-inbox kick go
through `kick_session`, so a stale kick leaves the newer session under the key open.

The reader never awaits anything slow (013 backpressure rule): `try_packet` and the table lock are
the only work per frame. A gate's frames for one session ride one tunnel and one reader, so
per-session order reaches the world unchanged. Who writes `InWorld` and `Transferring` is 031 and
033.

A base decode failure in the world task is dropped with a throttled `warn!` (power-of-two gate
from `rust.md`) and counted: the gate produced those bytes from a `Packet`, so a failure means the
gate and game builds disagree on a message under the same stable command id (008), which the
checked-in lock file test (010) exists to stop. It is never client input.

### World task

```rust
pub type WorldCall = Box<dyn FnOnce(&mut WorldCx) + Send>;

pub enum WorldInput {
    Packet(InboundPacket),
    Run(WorldCall),
    Shutdown,
}

pub struct WorldCx<'a> {
    pub world: &'a mut World,
    pub registry: &'a Registry,
    sessions: &'a mut HashMap<Uid, SessionRef>,
    stats: &'a mut WorldStats,
    react: &'a mut Schedule,
    key: WorldKey,
    env: &'a RuntimeEnv,
}

impl WorldCx<'_> {
    pub fn key(&self) -> WorldKey;
    pub fn env(&self) -> &RuntimeEnv;
    pub fn stats(&self) -> &WorldStats;
    /// Delivers what this call queued so far, as the settle after it would.
    pub fn settle(&mut self);
    pub fn attach(&mut self, uid: Uid, session: SessionRef);
    pub fn detach(&mut self, uid: Uid) -> Option<SessionRef>;
    pub fn session(&self, uid: Uid) -> Option<&SessionRef>;
    pub fn is_attached(&self, uid: Uid) -> bool;
    /// Closes the session on its gate (`kick_session`) and detaches it; the player stays.
    pub fn kick(&mut self, uid: Uid, reason: CloseReason);
    /// Players present in `PlayerIndex`, attached or held for reconnect (031).
    pub fn players(&self) -> usize;
}

/// Queues `f` to run on this world after the current flush, then settles and flushes again.
pub fn defer(world: &mut World, f: impl FnOnce(&mut WorldCx) + Send + 'static);
```

`defer` pushes onto a `Deferred` world resource that the task drains, in push order, after each
flush; a deferred closure that defers again runs in the same drain, and the drain stops once the
world is `Stopping` (a deferred call reaching the panic limit). One drain runs at most
`max_signals` calls (human, open question 5); the rest wait for the loop's last `select!` arm,
which yields once and drains again, so inputs, timers and ticks still get their turn, and a
leftover call can run after the next inbox input where it used to run before it. A world that
stops with calls left drops them, as it drops a panicking wake's: at shutdown the stopping drain
runs at most `max_signals` calls and `stop` drains none, so calls past the cap are dropped where
all of them used to run. Handlers use it to leave the
world (logout, 031) or to start async work, which the closure spawns through its owner (036's
`ServerCalls`, 033's transfer driver) and which comes back with `WorldHandle::run`.

```rust
struct WorldTask {
    key: WorldKey,
    id: WorldTaskId,
    parts: WorldParts,                         // world, tick schedule, react schedule
    sessions: HashMap<Uid, SessionRef>,
    rx: mpsc::Receiver<WorldInput>,
    state: TaskState,
    panics: PanicWindow,
    stats: WorldStats,
    env: RuntimeEnv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskState { Running, Sleeping { since: Instant }, Stopping }
```

Lifecycle (agent):

```
spawned --------------------------------> Sleeping   (no players yet; 031 attaches the first)
Sleeping --attach--> Running
Running --last detach--> Sleeping
Sleeping --idle_unload(kind) elapsed--> Stopping
Running | Sleeping --Shutdown input, process shutdown, or panic limit--> Stopping
Stopping: run save::leave_world for every present uid, attached or not, wait for 031's hand-off
```

Until 031 lands, `Stopping` kicks every attached session (`ServerShutdown` on process shutdown,
`ServerKick` otherwise) and removes the directory entry (agent). It closes the inbox first, so
`get_or_start` sees the handle as stopped and starts a fresh task instead of handing it out; a
call that still lands in the closed inbox answers `WorldError::Gone` (agent).

The idle unload decides and unlists under the directory lock, the lock `get_or_start` and `get`
hand worlds out under, and each hand-out stamps the entry. A world handed out after its idle
window began restarts the window from that stamp instead of stopping, so a caller that got the
handle a moment before the deadline still lands its call (agent). Only a caller that holds a
handle for a whole idle window before sending can still get `Gone`. `WorldHandle::shutdown`
marks the handle stopping before it queues `Shutdown`, so from then on `get_or_start` starts a
fresh world for the key while the old one finishes (agent).

`Sleeping` runs no tick schedule and fires no timers; only inputs wake it. A world with no players
has nobody to send to and no player clock to advance, so nothing is lost; wall timers that came due
fire on the first wake after, once each (020 repeat rule). Leaving a `Big` world empty normally
means its host logged out, so 031 sends `Shutdown` right away and `idle_unload` only covers homes
and aborted logins. A `Home` world waits `home_idle_unload_ms` (600 s) without a player, as the
official `Home::onTimer` does, so a visitor or the owner coming back within that window finds it
running; every other kind waits `idle_unload_ms`.

The loop, one `tokio::select!` with `biased;` in this order:

1. `env.shutdown.cancelled()`: close the inbox, run what is already queued (bounded by the inbox
   capacity) so the last moves, logouts and leaves land before the kicks and 031's save, then
   `Stopping` (agent).
2. `sleep_until(next timer deadline)`, if `Running` and a deadline exists: timer wake.
3. `tick.tick()`, if `Running`: tick wake. `interval(1 s / tick_hz)` with
   `MissedTickBehavior::Delay`, so a slow tick shifts the next one instead of bursting. After the
   tick, the inputs queued at that moment run, at most that many: a tick that overran its period
   is due again at once and would otherwise win every turn and starve the inbox (agent).
4. `sleep_until(since + idle_unload(key.kind))`, if `Sleeping`: `Stopping`, unless an input is
   already queued or the world was handed out since `since`; a queued input runs, a hand-out
   moves `since` to it, and the deadline comes round again (agent).
5. `rx.recv()`: input wake; `None` means every handle dropped, then `Stopping`.

Timers and ticks come before inputs so a packet flood cannot starve them; inputs cannot starve
ticks either, since ticks are rare and the batch after a tick is bounded. After each wake the
state follows `players()`.

### What each wake does

Every wake starts the same way: set `WallClock` from `RuntimeClock::now()` (start unix millis plus
`tokio::time::Instant` elapsed, so it is monotonic and follows paused test time, plus the region's
admin offset), then `advance_clocks`. When `now` reads earlier than the world's `WallClock` (the
offset went down), the wake first runs 020's `rewind_wall_clock`, which moves the clock, every
wall timer and every running clock's anchor back by the difference and queues
`WallClockRewound`, and moves the per-player `LastSave` and `LastPing` stamps back by as much,
so autosave, the ping timeout and every wall timer keep their remaining delays. Then:

`RuntimeClock::now` is the game-rule clock and the one function every world reads time through:
`real_now` plus the offset 034's `time` sets, 011's `ClockOffset` every clone shares, 0 unless an
operator set one. `instant_at` maps a game time back through the current offset, so a timer
wakes when `now` reaches it. `real_now` is for what is not a game rule: the account ban check at
login. 011's `follow_clock` lists sdk's `clock/<region>` (035) at start and every 60 s and
applies `G.sdk.setting.changed` between, dropping a change older than the stamp it last applied
(023's setting stamps); a change to a non-zero offset logs at `warn!`, back to 0
at `info!`, an unreadable value at `warn!` and keeps the offset. Running worlds follow a lower
offset as above; other absolute times a world holds (a saved deadline, a cooldown stamp) stay at
the later clock, and the ones a player notices tolerate that on their own: the daily reset (054),
resin regen (054), expeditions (056) and forge queues (068). Official 3.4 reads one offset from
`../time_offset.txt` at start into `TimeUtils`, so its clock never moves back at runtime; Lua's
`os.time` stays real time here as there.

| Wake | Body (inside the panic guard) | Settles | Flushes |
|---|---|---|---|
| `Packet` | dispatch (below) | once after the handler | once |
| `Run(f)` | `f(cx)` | once after `f` | once |
| timer | `fire_due` | after each fired timer | once after all |
| tick | `fire_due`, then `tick.run(world)` | after each timer, then after the schedule | once |

`settle` is 020's: drain signals to the fixpoint and run the react schedule between rounds, within
`SettleLimits { max_signals, max_rounds }`. A `GuardTrip` is logged at `error!` with the world key
and the sample of signal type names, counted, and processing continues.

### Dispatch and response order

```rust
fn dispatch(task: &mut WorldTask, input: InboundPacket);
```

1. `PlayerIndex::get(uid)`; missing means the player left after the packet was queued: drop at
   `debug!`. Found, the player's `LastPing` (020) is set to `WallClock` now, before the decode,
   whatever the kind: official `defaultProcessPacketFunc` refreshes `last_recv_ping_time_` there
   for every reliable packet the client may send, and every client packet is reliable over KCP
   (the official gate marks each one so). The ping timeout (031) and 039's stale-holder check
   read it.
2. `Packet::decode_base(kind, &body)`; a failure is dropped as above.
3. `registry.handler(kind)`; missing: drop with a throttled `debug!` naming the kind. No
   generic error response exists in the protocol, so none is sent.
4. `HandlerCtx { uid, player, client_seq }`.
5. `Handler::Notify(f)`: call. `Handler::Request(f)`: call and keep the returned response.
6. `settle`.
7. Push the response, if any, as `Outbound { to: Recipient::Player(uid), packet, client_seq:
   Some(client_seq) }`, after everything the handler and settle pushed.
8. Flush.

Client-visible ordering this guarantees, per receiver: everything a request caused (its own
notifies, every event chain, every react-schedule reaction such as fight property recalculation)
arrives before its response, and in push order. That is the official order: the handler wrapper
sends the Rsp after `on*Req` returns, and `FightPropGuard` recalculates inside the handler. A
handler that needs a different order (a response the client must see before a following notify)
registers with `on_notify` and places it with `Outbox::respond` (020).

The time from `received` to the end of the flush is measured; above `slow_input` it is logged at
`warn!` (throttled) with the kind, as the official `checkPacketCostTimeOnPacketEnd` does.

### Flush

```rust
pub(crate) struct Resolved { pub entry: Outbound, pub receivers: Vec<Uid> }

pub(crate) fn resolve(world: &World, attached: &HashMap<Uid, SessionRef>, to: &Recipient)
    -> Vec<Uid>;

/// One per tunnel: each outbox entry once, with the sessions on that tunnel it reaches.
pub(crate) struct GateBatch {
    pub gate: ServerId,
    pub reader: ReaderId,
    pub tunnel: TunnelTx,
    pub entries: Vec<(OutFrame, Vec<SessionId>)>,
}

/// One batch per tunnel, entries in outbox order, each encoded once; also the uids whose
/// frame passed 013's cap.
pub(crate) fn group(world: &World, attached: &HashMap<Uid, SessionRef>, entries: Vec<Outbound>)
    -> (Vec<GateBatch>, Vec<Uid>);
/// One `TunnelTx::send` per tunnel; returns the frames sent.
pub(crate) fn send(batches: Vec<GateBatch>) -> u64;
```

`resolve` reads the `World` for 039's `players_in_scene`. Batches are grouped by the
`SessionRef`'s reader, one per tunnel: while a gate's replacement tunnel takes over, the old
tunnel's sessions and the new one's share a gate id, and grouping by it sent the new sessions'
frames down the dead tunnel (agent). A fan-out frame carries no `client_seq`; only responses set
one, and they name one player.

1. `Outbox::take()`.
2. Resolve each entry: `Player` and `Players` as given; `Scene { scene, except }` through
   `players_in_scene`; `World { except }` as every attached uid. Remove `except`, deduplicate,
   drop uids that are not attached (`trace!`).
3. Encode each entry once with `OutFrame::encode(&packet, client_seq)` (`ClientSeq(0)` when the
   entry has none); every receiver shares the body.
4. Walk the entries in order and split receivers by tunnel. On each tunnel, an entry with one
   receiver there is `batch.frames(session, &[frame])`; with several, `batch.fanout(&sessions,
   &frame)`. Each receiver's frames therefore keep outbox order, which is the "one ordered batch"
   per receiver. Before an entry joins a tunnel's batch, `OutFrame::fits` checks it against 013's
   `MAX_FRAME` for that tunnel's receiver count. One that does not fit is dropped for those
   receivers (human): a throttled `warn!` names the kind and size,
   `open_shen_game_oversize_frames_total` counts it, and those uids are left out of every later
   entry of the flush, so nothing they would have seen after it is sent either. There is no
   flush split (human): a batch past the 32 MiB budget still stalls the tunnel.
5. `TunnelTx::send(batch)` once per tunnel. 013 writes a batch contiguously (O4) and marks the
   last frame of each session `BATCH_END`, where the gate flushes KCP. An error means the tunnel is
   stalled or gone as a whole; it is logged at `debug!` and the reader's `Lost` event cleans up.
6. Kick every uid step 4 dropped with `CloseReason::ServerKick` through `WorldCx::kick`, after the
   sends, so the frames before the oversize one reach the gate ahead of the close.

Version re-encoding per receiver happens in the gate (026_GATE_SESSION, 027_GATE_ROUTING); the
world never sees a client version.

### Panic isolation

Every wake body runs inside `std::panic::catch_unwind(AssertUnwindSafe(..))`. On a panic:

1. `error!` with the world key, the input kind or wake type, and the panic message.
2. `SignalQueue::clear()`: the chain that panicked does not continue. The calls the panicking body
   `defer`red are dropped with it; calls queued before it still run (agent).
3. Flush what is already in the outbox (agent): those packets describe changes that did happen; no
   response is sent for a panicked request. If the input was a request of a scene-entry or login
   step (`PlayerLoginReq`, `EnterSceneReadyReq`, `SceneInitFinishReq`, `EnterSceneDoneReq`,
   `PostEnterSceneReq`), kick that session with `CloseReason::ServerKick` through 031 after the
   flush, since the client would sit on the loading screen waiting for the response; other
   requests leave the session open (agent; Starlight (kitkat-multiverse) kicks on every fault).
4. Rebuild both schedules from the registry. Verified in 0.20.1: the single-threaded executor keeps
   its `completed_systems` bits when a system unwinds, so a reused schedule would skip systems on
   its next run.
5. Record the time in `PanicWindow`; `panic_limit` panics inside `panic_window` move the task to
   `Stopping`, which saves and kicks its players through 031 (agent, accepted: most panics are a
   bad index in one handler and leave the rest of the state sound).

`Run` closures that panic answer their caller with `WorldError::Panicked`. The task future itself
runs inside `supervise`, spawned on the directory's `TaskTracker`, which polls it under
`catch_unwind`; a panic outside every wake guard logs `error!`, removes the entry, and kicks every
session whose route names that `WorldTaskId` (agent: a `JoinHandle` would need a task to await
it, `catch_unwind` around `poll` needs none). Unwinding must stay enabled: no `panic = "abort"` in any profile.

### Tracing and counters

Spans: `world{kind, owner}` for the task's life; `input{uid, kind}` per packet; `call` per `Run`;
`tick`; `timers{count}`; `flush{receivers, frames}` at `trace`. Ids ride on spans, values are
interpolated into messages (`rust.md`). Lifecycle lines at `info!`: world started, stopped.

```rust
#[derive(Clone, Debug, Default)]
pub struct WorldStats {
    pub inputs: u64,
    pub ticks: u64,
    pub timers_fired: u64,
    pub signals: u64,
    pub guard_trips: u64,
    pub panics: u64,
    pub frames_sent: u64,
    pub slow_inputs: u64,
}
```

Kept on the task, read through `WorldHandle::run(|cx| cx.stats())` by the console and admin
(034, 035), and summarised at `debug!` on the first tick after each 60 s. `inputs` counts client
packets, not `Run` calls. The process-wide inbound drops are only the labelled metric below.

Every increment of a `WorldStats` field also records the process-wide metric of the same name
through the `metrics` macros, so `/metrics` (022) serves the sum over all worlds (human) and the
console keeps the per-world view. After each wake the task also adds the growth of 040's
`AoiStats` resource since the last wake to the AOI counters. No metric carries a world key or
uid label (022's rules). `run` describes every metric below with `describe_counter!` and its
siblings before the first world starts:

| Metric | Kind | Source |
|---|---|---|
| `open_shen_game_worlds` | gauge, label `kind` (`big`, `home`) | directory, on task start and exit |
| `open_shen_game_inputs_total` | counter | `WorldStats::inputs` |
| `open_shen_game_ticks_total` | counter | `ticks` |
| `open_shen_game_timers_fired_total` | counter | `timers_fired` |
| `open_shen_game_signals_total` | counter | `signals` |
| `open_shen_game_guard_trips_total` | counter | `guard_trips` |
| `open_shen_game_panics_total` | counter | `panics` |
| `open_shen_game_frames_sent_total` | counter | `frames_sent` |
| `open_shen_game_slow_inputs_total` | counter | `slow_inputs` |
| `open_shen_game_inbound_dropped_total` | counter, label `reason` (`full`, `gone`, `no_route`, `decode`) | `SessionTable`, the world task |
| `open_shen_game_oversize_frames_total` | counter | flush, a frame past 013's `MAX_FRAME` dropped |
| `open_shen_game_input_seconds` | histogram | `received` to the end of the flush |
| `open_shen_game_tick_seconds` | histogram | one tick's run and flush |
| `open_shen_game_tick_overruns_total` | counter | ticks whose run and flush took longer than the tick period |
| `open_shen_game_tick_lateness_seconds` | histogram | a tick's scheduled instant to its start; grows first when the runtime is short of CPU |
| `open_shen_game_tick_period_seconds` | gauge | `1 / tick_hz`, set once by `run`, so a load test judges ticks by this server's budget |
| `aoi_recomputes_total` | counter | 040's `AoiStats::recomputes` |
| `aoi_relocations_total` | counter | `AoiStats::relocations` |
| `aoi_appears_total` | counter | `AoiStats::appears` |
| `aoi_disappears_total` | counter | `AoiStats::disappears` |
| `aoi_slow_ticks_total` | counter | `AoiStats::slow_ticks`, ticks whose `update_sight` took over 5 ms |
| `open_shen_game_quest_exec_failures_total` | counter, label `exec` (the exec type name) | 059's `run_execs`, beside `QuestExecFailures::record` |

M1 records and describes every row but the quest counter, which lands with 059 (agent).

The player gauges and the login and save counters are 031's. The quest counter is the one a
logic crate records itself (059), through the same process recorder; it is listed here because
059 is not a server plan.

## Persistence

None. The runtime calls 031's save path and 021's snapshot functions; it stores nothing.

## Events and intents

None of its own. It runs `settle` after every input and wake.

## Packets

Handles none itself and sends none itself. Ordering it guarantees for every handler: per receiver,
push order; a request's response after every notify the request caused. Packets for sessions still
logging in go to 031.

## Data

None.

## Tests

Unit tests in `src/open-shen-game`, with tokio time paused (`#[tokio::test(start_paused = true)]`)
and a real in-process tunnel pair from 013 where a tunnel is needed:

- `runtime/flush.rs`: `entries_for_one_receiver_keep_push_order`,
  `a_scene_recipient_skips_its_except_uid`,
  `a_scene_recipient_reaches_the_attached_members_of_that_scene_only`,
  `a_world_recipient_reaches_every_attached_player_once`,
  `an_entry_for_a_detached_player_is_dropped`, `an_entry_is_encoded_once_for_all_receivers`,
  `receivers_on_two_gates_get_one_batch_per_tunnel`,
  `a_replacement_tunnel_from_the_same_gate_gets_its_own_batch`,
  `an_entry_for_several_receivers_on_one_gate_becomes_one_fanout_frame`,
  `an_entry_over_the_frame_cap_is_dropped_and_names_its_receivers`,
  `a_receiver_of_an_oversize_entry_gets_no_later_entry_of_the_flush`.
- `runtime/task.rs` also: `an_oversize_frame_kicks_only_its_receivers_and_keeps_the_tunnel`.
- `runtime/dispatch.rs`: `a_response_is_flushed_after_the_notifies_its_request_caused`,
  `a_response_carries_its_request_client_seq`, `a_packet_for_a_player_not_in_the_world_is_dropped`,
  `an_unhandled_kind_is_dropped_without_a_response`, `a_body_that_fails_to_decode_is_dropped`,
  `any_client_packet_stamps_the_last_ping_even_one_nothing_handles`.
- `runtime/task.rs`: `a_world_with_players_ticks_ten_times_per_second`,
  `a_world_without_players_neither_ticks_nor_fires_timers`,
  `a_due_timer_fires_between_ticks_at_its_deadline`,
  `an_empty_world_stops_after_the_unload_delay`,
  `an_empty_home_world_runs_until_600_seconds_without_a_player`,
  `attaching_a_player_wakes_a_sleeping_world`,
  `a_guard_trip_is_counted_and_the_world_keeps_running`,
  `a_tick_that_overruns_its_period_still_lets_inputs_through`,
  `a_call_queued_at_the_unload_deadline_is_answered`,
  `a_world_handed_out_before_its_unload_deadline_takes_the_call`,
  `inputs_queued_before_process_shutdown_run_before_the_world_stops`,
  `a_world_stopping_on_a_deferred_panic_runs_no_more_deferred_calls`,
  `a_closure_deferred_by_a_panicking_call_never_runs`,
  `a_self_deferring_closure_cannot_keep_its_world_from_its_inbox`.
- `runtime/guard.rs`: `a_panicking_handler_does_not_stop_the_world`,
  `signals_left_by_a_panic_are_cleared`, `the_tick_schedule_runs_every_system_after_a_panic`,
  `three_panics_within_a_minute_stop_the_world`, `a_panicking_run_call_returns_panicked`,
  `a_panic_in_a_scene_entry_request_kicks_its_session`,
  `a_panic_in_another_request_leaves_the_session_open`,
  `the_panic_window_counts_only_panics_inside_it`, `a_panic_message_reads_str_and_string_payloads`.
- `runtime/sessions.rs`: `frames_of_one_session_reach_the_world_in_order`,
  `a_full_world_inbox_closes_the_session_with_server_kick`,
  `a_frame_for_a_transferring_session_is_dropped`, `a_closed_session_leaves_its_world` (M1:
  `a_closed_session_is_detached_from_its_world`; 031 makes it leave),
  `a_lost_tunnel_closes_every_session_of_that_gate`,
  `the_same_session_id_on_two_gates_routes_to_two_players`,
  `an_old_tunnel_neither_closes_nor_feeds_the_session_that_replaced_its_own`,
  `a_world_kicking_an_old_session_leaves_the_replacement_with_the_same_key_open`,
  `a_stale_leave_keeps_the_newer_session_with_the_same_key_attached`,
  `a_reader_outlives_the_worlds_until_its_own_token`.
- `runtime/directory.rs`: `get_or_start_returns_the_running_world_for_a_key`,
  `a_stopped_world_is_replaced_by_a_fresh_task`,
  `a_new_world_holds_the_registry_and_the_pack`,
  `a_stopping_task_does_not_remove_its_successor_entry`, `a_call_on_a_stopped_world_is_gone`,
  `a_world_whose_init_panics_stops_without_failing_the_caller`,
  `get_or_start_starts_a_fresh_world_once_shutdown_is_requested`,
  `the_shutdown_wait_gives_up_on_a_wedged_world_and_names_it`.
- `runtime/config.rs`: `no_profile_sets_panic_abort` (reads the root `Cargo.toml`),
  `an_empty_runtime_section_loads_the_defaults`, `an_unknown_runtime_key_is_rejected`.
- `config.rs`: `a_game_table_with_only_the_tunnel_loads_every_section_default`,
  `a_missing_tunnel_section_is_a_config_error`, `a_tick_rate_of_zero_is_a_config_error`,
  `an_inbox_capacity_of_zero_is_a_config_error`, `an_unknown_game_section_is_rejected`,
  `the_lua_section_defaults_to_64_mib_and_five_million_instructions`,
  `the_interact_log_defaults_to_one_line_per_minute`,
  `half_remote_level_reads_a_vision_level_script_name`,
  `the_home_pools_default_to_astaps_resource_rows`, `a_bag_override_replaces_only_its_own_store`,
  `a_zero_unload_delay_panic_limit_or_settle_limit_is_a_config_error`,
  `an_inbox_capacity_above_the_channel_limit_is_a_config_error`,
  `the_coop_section_defaults_to_the_stock_windows_with_the_run_out_refusal_on`,
  `the_team_section_defaults_to_four_presets_of_twenty_teams`,
  `the_sections_of_unbuilt_owners_load_only_while_empty`.
- `runtime/clock.rs`: `now_follows_paused_tokio_time`, `instant_at_is_when_now_reaches_that_time`,
  `the_offset_moves_now_and_instant_at_for_every_clone`, `a_negative_offset_never_reads_before_1970`.
- `runtime/task.rs` (clock): `a_running_world_follows_a_lowered_offset_and_keeps_firing_timers`,
  `the_save_and_ping_stamps_follow_a_lowered_offset`.
- `preset.rs` (with the preset): `two_worlds_share_one_quest_exec_failures_table`,
  `a_new_world_holds_script_inputs_with_the_lua_section_limits`,
  `every_new_world_holds_the_builder_activity_kinds`,
  `a_plugin_init_world_reads_the_combat_limits_from_the_config`,
  `a_new_world_holds_the_daily_offset_as_home_week_clock`.
- `runtime/stats.rs` (with 040): `aoi_counters_grow_by_the_aoi_stats_delta_of_each_wake`.
- `runtime/task.rs` also: `a_deferred_closure_runs_after_the_flush_in_push_order`,
  `a_player_held_for_reconnect_keeps_the_world_running`.
- `runtime/sessions.rs` also (with 031): `a_closed_login_session_reaches_on_session_closed`.

The in-process tunnel pair is a game `TunnelListener` on `listen = "mem"` and a gate
`TunnelConnector` on one `InProcessBus` (`runtime/testing.rs`); two `Link`s give two tunnels
from the same gate id without the listener replacing the first. The full-inbox test routes its
session to a test-only handle whose inbox nobody reads, so it fills on paused time. The overrun
tick test alone runs on real time over four workers: its tick has to block its worker past the
period, and paused time cannot pass inside a synchronous system.

In-game checks live in `docs/CATALOGUE.md` (1.1 and 1.4) under the feature each proves:

- `task.rs`, two minutes of walking and ten teleports in a row: ACC-41.
- `task.rs`, a relog within ten seconds: ACC-13.
- `flush.rs`, a co-op `ShowReminder` reaching both clients: ACC-44.
- `stats.rs`, the AOI counters in `/metrics`: ACC-47.

## References

- hk4e-sources: `gameserver/src/gameserver_service.cpp` (`packetThreadRoute`, `workThreadProc`:
  timers, save queues, thread pinning), `gameserver/src/player/player.cpp` (`corotinueLoop`,
  `checkPacketCostTimeOnPacketEnd`), `gameserver/src/misc/player_handler_base.h` (handler map per
  cmd id), `gameserver/src/handler/item_handler.cpp` (wrapper sends the Rsp after the handler),
  `gameserver/src/network/gateserver_session.cpp` and
  `gameserver/src/network/player_session_proxy.cpp`
  (session to player mapping), `gameserver/src/player/event/event_center.cpp` (800 item guard),
  `gameserver/src/home/home.cpp` (`Home::onTimer`: a home stops after
  `home_no_player_destroy_time` without a player), `gameserver/src/config/config.cpp`
  (`home_no_player_destroy_time` 600).
- Starlight (kitkat-multiverse), 7.0 evidence: `Source/Starlight.Game/GameServerService.cs` and
  `Source/Starlight.Game/Player/PlayerModule.cs` (a handler fault disconnects the client with
  ServerKick).
- Grasscutter: `src/main/java/emu/grasscutter/server/game/GameServer.java` (`onTick` once per
  second over every world),
  `src/main/java/emu/grasscutter/server/game/GameServerPacketHandler.java` (opcode to handler map,
  session state gating).
- AstaPS: `src/main/java/emu/grasscutter/server/game/GameSessionManager.java` (all logic on one
  event loop; the single-writer idea, here per world instead of per process).
- Starlight: `Libraries/Starlight.Rpc.Tunnel/TunnelHost.cs`,
  `Libraries/Starlight.Rpc.Tunnel/RpcTunnel.cs` (tunnel ends and close semantics the reader builds
  on).

## Tasks

- [x] `config.rs` (`GameConfig` with every section of the table, `load_config`),
  `runtime/config.rs` and `runtime/clock.rs` with their tests; the `panic = "abort"` test.
  `[game.login_save]`, `[game.console]` and `[game.mail]` come with 031, 034 and 065.
- [x] `preset.rs`: tests, then `ProcessResources` and `WorldPreset`. With the first logic plan
  whose resource it inserts (046, 052, 059, 062 or a `[game.*]` owner). Built:
  `src/open-shen-game/src/preset.rs` (`WorldPreset`); `ProcessResources` is dropped, as both its
  members sit on `WorldPreset` itself (Progress, 11-21 08:42).
  - [x] 062's `ActivityKinds` in every world, with
    `every_new_world_holds_the_builder_activity_kinds`.
- [x] `lib.rs`: `GameServer`, `GameError`, `run` (pack load, `TunnelIdentity::generate` and
  `TunnelListener::start`) and the accept loop; `main.rs` through the bootstrap.
- [x] `lib.rs`: the script preload and the preset in `run`, with `preset.rs`.
- [x] `member_levels`: fill `MemberLevels.monsters` from `MonsterExcelConfigData` `visionLevel`
  once 017 phase 2 loads the monster rows (049).
- [x] `runtime/flush.rs`: resolution and batching tests, then `resolve`, `group`, `send`.
- [x] `runtime/flush.rs`: `Scene` recipients through `players_in_scene`, with 039.
- [x] `runtime/input.rs` and `runtime/dispatch.rs`: response-order tests with a two-handler test
  registry, then dispatch.
- [x] `runtime/guard.rs`: panic tests, then the guard, `PanicWindow` and schedule rebuild.
- [x] `runtime/task.rs`: lifecycle and timing tests with paused time, then the select loop.
- [x] `runtime/directory.rs`: tests, then `WorldDirectory` and `WorldHandle::run`.
- [x] `runtime/sessions.rs`: tests on an in-process tunnel pair, then the reader.
- [x] `runtime/stats.rs`, the spans and the `open_shen_game_*` metrics in the table above and
  their descriptions.
- [x] `runtime/stats.rs`: the AOI deltas and descriptions, with 040's `AoiStats`.
- [x] Create `src/open-shen-game/src/runtime/INDEX.md` with the in-game items; run the full gate.
- [x] `runtime/flush.rs` and `task.rs`: the oversize frame drop, its kick and its metric, tests
  first.
- [x] `runtime/clock.rs`: offset tests with `todo!()` bodies, then the offset; `clock_setting.rs`
  and its start in `GameServer::serve`; `real_now` for the login ban check.

## Open questions

Answered: 1. Every server exposes `/metrics` through the bootstrap crate (human); the game's
`main.rs` goes through `open_shen_bootstrap::main`. 4. A message over 013's 8 MiB frame cap is
dropped and kicks only its receivers instead of losing the tunnel, counted in
`open_shen_game_oversize_frames_total`; no flush split; 013 exports its cap (human, Flush step 4).

2. How long may `run` wait for the worlds to stop at shutdown? `WorldDirectory::wait` has no
   bound, so one wedged world (a handler that never returns) holds the process until it is
   killed, and no plan states a timeout for it. Recommended: bound the wait with 031's save drain
   timeout (`[game.login_save] save_drain_timeout_ms`, 60 s) when 031 lands, log the worlds still
   running at `error!`, then stop the readers anyway. Alternative: a `[game.runtime]` key of its
   own now, or leave it to the orchestrator's kill (038's `stop_grace_period`).
   Answered (human, 11-28-2026): "Bound by save drain timeout (recommended)". Built as
   recommended (The game server, above); the save flush that follows shares the same deadline.
3. Rebuilding both schedules after a panic (Panic isolation, step 4) also resets every system's
   `Local` state and its change ticks, so the first run after it sees every component as
   `Added` and `Changed`. Keep the rebuild and accept that resync burst? Recommended: keep it;
   panics are rare, a reused schedule skips systems, and the burst is the same full sync a
   reconnect gets. Alternative: keep the schedules and clear only the executor's completed bits,
   which bevy 0.20.1 has no API for. Answered (human, 11-28-2026): "Keep (recommended)". Both
   schedules are still rebuilt after a panic, as built.
5. A deferred closure that defers itself again, or a timer callback that schedules a zero-delay
   timer each time, keeps its world busy forever: a deferred closure's own `defer` runs in the
   same drain (World task, above), and timer wakes come first in the loop. Cap the drain per wake?
   Recommended: cap it at `max_signals` calls per wake and wake again at once for the rest; leave
   timers to 020's watermark, which already defers a callback's timer to the next pass.
   Alternative: keep both unbounded and treat a self-requeueing plugin as a bug.
   Answered (human, 11-28-2026): "Cap at max_signals per wake (recommended)". Built as
   recommended (World task, above); timers keep 020's watermark.

## Progress

- [11-16-2026] (14:40:00) 016's zip pack slice rewrote the interface lines above that named its
  removed APIs: `ResourcePack::scripts_root()` and a path-taking `preload` are gone, so `run`
  opens the pack once, loads the tables with `ResourcePack::load_from` and hands
  `read_scripts`' pairs to `preload`, and `GameError::Pack` carries the `PackError` from the
  open and the script read. `preload` returns no `Result` now; whether `run` still needs
  `GameError::Scripts` is this plan's call.
- [11-17-2026] (22:21:32) M1 slice built in `src/open-shen-game`: config, clock, directory,
  sessions and the reader, dispatch, flush, guard, the world task, stats and metrics, `run` and
  `main.rs` through the bootstrap. Config table gained `[game.world.interact_log]` (048),
  `[game.exploration] tribal_open_when_unresolved` (069) and `[game.groups]` with
  `half_remote_level` (046); `GameConfig` split into `GameSections` plus `resources`, with
  `[game.tunnel]` required. Left for the plans that own the pieces: the preset and script
  preload, 031's login and leave calls and `[game.login_save]` (where 031 renames
  `shutdown_timeout_ms` to `save_drain_timeout_ms`), 034's console, 039's scene recipients, 040's
  AOI deltas, 065's `[game.mail]`, 049's `SpawnTableMode`.
- [11-17-2026] (22:56:48) Review fixes on the M1 slice: readers take their own token and `run`
  drains the listener, stops the worlds, then the readers; a new world is built on its task under
  `supervise`; inputs queued after an overrun tick run before the next turn; an input queued
  behind the idle deadline wins and a stopping world closes its inbox first; `SessionRef` carries
  its reader, so flushes group by tunnel and `Frame`, `Closed`, leaves and kicks act only on the
  same session; the panicking wake's deferred calls are dropped; the `timers` count and the
  `flush` span; `[game.coop]`, `[game.player.teams]` and empty unbuilt sections in the config;
  zero unload delay, panic and settle limits refused. Not changed, by this plan's or 013's rules:
  the full-inbox kick hits the session whose frame found it full, and `Gone` drops the frame
  without a kick. A listener ending on its own needs no error: the bootstrap already exits
  non-zero when `run` returns `Ok` before shutdown. Open questions 2 to 5 added.
- [11-18-2026] (00:04:47) Second review fixes: the idle unload decides and unlists under the
  directory lock, and a hand-out restarts the idle window; `WorldHandle::shutdown` marks the world
  stopping so `get_or_start` starts a fresh one; process shutdown runs the inputs already queued
  before the kicks; the deferred drain stops once the world is `Stopping`; `home_idle_unload_ms`
  and `panic_window_ms` of 0 and an `inbox_capacity` above `Semaphore::MAX_PERMITS` are refused;
  the full-inbox test runs on paused time. Kept by the plan: the ping starts before the pack load
  (022 rule 1), `RuntimeClock` reads the Unix time once and then follows the monotonic clock, and
  `Gone` drops a frame without a kick.
- [11-18-2026] (01:03:05) From 031's M1 slice: the login entry points take `&RuntimeEnv` (the
  login service lives in it, so it cannot hold the env itself) and `on_session_closed` takes the
  closed `SessionRef`, so a stale attempt under a reused key is told apart. The reader decodes
  `Login` frames and hands them to the driver, closed `InWorld` sessions run `leave_world` with the
  close reason, and a stopping world leaves its players instead of kicking them. `RuntimeEnv`
  gained `broker`, `login` and `saves`. Open question 2 is unchanged: 031's plan bounds only the
  save drain with `save_drain_timeout_ms`, not the world wait.
- [11-18-2026] (01:37:54) From 031's review fixes, recorded here instead of in the body above:
  the reader's three login calls are built, so the "M1, before 031" note on the reader no longer
  holds; the leave path is `save::leave_world` with the close reason; `Stopping` runs
  `leave_world` for every present player (`Shutdown` on process shutdown, `Kick(ServerKick)`
  otherwise) and then kicks any session a failed leave left attached. `SessionTable::set_route`
  takes the `SessionRef` and refuses one that no longer owns its key, `WorldHandle::finished`
  resolves once the task has ended, `WorldCx::id` names the task, and a world that dies outside
  its guard also drops its players from 031's locator.
- [11-18-2026] (04:09:03) From 032 phase 1: `preset.rs` holds `WorldPreset` without
  `ProcessResources` (no consumer yet); `WorldPreset::new(&GameSections, SceneLayouts)` takes the
  layouts that `load_pack` reads from the scene meta scripts in the same blocking task (only
  `Scene/<id>/scene<id>.lua` is compiled; the full `ScriptCache` preload still waits for 046).
  `RuntimeEnv` gained `preset` and `http`; worlds start through `env.preset.insert`.
- [11-18-2026] (18:21:04) Script preload and the M2 plugins: `stock_registry` registers
  world-gadget's and script's `PLUGIN` after world-group's. `load_pack` also reads every script
  with `read_scripts` into one `ScriptCache`, builds the startup `Vm` with world-group's and
  world-gadget's `SANDBOX_TABLES`, and runs 046's `load_scene_scripts` over the scenes the meta
  scripts name, with `MemberLevels` from the gadget rows' `visionLevel` (a name 040 lacks is
  `HalfRemote`; no monster rows exist yet). `WorldPreset::new` takes the result as
  `GroupScripts { inputs: ScriptInputs, scenes: SceneScripts }` and inserts both, with
  `GroupLoadConfig` from `[game.groups]`, `GatherConfig` from the new `[game.world.gather]` and
  `InteractLogLimit` from `[game.world.interact_log]`; the example config lists both sections.
  Against the 7.2.0 pack the load builds 2340 scenes with 37,069 block group entries. Agent
  pick: the gather keys take `_ms` like the other durations.
- [11-18-2026] (18:21:44) Open question 4 answered (human) and built: `group` checks each entry
  with 013's `OutFrame::fits` per tunnel, drops one that does not fit with a throttled `warn!` and
  `open_shen_game_oversize_frames_total`, leaves its receivers out of the rest of the flush and
  returns them; `WorldTask::flush` kicks them with `ServerKick` after the sends. The tunnel stays
  open for every other session. No flush split. The three tests were seen failing first (the task
  test on `Lost(Protocol)`, the behaviour before).
- [11-18-2026] (18:47:36) Review fixes: `member_levels` inserts every gadget row, an empty `visionLevel` as
  `RowLevel::Level(Normal)`, since 046's fill reads a missing id as a missing row and stops (the
  earlier "left out of the map" pick was wrong). `MemberLevels.monsters` stays empty until 017
  phase 2 loads the monster rows (a Task), so groups with monsters still fill only around their
  `pos`.
- [11-18-2026] (19:27:56) 049 build: `member_levels` takes the monster rows too and maps both kinds by the same
  rule, so groups with monsters fill the load mesh around every member (test
  `a_normal_row_monster_far_from_its_group_pos_loads_the_group_around_it`).
- [11-18-2026] (19:34:41) M1 audit gaps built: `resolve` and `group` take the `World`, and a
  `Scene { scene, except }` recipient resolves through `players_in_scene`, then drops `except`,
  duplicates and detached uids like the others. `stats::aoi_growth` adds the growth of 040's
  `AoiStats` over the task's last-seen copy to the five `aoi_*` counters after every turn of the
  select loop and once more after `stop`; a world without the resource adds nothing. All five are
  described. The world seed comes from `RandomState::new().hash_one(key)`, logged at `debug!`
  (020), so the game crate no longer depends on `rand`. Tests seen failing first:
  `a_scene_recipient_reaches_the_attached_members_of_that_scene_only` (replacing the test that
  expected nobody) and `aoi_counters_grow_by_the_aoi_stats_delta_of_each_wake`;
  `a_scene_recipient_skips_its_except_uid` holds the `except` check, split out of the first
  after it went green.
- [11-18-2026] (19:43:57) Review fixes: the 039 dependency names its real path
  `open_shen_world_scene::scene::players_in_scene`, the in-game list adds the `flush.rs` and
  `stats.rs` checks, and the `flush.rs` one names group 133001004's region 4018 and its
  milestones (M6 co-op, M2 `ShowReminder`).
- [11-18-2026] (19:46:26) Review fix: the `flush.rs` check names its preconditions, an unsolved seelie
  puzzle and the guest present before region 4018's one-shot trigger first fires.
- [11-18-2026] (21:08:21) `load_pack` with the 7.2.0 pack fits the all-in-one's world ready wait
  again (`WORLD_READY_TIMEOUT` unchanged): 046's mesh fill and parallel group loads plus 019's
  parallel compile; `group_scripts` is unchanged. In-game check on `src/lib.rs` in the index.
- [11-19-2026] (00:09:10) 013's answered open question 2 moved the trace out of the body:
  `TunnelEvent::Opened` now carries `trace: Option<TraceId>`, and the reader passes it on as
  `login::on_session_open(env, session, open, trace)`. The `Opened` bullet above predates it.
- [11-19-2026] (00:04:42) Sweep (`chore/m2-sweep-small-gaps`): `load_config` refuses a zero
  `[game.lua]` `memory_bytes` or `instructions_per_call` (019 human answer), test
  `a_zero_lua_memory_or_instruction_limit_is_a_config_error`; `GameServer::serve` owns a task
  calling 019's `ScriptCache::evict_idle` every 120 s with a 10 minute idle time, stopped with the
  listener and awaited at shutdown, test
  `the_evict_timer_drops_a_group_no_world_fetched_for_ten_minutes`. Both seen failing first.
- [11-19-2026] (00:28:32) Review fix: the group script eviction timer uses the official 300 s
  idle time (`lua_script_cache_map_clear_time`), not 10 minutes; the test is renamed
  `the_evict_timer_drops_a_group_no_world_fetched_for_five_minutes`.
- [11-19-2026] (01:42:12) From 044: `[game.ability] max_instanced_modifier_id` now defaults to 2000
  (official `modifier_id_error_num`, `4294967295` lifts it); the `[game.ability]` row of the
  config table above is stale.
- [11-19-2026] (03:36:58) From 045: `[game.ability]` gains `use_server_override_map = false`
  (official `is_use_server_override_map`): evals and the ability sync read the server override
  map first only when it is on.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#vision-level-grid-widths-and-ranges`, `079#gather-respawn-and-gather-point-lists`.
- [11-20-2026] (01:10:03) From 031 (`feat/game-debug-auto-born`): `[game.debug]` with
  `auto_born = false` joins `GameSections` as `DebugSection`; the preset carries it as login's
  `AutoBorn` resource.
- [11-20-2026] (00:47:02) Human answer applied: the `[game.ability]` row of the config table shows
  the modifier cap `max_instanced_modifier_id = 2000` (official default, on), replacing the stale
  "unset" noted at 01:42:12, and 045's `use_server_override_map = false`.
- [11-20-2026] (16:35:59) `feat/player-core-level-reward-and-charge-back`: the `preset.rs` task's
  `QuestExecFailures` half was already on main (`WorldPreset.quest_exec_failures`, built once by
  `WorldPreset::new` in `run` and cloned into every world by `insert`), so 059's `run_execs`
  lookup finds it; the new test
  `every_world_of_one_preset_counts_into_one_quest_exec_failure_table` pins that, passing as
  written since no code changed. `ProcessResources` is still not built: its only other member is
  062's `ActivityKinds`, not built, and threading it from `GameBuilder` through `GameServer::new`
  and `run` touches `lib.rs`, outside this branch. The task stays open.
- [11-21-2026] (03:58:52) The game's `script-world-dungeon` feature registers
  `open_shen_script_world_dungeon::PLUGIN` after `script-world-gadget` in `stock_plugins`, and
  `the_stock_registry_registers_the_seam_last` lists it under the same feature.
- [11-21-2026] (08:42:22) On `feat/feature-activity`: `WorldPreset::with_activity_kinds` takes the builder's
  `ActivityKinds` from `GameServer` and `insert` clones the one map into every world, beside
  `QuestExecFailures`. `ProcessResources` is still not built, as both of its members now sit on
  `WorldPreset` directly (agent pick); the task stays open for the lead to drop or build it.
- [11-21-2026] (10:51:39) The game's `script-world-play` feature registers
  `open_shen_script_world_play::PLUGIN` after `script-world-dungeon`, and
  `script-feature-exploration` registers its plugin after `feature-exploration`, in
  `stock_plugins`; `the_stock_registry_registers_the_seam_last` lists both under their features.
- [11-21-2026] (23:07:51) The game's `script-feature-activity` feature registers
  `open_shen_script_feature_activity::PLUGIN` after `feature-activity` in `stock_plugins`;
- [11-21-2026] (23:16:38) The game's `script-feature-widget` feature registers
  `open_shen_script_feature_widget::PLUGIN` after `feature-widget` in `stock_plugins`;
  `the_stock_registry_registers_the_seam_last` lists it under its feature.
- [11-22-2026] (05:08:32) `[game.groups] unlisted_npc_born` (046, default false) maps to
  `GroupLoadConfig::unlisted_npc_born`; tests `unlisted_npc_born_groups_stay_off_unless_switched_on`
  and the preset's group section test.
- [11-23-2026] (12:37:42) Design on `feat/game-admin-clock-and-gm-commands`: `RuntimeClock` gains
  the region's admin offset (`now` shifted, `real_now`, `offset_ms`, `set_offset_ms`,
  `instant_at` through the offset) and `runtime/clock_setting.rs` follows sdk's `clock/<region>`
  into it; the login ban check reads `real_now`.
- [11-23-2026] (13:09:19) Built on `feat/game-admin-clock-and-gm-commands`: the offset on
  `RuntimeClock`, `clock_setting::follow` and the `real_now` ban check; gate green. The stubs were
  written before a compile slot was free, so the red run was never seen.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: a running world follows a
  lowered admin offset (`begin_wake` rewinds its `WallClock`, wall timers, clock anchors and the
  `LastSave` and `LastPing` stamps) instead of freezing until real time caught up; the follower
  moved to transport (011). Tests written before the code; failed first and passed the gate. In-game
  check recorded in `runtime/INDEX.md`, not run.
- [11-24-2026] (10:18:43) Input cost on `fix/game-world-input-cost`: `runtime/input_cost.rs`, an
  ignored bench on the real pack (two players joined at a camp, a co-op input mix), sampled with
  stack snapshots. The tick's `refresh_authority` built two player queries per ruled entity, so a
  tick grew with every loaded entity; it now reads the players once per refresh. Exclusive react
  systems that built a query on every settle (`publish_changed`, `publish_changed_briefs`,
  `send_prop_notifies`, `flush_store`, both `despawn_removed`, `send_info_notifies`,
  `sync_field_weapons`) take a cached `QueryState`, and `advance_clocks` keeps its query in a
  resource. No behaviour change, so no new unit test; the existing authority, mp and clock tests
  cover it. No clock loop was found behind the slowdown after a time shift: timers fired at the
  same rate before and after it, in the server log and in the bench. In-game check in
  world-scene's `INDEX.md`, not run.
- [11-24-2026] (19:59:15) `[game.exploration]` removed with its one key,
  `tribal_open_when_unresolved` (human, 11-24-2026: "REMOVE the switch"; 069's Progress).
- [11-25-2026] (17:47:00) on `fix/game-clock-rewind-deadlines`: the absolute times above no longer all stay at the later
  clock: expeditions (056), forge queues (068), bounty chases (069), portable waypoints (072), the
  realm jar and furniture crafts (075), crops (052) and seal battles (051) move back by the
  rewind's `back` on `WallClockRewound` (020), keeping the time they had left, and resend what the
  client shows. A save or a world that was not running keeps the later clock as before.
- [11-25-2026] (18:27:37) on `fix/game-clock-rewind-stamps`: widget cooldowns and the anchor and bonfire uses
  (072), a loaded group's gather picks and timed boss and blossom chests (048) and quest time vars
  (059) also move back on `WallClockRewound`, so none stays a day ahead until the next login.
- [11-25-2026] (19:40:00) on `fix/game-clock-shift-time-notify` (L11-9): a client keeps the server clock it was sent at
  login, so after `time shift` or `time reset` its countdowns stayed off until a relog.
  `begin_wake` now queues 020's `WallClockShifted` whenever `offset_ms` differs from
  `offset_seen`, raised or lowered, before the rewind; 054 sends the time notifies. Test
  `a_changed_offset_queues_one_shift_event_either_way`, seen failing first; gate green. In-game
  check under ACC-48, not run.
- [11-26-2026] (07:06:59) on `fix/feature-battlepass-login-mission-later-clock`: `begin_wake`
  queued `WallClockShifted` after `rewind_wall_clock` queued `WallClockRewound`, so the resends
  of rebased times (a furniture craft's `FurnitureMakeRsp`) reached the client before the time
  notifies, and an open Creation Queue showed the craft ready against the old clock for about
  16 s. The shift is queued before the rewind now, as the 19:40 entry meant. Test
  `a_lowered_offset_queues_the_shift_before_the_rewind`, seen failing first. In-game check under
  ACC-48, not run.
- [11-26-2026] (02:33:08) on `fix/game-world-worker-spin-after-clock-move` (ACC-42): every timer, boundary and stamp a clock move
  touches was audited for a busy loop. None was found: `fire_due` defers a timer scheduled
  during a pass, repeats skip to the first period after now, every self re-arming callback either
  re-arms past now or with a floor (forge and furniture crafts 1 s, tower 1 ms with a deadline
  always after now), and the boundary timers (daily reset, calendar, home shop, tower) re-arm
  strictly after now. Two set-back leftovers grew without bound and are fixed: the die records
  (043) and the group unload deadlines (046). The server log of the failed run shows the tick rate
  dropping in co-op fights with no clock move as well, so the load itself (the input cost bench)
  is the remaining suspect. Test
  `a_joined_world_keeps_its_pace_after_a_clock_shift_and_reset` (fixture pack: a minute after
  the reset ticks 10 times a second, timers fire at the rate before the shift, a ping answers);
  it passed before the fixes too. The ignored bench
  `coop_inputs_near_a_camp_cost_the_same_after_a_clock_shift_and_reset` prints input cost,
  ticks and timers per second before, during and after the moves on the real pack; not run.
- [11-26-2026] (04:19:31) on `fix/bootstrap-non-blocking-log-writer` (ACC-42, L15-1): the rerun
  stalled every session for 4.3 s with the busiest tokio worker in disk wait, while the debug log
  with packet logging grew to 212 MB on a file-backed stdout. Every log line was written
  synchronously by the thread that logged, so a world task or gate session could sit on the
  disk. 022's `init_logging` now writes through tracing-appender's lossy `non_blocking` writer on
  its own thread and returns a `LogGuard` both entry points hold until they return; a full queue
  drops lines and the count goes to stderr at shutdown. Test
  `a_stuck_output_drops_lines_instead_of_blocking_the_caller`, seen failing first (and again with
  the writer set to blocking). Other synchronous writes on the world path: packet logging is
  `debug!` lines, now behind the same writer; saves seal on `spawn_blocking` and go to dbgate
  over the broker; console replies `println!` from their own task, rare and off the tick. In-game
  check under ACC-42, not run.
- [11-26-2026] (15:20:03) on `fix/game-coop-worker-load` (ACC-42): the world's per-input and
  per-tick paths were audited for work that grows with the loaded entity count. Per input:
  `begin_wake` (clock query kept across wakes), the handler, one react pass of about twenty
  change-filtered systems, the flush and the deferred calls; a combat or ability entry reads its
  viewers with one small player query. Per tick: `update_sight` (cell crossings only),
  `refresh_authority` (one `Players` read), the group load and region passes and the modifier
  expiry, each linear. The one quadratic step was 040's `entity_diff`, which deduplicated through
  `Vec::contains`; it now keeps a seen set, same order and output. Redundant but small:
  `publish_changed` rebuilds every player's co-op listing on each react pass, `claim_before_appear`
  reads `Players` once per unheld entity on a spawn. The last co-op server log after the log
  writer fix ran 450 inputs a second at 10 ticks a second with ping replies under 15 ms, so the
  near 100% worker was not reproduced from the log and still wants a profile of a loaded run; the
  ignored input cost bench was not run. No new test: the diff's behaviour is unchanged and its
  order tests cover it.
- [11-26-2026] (18:13:33) on `fix/game-coop-join-kick-world-hold` (ACC-42): a co-op join or kick
  held the host's world for 0.4 to 0.85 s. The join is one world call (`enter_world` for the
  guest: restore, `Login` hooks, burst) then its settle and deferred calls; the kick's
  `leave_world` runs deferred behind `SceneKickPlayerReq`, so its time was charged to the inputs
  queued after it. Neither waits on I/O (saves seal on `spawn_blocking`, loads come over the
  broker), so the hold is CPU on the world task. Fixed: 061's global login pass redid every
  avatar's `COMBAT_CONFIG_COMMON` grants for each combat row it enabled (one debug line per
  avatar per refresh for a group the pack lacks: 6118 in the first join); it now holds the
  refresh and runs it once at the end. The co-op checks (`blocking_quests`, run by the co-op
  listing on every react pass for every player and by the availability refresh) looked each live
  quest up in the sub quest table, 8.5 % of all cycles in a flat profile of a loaded co-op run;
  058's `SubQuest` now carries the row's `isMpBlock`, copied at accept and load, as official keeps
  `mp_block_quest_set_` beside the quests. Timings for the next run: 020's player hooks and login
  burst run each hook in a `hook` span naming its plugin and log one taking 10 ms or more;
  `enter_world` logs `enter of <uid> took ...` with its laps (restore, session and offline ops,
  login hooks, attach, burst and entry), `leave` logs `leave of <uid> took ...` (dissolve,
  extract, flush, despawn, settle, saves); a world call or a deferred call slower than
  `slow_input_ms` warns with its own time (throttled), where the input warning counts queueing.
  Left for those timings to decide: player-quest's login round (`refresh_on_login`, every main's
  startability and about 2000 refused accepts for the guest), which official runs at login too.
  The profiled binary carried debug assertions, which inflates every phase. Tests
  `a_held_refresh_grants_the_group_once_the_hold_ends`,
  `a_hold_without_a_combat_change_leaves_the_avatars_untouched` (061),
  `a_loaded_quest_carries_its_rows_mp_block_flag` (058), seen failing first; the game's
  availability tests cover the accept path. In-game check under ACC-42, not run.
- [11-26-2026] (19:16:55) `[game.groups] unlisted_npc_born` defaults to true (046, human answer
  2026-11-26); test `unlisted_npc_born_groups_stay_on_unless_switched_off`, seen failing first,
  and the preset's group section test now maps an explicit `false`.
- [11-27-2026] (05:30:21) on `fix/game-coop-join-leave-world-stalls` (ACC-42, L19-2): a guest
  leaving and rejoining three times still made slow inputs in the host world and a 491 ms call in
  its own. The ignored bench `a_guest_leaving_and_rejoining_three_times_stalls_neither_world`
  (`input_cost.rs`) replays the cycles on the real pack, optionally on saved players
  (`OPEN_SHEN_TEST_HOST_SAVE` and `OPEN_SHEN_TEST_GUEST_SAVE`, `<uid>:<path>` of a `player.blob`;
  a blob only loads under its own uid), and prints the longest wait of a call queued on the host
  world every 2 ms. Per-hook and per-signal timings on it gave three causes, all on the world task:
  the join's settle delivered about 150 `QuestStateChanged` from the quest login round and 062's
  activity plugin rechecked every open record's conds for each one; 058's login round asked for
  a main's startability about 6500 times, each a walk of its rows; and each content event cloned
  both progress lists of every running quest. Design: 058's `Startabilities` keeps each main's
  answer for one pack, plugin list and handler table (a process-wide memo keyed by a `Weak` to
  the pack, so a new pack never reuses a dropped one's address) and every world path reads it;
  062 marks the player with `QuestRecheck` and one react system in `Phase::Feature` rechecks once
  the round's signals are delivered (the recheck reads only current state, never the event); the
  content step collects the matched steps and copies the progress only when one matched. Tests
  `a_world_reads_what_the_gate_works_out_on_every_read`,
  `other_handlers_or_another_pack_get_their_own_startability` (058),
  `a_burst_of_quest_changes_in_one_settle_rechecks_the_conds_once` (062), seen failing first, and
  `a_quest_change_still_meets_the_cond_its_settle_made_true` (062), which guards the coalescing.
  Still on the join path and left as they are: feature-achievement's `Spawned` hook adds one
  watcher per unfinished achievement (about 1800, the largest restore step), the save's decode and
  extract, and the owner's own login round, whose rollback re-runs each content event over every
  running quest. ACC-42's check now reads the host world's `slow_inputs` in the `world stats` line,
  since the slow-input warning is throttled to powers of two. In-game check under ACC-42, not run.
- [11-27-2026] (06:37:11) on `fix/game-coop-arrival-stalls` (ACC-42, L19-2): the four stall
  sources left by the entry above, timed on the leave and rejoin bench with saved players and
  every plugin compiled in (the bench now also logs each player hook of 10 ms or more). The
  achievement `Spawned` hook's cost was not the inserts but 061's grant refresh: every
  `COMBAT_CONFIG_COMMON` watcher added redid every avatar's grants from all live watchers.
  Player-watcher's new `add_all` adds a batch under one grant hold, so the refresh runs once at
  the end, and a hold nested in another now leaves the refresh to the outer one instead of
  dropping its stale mark; feature-achievement adds its spawn watchers through it. The owner's
  rollback round is official (`tryRollbackAllParentQuest` removes and re-accepts each main's
  last live rewind step at every login, so it is not skipped); its cost was 058's content
  update reading the quest book and the main row again for each live quest of each event. An
  update now takes each quest's main and start minutes from the one pass that lists the
  `Unfinished` quests (an update only writes progress) and reads the main row only in co-op,
  the one place it decides anything. The save's dirty check (`changed_on_objects`) skips an
  object whose archetype is unchanged and lacks the component, instead of looking the
  component up twice for each of the player's objects; restore decode, the snapshot's encodes
  and the despawn of the player's objects are linear and were left. Group loading was not on
  the arrival call: the guest's own world loads the groups around it from the tick's
  `load_around_anchors`, as official `doReload` does at once; chunking it across ticks would
  part from official and was not built. Tests
  `a_batch_add_grants_every_combat_group_it_adds`,
  `a_batch_add_inside_a_hold_leaves_the_refresh_to_the_hold` (player-watcher), seen failing
  first; the quest, achievement and persist changes keep their behaviour and their existing
  tests cover it. In-game check under ACC-42, not run.
- [11-27-2026] (14:53:48) on `fix/game-coop-leave-rejoin-slow-spots` (ACC-42, L21-2): the two
  slow spots left on the rerun. The host world's slow `TowerAllDataReq` was not the tower: its
  handler answers in well under a millisecond on the real pack, and the same request answered at
  once on the other two joins. Its time counts from the game's receipt, so it waited behind
  something the log cannot name, as ticks and timer wakes were never timed and the slow call
  warnings share one throttle. Ticks and timer wakes now warn over `slow_input_ms` with their own
  time, like calls, so the next rerun names what held the world. The guest's own world: the slow
  call is the return login, whose `enter of` laps put most of it in player-quest's login round.
  The ignored bench `a_saved_player_logging_in_to_its_own_world_logs_its_phase_times`
  (`input_cost.rs`, the guest's `player.blob` in `OPEN_SHEN_TEST_GUEST_SAVE`) replays it on the
  real pack after a born player warms 058's startability memo; per-op timings showed the round's
  rollbacks queueing a quest state and a quest var update per main, each walking every unfinished
  quest (several hundred on that save) and every content of each. Official
  `internalUpdateQuestContentProgress` reads `event_quest_map_`, the quests holding a content of
  the updated type; `QuestTables::content_candidates` now indexes the steps by content kind and
  first param, and `apply_update` tries for a quest state event only the steps whose state
  content names that quest, and for a quest var event only the main's own steps, plus any rolled
  random step (058 entry). Other events still try every quest. The trial check after each
  outermost quest op drain walked every child of the player, its weapons and artifacts included;
  player-core's `trial_avatars` now returns at once when no trial avatar belongs to the player.
  Left as they are, each official or out of this slice: the group loads `RefreshGroupSuite`
  makes (official `findGroup` loads a missing group), the restore's `Spawned` hooks, the daily
  task login and the cond accept pass. Tests
  `a_step_is_listed_under_each_finish_and_fail_content_by_its_first_param` (resources) and
  `no_handler_outside_an_events_content_kinds_moves_on_it` (058), seen failing first, and
  `a_quest_state_reaches_the_steps_naming_it_and_a_quest_var_its_mains_steps` (058). In-game
  check under ACC-42, not run.
- [11-27-2026] (13:31:33) `fix/game-ping-stamp-on-every-packet`: dispatch stamps `LastPing` on
  every client packet for a player found in the world, before the decode (step 1 above), as
  official `defaultProcessPacketFunc` does; `PingReq` no longer stamps it itself (031). Official
  also requires the command to be in its client-allowed set; ours has no such set, and only
  client frames reach dispatch. Test `any_client_packet_stamps_the_last_ping_even_one_nothing_handles`
  seen failing first. `a_joined_world_keeps_its_pace_after_a_clock_shift_and_reset` now pings
  both sessions after its first minute, since its 140 s of silence trips the ping timeout once
  the join's packets stamp `LastPing`. No in-game check of its own: 039's WLD-404 stale-host
  check covers it.
- [11-27-2026] (14:02:00) on `fix/game-coop-first-leave-extract` (ACC-42, L21-2 rerun on
  MAIN72): the first guest leave took 106 ms in the host world (extract 95 ms, world-scene's
  `Leaving` hook 41 ms), the next two about 10 ms. Nothing on the leave does work only the first
  time: the extract and the `Leaving` hooks build no lazy table, memo or one-off scan, and every
  phase of that leave was slower by about the same factor (flush, despawn, settle and saves too),
  as was the guest world's first leave (117 ms against 17, 6 and 5). What differs is how long the
  leaver had sat untouched: the slow leaves follow stays of minutes (3.5 min here, 8 min before a
  91 ms fourth leave later in the same run, 12 min before two leaves over 100 ms on an earlier run
  that day), the fast ones stays of about 15 s, and one 7.5 min stay on MAIN68 left in 12 ms.
  During the run the server held about 220 MB resident and 1.9 GB in zram swap, with about 440 000
  major page faults in its first 23 minutes and about 55 a second while idle, and idle worlds
  logged 55 to 250 ms ticks, timer wakes and deferred calls with no input. A leave reads every
  component of the leaver, which after minutes untouched sits in swap; a player restored seconds
  earlier is still resident. The guest world's slow `GetInvestigationMonsterReq` after each
  return and its 53 ms hand-off call fit the same. So there is nothing to warm at world start or
  join: warmed data is swapped out again before the leave. To confirm it on the rerun, the
  `leave of` and `enter of` lines and the slow input, call, tick, timer wake and deferred call
  warnings now end with the world thread's major page faults over that stretch (`getrusage` with
  `RUSAGE_THREAD`, Linux only, nothing printed elsewhere): thousands mean swap, a handful mean
  the code. Not built, a host decision: keeping the server resident (`mlockall` needs a raised
  memlock limit; a memory cgroup floor, or running the test server away from the build load).
  No unit test, as the change is log output only. In-game check under ACC-42, not run.
- [11-28-2026] (09:32:35) Coverage sweep of the 6 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`). No GAP, so no code changed.
  - DONE, `preset.rs`: `WorldPreset` carries every section resource and both process-wide
    values, tests `every_world_of_one_preset_counts_into_one_quest_exec_failure_table` and
    `every_new_world_holds_the_builder_activity_kinds`. STALE, its `ProcessResources` half:
    `WorldPreset::with_activity_kinds` and `WorldPreset::new` hold the `ActivityKinds` map and the
    `QuestExecFailures` table directly, so a wrapper type would add nothing; the design's
    `ProcessResources` and `GameServer.process` lines are superseded by those two.
  - STALE, the 5 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-41, ACC-13, ACC-44 and ACC-47, where their state lives (all ticked there but
    ACC-44's co-op reminder; none was run in this task). The list now names the catalogue
    features.
- [11-28-2026] (10:42:00) on `fix/game-rejoin-first-invocations-stall` (ACC-42, L25-5 on MAIN93):
  the host world's `slow_inputs` rose from 21 to 68 over three guest rejoins, with
  `CombatInvocationsNotify took 113.946868ms` and `141.926679ms` at the second and third. The
  slow input time runs from the packet's arrival to its flush, so it counts the inbox wait. Both
  warned packets arrived in the host client's 100 ms `UnionCmdNotify` batch while the guest's
  `enter of` call was running, and ran within about a millisecond of the call's end at 0 major
  faults: the first invocations after a join do no costly work of their own. The 15 new slow
  inputs at the second rejoin are that one batch; the 32 at the third are the batch behind that
  enter plus the batches behind the 162 ms host world leave at 15:30:02. Each slow call was
  paging in: the enters took 148.8, 106.9 and 137.8 ms with 6955, 6995 and 7338 major faults and
  that leave 5096, while the rejoin 75 s after the first join took 37.3 ms with 494 faults and
  added no slow input, which is about 11 to 15 µs a fault on this host's zram swap. The guest
  world logged nothing slow. No code changed, and the extended rejoin bench was not run, as this
  run's memory rules allow no ignored load tests; the warm rejoin already gives the in-memory
  cost. Still waits on the swap decision of the 11-27 entry. In-game check under ACC-42, not run.
- [11-30-2026] (05:54:52) From 068's `feat/features-misc-gaps`: `GameSections` gains `[game.craft]`
  (`CraftSection`, `escoffier_weekly_cook_cap`, default 10 since 12-26-2026), which the preset hands feature-craft as
  `CookRules` behind `feature-craft`; the `GameSections` listing above is the owner's to update.
- [12-03-2026] (12:07:54) `[game.groups] mp_play_head_groups` (071 open question 2, built on its
  assumed answer, default false) reaches every world as the seam's `MpPlayHeadGroups`.
- [12-14-2026] (03:40:00) `[game.groups] unlisted_npc_born` defaults to false (046, human answer
  2026-12-14); test `unlisted_npc_born_groups_stay_off_unless_switched_on`, seen failing first,
  and the preset's group section test now maps an explicit `true`.
