# Human - Server Facade

"The `open-shen` core library is meant to be the published crate (if we do in the future) for
developers to link against and include features from. It can also share core logic and utilities
if you find that useful."

"Compose-your-own server"

"Yes, `open-shen` binary in the facade crate"

"`src/open-shen-<server>` is lib + thin main".

"Multi-region by design"

"Key files under `resources/`, no linking"

---

# Agent - Server Facade

## Scope

Builds the process plumbing every server shares and the published facade:

- `crates/open-shen-bootstrap` (new, agent): the config document (TOML file plus environment
  overlay), the common sections, logging bootstrap, the Prometheus `/metrics` endpoint every
  server exposes, signal-driven shutdown, the generic `main` that every
  `src/open-shen-<server>/src/main.rs` calls, and the `--health` probe.
- The shape every `src/open-shen-<server>` library follows (`load_config` plus `run`).
- `GameBuilder`, which lives in `src/open-shen-game` but is specified here.
- `src/open-shen`: re-exports behind Cargo features mirroring every logic crate, the all-in-one
  `open-shen` binary and its stage runner, and `resources/open-shen.example.toml`.
- The formal freeze of the public API: what is stable, `src/open-shen/CHANGELOG.md`, and how it
  tracks 020's `PLUGIN_API`.

Human decisions this plan implements, in the ledger's words: the facade re-exports logic crates
behind Cargo features plus a builder, the stock game binary registers every feature plugin, no
dynamic loading; config is a TOML file plus `OPEN_SHEN__SECTION__KEY` environment overrides,
runtime operator config lives in the database; the all-in-one starts every enabled server on the
in-process broker from one TOML file with SQLite and no Docker; each server otherwise runs
separately, Compose starts them all and the broker connects them; every server except sdk and
dispatch belongs to the region named in its config; key files are committed under
`resources/keys/` and servers read them from `crypto.keys_dir`.

Left to other plans: each server's own config fields (its plan), `BrokerConfig`
(`012_TRANSPORT_BACKENDS`), `DatabaseConfig` (`014_DATA_STORAGE`), `ResourcesConfig`
(`016_RESOURCES_READER`), `RuntimeConfig` (`030_GAME_RUNTIME`), the stdin console
(`034_GAME_COMMANDS`), admin bearer tokens (`035_ADMIN`), Compose files and the Dockerfile
(`038_COMPOSE_DEPLOY`).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Broker::serve_ping`, `Identity`, `Scope`, `Region`,
  `ServiceKind`, `ServerId`, `Incarnation`, `BrokerError`, catalogue `server::PING`.
- `012_TRANSPORT_BACKENDS`: `BrokerConfig`, `BackendConfig`, `HubConfig` (with
  `broker.hub.secret_file`, required for a TCP hub and optional for a Unix one), `InProcessBus`,
  `Broker::in_process`, `serve_hub`, `HubHandle`.
- `013_TRANSPORT_TUNNEL`: `TunnelListenConfig` and its `"mem"` listen value, `TunnelIdentity`.
- `011` to `014`: the metric names transport and data record through the `metrics` facade.
- `014_DATA_STORAGE`: `DatabaseConfig`. `016_RESOURCES_READER`: `ResourcesConfig`,
  `ResourcePack::load`. `017_RESOURCES_TABLES`: `Area`. `019_LUA`: `VmLimits` (`[game.lua]`).
  `039` to `075`: the `[game.*]` keys of 030's section table (`CombatLimits`, `GroupLoadConfig`,
  `SpawnTableMode`, `AuditRules`, `DailyRules`, `BagLimits` and the rest).
- `023_SDK_ACCOUNTS`, `024_SDK_ENDPOINTS`: `SdkConfig` (login limits, `audit_keep_days`,
  `[sdk.turnstile]`, `country`, `[sdk.geoip]`, `static_dir`, `[sdk.announcements]`,
  `pack_path`) and the `setting` table. `035_ADMIN`: `AdminConfig` with `[admin.tls]`. `036`,
  `076`: `MultiConfig` with `[multi.gcg]`.
- `062_FEATURE_ACTIVITY`: `ActivityKind`, `ActivityKinds`, `NewActivityType`.
- `020_ECS_CORE`: `Plugin`, `PLUGIN_API`, `Registrar`, `Registry`, `RegistryError`.
- `053_SCRIPT_LIB`: the core `open-shen-script`, one binding crate `open-shen-script-<provider>`
  per provider crate, each a `Plugin`, and the unimplemented-binding stub.
- `015_SAVE_FORMAT`: `OfflineOpKind`, `OfflineOpHandler`.
- `030_GAME_RUNTIME`: `GameServer` (`GameServer::new(Arc<Registry>, Arc<CommandRegistry>,
  Arc<OfflineOpTable>, ProcessResources)`,
  `GameServer::run(self, config, broker, shutdown)`), `GameConfig`, `GameError`, `load_config`,
  `RuntimeConfig`, `ProcessResources`.
- `032_GAME_SEAM`: the `game-seam` plugin, added after every logic plugin.
- `028_NODE`: `open_shen_node::run(config, broker, shutdown)`; its `main.rs` stops calling
  `serve_hub` itself, the bootstrap does it (below).
- Names assumed from plans not yet written: every server plan defines `<Server>Config`,
  `<Server>Error` and `load_config` as below; `034_GAME_COMMANDS` provides
  `open_shen_game::console::run_stdin(handle, shutdown)`, `CommandSpec`, `SpecKind` (`Op`,
  `Custom`, `Local`, `Builtin`), `CommandError` (including `CustomNeedsTarget`), `ConsoleHandle`,
  `GameBuilder::command` and `GameServer::console`.
- Crates, checked on crates.io 2026-11-16: `toml` 1.2.1, `serde` 1.0.229, `tracing` 0.1.44,
  `tracing-subscriber` 0.3.23 (features `fmt`, `env-filter`, `json`), `tokio` 1.54.1
  (`rt-multi-thread`, `signal`, `macros`), `tokio-util` 0.7.20, `thiserror` 2.0.21, `axum` 0.8.9
  (bootstrap feature `http` only), `anyhow` 1.0.104 (binaries only), `metrics` 0.24.6,
  `metrics-exporter-prometheus` 0.18.3 (`default-features = false`, `features =
  ["http-listener"]`, bootstrap only; the current release built on the `metrics` 0.24 facade that
  every crate records through).
- No `figment` or `config` crate (agent): `figment` 0.10.19 has had no release since 2024-05 and
  `config` 0.15.27 brings formats we do not use. The overlay below is about 60 lines over
  `toml::Table`, which `016_RESOURCES_READER` already pulls in.

## Design

### Why a bootstrap crate (agent, accepted)

001 puts the config and logging bootstrap in `src/open-shen`, but the facade depends on every
server library for the all-in-one binary, and each server's `main.rs` needs the bootstrap. Cargo
rejects that package cycle, so the shared plumbing moves one level down into
`crates/open-shen-bootstrap`, which depends only on `open-shen-transport` and `open-shen-common`
(the ping messages). The facade re-exports it
as `open_shen::bootstrap`. 001's crate table carries the row.

### Module layout

```
crates/open-shen-bootstrap/
  Cargo.toml            features: http = ["dep:axum", "dep:ipnet"]
  src/lib.rs            pub use of the items below
  src/args.rs           ServerArgs, RunMode, parse_args
  src/doc.rs            ConfigDoc, ConfigSource, ConfigError
  src/env.rs            apply_env, EnvError
  src/common.rs         CommonConfig, ServerSection, LoggingConfig, LogFormat
  src/logging.rs        init_logging, LoggingError
  src/metrics.rs        MetricsConfig, install_metrics, MetricsError
  src/shutdown.rs       ShutdownSignal
  src/health.rs         probe
  src/entry.rs          main, Exit, classify
  src/http.rs           HttpService, serve_http (feature http)
  src/client_ip.rs      HttpConfig, ProxyRange, HttpConfig::client_ip (feature http)
  src/limiter.rs        AddressLimiter, per_host (feature http)
src/open-shen/
  Cargo.toml            features below, [[bin]] name = "open-shen"
  CHANGELOG.md          the stable tier's changes, from the first commit
  src/lib.rs            re-exports
  src/all_in_one/mod.rs PlannedServer, plan_servers, main
  src/all_in_one/stages.rs  Stage, StageRunner, RunOutcome
  src/all_in_one/edge.rs    sdk with dispatch's router on sdk's listener, EdgeError
  src/bin/open-shen.rs  fn main() -> ExitCode { open_shen::all_in_one::main() }
src/open-shen-game/src/builder.rs   GameBuilder, BuildError, stock_plugins
resources/open-shen.example.toml    every section with its defaults, all-in-one ready
```

### The config file

One TOML file serves every process. A standalone server reads `[server]`, `[logging]`, `[broker]`
and its own section; the all-in-one reads them all. The shared sections below name their readers,
and the game also reads `[[dispatch.hotfix]]` for `PlayerLoginRsp`'s version fields (031, human),
so a game deployed apart from dispatch needs the same entries in its file. Region definitions
live under the dispatch section as a table keyed by region name, so env overrides can address
them (an array of tables cannot be addressed by a path) (agent).

```toml
[server]                      # this process
region = "dev"                # required for regional kinds, ignored by sdk and dispatch
id = 1                        # ServerId, unique per (scope, kind); default 1
shutdown_timeout_ms = 90000   # all-in-one only, every stage together, above 031's 60 s (human)

[logging]
level = "info"                # tracing EnvFilter directives; RUST_LOG wins when set
format = "text"               # text (one line) | pretty (multi-line) | json

[metrics]                     # this plan
enabled = true
listen = "0.0.0.0:9464"       # GET /metrics, Prometheus text format

[broker]                      # 012
kind = "nats"
[broker.nats]
urls = ["nats://nats:4222"]
# [broker.hub] secret_file: required for a tcp hub, optional for a unix one (012)

[resources]                   # 016, read by game and multi
path = "/pack/7.2"

[crypto]                      # 004, read by sdk, dispatch and gate
keys_dir = "resources/keys"   # committed community set (001); override for private keys

[sdk]                         # 023, 024: login limits, audit_keep_days, country, static_dir,
                              # pack_path
# [sdk.turnstile]             # 023, required when registration = "open"
[sdk.geoip]                   # 024
[sdk.announcements]           # 024, entries under [[sdk.announcements.entry]]
[sdk.database]                # 014
url = "sqlite://data/accounts.db"
[dispatch]                    # 025
# [[dispatch.hotfix]]         # 025, also read by game (031)
[dispatch.regions.dev]
title = "Open Shen"
[gate]                        # 026, 027
[node]                        # 028
[dbgate]                      # 029
[dbgate.database]
url = "sqlite://data/region-dev.db"   # sqlite://data/region-<name>.db per region
[game]                        # 054
region_id = 0
[game.runtime]                # 030
[game.tunnel]                 # 013
listen = "tcp:0.0.0.0:22301"
[game.login_save]             # 031
[game.console]                # 034
[game.lua]                    # 019 VmLimits
memory_bytes = 67108864
instructions_per_call = 5000000
[game.world]                  # 039, 049
area_polygon_check = false
check_unexpected_pos = false
strict_point_scene = false
strict_force_sync = false
strict_projector_owner = false
station_train_state = false
world_spawns = false
climate_meter = true
keep_last_valid_across_console_tp = false
[game.world.speed_check]      # 039
enforce = false
kick = false
[game.world.drop]             # 048
max_split_count = 30
[game.combat]                 # 043 CombatLimits, 042
check_hit_sender = false
# max_hit_damage = 100000000.0   unset: no cap
recompute_damage = false
abyss_kill_limbo_monster = true
[game.ability]                # 044, 045
max_instanced_modifier_id = 2000   # official default; 4294967295 lifts it
use_server_override_map = false
[game.groups]                 # 046 GroupLoadConfig, 049 SpawnTableMode
[game.audit]                  # 054, executed by 032
# url = "https://moderation.example/audit"   unset: audit off
nickname_monthly_limit = 5
signature_monthly_limit = 5
auto_pass_hours = 72
[game.daily]                  # 054
timezone = "UTC"
[game.player.bag]             # 055; an unset store keeps the pack's 7.2 constants
# weapons = { soft = 2000, hard = 2400 }
legendary_key_limit = 3
[game.shop]                   # 064
# rotate_anchor = "2020-10-01T04:00:01-05:00"   in the region zone's offset; unset: each row's own beginTime
[game.gacha]                  # 063
general_restrict = false
[game.gcg]                    # 074
match_punish_secs = []
[game.home]                   # 052, 075
# limited_shop_pools = [{ level = 1, pool_id = 1, count = 2 }]   unset: AstaPS-Resource's rows
# furniture_make_slots_fallback = [1, 2, 3, 4, 5, 6, 7, 8, 9, 15]   unset: name map only
leave_room_at_main_house = true   # beyond official, which lands at the born point
[game.coop]                   # 033
refuse_home_apply_run_out = true  # beyond official, which leaves the visitor waiting
refuse_quest_banned_apply = false # beyond official, which lets the 7.2 client drop the join
[game.mail]                   # 065
[multi]                       # 036, 037
[multi.gcg]                   # 076
# operation_timers unset: each duel runs its rule row's timers; set, it overrides them all
# [admin]                     # 035, commented: its token comes from OPEN_SHEN_ADMIN_TOKEN
# [admin.tls]                 # 035, dir; required unless admin listens on loopback
```

### Loading

```rust
pub struct ConfigDoc {
    root: toml::Table,
    source: ConfigSource,
    overridden: Vec<String>,      // dotted keys set from the environment, for the startup log
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigSource {
    File(PathBuf),
    DefaultFileMissing,           // ./open-shen.toml absent: environment only
    Inline,                       // from_parts; parse errors name the path `<inline>` (human)
}

impl ConfigDoc {
    /// File then environment; a path given explicitly must exist.
    pub fn load(explicit: Option<&Path>) -> Result<Self, ConfigError>;
    pub fn from_parts(
        toml_text: &str,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError>;
    pub fn has(&self, path: &str) -> bool;
    pub fn section<T: DeserializeOwned>(&self, path: &str) -> Result<T, ConfigError>;
    /// Absent section deserialises from an empty table, so `#[serde(default)]` fills it.
    pub fn section_or_default<T: DeserializeOwned>(&self, path: &str) -> Result<T, ConfigError>;
    /// The all-in-one's forced values and defaults; creates missing tables, returns the old value.
    pub fn set(&mut self, path: &str, value: impl Into<toml::Value>)
        -> Result<Option<toml::Value>, ConfigError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("read {path}: {source}")]
    Read { path: PathBuf, #[source] source: io::Error },
    #[error("parse {path}: {source}")]
    Parse { path: PathBuf, #[source] source: toml::de::Error },
    #[error("environment: {0}")]
    Env(#[from] EnvError),
    #[error("section [{0}] is missing")]
    MissingSection(String),
    #[error("[{path}]: {source}")]
    Section { path: String, #[source] source: toml::de::Error },
    #[error("[{path}]: invalid, set from the environment, value hidden")]
    SectionFromEnv { path: String },
    #[error("[{path}] {key}: {detail}")]
    Invalid { path: String, key: &'static str, detail: String },
}
```

Path resolution: `--config <path>`, else `OPEN_SHEN_CONFIG`, else `./open-shen.toml`. A missing
default file is an empty document (Compose may configure everything by environment); a missing
explicit file is `ConfigError::Read` (agent).

A section that fails to deserialise is `SectionFromEnv` instead of `Section` when an overridden
key lies inside it or replaced a table above it, since the deserialiser's message can quote the
value and environment values may be secrets (human). Its message names only the path.

### Environment overlay (`env.rs`)

```rust
pub const ENV_PREFIX: &str = "OPEN_SHEN__";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EnvError {
    #[error("{var}: empty key segment")]
    EmptySegment { var: String },
    #[error("{var}: `{at}` is a value, not a table")]
    NotATable { var: String, at: String },
    #[error("{var}: `.` inside a key segment")]
    DotInSegment { var: String },
    #[error("{var} and {other} name the same key")]
    DuplicateKey { var: String, other: String },
}

pub(crate) fn apply_env(
    root: &mut toml::Table,
    env: impl IntoIterator<Item = (String, String)>,
) -> Result<Vec<String>, EnvError>;
```

Rules (agent):

1. Only variables starting with exactly `OPEN_SHEN__` are read. `OPEN_SHEN_CONFIG` (one
   underscore) is the file path, never an override.
2. The rest of the name splits on `__`; each segment is lowercased:
   `OPEN_SHEN__GAME__RUNTIME__TICK_HZ` sets `game.runtime.tick_hz`. Single underscores stay
   inside a segment.
3. The value is parsed as a TOML value (`toml::Value` from `v = <value>`): `20` is an integer,
   `true` a boolean, `["a","b"]` an array, `{ a = 1 }` an inline table. When that parse fails the
   raw text becomes a string. A string that looks like a number must be quoted:
   `OPEN_SHEN__SERVER__REGION='"123"'` (human). The wiki documents this rule, since a target
   type never coerces a value.
4. Missing intermediate tables are created; a non-table value on the way is `NotATable`.
5. Variables apply in name order, so a later, longer path wins over a table set by a shorter one.
6. Values are never logged; the startup line lists the dotted keys only (secrets travel this way).
7. Two variables that differ only in case name the same key and are `DuplicateKey` (human).
8. A `.` inside a segment (`OPEN_SHEN__DB.PORT__X`) is `DotInSegment`, since no section path
   could reach the key it would create (human).

### Common sections (`common.rs`)

```rust
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerSection {
    #[serde(default, deserialize_with = "region")]
    pub region: Option<Region>,   // deserialised through Region::new (011), rejects `global`
    #[serde(default = "defaults::server_id")]
    pub id: NonZeroU32,
    #[serde(default = "defaults::shutdown_timeout_ms")]
    pub shutdown_timeout_ms: u64, // all-in-one only (its step 7); a lone server ignores it
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoggingConfig {
    #[serde(default = "defaults::level")]
    pub level: String,
    #[serde(default)]
    pub format: LogFormat,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LogFormat {
    #[default]
    Text,                         // one line per event (human)
    Pretty,                       // multi-line, `fmt::layer().pretty()` (human)
    Json,
}

#[derive(Clone, Debug)]
pub struct CommonConfig {
    pub server: ServerSection,
    pub logging: LoggingConfig,
    pub metrics: MetricsConfig,   // [metrics], absent means the defaults
    pub broker: BrokerConfig,
}

impl CommonConfig {
    /// Every section but `[broker]` may be absent; a missing `[broker]` is `MissingSection`.
    pub fn from_doc(doc: &ConfigDoc) -> Result<Self, ConfigError>;
    /// Global kinds get `Scope::Global`; regional kinds need `server.region`.
    pub fn identity(&self, kind: ServiceKind) -> Result<Identity, ConfigError>;
}

/// `[crypto]`, not part of `CommonConfig`: only sdk, dispatch and gate read it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CryptoConfig {
    /// Relative to the working directory; the layout is 004's.
    #[serde(default = "defaults::keys_dir")]
    pub keys_dir: PathBuf,        // "resources/keys", the committed community set (001)
}
```

`#[serde(deny_unknown_fields)]` goes on every config struct that has no `#[serde(flatten)]`
field, so a typo fails at startup instead of silently keeping a default (agent).

### Logging (`logging.rs`)

```rust
#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    #[error("filter `{0}`: {1}")]
    Filter(String, String),
    #[error("a global subscriber is already set")]
    AlreadySet,
}

/// Hold for the whole process: dropping it flushes the queued lines and reports any dropped.
pub struct LogGuard { /* tracing-appender's WorkerGuard and ErrorCounter */ }

pub fn init_logging(config: &LoggingConfig) -> Result<LogGuard, LoggingError>;
```

`EnvFilter` from `RUST_LOG` when set and non-empty, else `config.level`; a `fmt` layer, one-line
`text` or multi-line `pretty`, either with ANSI only when stdout is a terminal, or JSON with the
current span list. The one-line default and its `text` name are the human's. Output goes to
stdout only; containers collect it (agent). Lines reach stdout through tracing-appender's
lossy `non_blocking` writer and its own thread, so a stdout that stalls on disk drops lines
instead of blocking the runtime worker that logged; both entry points keep the `LogGuard` until
they return, and a non-zero dropped count goes to stderr then (agent, ACC-42). Each server's `run` is entered inside
`info_span!("server", kind = %kind, id = %id)` by the caller, so the all-in-one's interleaved
lines stay attributable.

### Metrics (`metrics.rs`)

Every server exposes `GET /metrics` in the Prometheus text format from the first commit (human),
through the `metrics` 0.24.6 facade and `metrics-exporter-prometheus` 0.18.3, the exporter
release built on that facade. Servers, the game crate, and the transport and data crates (011 to
014) record with the `metrics` macros (`counter!`, `gauge!`, `histogram!`); only the bootstrap
installs a recorder, so one exporter serves all of them and a library embedded in another
process records into whatever recorder that process installed. Logic crates record nothing:
what they count reaches the game crate as events, return values or a world resource (040's
`AoiStats`), and the game crate records it. The one exception is a counter 030's metrics table
lists for a logic crate (059's quest exec failures), recorded into the same process recorder.

```rust
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsConfig {
    pub enabled: bool,            // true
    pub listen: SocketAddr,       // 0.0.0.0:9464
}

#[derive(Debug, thiserror::Error)]
pub enum MetricsError {
    #[error("metrics on {addr}: {source}")]
    Build { addr: SocketAddr, #[source] source: metrics_exporter_prometheus::BuildError },
    #[error("a global metrics recorder is already set")]
    AlreadySet,
}

/// Binds and sets the process recorder, inside a tokio runtime; the future serves `/metrics`.
pub fn install_metrics(config: &MetricsConfig, process: &str, server: &ServerSection)
    -> Result<Option<ExporterFuture>, MetricsError>;
```

`install_metrics` returns `None` when `enabled` is false. Otherwise it builds
`PrometheusBuilder::new().with_http_listener(listen)` with the global labels `process` (the
service kind's label, or `all-in-one`), `region` (absent when `process` is `sdk` or `dispatch`, or
`server.region` is unset) and `server_id`, sets the recorder with `metrics::set_global_recorder`,
and returns the exporter future, which `main` runs under the shutdown token. In 0.18.3 `build`
binds the listener at once (a bind failure is `BuildError`) and spawns the recorder's upkeep task
on the current runtime, so it panics outside one.

The exporter future also refreshes two process metrics every 5 s, on every server and the
all-in-one:

| Metric | Kind | Source |
|---|---|---|
| `open_shen_process_cpu_milliseconds_total` | counter | `getrusage(RUSAGE_SELF)`, user plus system time; milliseconds, as the exporter's counters hold whole numbers; Unix only |
| `open_shen_process_resident_bytes` | gauge | the second field of `/proc/self/statm` times the page size; Linux only, absent elsewhere |

Rules (agent):

1. A server's own metrics are named `open_shen_<server>_<what>`, with `_total` on counters and
   `_seconds` on durations; each server's plan lists its own. Transport, data and world-crate
   metrics keep the names their plans list (011 to 014, 040).
2. No label carries a uid, account, session, world key or any other unbounded value. Per-player
   and per-world detail stays in the console and admin views (030).
3. A bind failure is fatal (`Exit::Failed`). Compose gives every container its own network
   namespace, so the default port never collides; several servers on one host from one file set
   `OPEN_SHEN__METRICS__LISTEN` per process. The listen key is `metrics.listen`, default
   `0.0.0.0:9464`, for every server and the all-in-one.

This is the official `MonitorReport` (process-wide labelled values, accumulated and reported by a
worker thread) in the shape operators scrape today.

### Shutdown (`shutdown.rs`)

```rust
pub struct ShutdownSignal {
    token: CancellationToken,
    listener: JoinHandle<()>,     // aborted on drop
}

impl ShutdownSignal {
    pub fn install() -> io::Result<Self>;
    pub fn token(&self) -> CancellationToken;
}
```

The first SIGINT or SIGTERM (`tokio::signal::unix`; `ctrl_c` on Windows) logs
`info!("shutdown requested")` and cancels the token. A second one logs `error!` and calls
`std::process::exit(130)` (agent). Servers never install handlers themselves.

### The shape of every server library

Binding for every `src/open-shen-<server>` (sdk, dispatch, gate, node, game, dbgate, multi,
admin). `028_NODE`'s assumed `run(config, broker, shutdown)` is kept.

```rust
// src/open-shen-<server>/src/lib.rs
#[derive(Clone, Debug, Deserialize)]
pub struct <Server>Config { /* the server's own section; its plan defines it */ }

#[derive(Debug, thiserror::Error)]
pub enum <Server>Error { /* its plan defines it */ }

/// Reads and validates this server's sections; key files and URLs are checked here.
pub fn load_config(doc: &ConfigDoc) -> Result<<Server>Config, ConfigError>;

pub async fn run(
    config: <Server>Config,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), <Server>Error>;
```

```rust
// src/open-shen-<server>/src/main.rs, the whole file
fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        ServiceKind::Gate,
        open_shen_gate::load_config,
        open_shen_gate::run,
    )
}
```

Rules:

1. A regional `run` starts with `broker.serve_ping(shutdown.child_token())`, so health probes and
   node's liveness probes answer from the first moment. Two servers with startup work serve it
   once ready instead, so their ping means ready and the all-in-one's next stage can rely on
   them: dbgate after its store connects, game after its pack loads and its tunnel listener and
   presence are up. Global kinds (sdk, dispatch) answer no broker ping (human answer on 011's
   global ping) and serve HTTP `GET /healthz` instead.
2. `run` returns `Ok(())` only after `shutdown` is cancelled and every task it spawned has
   finished. Returning before cancellation is a failure even when `Ok` (`classify` below).
3. `run` owns everything it spawns (`JoinSet` or `JoinHandle`) and never installs signal
   handlers, initialises logging, or reads files and variables beyond paths in its config.
4. Every server runs the presence helper of `028_NODE` itself. Regional servers register with
   their region's node; sdk and dispatch, which are global, register with every region's node so
   the list of instances is central, and are only ever reached through their queue groups, never
   addressed by instance (011).
5. `load_config` does every check that can fail without the network, so the all-in-one fails
   before it starts anything. Game's `load_config` reads `[game]` and `[resources]`; multi's reads
   `[multi]` and `[resources]`, and multi's `run`, like the game's, loads the pack: `Area::Item`
   for the mail and social caps (036); 037's card game adds `Area::Gcg` with its duel host.
6. Each server's config type takes defaults with `#[serde(default)]`, so an empty section is valid
   wherever the server can run on defaults.
7. Every `[game.*]` section is a field of 030's `GameConfig`, listed with its keys, defaults and
   owner in 030's section table: `[game.lua]` (019's `VmLimits`), `[game.world]`
   (`area_polygon_check`, `check_unexpected_pos`, `strict_point_scene`, `strict_force_sync`, `strict_projector_owner`, `station_train_state`, `world_spawns`, `climate_meter`, `keep_last_valid_across_console_tp`), `[game.world.speed_check]` (`enforce`, `kick`),
   `[game.world.drop]` (`max_split_count`), `[game.combat]`, `[game.ability]`, `[game.groups]`,
   `[game.audit]`, `[game.daily]`, `[game.player.bag]`, `[game.shop]`, `[game.gacha]`, `[game.gcg]`,
   `[game.home]` and `[game.mail]`. The game's world preset (030) turns them into world resources
   before any plugin's `init_world` runs; logic crates never read config themselves. Multi's
   `[multi.gcg] operation_timers` (076, default none) is a `MultiConfig` field (036).
8. The game's `run` calls `TunnelIdentity::generate` once and passes it to
   `TunnelListener::start` (013, 030); no other server makes a tunnel identity.

HTTP servers (sdk, dispatch) also expose the router, so the all-in-one can put both on one
listener (the patched client sends everything to one origin, see `024_SDK_ENDPOINTS`):

```rust
// open-shen-bootstrap, feature "http"
pub struct HttpService<E> {
    pub listen: SocketAddr,
    pub router: axum::Router,
    pub background: JoinSet<Result<(), E>>,
}

/// Serves until `shutdown` or a background failure before it (aborts the rest); first error wins.
pub async fn serve_http<E: std::error::Error>(
    service: HttpService<E>,
    shutdown: CancellationToken,
) -> Result<(), HttpServeError<E>>;

#[derive(Debug, thiserror::Error)]
pub enum HttpServeError<E: std::error::Error> {
    #[error("bind {addr}: {source}")]
    Bind { addr: SocketAddr, #[source] source: io::Error },
    #[error("serve: {0}")]
    Serve(io::Error),
    #[error(transparent)]
    Background(E),
    #[error("background task panicked")]
    Panicked,
}

// open-shen-sdk and open-shen-dispatch
pub async fn start(config: <Server>Config, broker: Broker, shutdown: CancellationToken)
    -> Result<HttpService<<Server>Error>, <Server>Error>;
// run = start, then serve_http
```

`serve_http` serves on a child token of `shutdown` and watches `background` while it serves. A
background task that fails (or panics) before `shutdown` cancels the child token; once the server
has drained, `serve_http` returns that error and drops `background`, aborting the other tasks
(human). After `shutdown`, it joins every background task, even when one fails while the server
drains, and returns the first error. It serves through
`into_make_service_with_connect_info::<SocketAddr>()`, so every handler can extract the peer as
`ConnectInfo<SocketAddr>` (human, 025's open question 2); without it such a handler answers 500.
The crate's tests turn on `http` through a dev-dependency on itself, so the workspace gate runs
them.

The game's `run` is `GameBuilder::stock().build()?.run(config, broker, shutdown)`.

### `open_shen_bootstrap::main` (`entry.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    Clean = 0,
    Failed = 1,
    BadConfig = 2,
    Forced = 130,
}

pub fn main<C, E, Fut>(
    kind: ServiceKind,
    load: fn(&ConfigDoc) -> Result<C, ConfigError>,
    run: impl FnOnce(C, Broker, CancellationToken) -> Fut,
) -> ExitCode
where
    Fut: Future<Output = Result<(), E>>,
    E: std::error::Error;

pub(crate) fn classify<E>(result: Result<(), E>, shutdown_requested: bool) -> Exit;
```

Order, each step's failure exiting with the code named:

1. `parse_args`: `--config <path>`, `--health`, `--help`, `--version`; anything else prints usage,
   exit 2. No `clap`; four flags do not need it (agent).
2. Build a multi-thread tokio runtime.
3. `ConfigDoc::load`, `CommonConfig::from_doc`, `common.identity(kind)`, and `broker.kind` must
   be `hub` (only the all-in-one has an `InProcessBus`, and it ignores `[broker]`); errors go to
   stderr (no logger yet), exit 2. Both are checked here so a missing region or an `in_process`
   broker is bad config, not a connect failure (agent).
4. `init_logging`, exit 2 on a bad filter, its guard held until `start` returns; `info!` the config source and the overridden keys.
5. `load(&doc)`; exit 2.
6. `--health`: `health::probe`, exit 0 or 1. Before the probe existed `--health` printed one
   line on stderr and exited 2 (human); with 011's `server::PING` on main it is built.
7. `install_metrics(&common.metrics, kind.label(), &common.server)`; failure exit 1.
   The `--health` probe returned at step 6, so it never binds the metrics port it probes. Before
   the hub, so the hub's first `hub_connections` increment is not dropped by the no-op recorder
   while its decrement lands in the real one (agent).
8. `ShutdownSignal::install`, failure exit 1. Then, for `kind == Node` with `broker.kind = "hub"`
   and `broker.hub.serve = true`: `serve_hub` (it reads `broker.hub.secret_file` itself; 012:
   required for a TCP hub, optional for a Unix one) on a child of the shutdown token, so the hub
   stops when shutdown is requested (human), failure exit 1 (moved here from `028_NODE`'s
   `main.rs`). The handle is stopped again after the broker closes, which joins its accept task.
   On a single-host hub the node must stop last: signalling every server at once (a process-group
   Ctrl-C, a stop-all unit) drops the hub under the others' drains, 031's save flush included.
9. `Broker::connect(&common.broker, identity)` raced against the shutdown token, so a signal
   while connecting exits 0 at once instead of waiting out `connect_timeout_ms`; failure exit 1.
10. Spawn the exporter future until the token is cancelled, `info!("{kind} {id} starting")`, then
    `run` inside the server span.
11. Log the error, or `Ok` before shutdown; `classify`; on `Failed` cancel the token so stray
    tasks stop; `broker.close()`; abort the exporter task; stop the hub; exit.
12. `block_on_and_stop` stops the runtime with a 5 s `shutdown_timeout` instead of dropping it:
    a drop joins every worker thread with no bound, so one stuck in a poll (030's wedged world)
    would hold the process forever (agent). The all-in-one ends the same way.

`--help` prints the usage and `--version` the bootstrap crate's version, which is the workspace
version every member inherits; both exit 0 without a runtime.

### Health probe (`health.rs`)

```rust
/// One request to `target`'s own `server.ping`; the all-in-one's start order reuses it.
pub async fn ping(broker: &Broker, target: &Identity, timeout: Duration) -> Result<(), BrokerError>;
pub(crate) async fn probe(common: &CommonConfig, identity: Identity) -> Exit;
```

Connects a broker client with the same identity and broker config, `secret_file` included (a fresh
`Incarnation`), requests the server's own
`<scope>.<kind>.<id>.server.ping` with a 2 s timeout, closes. `Clean` on a reply, `Failed`
otherwise, one line on stderr either way. Compose uses it as the health check of every server
container (`038_COMPOSE_DEPLOY`). The 2 s bound covers the connect too, so a hub that is down
fails the probe instead of waiting out `connect_timeout_ms` (agent). The hub accepts the second
connection: every client attaches its own random inbox, and nothing keys on the identity.
A global kind has no ping subject, so its probe always exits 1; 038 probes `/healthz` instead.

### `GameBuilder` (`src/open-shen-game/src/builder.rs`)

It lives in the game crate because the stock `open-shen-game` binary needs it and cannot depend on
the facade. The facade re-exports it.

```rust
/// Every logic plugin compiled into this build, dependency order, the game's own excluded.
/// Each `open-shen-script-<provider>` plugin comes after `open-shen-script` and its provider's.
pub fn stock_plugins() -> Vec<Plugin>;

const CORE: [Plugin; 2] = [open_shen_world_scene::PLUGIN, open_shen_player_core::PLUGIN];

#[derive(Clone, Debug, Default)]
pub struct GameBuilder {
    plugins: Vec<Plugin>,
    omitted: Vec<Plugin>,          // compared by `Plugin::name`
    commands: Vec<CommandSpec>,    // 034
    offline_ops: Vec<(OfflineOpKind, OfflineOpHandler)>, // 015
    #[cfg(feature = "feature-activity")]
    activity_kinds: Vec<feature_activity::ActivityKind>, // 062
}

/// One handler per offline op kind; 031 applies ops through it.
pub type OfflineOpTable = HashMap<OfflineOpKind, OfflineOpHandler>;

impl GameBuilder {
    pub fn new() -> Self;                                // core plugins only
    pub fn stock() -> Self;                              // new() plus stock_plugins()
    pub fn add(mut self, plugin: Plugin) -> Self;
    pub fn without(mut self, plugin: Plugin) -> Self;
    pub fn command(mut self, spec: CommandSpec) -> Self; // 034
    pub fn offline_op(mut self, kind: OfflineOpKind, handler: OfflineOpHandler) -> Self; // 015
    #[cfg(feature = "feature-activity")]
    pub fn activity_kind(mut self, kind: feature_activity::ActivityKind) -> Self;        // 062
    pub fn build(self) -> Result<GameServer, BuildError>;
}

// GameServer::console(&self) -> ConsoleHandle is 034's, for the stdin console.

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("core plugin {0} cannot be left out")]
    CoreOmitted(&'static str),
    #[error("plugin {0} was left out but another plugin depends on it")]
    OmittedButRequired(&'static str),
    #[error(transparent)]
    Command(#[from] CommandError),  // 034: every CommandError, CustomNeedsTarget included
    #[error("offline op kind {0:?} has two handlers")]
    DuplicateOfflineOp(OfflineOpKind),
    #[cfg(feature = "feature-activity")]
    #[error("activity type {0:?} is one of 062's kinds or registered twice")]
    DuplicateActivityKind(NewActivityType),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}
```

`build`:

1. Any omitted plugin whose name is in `CORE` is `CoreOmitted`.
2. `Registrar::new()`, `add` each core plugin, then each builder plugin whose name is not omitted,
   in insertion order. `Registrar::add` is depth first and idempotent by name.
3. Add the game's own plugins (login and save, commands, transfer), then `game-seam` last.
4. `finish()`; a `RegistryError` passes through.
5. For each omitted plugin: present in `registry.plugins()` means a dependency pulled it back in,
   `OmittedButRequired`. A typed `Plugin` handle cannot name a plugin that does not exist, so no
   typo guard is needed.
6. Register the builder's commands (034); any `CommandError` (a duplicate name or alias, a bad
   name or node, a `Custom` spec without a target) is `BuildError::Command`.
7. Collect the offline op handlers into an `OfflineOpTable`; a kind given twice is
   `BuildError::DuplicateOfflineOp`. `stock()` registers the game's own handlers (015's
   `GrantItems`, 074's settle, 075's help) through the same method.
8. With `feature-activity`, collect the builder's activity kinds into 062's `ActivityKinds`; a
   type given twice, or one of 062's own kinds, is `BuildError::DuplicateActivityKind`.
9. `GameServer::new(Arc::new(registry), Arc::new(commands), Arc::new(offline_ops), process)`
   (030), `process` being the `ProcessResources` holding those `ActivityKinds` and a fresh 059
   `QuestExecFailures`.

A developer's own server:

```rust
async fn run(config: GameConfig, broker: Broker, shutdown: CancellationToken)
    -> Result<(), GameError> {
    open_shen::game::GameBuilder::stock()
        .without(open_shen::feature::gacha::PLUGIN)
        .add(my_events::PLUGIN)
        .build()?                     // GameError: From<BuildError>
        .run(config, broker, shutdown)
        .await
}

fn main() -> std::process::ExitCode {
    open_shen::bootstrap::main(ServiceKind::Game, open_shen::game::load_config, run)
}
```

Leaving a plugin out at runtime only drops its handlers; leaving its code out of the binary is the
Cargo feature below.

### Cargo features (`src/open-shen/Cargo.toml`)

Always compiled: `open-shen-types`, `-crypto`, `-protobuf`, `-proto`, `-transport`, `-data`,
`-resources`, `-ecs`, `-bootstrap`. `open-shen-world-scene` and `open-shen-player-core` are core
whenever `game` is on, since every plugin sits on them (agent).

```toml
[features]
default = ["full"]
full = ["all-servers", "all-logic", "all-scripts", "sqlite", "postgres", "mysql", "mongodb",
        "nats"]
all-servers = ["sdk", "dispatch", "gate", "node", "game", "dbgate", "multi", "admin"]
all-logic = ["world-home", "player-quest", "player-watcher", "feature-activity",
             "feature-gacha", "feature-shop", "feature-mail", "feature-social",
             "feature-achievement", "feature-craft", "feature-exploration", "feature-tower",
             "feature-match", "feature-widget", "feature-ugc", "feature-gcg", "feature-home"]
all-scripts = ["script-world-ability", "script-world-gadget", "script-world-dungeon",
               "script-world-play", "script-world-home", "script-player-quest",
               "script-feature-exploration", "script-feature-activity", "script-feature-widget"]

sdk = ["dep:open-shen-sdk"]
dispatch = ["dep:open-shen-dispatch"]
gate = ["dep:open-shen-gate"]
node = ["dep:open-shen-node"]
game = ["dep:open-shen-game", "dep:open-shen-world-scene", "dep:open-shen-player-core"]
dbgate = ["dep:open-shen-dbgate"]
multi = ["dep:open-shen-multi"]
admin = ["dep:open-shen-admin"]

world-combat = ["game", "open-shen-game/world-combat", "dep:open-shen-world-combat"]
world-ability = ["world-combat", "open-shen-game/world-ability", "dep:open-shen-world-ability"]
world-group = ["world-ability", "open-shen-game/world-group", "dep:open-shen-world-group",
               "dep:open-shen-script"]
world-gadget = ["world-group", "open-shen-game/world-gadget", "dep:open-shen-world-gadget"]
world-dungeon = ["world-gadget", "open-shen-game/world-dungeon", "dep:open-shen-world-dungeon"]
world-play = ["world-dungeon", "open-shen-game/world-play", "dep:open-shen-world-play"]
world-home = ["world-play", "open-shen-game/world-home", "dep:open-shen-world-home"]
player-quest = ["game", "open-shen-game/player-quest", "dep:open-shen-player-quest"]
player-watcher = ["game", "open-shen-game/player-watcher", "dep:open-shen-player-watcher"]
feature-gacha = ["game", "open-shen-game/feature-gacha", "dep:open-shen-feature-gacha"]
feature-exploration = ["game", "open-shen-game/feature-exploration",
                       "dep:open-shen-feature-exploration"]
# one line per leaf feature, same pattern; a leaf that needs quest or watcher lists it

# one per 053 binding crate: on only with world-group and the provider both on
script-world-ability = ["world-group", "world-ability", "open-shen-game/script-world-ability",
                        "dep:open-shen-script-world-ability"]
script-world-gadget = ["world-group", "world-gadget", "open-shen-game/script-world-gadget",
                       "dep:open-shen-script-world-gadget"]
script-player-quest = ["world-group", "player-quest", "open-shen-game/script-player-quest",
                       "dep:open-shen-script-player-quest"]
# script-world-dungeon, -world-play, -world-home, -feature-exploration, -feature-activity and
# -feature-widget follow the same pattern

sqlite = ["open-shen-data/sqlite"]
postgres = ["open-shen-data/postgres"]
mysql = ["open-shen-data/mysql"]
mongodb = ["open-shen-data/mongodb"]
nats = ["open-shen-transport/nats"]
```

- `open-shen-game` declares the same `world-*`, `player-*`, `feature-*` and `script-*` features with
  optional dependencies, and its seam bridges and routes are `#[cfg]`-gated on the features they
  join (`030_GAME_RUNTIME` and `032_GAME_SEAM` adopt this). `stock_plugins` lists only enabled ones.
- Every world crate is its own feature, and scene Lua is split per crate along the same lines
  (human). `world-group` pulls only the core `open-shen-script`, which binds what `world-group`
  and the crates below it provide (log, the client notifies, group, region, challenge, scene and
  the world-side player functions), world-ability's skill lock and server global values aside
  (those are `open-shen-script-world-ability`); it forces no player or leaf feature. Each
  provider crate Lua reaches beyond those has its own binding crate
  `open-shen-script-<provider>` (053; separate
  crates, not features of one crate, human), compiled in
  by a `script-<provider>` feature that turns on `world-group` and that provider, so the binding
  is present exactly when both are. `all-scripts` lists every one and `full` includes it.
  `stock_plugins` registers each enabled binding plugin after `open-shen-script` and after its
  provider's plugin. A `ScriptLib` name whose binding crate is compiled out binds 053's
  unimplemented stub (returns 0, logged once), exactly like a name nobody implemented. So a game
  server with group scripts but without homes, or with quests but without the card game, is one
  feature list away. Without `world-group` a server still logs in and walks (M1).
- `open-shen-gcg-engine` is an unconditional dependency of `open-shen-multi`, not a facade
  feature (agent).

Re-exports (`src/lib.rs`):

```rust
pub use open_shen_bootstrap as bootstrap;
pub use {open_shen_data as data, open_shen_ecs as ecs, open_shen_proto as proto,
         open_shen_resources as resources, open_shen_transport as transport,
         open_shen_types as types};

#[cfg(feature = "game")]
pub mod game {
    pub use open_shen_game::{BuildError, GameBuilder, GameConfig, GameError, GameServer,
                             load_config, run, stock_plugins};
}
pub mod world {
    #[cfg(feature = "game")] pub use open_shen_world_scene as scene;
    #[cfg(feature = "world-combat")] pub use open_shen_world_combat as combat;
    // one line per world crate
}
pub mod player { /* core, quest, watcher, same pattern */ }
pub mod feature { /* one line per leaf feature */ }
pub mod servers { /* sdk, dispatch, gate, node, dbgate, multi, admin, each cfg-gated */ }
#[cfg(feature = "all-servers")]
pub mod all_in_one;
```

### The all-in-one binary (`all_in_one/`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    Registry = 0,   // node
    Storage = 1,    // dbgate
    Services = 2,   // multi, admin
    World = 3,      // game
    Edge = 4,       // gate, and sdk plus dispatch on one HTTP listener
}

pub struct PlannedServer { pub kind: ServiceKind, pub stage: Stage }

/// Servers whose section is present, in start order; warns when a login needs a missing one.
pub fn plan_servers(doc: &ConfigDoc) -> Vec<PlannedServer>;

pub fn main() -> ExitCode;
```

Behaviour (agent where not named by the human):

1. Same bootstrap steps 1 to 5 as a single server, then every planned server's `load_config`.
   The planned servers are exactly those whose section is in the file (human); the example file
   lists the section of every server this build can start (sdk, dispatch, gate, node, dbgate,
   multi and game; admin commented, since its token is the operator's). A file naming none of
   them is bad config, exit 2, rather than a process that waits for a signal with nothing
   running. So is a `[multi]` listing no `services`: multi's own `run` refuses it, but only
   after `Registry` and `Storage` have started. So is a non-loopback `[admin] listen` without
   `[admin.tls]`, which admin's own `load_config` refuses (035), and so are admin tokens its
   `run` would refuse (none, an unset `token_env`, short or repeated). One recorder
   serves the whole process with `process = "all-in-one"`, and every server's metric names
   already carry the server.
2. Forced settings, each logged at `warn!` when the file says otherwise: the broker is one
   `InProcessBus` (`broker.kind = "in_process"`; `[broker.hub]` and `[broker.nats]` are dropped,
   the tunables such as `request_timeout_ms` kept), `game.tunnel.listen = "mem"` with
   `game.tunnel.advertise` dropped (the listener refuses an advertised kind other than its own),
   and dispatch's own `http.listen` is unused because its router is merged into sdk's listener;
   when the file gives dispatch none, it is set to sdk's so dispatch's `load_config` passes. The
   merge takes both `start` routers, so dispatch's `GET /healthz` is the one served there; sdk
   mounts its own `health()` only in its `run` (023), since axum panics on a route mounted twice.
   Database defaults (014), used when the file gives no URL: sdk opens
   `sqlite://data/accounts.db` and each region's dbgate `sqlite://data/region-<name>.db`,
   `<name>` being the region. sdk's `pack_path`, when the file gives none, is `[resources] path`,
   so `listPriceTier` lists the pack's recharge tiers (024).
3. `[server] region` is required. Every server uses `[server] id`; ids are unique per kind, so
   one process can give every kind id 1.
4. Each server gets `Broker::in_process(&bus, identity, &broker_config)` and runs inside its span.
5. Stages start in ascending order. Before the next stage starts, the start waits 5 s for each
   server of the current one to answer its own `server.ping` (in process), `World` included (human
   answer 2026-11-26, was 60 s for `World`). A server of any other stage still silent then stops
   the start, exit 1. The game answers only once its pack is loaded, so a silent game does not
   (`on_silence`, human answer 2026-11-26: block connections until it loads, the process itself
   continues): the next stage starts with a `warn!` and the process runs while the game loads.
   Until then logins are refused: the game announces its presence to node only after the load,
   so node answers the login grant `NO_GAME_SERVER` and gate answers `PlayerLoginReq` with
   `FAIL` (-1), as official 3.4 gate does when it finds no game server. Dispatch keeps handing
   out the gate, since official dispatch knows no game servers either. A server that ends while
   its stage starts stops the start at once with its own error, not the ping timeout. The probe's requests
   run under a no-op metrics recorder, so the unanswered pings of a starting server never reach
   `/metrics`. A signal during the start starts no further stage.
6. The game's stdin console (`034_GAME_COMMANDS`) is attached to the process's stdin.
   `--health` prints one line and exits 2: no other process can reach the in-process broker
   (038). The folder of every sdk and dbgate SQLite file URL is created first, since SQLite
   creates a missing file but not its folder (agent). The file is read from the URL as sqlx reads
   it: `sqlite://` or `sqlite:`, the query cut, percent-decoded, nothing for an in-memory one.
7. Shutdown, on signal or on any server failing: cancel `Edge`, await it, then `World` (players
   saved), `Services`, `Storage`, `Registry`. `shutdown_timeout_ms` is one budget for all of them,
   counted from the first cancel (human, 038's open question 1): each stage gets what is left of
   it, and a stage above `World` gets that less the game's `[game.login_save]
   save_drain_timeout_ms` and a 10 s margin (`WORLD_STOP_MARGIN`, agent), so `Edge` can never eat
   `World`'s save drain. The margin covers what the game does in `World` around the drain, whose
   deadline starts only once its worlds have stopped: the leaves before it, the saver, login and
   `presence.stop` (the remaining `Offline` statuses) after it. A stage that overruns its
   share is aborted with `error!` and teardown continues; once the budget is spent the stages
   left are aborted as they are cancelled. `0` is bad config, exit 2, since it would abort every
   stage at once. With a game planned, so is a value at or below `World`'s reserve (the game's
   `save_drain_timeout_ms` plus `WORLD_STOP_MARGIN`), since the stages above `World` would get
   nothing (assumed, recommended, 038). An operator whose file now exits 2 raises
   `shutdown_timeout_ms` above the drain plus 10 s (the `CHANGELOG.md` line says so).
8. Exit code: `Clean` when every server returned `Ok` after cancellation, else `Failed`.

```rust
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

pub struct StageRunner { slots: BTreeMap<Stage, Slot> }
struct Slot { token: CancellationToken, tasks: JoinSet<(ServiceKind, Result<(), BoxError>)> }

#[derive(Debug)]
pub enum RunOutcome {
    Clean,
    Failed { kind: ServiceKind, error: String },
    Overran(Vec<ServiceKind>),
}

impl StageRunner {
    pub fn new() -> Self;
    pub fn spawn<F>(
        &mut self,
        stage: Stage,
        kind: ServiceKind,
        run: impl FnOnce(CancellationToken) -> F,
    ) where
        F: Future<Output = Result<(), BoxError>> + Send + 'static;
    /// Waits for `shutdown` or the first server to end, then tears down in descending order.
    pub async fn wait(self, shutdown: CancellationToken, budget: ShutdownBudget) -> RunOutcome;
}

/// `[server] shutdown_timeout_ms` for every stage together; `World` always keeps `world_reserve`.
#[derive(Clone, Copy, Debug)]
pub struct ShutdownBudget {
    pub total: Duration,
    /// The game's `save_drain_timeout_ms` and a margin, or zero when the process runs no game.
    pub world_reserve: Duration,
}
```

The runner is generic over the futures it holds, so its ordering is unit tested with fake servers.

### Runtime settings

Settings an operator changes while running belong in the database of the server that owns them
(human). This plan adds no table; each plan that needs one adds a migration to `open-shen-data`
(`014_DATA_STORAGE`'s rule). The first table is sdk's `setting` (`023_SDK_ACCOUNTS`), served on
the broker; its first user is dispatch's maintenance windows (`025_DISPATCH`), which admin
changes with its maintenance command (`035_ADMIN`).

### Public API stability

The stable tier is frozen formally from the first commit (human); `publish = false` stays until a
first publish, which changes nothing below. Two tiers:

- **Kept stable:** config keys and their env names; `--config` and `--health`; metric names under
  `/metrics`; the server shape above; `GameBuilder`; the plugin contract that 020 versions as
  `PLUGIN_API` (`Plugin`, `Registrar`, `HandlerCtx`, the phases, `LoginRank`, 021's `PersistEntry`)
  together with the builder's extension types: 034's `CommandSpec`, `SpecKind` (`Local` included)
  and `GameBuilder::command`, and 062's `ActivityKind` and `GameBuilder::activity_kind`; broker
  subject names (`011_TRANSPORT_BROKER` rule 6). A breaking change needs a plan update that names
  the migration for operators or plugin authors, a `CHANGELOG.md` line, and, for the plugin
  contract, a `PLUGIN_API` bump.
- **Unstable:** everything else re-exported under `world`, `player`, `feature`, `servers`,
  `transport`, `data`, `proto`, `ecs` and `resources`. It may change in any commit.

`src/open-shen/CHANGELOG.md` exists from the facade's first commit, in the Keep a Changelog
layout, with an `Unreleased` section at the top. Every change to a kept-stable item adds one line
there in the same commit; a plugin contract line names the `PLUGIN_API` it applies to, as
`(plugin API 2)`. Plugin authors read it to see why their plugin's `api` no longer matches. The
first entries, under plugin API 1, name the contract items above, `CommandSpec`, `SpecKind`,
`GameBuilder::command` and `ActivityKind` among them; a change to any of them is an entry.

## Persistence

None.

## Events and intents

None.

## Packets

None.

## Data

None directly; the game's and multi's `load_config` read `[resources]` for `016_RESOURCES_READER`.

## Tests

Unit tests in `open-shen-bootstrap`:

- `env.rs`: `env_key_maps_double_underscores_to_nested_lowercase_keys`,
  `env_value_parses_as_a_toml_value_or_falls_back_to_a_string`,
  `a_quoted_env_value_stays_a_string_even_when_it_looks_numeric`,
  `env_override_replaces_a_value_from_the_file`,
  `env_override_creates_missing_intermediate_tables`,
  `env_override_through_a_non_table_value_is_a_not_a_table_error`,
  `env_var_with_an_empty_segment_is_rejected`,
  `open_shen_config_with_one_underscore_is_not_an_override`,
  `env_overrides_apply_in_name_order`, `env_var_with_a_dot_inside_a_segment_is_rejected`,
  `env_vars_differing_only_in_case_are_a_duplicate_key_error`.
- `doc.rs`: `a_missing_default_config_file_loads_as_an_empty_document`,
  `a_missing_explicit_config_file_is_a_read_error`,
  `a_section_error_names_the_dotted_path_and_the_bad_key`,
  `section_or_default_deserialises_an_absent_section_from_defaults`,
  `an_unknown_key_in_a_deny_unknown_fields_section_is_rejected`,
  `a_document_built_from_parts_records_an_inline_source`,
  `a_section_error_hides_a_value_set_from_the_environment`,
  `an_override_in_another_section_leaves_the_error_text_alone`,
  `set_replaces_a_value_and_creates_missing_tables`, `set_through_a_value_is_a_section_error`,
  `remove_deletes_a_value_and_ignores_a_missing_one`, `remove_through_a_value_is_a_section_error`.
- `metrics.rs`: `an_absent_metrics_section_is_enabled_on_the_default_port`,
  `metric_labels_name_the_process_region_and_server_id`.
- `tests/metrics_disabled.rs`, its own test binary since it sets the process recorder:
  `disabled_metrics_install_no_recorder`.
- `common.rs`: `a_regional_kind_without_a_region_is_a_config_error`,
  `a_global_kind_gets_the_global_scope_whatever_the_region`, `server_id_zero_is_rejected`,
  `a_server_region_named_global_is_rejected`, `absent_common_sections_take_their_defaults`,
  `a_missing_broker_section_is_a_config_error`,
  `logging_defaults_to_one_line_text_and_pretty_is_its_own_format`.
- `http.rs` (paused time): `a_background_failure_before_shutdown_stops_serving_with_its_error`,
  `background_tasks_are_joined_after_shutdown`,
  `a_background_failure_after_shutdown_still_joins_the_other_tasks`,
  `handlers_see_the_peer_address`.
- `args.rs`: `args_accept_config_and_health_and_reject_anything_else`.
- `health.rs`: `a_ping_succeeds_only_while_the_server_answers_it`,
  `a_global_kind_has_no_ping_to_answer`.
- `entry.rs`: `ok_before_shutdown_is_classified_as_failed`,
  `ok_after_shutdown_is_classified_as_clean`, `an_error_is_classified_as_failed`,
  `a_standalone_server_rejects_the_in_process_broker_as_bad_config`,
  `a_shutdown_while_the_broker_connects_exits_clean_without_running`,
  `a_worker_stuck_in_a_poll_does_not_hold_the_runtime_s_stop`.

Unit tests in `open-shen` (`stages.rs` on paused time):

- `stages_stop_in_descending_order_whatever_the_spawn_order` (start order is `plan_servers`'s)
- `a_server_that_fails_triggers_the_ordered_shutdown_of_the_rest`
- `a_stage_that_overruns_its_timeout_is_aborted_and_teardown_continues`
- `a_stage_before_world_is_cut_short_to_leave_world_its_reserve`
- `stages_share_one_budget_so_later_stages_get_what_is_left`
- `without_a_world_stage_the_edge_gets_the_whole_budget`
- `a_server_that_returns_before_shutdown_is_reported_as_failed`
- `plan_servers_starts_only_servers_whose_section_is_present`
- `all_in_one_forces_the_in_process_broker_and_the_mem_tunnel` (`advertise` dropped too)
- `forcing_the_broker_keeps_its_tunables_and_drops_the_hub`
- `dispatch_takes_sdks_listener_when_both_run`
- `dbgate_without_a_database_gets_its_regions_sqlite_file`
- `sdk_without_a_database_gets_the_accounts_file`
- `sdk_without_a_pack_path_gets_the_resources_pack`
- `a_sqlite_file_url_names_its_folder_and_nothing_else_does` (`sqlite:` and `sqlite://`,
  percent-decoding, the in-memory forms)
- `a_file_naming_no_startable_server_is_bad_config`, `a_zero_shutdown_timeout_is_bad_config`,
  `a_shutdown_timeout_within_the_games_save_drain_is_bad_config`
- Start order on paused time with fake servers on one `InProcessBus`:
  `stages_start_in_order_each_once_the_last_answers_its_ping`,
  `a_server_silent_past_the_deadline_stops_the_start`,
  `a_game_still_loading_past_the_wait_lets_the_edge_stage_start`,
  `only_the_world_stage_keeps_starting_past_a_silent_ping`,
  `a_server_that_ends_while_its_stage_starts_stops_the_start_at_once`,
  `a_shutdown_during_the_start_starts_no_later_stage`,
  `a_global_server_counts_as_ready_without_a_ping`, `unanswered_start_pings_record_no_metrics`
- `edge.rs`: `before_shutdown_the_first_failure_ends_the_rest_at_once`,
  `after_shutdown_every_task_is_joined_and_the_first_failure_wins`
- `every_server_library_is_a_feature_in_all_servers` (each `src/open-shen-<kind>` with a library
  is a feature listing its `dep:` and is in `all-servers`)
- `facade_features_match_the_game_crate_features` (reads both `Cargo.toml` files with
  `include_str!` and compares the `world-*`, `player-*`, `feature-*` names; vacuous until the
  first logic crate, since both sides list none)
- `every_script_binding_crate_has_a_feature_needing_world_group_and_its_provider` (reads the
  facade's `Cargo.toml` and the workspace members: one `script-<provider>` feature per
  `open-shen-script-<provider>` crate, each listing `world-group` and `<provider>`, all in
  `all-scripts`; vacuous until the first such crate)
- `changelog_names_the_current_plugin_api` (reads `CHANGELOG.md` with `include_str!`; fails when
  `PLUGIN_API` moved without a line naming the new number)
- `the_example_config_loads_with_every_servers_load_config`

Unit tests in `open-shen-game` (`builder.rs`, with test plugins):

- `the_stock_builder_registers_every_compiled_plugin`
- `a_left_out_plugin_is_absent_from_the_registry`
- `leaving_out_a_plugin_another_depends_on_is_a_build_error`
- `leaving_out_a_core_plugin_is_a_build_error`
- `game_seam_is_registered_after_every_added_plugin`
- `a_duplicate_command_name_is_a_build_error`
- `a_second_handler_for_one_offline_op_kind_is_a_build_error`
- `a_custom_command_without_a_target_is_a_build_error`
- `an_activity_kind_registered_twice_is_a_build_error` (feature-activity)
- `stock_plugins_put_each_script_binding_after_its_provider_and_the_script_core`

Logging output and signal handling get no unit tests (`testing.md`). In-game checks live in
`docs/CATALOGUE.md` (14.20 and 14.21) under the feature each proves:

- The all-in-one with no Docker: PLT-224.
- A cold-cache login and a single Ctrl-C: PLT-225.
- An environment override (`TICK_HZ`): PLT-218.
- The game's `/metrics` while logged in: PLT-221.
- A custom game binary from `GameBuilder::stock().without(...)`: PLT-227.

## References

- Starlight: `Source/Starlight/Program.cs` (one host, config file plus `SL__` environment
  variables, one `Add<Server>` per server), `Source/Starlight/Config.cs` (combined config with a
  section per server), `Source/Starlight.SDK/SdkService.cs` and `DispatchService.cs` (a server
  reading only its own section).
- Grasscutter: `src/main/java/emu/grasscutter/Grasscutter.java` (run modes for one process or
  split dispatch and game), `src/main/java/emu/grasscutter/config/ConfigContainer.java` (single
  config file with sections and version migration).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `framework/gamecore/src/core_class/app_base.cpp` (signal popping and `notifyToStopServer`:
  a signal starts an orderly stop), `dispatch/src/main.cpp` (per-binary entry that only builds
  its app), `framework/gamecore/src/utils/monitor_report.cpp` (`MonitorReport::addValue`,
  `accumMonitorValue`, `workThread`: process-wide labelled values reported periodically).

## Tasks

- [x] Create `crates/open-shen-bootstrap` with `Cargo.toml` and an empty `lib.rs`, add it and the
  workspace dependencies above in sorted position; create its `INDEX.md`.
- [x] `env.rs`: write the overlay tests with a `todo!()` body, watch them fail, implement.
- [x] `doc.rs` and `common.rs`: tests, then `ConfigDoc`, `ConfigError`, `CommonConfig`.
- [x] `args.rs`, `entry.rs::classify`: tests, then implementation.
- [x] `metrics.rs`: config tests, then `install_metrics`, checked against the 0.18.3 docs.
- [x] `logging.rs`, `shutdown.rs`, `health.rs`, `entry.rs::main`.
- [x] `http.rs` behind feature `http`: `HttpService`, `serve_http`.
- [x] `serve_http` with connect info, `handlers_see_the_peer_address` first.
- [x] Convert every existing `src/open-shen-*/src/main.rs` to the three-line form as each server
  lib gains `load_config` and `run` (each server plan's own task; this one lands the helper). Built:
  every server `main.rs` calls `open_shen_bootstrap::main`; `src/open-shen-game/src/main.rs` first
  routes the 058 and 061 report subcommands.
- [x] `src/open-shen-game/src/builder.rs`: builder tests with test plugins, then `GameBuilder`
  (with `activity_kind`), `stock_plugins`, `BuildError`; mirror the logic and script features in
  the game crate's `Cargo.toml`. Built: `src/open-shen-game/src/builder.rs`.
  - [x] `activity_kind`, `BuildError::DuplicateActivityKind` and the `feature-activity` mirror,
    with `an_activity_kind_registered_twice_is_a_build_error`.
- [x] `src/open-shen/Cargo.toml` features and `src/lib.rs` re-exports, with
  `facade_features_match_the_game_crate_features` and
  `every_script_binding_crate_has_a_feature_needing_world_group_and_its_provider` written first.
- [x] `src/open-shen/CHANGELOG.md` with its `Unreleased` section and the first lines, "plugin
  API 1" naming the contract items, `CommandSpec`, `SpecKind`, `GameBuilder::command` and
  `ActivityKind`; `changelog_names_the_current_plugin_api`; add the file to
  `src/open-shen/INDEX.md`.
- [x] A `docs/wiki/` page on configuration: file resolution, the environment overlay and its
  quoting rule, `[metrics]`; add it to the wiki's `INDEX.md`.
- [x] `all_in_one/stages.rs`: runner tests on paused time, then `StageRunner`.
- [x] `all_in_one/mod.rs`, `src/bin/open-shen.rs`, `resources/open-shen.example.toml` (and its
  entry in `resources/INDEX.md`), with `the_example_config_loads_with_every_servers_load_config`.

## Open questions

- Answered (human): `038_COMPOSE_DEPLOY`'s servers get `stop_grace_period: 100s`. A lone server
  ignores `[server] shutdown_timeout_ms`, so 038's `stop_grace_period_exceeds_the_shutdown_bounds`
  compares it against 031's 60 s `[game.login_save] save_drain_timeout_ms` and the all-in-one's
  90 s stage limit. Written into 038, whose open question 1 asked whether step 7's per-stage limit
  becomes one total budget, since an overrunning `Edge` leaves `World` about 10 s. Answered
  (human): one total budget, with `World`'s save drain kept out of the stages above it (step 7).
- Answered (human answer 2026-11-26): one 5 s ping wait for every stage, `World` included, and
  "Block connections until loads, but server process itself can continue." A game silent past
  the wait lets the next stage start, and logins are refused until it has loaded (rule 5).

## Progress

- [11-16-2026] (07:58:30) Bootstrap slice landed without `open-shen-transport` (011, 012), which
  is still an empty crate. Built: `ConfigDoc`, `ConfigSource`, `ConfigError`, the environment
  overlay, `LoggingConfig`, `LogFormat`, `CryptoConfig`, `MetricsConfig`, `parse_args`, `Exit`,
  `classify`, `init_logging`, `ShutdownSignal`, `serve_http`. Waiting on 011 and 012:
  `ServerSection` (`Region`), `CommonConfig` (`BrokerConfig`, `Identity`), `install_metrics` and
  `MetricsError` (their labels come from `ServerSection`), `health::probe`, `entry::main`, and the
  `common.rs` and `disabled_metrics_install_no_recorder` tests. `ConfigDoc::from_parts` records no
  source (`source()` is `None`) and names its parse errors `<inline>`. The workspace has no
  `open-shen-bootstrap` path entry yet; its first consumer adds it.
- [11-16-2026] (08:11:34) Review fixes: an empty `RUST_LOG` falls back to `[logging] level` and a
  non-Unicode one is a `LoggingError::Filter`; overrides sort by their lowercased key; a section
  path through a non-table value is `ConfigError::Section`; the `--config`, `OPEN_SHEN_CONFIG`,
  default order has a test; `ConfigDoc::source` and `overridden` are crate-private. The workspace
  now lists `anyhow`, `metrics-exporter-prometheus` and the `open-shen-bootstrap` path entry.
- [11-16-2026] (12:54:40) The human's answers to the six undecided details are applied:
  `ConfigSource::Inline` for `from_parts`; `ConfigError::SectionFromEnv` hides a section error's
  text when the environment set a key in it; `EnvError::DuplicateKey` and `DotInSegment`;
  `serve_http` stops on a background failure; `LogFormat::Text` (one line) is the default and
  `pretty` is the multi-line formatter. With 011 and 012 on main: `ServerSection`,
  `CommonConfig`, `install_metrics`, `MetricsError` and `entry::main`, smoke-run once as a node
  hosting a Unix hub (`/metrics` answered with the three labels, SIGINT exited 0). Waiting on
  `server::PING` and `serve_ping` (another branch): `health::probe`, so `--health` exits 1 for
  now and the logging, shutdown, health and `main` task stays open.
- [11-16-2026] (13:09:30) Review fixes: `serve_http` aborts the other background tasks only for a
  failure before `shutdown` and joins them for one after it; `install_metrics` runs before the
  node's own hub; a standalone server with `broker.kind = "in_process"` exits 2; the
  `disabled_metrics_install_no_recorder` test moved to its own binary so its global recorder
  leaks into no other test. The hub token, the `text` name and the `--health` placeholder are now
  open questions.
- [11-16-2026] (13:17:54) Cross-plan review: `[server] shutdown_timeout_ms` is documented as read
  only by the all-in-one, and its 30 s default against 031's 60 s save drain is an open question.
- [11-16-2026] (13:33:29) The human's answers to the four open questions are applied:
  `[server] shutdown_timeout_ms` defaults to 90 s, `text` stays the one-line format's name,
  `--health` exits 2 until the probe exists, and the node's own hub serves on a child of the
  process shutdown token, so `ShutdownSignal::install` moved before the hub. Smoke-run as a node
  hosting a Unix hub: SIGINT stopped the hub, removed its socket and exited 0; the node's own
  broker lost the hub while `run` drained. `health::probe` still waits on `server::PING`.
- [11-16-2026] (13:48:46) Review fixes: `Broker::connect` is raced against the shutdown token,
  since the handler now runs before it and a signal while connecting waited out
  `connect_timeout_ms` and exited 1. The Ctrl-C in-game check no longer names the old 30 s, and
  038's grace period against the 90 s default is an open question.
- [11-16-2026] (14:36:40) Cross-branch critique: the node's hub stopping on the process token is
  the human's answer and stays; step 8 now records that the node must stop last on a single-host
  hub. `--health` keeps exit 2 (human); Docker counts it as unhealthy like 1. 038's stale 30 s
  and its grace period are flagged in 038's own progress, since this plan does not own it.
- [11-17-2026] (17:05:00) From 023's branch, on the human's answer to 025's open question 2:
  `serve_http` now serves with connect info, so a `ConnectInfo<SocketAddr>` handler (sdk's
  registration) no longer answers 500; `handlers_see_the_peer_address` was seen failing first.
  The all-in-one rule now names which `/healthz` it serves (dispatch's). Gate passed.
- [11-17-2026] (20:19:39) 021 agent: `PLUGIN_API` stays 1 (human); the first plugin API 1
  entries describe 021's contract as it stands at the facade's first commit, `LoadCx::link` with
  its `LinkSlot`, the restore restart, `SaveCx::unresolved` and `changed_on_entities` included.
- [11-17-2026] (21:33:46) From 025's fix round: the bootstrap layout gains `client_ip.rs` and
  `limiter.rs` and the `http` feature pulls `ipnet`; `pack_path` joins the sdk key lists (024);
  rule 1 starts `serve_ping` in regional servers only, sdk and dispatch serving `/healthz`.
- [11-17-2026] (22:07:49) Post-merge cleanup: the grace period question is answered (human): 038's
  servers stop with `stop_grace_period: 100s`, above the 90 s `[server] shutdown_timeout_ms`
  default. 031's `[game.login_save] shutdown_timeout_ms` is renamed `save_drain_timeout_ms`
  (human), so only `[server]` keeps the old name.
- [11-17-2026] (22:21:47) Post-merge cleanup, from review, correcting the 22:07:49 note: the 100 s
  grace is checked against the key each process honours (the game's 60 s save drain, the
  all-in-one's 90 s per stage), and the open question on a total shutdown budget is 038's.
- [11-18-2026] (02:33:19) M1 facade slice. Built: `ConfigDoc::set`; `health::ping` and the
  `--health` probe (exit 0 or 1, the 2 s bound covering the connect; smoke-run against a node on
  a TCP hub: its own id answered, another id got no responders); `log_config` exported; the
  facade's re-exports and features for the crates that exist (`full` is `all-servers`, `sqlite`
  and `postgres`; no `nats` until transport has one, no `all-logic` or `all-scripts` until a
  logic crate exists, no `multi` or `admin` until they have a library); `CHANGELOG.md` at plugin
  API 1 with 020's and 021's contract as it stands; `StageRunner`; the all-in-one and
  `resources/open-shen.example.toml`. Not built: `GameBuilder` (the game crate's own task, and
  `CommandSpec`, `ActivityKind` and the core plugins do not exist yet), so the all-in-one builds
  the game's registry the way its `main.rs` does, and the changelog gains the builder's lines
  with it; the configuration wiki page; the stdin console (034). The all-in-one ignores `[sdk]`
  (sdk has no `start` or `run` yet) and `[multi]` with a warning, and dispatch serves on its own
  `http.listen` until the merge with sdk's router exists. Node and gate do not call
  `serve_ping` yet (rule 1), so the all-in-one stops at the node stage with exit 1 and their
  `--health` exits 1; with one `serve_ping` line added to each locally, the all-in-one started
  every stage, served `/metrics` and dispatch's `/healthz`, and a SIGINT stopped `Edge` to
  `Registry` and exited 0. Gate passed.
- [11-18-2026] (03:10:07) Review fixes after merging main. Built: sdk in the all-in-one's `Edge`
  stage through `open_shen_sdk::start`, dispatch's router merged onto its listener
  (`edge.rs`), sdk's default `sqlite://data/accounts.db`; `ConfigDoc::remove`; the forced broker
  keeps its tunables and drops only `[broker.hub]` and `[broker.nats]`; `game.tunnel.advertise`
  is dropped with the forced `mem` listen; SQLite folders read as sqlx reads the URL; a file
  naming no server and `shutdown_timeout_ms = 0` exit 2; the start watches the servers and runs
  its pings under a no-op recorder; `--health` closes its broker outside the 2 s bound. Node and
  gate now serve their ping first thing in `run`, dbgate once its store opens and game once its
  pack, tunnel listener and presence are up (rule 1); node's
  `a_running_node_answers_its_own_ping` was seen failing first. Smoke-run with the example config
  and the 7.2 pack: every stage started (the game's ping came after its 2.4 s pack load in a debug
  build), `/healthz` and `/query_region_list` answered on sdk's listener, `/metrics` held no
  failed ping, SIGINT stopped `Edge` to `Registry` and exited 0, an empty file exited 2. Not
  changed: the facade's `sqlite` and `postgres` features cannot turn a backend off while dbgate
  or sdk is built, since both enable both on `open-shen-data`; the example lists no
  `[sdk.geoip]`, `[sdk.announcements]`, `[multi]`, `[multi.gcg]` or `[admin]`, since sdk refuses
  unknown keys and multi and admin have no loader yet; 001's crate table still names only
  `transport` under the bootstrap's dependencies, `open-shen-common` is missing there. The 5 s
  readiness wait now covers the game's pack load, which a slow disk or a larger pack could pass.
- [11-18-2026] (04:20:00) From 038's M1 branch, assumed, awaiting confirmation: the all-in-one
  waits 60 s for the `World` stage's ping instead of 5 s, since the game answers only once its
  pack is loaded; every other stage keeps 5 s (rule 5).
  `the_world_stage_waits_a_minute_for_the_games_ping` and
  `a_game_silent_for_a_minute_stops_the_start` were seen failing against the 5 s wait first.
- [11-18-2026] (13:11:45) From `feat/game-seam-login`: `all_in_one::stock_game` calls
  `open_shen_game::stock_registry()`, and the `game` feature pulls `open-shen-world-scene` and
  `open-shen-player-core` as optional dependencies, as the feature list above says.
- [11-18-2026] (14:15:54) From 024's build: the merge in `all_in_one::edge` needed no change, as
  `open_shen_sdk::start` now returns every client route with its own 404 fallback and dispatch's
  router has none; `edge.rs` gained the end-to-end login test (shield login, granter login,
  region list and cur region over TCP with `auto_create` on).
- [11-18-2026] (17:06:24) Human answer to 038's open question 1 built: `[server]
  shutdown_timeout_ms` is one budget for every stage, counted from the first cancel; a stage above
  `World` gets what is left less the game's `save_drain_timeout_ms` (`ShutdownBudget { total,
  world_reserve }`, zero without a game), so `Edge` cannot eat `World`'s drain. Once the budget is
  spent the stages left are aborted.
  `a_stage_that_overruns_its_timeout_is_aborted_and_teardown_continues` now has a `World` stage,
  since without one an overrunning `Edge` spends the whole budget. Tests added as listed, plus
  `the_shutdown_budget_keeps_the_games_save_drain_for_world`. In-game check recorded unticked in
  `src/open-shen/INDEX.md`; none run.
- [11-18-2026] (17:24:49) Review fix: `world_reserve` is the game's `save_drain_timeout_ms` plus
  `WORLD_STOP_MARGIN` (10 s), since the game's drain deadline starts after its worlds stop and
  `presence.stop` runs after it, all inside `World`'s share;
  `the_shutdown_budget_keeps_the_games_save_drain_for_world` expects 55 s for a 45 s drain. The
  all-in-one in-game check now reads 20 s after `Edge`.
- [11-18-2026] (17:43:05) 038's budget check taken as recommended (assumed, the human deferred
  it): `configure` refuses a `[server] shutdown_timeout_ms` at or below `World`'s reserve when a
  game is planned, as `ConfigError::Invalid` naming the reserve, written into step 7. Test added:
  `a_shutdown_timeout_within_the_games_save_drain_is_bad_config`.
- [11-18-2026] (17:57:26) Review fix: the budget check changes a kept-stable key, so
  `CHANGELOG.md` gets its line under Unreleased and step 7 names the operator's migration.
- [11-18-2026] (18:20:37) From 031 (human: "Build it: shared config home."): the game reads
  `[[dispatch.hotfix]]` from the shared file, absent as none, through `open-shen-transport`'s
  `HotfixConfig`; the config file section and the example layout say so. Test added in the
  game's `config.rs`: `the_game_reads_the_dispatch_hotfix_entries_of_the_shared_file`.
- [11-18-2026] (19:37:54) From 029's branch: dbgate's `load_config` reads `[broker]
  heartbeat_interval_ms` for its node presence and refuses 0, as sdk's does; its `run` returns
  `DbgateError::Superseded` when a newer dbgate takes its id. New metric
  `open_shen_dbgate_login_block_pages` (histogram).
- [11-18-2026] (19:30:21) From 025's branch: `docs/wiki/CONFIGURATION.md` covers file resolution
  (`--config`, `OPEN_SHEN_CONFIG`, then `./open-shen.toml`, only the default allowed missing as an
  empty document), the `OPEN_SHEN__SECTION__KEY` overlay and its rules, the TOML value quoting
  rule (`OPEN_SHEN__SERVER__REGION='"123"'`) and `[metrics]` (`enabled`, `listen` default
  `0.0.0.0:9464`, `OPEN_SHEN__METRICS__LISTEN` per process). `docs/wiki/` has no `INDEX.md`, so
  the page is listed on the `wiki/` entry of `docs/INDEX.md`.
- [11-18-2026] (19:55:30) `src/open-shen-game/src/builder.rs` built: `GameBuilder` (`new`,
  `stock`, `add`, `without`, `command`, `offline_op`, `build`), `stock_plugins` (world-group,
  world-gadget, script), `CORE` and `BuildError` (`CoreOmitted`, `OmittedButRequired`,
  `Command`, `DuplicateOfflineOp`, `Registry`), following steps 1 to 7 and 9; `stock_registry` is
  gone, the game binary and the all-in-one run `GameBuilder::stock().build()`, and the facade
  re-exports `BuildError`, `GameBuilder` and `stock_plugins`. Core first changes the stock order
  to world-scene, player-core, world-group, world-gadget, script, game-login, game-seam; every
  game test passes, and the seam's order test now names that order. `GameServer::new` takes the
  registry, the `CommandRegistry` (reached through `GameServer::commands` until 034's console)
  and the offline op table; `GameError::Build` wraps `BuildError`. Builder tests: the eight
  listed above other than the `activity_kind` and script binding order tests, the seven without
  offline ops seen failing on `todo!()` first, plus
  `the_stock_builder_handles_grants_and_audit_verdicts`. Not built: `activity_kind` and
  `DuplicateActivityKind` (062), `ProcessResources` (062, 059), the script binding order test
  (no `open-shen-script-<provider>` crate exists). The feature mirror is vacuous: neither
  `Cargo.toml` has a logic or script feature, and making world-group, world-gadget and script
  optional needs `#[cfg]` gates in the game's preset and pack load. `add` carries
  `#[allow(clippy::should_implement_trait)]`, the plan's name.
- [11-19-2026] (01:42:12) From 044: `[game.ability] max_instanced_modifier_id` now defaults to 2000
  (official `modifier_id_error_num`, `4294967295` lifts it); the `[game.ability]` line of the
  TOML sample above is stale.
- [11-19-2026] (03:36:58) From 045: `[game.ability]` gains `use_server_override_map = false`
  (official `is_use_server_override_map`): evals and the ability sync read the server override
  map first only when it is on.
- [11-19-2026] (11:34:29) Human decision on `feat/script-world-ability`: world-ability's
  bindings keep their own crate (abilities are not necessarily scripts), so `all-scripts` and the
  feature block gain `script-world-ability`, which needs `world-group` and `world-ability`.
- [11-19-2026] (11:47:33) Keep-crate follow-up: the core `open-shen-script` no longer lists
  world-ability; its skill lock and server global value calls are bound in
  `open-shen-script-world-ability` (human).
- [11-19-2026] (16:40:18) From 012: `init_logging` puts `async_nats=warn` ahead of `RUST_LOG` or
  `config.level`, since async-nats logs every event at `info`, one line per dropped message; a
  directive naming `async_nats` overrides it, and a filter already at `warn` or quieter gets no cap.
- [11-19-2026] (22:37:11) Human request from the in-game session: the all-in-one starts multi in the
  `Services` stage, after dbgate and before the game, from `open_shen_multi::load_config` (its
  `[multi]` and `[broker]`; `[resources]` waits on 036's `Area::Item` task) and
  `open_shen_multi::run`, its ping gating `World` within the 5 s wait. The example file gains
  `[multi]` with every service, as the compose file has it, so
  `the_example_config_loads_with_every_servers_load_config` covers multi's loader;
  `plan_servers_starts_only_servers_whose_section_is_present` now expects multi in `Services` and
  was seen failing first. Not built: admin in the all-in-one (its tokens and TLS rule need their own
  example section and decision, 035). In-game check recorded unticked in `src/open-shen/INDEX.md`.
- [11-19-2026] (22:59:00) Review fixes for multi in the all-in-one: a `[multi]` listing no
  `services` is now bad config, exit 2, before anything starts (`load_multi`, test
  `a_multi_section_listing_no_service_is_bad_config`, seen failing first), and `CHANGELOG.md`
  records multi in the `Services` stage and that exit.
- [11-19-2026] (23:05:43) Known gap: a `[multi]` whose `serve` omits partition 0 while listing only
  region-wide services passes the config check, then multi's `run` ends with `NoServices` (exit 1,
  not 2).
- [11-20-2026] (00:47:02) Human answer applied: the `[game.ability]` lines of the TOML sample show
  the modifier cap `max_instanced_modifier_id = 2000` (official default, on), replacing the stale
  commented line noted at 01:42:12, and 045's `use_server_override_map = false`.
- [11-20-2026] (01:03:16) From 036's answer batch: multi's `load_config` now reads `[resources]` (a file
  without it fails to load) and its `run` loads `Area::Item`; the compose files mount the pack in
  multi. `a_multi_section_listing_no_service_is_bad_config` gains a `[resources]` section.
- [11-20-2026] (02:21:49) `http.rs`'s two connecting tests could hang: each freed a port-0 probe,
  then retried `connect` forever while `serve_http` rebound it, and a parallel process taking the
  port first left them waiting. `serve_http` now binds, then hands the listener to a private
  `serve_listener`, which the tests call with a listener they keep bound, so they connect once.
  No behaviour change. The workspace's other free-port tests (the all-in-one's edge test, the sdk's
  `start` tests, the admin service tests) bound their retries, so a lost port fails them instead.
- [11-21-2026] (02:13:37) The Cargo features block lists `mysql` and `mongodb`, which `full` now
  includes (014's review fix).
- [11-21-2026] (03:58:52) `script-world-dungeon` joins `all-scripts` with its optional
  `open-shen-script-world-dungeon` dependency (053's binding crate).
- [11-21-2026] (08:42:22) On `feat/feature-activity`: `GameBuilder::activity_kind` collects kinds into 062's
  `ActivityKinds` in step 8, `BuildError::DuplicateActivityKind` refuses a type given twice, and
  `GameServer` hands the map to the world preset. The `feature-activity` feature is mirrored in
  the game and facade `Cargo.toml`s (in `all-logic`) with `open_shen::feature::activity`, and the
  CHANGELOG names `ActivityKind`, so its task is ticked. The builder task stays open for the
  script binding order test.
- [11-21-2026] (10:51:39) `script-world-play` and `script-feature-exploration` join `all-scripts`
  with their optional binding crate dependencies (053).
- [11-21-2026] (12:48:20) Admin in the all-in-one, as the orchestrator decided: `[admin]` plans
  admin in the `Services` stage from `open_shen_admin::load_config` and `run` on the in-process
  broker, its ping gating `World` like multi's. Admin's `load_config` now refuses a non-loopback
  `listen` without `[admin.tls]`, so that is exit 2 before anything starts (035). The example
  file gains a commented `[admin]` on loopback with one `ops` token read through `token_env`
  from `OPEN_SHEN_ADMIN_TOKEN`, the CLI's own variable. With every kind startable, the
  "is ignored" warning in `plan_servers` is gone. Tests added, seen failing first:
  `plan_servers_starts_admin_in_services_only_when_its_section_is_present`,
  `a_non_loopback_admin_listen_without_tls_is_bad_config` and
  `the_example_admin_section_loads_once_uncommented`;
  `a_file_naming_no_startable_server_is_bad_config` no longer uses `[admin]`. In-game check
  recorded unticked in `src/open-shen/INDEX.md`.
- [11-21-2026] (14:33:52) `load_admin` runs `TokenAuth::from_config` at config load, so tokens
  admin's `run` would refuse are exit 2 before `Registry` starts, not exit 1 after it. Test added,
  seen failing first: `admin_tokens_that_its_run_would_refuse_are_bad_config`; the example test
  swaps `token_env` for a literal so it never reads the process environment.
- [11-21-2026] (23:07:51) `script-feature-activity` joins `all-scripts` with its optional binding crate
  dependency, needing `world-group` and `feature-activity` (053).
- [11-21-2026] (23:16:38) `script-feature-widget` joins `all-scripts` (053's widget binding crate).
- [11-22-2026] (11:04:43) Task boxes synced with main: the three-line `main.rs` conversion (every
  server under `src/open-shen-*/src/main.rs`) and `src/open-shen-game/src/builder.rs` ticked. Left
  open: the in-game checks are recorded in `src/open-shen/INDEX.md` but only the `/metrics` one is
  ticked; the full gate was not run for this sync. Docs only.
- [11-26-2026] (04:19:31) `init_logging` returns a `LogGuard` and writes through a lossy
  non-blocking writer (030's Progress, ACC-42); the Logging section and step 4 above say so.
- [11-26-2026] (19:01:22) Human answer 2026-11-26 to the `World` ping question applied: every stage waits 5 s
  for its pings, and a game still silent then lets the next stage start with a `warn!`
  (`on_silence`, rule 5) instead of stopping the start. Logins stay refused until the game has
  loaded through the existing path: the game announces to node only after its pack, node answers
  `NO_GAME_SERVER`, gate answers `FAIL`, as official 3.4 gate does with no game server.
  `WORLD_READY_TIMEOUT` and its two tests are gone; both new tests were seen failing on a
  `todo!()` first. One new in-game check, unticked.
- [11-28-2026] (09:32:35) Coverage sweep of the 8 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`). No GAP, so no code changed.
  - STALE, the 6 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-218, PLT-221, PLT-224, PLT-225 and PLT-227, where their state lives (PLT-221's
    is ticked there, the rest open; none was run in this task). The list now names the catalogue
    features.
  - STALE, removed: "Record the in-game checks in `docs/CATALOGUE.md` and run them" and "Full
    gate": the checks are recorded under those features, where running them is tracked, and
    every change merged to main runs the gate.
- [12-09-2026] (10:18:56) on `refactor/game-remove-old-parsers` (plan 088): `CommandSpec`,
  `SpecKind` and `GameBuilder::command` are removed from the builder and its kept-stable extension
  types; a plugin registers its commands through `Registrar::command` and its other permission nodes
  through `Registrar::permission`. `PLUGIN_API` stays 1, as nothing was released: every change sits
  under `[Unreleased]` in `CHANGELOG.md`. The plugin contract now also depends on `WorldCommand` and
  `WorldExec`, and on `open-shen-commands`' `CommandDef`, `Args`, `Reply` and `Failure`, which count
  as contract types.
