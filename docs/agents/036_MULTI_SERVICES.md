# Human - Multi Services

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"make a best judgement call"

"Blob per player. Support SQLite, Postgres, MySQL, MongoDB. The other databases can be later. At the
very least SQLite and Postgres. Make sure that it supports all kinds of databases in the future
(unless NoSQL comes with too many problems)."

"Pure logic, outbox + events"

"Multi-region by design"

---

# Agent - Multi Services

## Scope

Builds `src/open-shen-multi` (library plus thin `main.rs`): the service framework (one binary,
services selected by config, each a module with its own broker subjects, the player-keyed ones
partitioned by uid over several processes) and these services: mail, social (friends, requests,
blacklist, briefs of offline players, private chat across game servers), offline operations, the
region calendar (activity schedules from the pack and from operators, gacha banner windows and
battle pass seasons from operators only, each entry with conditions and a payload its owning crate
reads) and global activity state, and the home
blueprint share-code index (075). It also adds the `multi_blob` table to `open-shen-data`, the
uid-partition addressing in `open-shen-transport`, the game-side glue that calls these services,
and the service's `/metrics`.

Left to other plans: co-op directory, matching and card game hosting, which are services in the
same binary (`037_MULTI_MATCH_MP`); the card duel engine (`076_GCG_ENGINE`); client packets,
player-side caches and their handlers (`065_FEATURE_MAIL`, `066_FEATURE_SOCIAL`,
`062_FEATURE_ACTIVITY`); applying offline ops in the game (`015_SAVE_FORMAT`,
`031_GAME_LOGIN_SAVE`); dbgate's request handling (`029_DBGATE`); admin's gRPC surface for
mail, ops and schedules (`035_ADMIN`); chat commands to the built-in contact (`034_GAME_COMMANDS`).

Human decisions this plan follows, in the ledger's words: multi emulates the official
multiserver (mail, social, match, mp, offline messages and operations, global activity, card game)
next to a new node binary; shared state is the agent's best judgement (no Redis); persistence is a
blob per player behind dbgate, SQLite and Postgres first; logic crates never see the broker; every
regional server is named in config and its subjects carry the region; config is a TOML file with
environment overrides, runtime and operator settings live in the database.

UGC and custom dungeon storage (the official `ActivityService` content) is not here;
`073_FEATURE_UGC` adds a service module if it needs one. Home blueprints are only a share-code
index of layouts 075 publishes (below).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Rpc`, `Topic`, `InstanceTopic`, `Route`, `Delivery`,
  `QueueGroup`, `Context`, `Request`, `Responder`, `FailStatus`, `BrokerError`, `ServiceKind`,
  `Scope`, the catalogue in `catalogue.rs`, whose multi rows this plan gives their partitioned
  form (011's catalogue note points here: multi is never a plain queue group over in-memory
  state).
- `012_TRANSPORT_BACKENDS`: `BrokerConfig`.
- `028_NODE`: `Presence::start(broker, region, endpoints, commands, load, heartbeat_interval)`
  (multi passes its own region, the broker's, and an empty `commands` list; only game servers
  report commands), `Endpoint`, `LoadReport`,
  `Load`, `ServerState`, `LocatePlayersReq`, `LocatePlayersRsp`, `PlayerLocation`,
  `PlayerPresence`, `PlayerStatusNotify`, the server list callers read the partition count from.
  Node stores the `services` and `partitions` endpoints verbatim.
- `022_SERVER_FACADE` (030 for the metrics): the bootstrap crate's `/metrics` endpoint and its
  metric registry.
- `010_INTERNAL_MESSAGES`: schema placement, naming, evolution rules, the lock file test over
  every internal package, the shared internal package (`open-shen-common`: `ItemCount` and the
  other common shapes, imported as `import "open_shen/common.proto";` and written fully qualified,
  `open_shen.common.ItemCount`),
  `GamePayload` with its stable command id (008), valid between builds of different protocol
  revisions.
- `014_DATA_STORAGE`: `Store`, `DataVersion`, `SaveOutcome`, `DataError`, migration rules.
- `015_SAVE_FORMAT`: `OfflineOp` (transport `offline_op.proto`), `OfflineOpKind` (`SendMail` 4
  among them), `OfflineOpSeq`, `OfflineOpCursor`, the offline op flow, its runner `run` and the
  dead-letter list with its replay (`request_id = replay_request` on `offline_op.add`). Assumed
  addition: `OpOutcome::Handoff`, a third outcome on which `run` stops before the op as it stops
  at a rejection, so the caller can forward it and resume (the `SendMail` path below).
- `030_GAME_RUNTIME`: `WorldHandle::run`, `RuntimeEnv`, `WorldCx`.
- `020_ECS_CORE`: `Intent`, `Registrar::on_intent`, `PlayerIndex`, `HandlerCtx`.
- `022_SERVER_FACADE`: config loading; `pub async fn run(config, broker, shutdown)` entry shape.
- `003_TYPES`: `Uid`, `ItemId`, `UnixMillis`, `Retcode`.
- `017_RESOURCES_TABLES`: `Area::Item`, whose `ConstValues` carry `CONST_VALUE_MAIL_MAX_NUM`;
  `Area::Dungeon`, whose `DungeonRow.dungeon_type` gives 037's match sizes; the
  `Server/ActivitySchedule` overlay rows (062), the only source of pack calendar entries.
- `075_FEATURE_HOME`: `BlueprintCall::{Publish, Lookup, Delete}`, `LookupPurpose`,
  `on_blueprint_reply`, the layout as `HomeSceneArrangementInfo` bytes.
- `029_DBGATE`: subjects `R.dbgate.offline_op.append` (`AppendOfflineOpReq { uid, kind, payload,
  request_id }` to `{ retcode, seq, result: AppendResult }`, `APPEND_RESULT_DUPLICATE` returning
  the original seq for a reused `request_id`, also after its op was trimmed, `NO_SUCH_PLAYER`
  when the uid has no `player_uid` row), `SaveResult`, `R.dbgate.offline_op.list`
  (`ListOfflineOpsReq { uid, after_seq, limit }`), `R.dbgate.offline_op.trim`;
  `R.dbgate.player.exists` (`UidReq` to `PlayerExistsRsp { retcode, exists }`, the uid's
  `player_uid` row), called by multi alone. 029 hosts the
  `R.dbgate.multi.*` handlers whose messages this plan defines.
- `031_GAME_LOGIN_SAVE` (not written; assumed): `PlayerLocator::world_of(Uid) ->
  Option<WorldHandle>`; the player's creation time (`player_uid.created_at`, 014) on the loaded
  player, which the mail glue sends with every mailbox call;
  `offline::apply_through(&mut World, Uid, OfflineOpSeq,
  Option<(OfflineOpSeq, OfflineOp)>) -> Result<(), OfflineApplyError>`, which applies every op up
  to `seq` in order, fetching missing ones from dbgate first.
- Feature plans: `feature_mail::MailboxCache`, `feature_social::SocialCache`;
  `feature_activity::{ActivityCalendar, RawActivityEntry, apply_calendar}` (062),
  `feature_gacha::{RawBannerEntry, apply_banner_windows}` and `BannerOverridesBin` (063,
  `open_shen.feature_gacha` in its `proto/store.proto`),
  `feature_shop::{RawSeasonEntry, apply_battle_pass_windows}` (064). Each owner gives its
  calendar kind's `ref_id`, conditions and payload their meaning.

## Design

### Why multi asks dbgate instead of opening a database (agent)

001 says only dbgate and sdk open a database, and this plan keeps it:

- One owner of pools, migrations and backups per region; multi needs no `[multi.database]`.
- dbgate already implements `data_version` compare-and-set (014), which is exactly what multi's
  write-through needs, and already validates payload sizes.
- Multi keeps live state in memory and loads a record only on a cache miss, so dbgate sees one
  read per player per cache lifetime and one write per mutation.
- A document store later maps one `multi_blob` row to one document with no join.

The cost is one broker hop per write. Mail, friends and chat write at human speed, so it is
accepted.

### Crate layout

```
src/open-shen-multi/
  Cargo.toml        deps: transport, common, proto, resources, gcg-engine, and open-shen-data
                    with default-features = false (row types only; multi opens no database)
  build.rs          InternalBuild over proto/
  proto/store.proto MailboxBin, GlobalMailBin, SocialBin, BriefBin, ChatBin, CalendarBin
  src/main.rs       bootstrap::main(ServiceKind::Multi, load_config, run) (022)
  src/lib.rs        run, MultiConfig, MultiError
  src/config.rs     MultiConfig and per-service sections, validation
  src/service.rs    MultiService, per-partition single-instance guard, spawn and join
  src/partition.rs  the served-partition list and the count check (the map is transport's)
  src/blobs.rs      BlobStore: typed client for R.dbgate.multi.*
  src/slots.rs      Slots<T>: per-key cache, load on miss, per-key lock, idle eviction
  src/push.rs       Pusher: locate through node, publish to the player's game
  src/offline.rs    append helper, offline service handlers
  src/mail/         mailbox.rs (pure), global.rs (pure), service.rs (broker), retry.rs (claims)
  src/social/       record.rs, brief.rs, chat.rs (pure), service.rs (broker)
  src/activity/     calendar.rs (pure), service.rs (broker)
  src/metrics.rs    the service's counters and gauges
  src/blueprint/    index.rs (pure: share codes), service.rs (broker)
  src/mp.rs, src/matching/, src/gcg/                                  (037)
```

Pure modules hold the rules and take `now: UnixMillis`; `service.rs` modules only translate
messages, take locks and await I/O. Unit tests target the pure modules.

Every wall time multi reads, mail stamps and expiry, social ask and chat times, the blueprint
publish time, the match confirm deadlines (037) and the duel room epoch (074), comes from one
011 `ClockOffset` that `run` follows from sdk's `clock/<region>` setting (`follow_clock`, the
same follower the game uses, 030), so what multi stamps reads on the client's server clock as the
game's own times do. Official 3.4 reads the same offset file in every server process
(`AppBase::init`).

### Services and startup

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiService { Mail, Social, Offline, Activity, Blueprint, Mp, Match, Gcg }

impl MultiService {
    pub const ALL: [Self; 8] = [Self::Mail, Self::Social, Self::Offline, Self::Activity,
                                Self::Blueprint, Self::Mp, Self::Match, Self::Gcg];
    pub const fn label(self) -> &'static str;   // "mail", ..., "gcg"; also the subject word
}

pub async fn run(config: MultiConfig, broker: Broker, shutdown: CancellationToken)
    -> Result<(), MultiError>;
```

`run`:

1. Validate config; an empty `services` list is `MultiError::NoServices` (the official binary
   logs "no service in multiserver" and keeps running; failing is clearer) (agent). So is a list
   left empty once step 5 skips its region-wide services (agent).
2. Read the region's partition count from node's server list: a multi already registered with
   a different `partitions` count is `MultiError::PartitionCountMismatch`, so the count stays one
   region-wide value. The entry with this process's own server id is skipped: node may still
   list its previous incarnation from before a stop-the-region count change (agent).
3. For each enabled service and each partition this process serves, request
   `R.multi.{part}.<label>.alive` (`ServiceAliveReq` to `ServiceAliveRsp { int32 retcode = 1; }`,
   in `multi.proto`) with a 1 s timeout. A reply, a failed reply included, means another
   process serves that partition: `MultiError::AnotherInstance(service, part)`. Only
   `NoResponders` or `Timeout` continues. This is node's guard (028) per service and partition
   (agent). Since 095 phase 9 the guard runs only where partitions are static (the in-process and
   hub brokers); on NATS, leases decide ownership (step 5).
4. Start `Presence` (028) with `Endpoint { name: "services", address: "mail,social,..." }` and
   `Endpoint { name: "partitions", address: "<count>:<served list>" }` (`"2:0,1"`, written by
   `PartitionMap::endpoint`), and an empty `commands`
   list; node stores both endpoints verbatim. No schema hash is
   registered: `GamePayload` carries 008's stable command ids, so multi and game servers built
   from different protocol revisions interoperate and roll independently.
5. Spawn each service's task set per served partition into one `JoinSet`; each serves its
   partition's subjects with `Delivery::Queue(QueueGroup::service(ServiceKind::Multi))` plus its
   `alive` subject. The region-wide services (activity, blueprint and 037's mp) run only where
   partition 0 is served; a process that lists one without serving partition 0 logs a `warn!` and
   skips it (agent). Match is leased per match id since 095 phase 10. The `alive` subjects are
   served before `Presence` starts, so node lists the process only once a second multi's guard
   would see it.
   Since 095 phase 9 (`src/lease.rs`): on the in-process and hub brokers every partition (or the
   `serve` pin) is won before `Presence` starts; on NATS one `Leases::shared` runner per process
   holds every service's leases over `<region>_multi_leases` and `<region>_multi_state`, a
   partition served from `Won` and dropped (subjects aborted, caches forgotten) on `Lost`, and a
   non-empty `serve` is `MultiError::PinnedOnLeases`. A blob write passes `Owned::check` (the
   partition held here), and dbgate stores it only one version past the stored record, so a
   stalled former owner's save is `Stale`; deletes carry the version they expect.
   Since 095 phase 10, the replicated services (activity, blueprint, mp;
   `MultiService::is_replicated`) are served on partition 0 by every multi at once with
   `Tenure::LOCAL`, never leased, and match runs on every partition like mail, its pools placed by
   match id. On the in-process and hub brokers nothing changes: a replicated service runs where
   partition 0 is served and the twin guard still refuses a second multi there.
6. Wait for `shutdown` or the first task error; cancel the rest; `Presence::stop`. A service
   task that ends on its own (its subscription closed) is `MultiError::ServiceStopped`, so node
   never lists a process a second multi's guard can no longer see (agent).

One instance per service per partition: every service keeps state in memory, and 011 notes a
queue group of two would split it (on NATS, enforced by lease since 095 phase 9). Partitions spread the load of the player-keyed services
(mail, social, offline, and 037's duel rooms) over processes; services may also be split across
processes by config (mail and social in one, gcg in another). Since 095 phase 10 the match pools
are partitioned too, by match id (`target_id % partitions`, the game routing every match call of a
unit by its match state's target, else the target of its last start), and the calendar, blueprint
index and co-op directory are copies on every multi: blueprints keep no state, the calendar is a
cache dropped on `activity.changed`, and the co-op directory hears `mp.status.update` and
`mp.status.remove` as a fanout. A directory copy started while node lists another multi running mp
answers list and get only after 65 s (one game refresh), or once node lists no other copy.
A moved match pool starts empty; the game's 10 s `match.unit.sync` gets `MATCH_NOT_IN_MATCH` and
stops the match with `SYSTEM_ERROR`, so the player can queue again. Persisting the pools was not
built: a pool holds timers, confirms and pending pushes that a reload would have to replay.

```rust
#[derive(Debug, thiserror::Error)]
pub enum MultiError {
    #[error("no services enabled in [multi]")]
    NoServices,
    #[error("another multi already serves {0:?} partition {1:?} in this region")]
    AnotherInstance(MultiService, Partition),
    #[error("region runs {region} partitions, this multi is configured for {configured}")]
    PartitionCountMismatch { region: u16, configured: u16 },
    #[error("node answered the server list with retcode {0}")]
    ServerList(i32),
    #[error("another multi registered with this id")]
    Superseded,                         // node's PresenceEvent::Superseded, as in dbgate
    #[error("{0:?} partition {1:?} stopped answering its alive subject")]
    ServiceStopped(MultiService, Partition),
    #[error("service task: {0}")]
    Task(#[from] tokio::task::JoinError),
    #[error("config: {0}")]
    Config(String),                     // added by the first slice that needs it
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("resources: {0}")]
    Resources(#[from] open_shen_resources::LoadError),
    #[error("resources: {0}")]
    Limits(#[from] MissingConst),       // a const slot a cap needs is missing or 0
}
```

Concurrency inside a service (agent): `Service::next` hands each request to a task spawned into
that service's own `JoinSet`, which the service drains on shutdown, bounded by a `Semaphore` of
`max_inflight` (256); over the bound the request is answered
`FailStatus::Unavailable`. Ordering per player comes from the slot lock, not from the loop.

### Partitions (`open_shen_transport::multi`)

The addressing lives in `open-shen-transport` (`src/multi.rs`), so every caller of multi uses one
rule: the game glue, 035's `AdminRouter` (which sends `offline_op.add` and `mail.send` to the
owning partition and region-wide requests to partition 0) and multi itself.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize)]
#[serde(transparent)]
pub struct Partition(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartitionMap { count: NonZeroU16 }
impl PartitionMap {
    pub const REGION: Partition = Partition(0);      // region-wide services
    pub fn new(count: NonZeroU16) -> Self;
    /// Reads the count from a multi's `partitions` endpoint ("<count>:<served list>").
    pub fn from_servers(servers: &[ServerInfo]) -> Option<Self>;
    pub fn count(self) -> u16;
    pub fn of_uid(self, uid: Uid) -> Partition;      // uid % count
    pub fn of_key(self, key: u32) -> Partition;      // key % count: duel ids (037)
    /// The `partitions` endpoint a multi serving `served` registers.
    pub fn endpoint(self, served: &[Partition]) -> Endpoint;
}
```

A caller turns the chosen partition into a route with 011's `PartitionRpc::to(scope, part.0)` or
`PartitionTopic::to(scope, part.0)` (or `Broker::route_part` and `Broker::topic_part`), the form
every multi row of the catalogue takes. 011's grammar renders the partition token as `p<n>`:
`R.multi.{part}.mail.send` for partition 0 is `dev.multi.p0.mail.send`. A bare digit token is a
server id (0 is invalid there), so it never collides with a multi's own `R.multi.{id}.server.ping`.

- `[multi] partitions` (default 1) is the region's count; `[multi] serve` lists the partitions
  this process serves (default every one). Callers never configure it: the game glue, admin and
  other multis read the count with `PartitionMap::from_servers` over node's server list (the
  game glue asks the list per call, see Game side; admin and other multis keep a refreshed copy),
  and address `R.multi.{part}...` (the `p<n>` token) with `of_uid` of the record's owner.
- Region-wide requests (global mail send and revoke, the calendar and activity data, blueprints,
  037's mp and match) go to `PartitionMap::REGION`. Admin's global mail and activity schedule
  calls take that partition in the caller's region, or in the region named by `Rpc::to`.
- A second partition is a second multi process: every multi of the region sets the same
  `partitions`, and each lists its own `serve`. The Compose `multi-2` block (038) is the first
  block with the next server id and these two keys:

```toml
[multi]               # multi (server id 1)       # multi-2 (server id 2)
partitions = 2        # partitions = 2
serve = [0]           # serve = [1]
```

  As environment overrides (022): `OPEN_SHEN__MULTI__PARTITIONS: "2"` on both,
  `OPEN_SHEN__MULTI__SERVE: "[0]"` and `"[1]"`. Partition 0 holds the region-wide services, so
  the process serving it keeps `activity`, `blueprint`, `mp` and `match` in its `services`.
- Changing the count moves records between partitions; it is a stop-the-region operation (every
  multi stopped, the count changed, all started), because a slot cache must never be live in two
  processes (agent). Records need no migration: the store is keyed by owner, not by partition.
- Records keyed by one uid (mailbox, social record, brief) live in that uid's partition. A chat
  conversation lives in the partition of its lower uid, as its `multi_blob` row is owned by it.
  Region-wide records (global mail, calendar, activity data, blueprints) are served by
  partition 0, and every mail partition reads the global mail list (below).

### Durable records: `multi_blob`

New migration `0003_multi_blob.sql` in `open-shen-data`, both backends, following 014's rules
(single-row conditional writes, integer columns, raw bytes):

```sql
CREATE TABLE multi_blob (
    kind         INTEGER NOT NULL,   -- BlobKind
    owner        INTEGER NOT NULL,   -- uid, or 0 for region-wide records
    key          INTEGER NOT NULL,   -- 0 unless the kind has several records per owner
    data_version INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (kind, owner, key)
);
```

```rust
// open-shen-data rows.rs
pub struct MultiBlobKey { pub kind: u16, pub owner: u32, pub key: u32 }
pub struct MultiBlobRecord {
    pub key: MultiBlobKey,
    pub data_version: DataVersion,
    pub blob: Vec<u8>,
}

impl Store {
    pub async fn load_multi_blob(&self, key: MultiBlobKey)
        -> Result<Option<MultiBlobRecord>, DataError>;
    /// Records of `(kind, owner)` with a key in `keys` (empty: every key), ascending by key.
    pub async fn load_multi_blobs(&self, kind: u16, owner: u32, keys: &[u32])
        -> Result<Vec<MultiBlobRecord>, DataError>;
    pub async fn save_multi_blob(&self, record: &MultiBlobRecord, now: UnixMillis)
        -> Result<SaveOutcome, DataError>;        // only stored + 1; an identical resend is Written
    pub async fn delete_multi_blob(&self, key: MultiBlobKey, version: DataVersion)
        -> Result<bool, DataError>;               // only at the stored version
}
```

`kind` is a raw integer in the data crate, interpreted only by multi:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum BlobKind {
    Mailbox = 1,       // owner uid
    GlobalMail = 2,    // owner 0, key GlobalMailId
    Social = 3,        // owner uid
    Brief = 4,         // owner uid
    Chat = 5,          // owner min(uid), key max(uid)
    Calendar = 6,      // owner 0
    ActivityData = 7,  // owner activity id, key schedule id
    Blueprint = 8,     // owner 0, key the share code's number
    GcgRoom = 9,       // owner the partition, key the duel id (037)
}
```

dbgate subjects (handlers in 029, messages here, in
`crates/open-shen-transport/proto/dbgate.proto`):

```proto
message MultiBlob { uint32 kind = 1; uint32 owner = 2; uint32 key = 3;
                    uint32 data_version = 4; bytes blob = 5; }
// keys empty = every key of the owner
message LoadMultiBlobsReq { uint32 kind = 1; uint32 owner = 2; repeated uint32 keys = 3; }
message LoadMultiBlobsRsp { int32 retcode = 1; repeated MultiBlob blobs = 2; }
message SaveMultiBlobReq { MultiBlob blob = 1; }
message SaveMultiBlobRsp {
  int32 retcode = 1; SaveResult result = 2; uint32 stored_data_version = 3;
}
message DeleteMultiBlobReq { uint32 kind = 1; uint32 owner = 2; uint32 key = 3; uint32 data_version = 4; }
message DeleteMultiBlobRsp { int32 retcode = 1; bool deleted = 2; }
```

```
R.dbgate.multi.load    rpc  Q  multi -> dbgate  LoadMultiBlobsReq   036
R.dbgate.multi.save    rpc  Q  multi -> dbgate  SaveMultiBlobReq    036
R.dbgate.multi.delete  rpc  Q  multi -> dbgate  DeleteMultiBlobReq  036
R.dbgate.multi.create  rpc  Q  multi -> dbgate  SaveMultiBlobReq    095
```

A blob over 1 MiB is refused by multi before sending (agent; a mailbox at the 1000-mail cap is
about 300 KiB). Payloads are `store.proto` messages, golden-tested in multi; `BlueprintBin`,
which transport's reply also names, is common's and golden-tested there.

```rust
// blobs.rs
pub struct BlobStore { broker: Broker }
pub struct Versioned<T> { pub value: T, pub version: DataVersion }  // 0 = never stored

impl BlobStore {
    pub async fn load<M: Message + Default>(&self, kind: BlobKind, owner: u32, key: u32)
        -> Result<Versioned<M>, StoreError>;       // absent row = default value, version 0
    pub async fn load_all<M: Message + Default>(&self, kind: BlobKind, owner: u32)
        -> Result<Vec<(u32, Versioned<M>)>, StoreError>;
    /// Writes `version + 1` and bumps `versioned.version` on success.
    pub async fn save<M: Message>(&self, kind: BlobKind, owner: u32, key: u32,
        versioned: &mut Versioned<M>) -> Result<(), StoreError>;
    pub async fn delete(&self, kind: BlobKind, owner: u32, key: u32, version: DataVersion)
        -> Result<(), StoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("{kind:?}/{owner}/{key} is stale; stored version {stored}")]
    Stale { kind: BlobKind, owner: u32, key: u32, stored: u32 },
    #[error("{kind:?}/{owner}/{key} is {size} bytes, over 1 MiB")]
    TooLarge { kind: BlobKind, owner: u32, key: u32, size: usize },
    #[error("decode {kind:?}/{owner}/{key}: {source}")]
    Decode { kind: BlobKind, owner: u32, key: u32, source: DecodeError },
    /// The record is at `u32::MAX`; refused before sending, never wrapped (agent).
    #[error("{kind:?}/{owner}/{key} is at the last data version")]
    VersionExhausted { kind: BlobKind, owner: u32, key: u32 },
    /// A retcode other than `SUCC`, or a save result other than written or stale.
    #[error("{kind:?}/{owner}/{key}: dbgate answered retcode {retcode}, save result {result}")]
    Refused { kind: BlobKind, owner: u32, key: u32, retcode: i32, result: i32 },
}
```

`Stale` means a second writer exists, which the per-partition single-instance rule forbids: log
`error!`, evict the slot, answer `FailStatus::Internal`. Since 095 phase 9 it is also how a
stalled former owner is refused, and what a save after a lost reply meets when the lost one landed.

### Slots: the in-memory cache

```rust
pub struct Slots<K, T> {
    map: std::sync::Mutex<HashMap<K, Arc<tokio::sync::Mutex<Slot<T>>>>>,
    idle: Duration,                 // config cache_idle_ms, default 10 min
    service: MultiService,          // labels the slot metrics (agent)
}
pub struct Slot<T> { pub state: Option<Versioned<T>>, pub touched: Instant }

impl<K: Copy + Eq + Hash + Ord, T> Slots<K, T> {
    /// Locks the slot for `key`, loading it with `load` when empty; the guard is held across
    /// the write-back, which is the one place this crate holds a lock across an await.
    pub async fn lock<F, Fut>(&self, key: K, load: F)
        -> Result<OwnedMutexGuard<Slot<T>>, StoreError>
    where F: FnOnce() -> Fut, Fut: Future<Output = Result<Versioned<T>, StoreError>>;
    /// Locks two keys in ascending order so two players editing each other never deadlock;
    /// `a == b` panics, callers refuse a self-target first. Guards come back as `(a, b)`.
    pub async fn lock_pair<F, Fut>(&self, a: K, b: K, load: F)
        -> Result<(OwnedMutexGuard<Slot<T>>, OwnedMutexGuard<Slot<T>>), StoreError>
    where F: Fn(K) -> Fut, Fut: Future<Output = Result<Versioned<T>, StoreError>>;
    /// Drops unlocked slots untouched for `idle`; run every 60 s.
    pub fn sweep(&self, now: Instant) -> usize;
}
```

Write-through rule: mutate a clone of the value, `save` it, and only on success replace the
slot's value and reply. A failed save leaves memory equal to the database and the caller gets an
error retcode. A failed load leaves the slot empty, so the next call retries.

### Pushing to a player

```rust
pub struct Pusher { broker: Broker, service: MultiService }   // service labels the push metrics

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pushed { Delivered(ServerId), Offline }

impl Pusher {
    /// One `R.node.player.locate` for all uids; SaveWait and Pending count as offline.
    pub async fn locate(&self, uids: &[Uid]) -> Result<HashMap<Uid, ServerId>, BrokerError>;
    pub async fn push<M: Message>(&self, topic: &InstanceTopic<M>, uid: Uid, message: &M)
        -> Result<Pushed, BrokerError>;
}
```

No locate cache (agent): pushes are rare, and a stale cache would misdeliver during a co-op
transfer. A push that lands on a game the player just left is dropped there; every game-side
cache re-fetches on `PlayerPhase::Spawned`, so nothing is lost, only delayed.

A `PLAYER_PRESENCE_PENDING` entry (028: node granted the login, the game has not committed it)
counts as offline, as it did when `locate` left such entries out: the game commits before it
loads, the load lists the offline op queue, and every game-side cache fetches on
`PlayerPhase::Spawned`, so a push it misses arrives with the login. Online state in
`social.brief.get` comes from the same call, so a pending player shows offline until it commits.

### Mail service

State: `Slots<Uid, Mailbox>` and an in-memory `Vec<GlobalMail>` loaded with `load_all` at start.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MailId(NonZeroU32);          // per mailbox, increasing, never reused
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GlobalMailId(NonZeroU32);

pub struct Mail {
    pub id: MailId,
    pub title: String, pub content: String, pub sender: String,
    pub config_id: u32,                    // MailExcelConfigData id, 0 = free text
    pub arguments: Vec<String>,
    pub items: Vec<MailItem>,
    pub sent_at: UnixMillis,
    pub expire_at: UnixMillis,
    pub importance: Importance,
    pub read: ReadState,
    pub attachment: Attachment,
    pub collect: CollectState,
    pub source: MailSource,
    pub item_limit: ItemLimitType,         // MailBody.item_limit_type, NONE for most mails
}
pub struct MailItem { pub item_id: ItemId, pub count: u32, pub level: u32, pub promote_level: u32 }
pub enum Importance { Normal, Starred }
pub enum ReadState { Unread, Read }
/// `Claiming` holds the offline op request id until dbgate confirmed the append.
pub enum Attachment { None, Unclaimed, Claiming(OfflineOpRequestId), Claimed }
pub enum CollectState { NotCollectible, Uncollected, Collected }  // values of MailCollectState
pub enum MailSource { Game, Admin, Global(GlobalMailId) }

pub struct Mailbox {
    next_id: u32,
    global_cursor: u32,
    applied_op_seq: u64,               // highest offline SendMail op inserted (065)
    mails: BTreeMap<MailId, Mail>,
}

pub struct MailCaps { pub normal: usize, pub collected: usize }  // CONST_VALUE_MAIL_MAX_NUM

impl Mailbox {
    /// Drops expired mails; returns their ids.
    pub fn expire(&mut self, now: UnixMillis) -> Vec<MailId>;
    /// Copies global mails newer than the cursor whose window holds `now` and whose filter
    /// admits `created` (the player's creation time); advances the cursor.
    pub fn deliver_global(&mut self, globals: &[GlobalMail], created: UnixMillis,
        now: UnixMillis, caps: &MailCaps) -> Vec<MailId>;
    pub fn insert(&mut self, mail: NewMail, now: UnixMillis, caps: &MailCaps)
        -> Result<MailId, MailError>;
    /// An offline `SendMail` op: inserts once per seq; a seq at or below `applied_op_seq` is
    /// `Ok(None)`, so a resend after a lost reply changes nothing.
    pub fn insert_from_op(&mut self, seq: u64, mail: NewMail, now: UnixMillis, caps: &MailCaps)
        -> Result<Option<MailId>, MailError>;
    pub fn update(&mut self, op: MailUpdate, ids: &[MailId]) -> Vec<MailId>;   // ids changed
    /// Marks unclaimed, unexpired mails `Claiming`, one claim (and one request id drawn from
    /// `next_request`) per item limit type, ascending; items merged by item id.
    pub fn claim(&mut self, ids: &[MailId], now: UnixMillis,
        next_request: impl FnMut() -> OfflineOpRequestId) -> Vec<Claim>;
    /// `Claiming` to `Claimed` once the append is confirmed.
    pub fn confirm(&mut self, request: OfflineOpRequestId);
    /// `Claiming` back to `Unclaimed` after a definite refusal.
    pub fn unclaim(&mut self, request: OfflineOpRequestId);
}

pub enum MailUpdate { MarkRead, Star, Unstar, Delete }
pub struct Claim { pub claimed: Vec<MailId>, pub items: Vec<MailItem>,
                   pub item_limit: ItemLimitType, pub request: OfflineOpRequestId }

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MailError {
    #[error("mailbox is full")]
    Full,
    #[error("mail carries {0} attachments, over its sender's cap")]   // 20 admin, 50 game
    TooManyItems(usize),
    #[error("mail title is {0} bytes, over 300")]       // official muip `sendMail` limits
    TitleTooLong(usize),
    #[error("mail content is {0} bytes, over 3000")]
    ContentTooLong(usize),
    #[error("mail sender is {0} bytes, over 60")]
    SenderTooLong(usize),
}
```

Rules (agent unless cited):

- Caps come from `CONST_VALUE_MAIL_MAX_NUM` (7.2 values 1000 normal, 1000 collected), counted
  separately for collectible mails, as the official `ensureSpaceForNewMail` does.
- Making room for a new mail removes, soonest `expire_at` first (ties by id), mails whose items
  are granted or which carry none, read, unread or starred alike, as the official
  `ensureSpaceForNewMail` does (it lists ids by expire time and removes only mails with no items
  or `is_attachment_got`). A mail with unclaimed or `Claiming` items and a collected mail are
  never removed. The mails to remove are all picked before any goes, as the official function
  collects its candidates before `delMailData`: when they cannot make enough room the insert is
  `MailError::Full` and removes nothing.
- A mailbox's encoded `MailboxBin` stays within 960 KiB (agent): an insert that would pass it
  makes room the same way or is `Full`, so later read and claim marks never push it over
  `BlobStore`'s 1 MiB.
- `expire_at` defaults to `sent_at` plus `expireDays` of the mail's `MailExcelConfigData` row, or
  `mail.default_expire_days` (30) for free text. Expiry removes mails even with unclaimed items.
- `Delete` removes any mail asked, as official `onDelMailReq` does, but a `Claiming` one (agent,
  so a refused append can still put it back); `mail.strict_delete` (off, stricter than official)
  also skips mails whose attachment is `Unclaimed` and starred mails. Skipped ids are absent from
  the reply.
- Claiming a collectible mail sets `Collected`, as `takeMailAttachment` does.
- A claim splits by the mails' item limit type, as `takeMailAttachment` checks and grants each
  mail under its own type: one `Claim`, request id and `GrantItems` op (its `item_limit_type`
  set) per type. `pending_claims` regroups by request id, so a claim left `Claiming` keeps its
  type. The cap checks are the game's (065 `check_claim`).
- A confirmed claim marks the mail read unless it is starred, as `takeMailAttachment` does. A
  claim that makes a mail `Collected` then leaves it unread with no expiry (`expire_time`
  `u32::MAX`), as `takeMailAttachment` does; built with collectible mails, in `confirm` after the
  read mark and in `claiming_a_mail_marks_it_read_unless_starred`.
- A `MailText` title over 300 bytes, content over 3000 or sender over 60 is refused with
  `MAIL_TITLE_LEN_EXCEED`, `MAIL_CONTENT_LEN_EXCEED` or `MAIL_SENDER_LEN_EXCEED`, the official
  muip `sendMail` limits. Over 20 attachments on an admin or global mail is
  `MAIL_ITEM_NUM_EXCEED`, as official `addRedisMailByMuip` answers 1303 past 20 (human answer);
  a game mail keeps the agent cap of 50, since official `addRedisMailByGame` checks none.
  `send_global` checks the admin cap; a stored global mail is reloaded under the old 50, so one
  sent before the cap dropped to 20 is still delivered. Template arguments have
  no official limit and only meet the byte budget above.

Send (`R.multi.mail.send`), from the game's `SendMail` and `SendOverflowMail` executors (065)
and from admin (035); `MailBody` mirrors 054's `OutgoingMail`:

```proto
// common.proto (package open_shen.common): MailAttachment, MailTemplate, MailText,
// MailImportance and MailBody
message MailAttachment {
  ItemCount item = 1;  // id and count
  uint32 level = 2; uint32 promote_level = 3;
}
// config_id: a MailExcelConfigData row
message MailTemplate { uint32 config_id = 1; repeated string arguments = 2; }
message MailText { string title = 1; string content = 2; string sender = 3; }
enum MailImportance { MAIL_IMPORTANCE_NONE = 0; MAIL_IMPORTANCE_NORMAL = 1;
                      MAIL_IMPORTANCE_STARRED = 2; }
message GlobalMailBin {          // store.proto
  uint32 id = 1; open_shen.common.MailBody mail = 2; uint64 begin_at_ms = 3;
  uint64 end_at_ms = 4;
  uint64 created_before_ms = 5;   // accounts created at or after it never receive the mail
}
message MailBody {
  oneof content { MailTemplate template = 1; MailText text = 2; }
  repeated MailAttachment items = 3;   // at most 20 from admin, 50 from a game
  uint32 expire_days = 4;              // 0: the template's expireDays or mail.default_expire_days
  MailImportance importance = 5;
  uint32 item_limit_type = 6;          // the ItemLimitType a claim counts against, 0 none (055)
}
// multi.proto (package open_shen.transport) from here on
message SendMailReq {
  uint32 to_uid = 1; open_shen.common.MailBody mail = 2;
  uint64 from_offline_op_seq = 3;      // 0: a plain send; else the 065 SendMail op it applies
}
// MAIL_FULL (MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH), PLAYER_NOT_EXIST, MAIL_ITEM_NUM_EXCEED,
// MAIL_*_LEN_EXCEED, or SUCC
message SendMailRsp { int32 retcode = 1; uint32 mail_id = 2; bool duplicate = 3; }
// partition 0; created_before_ms 0 is the send time (035 fills it in when the operator gives none)
message SendGlobalMailReq {
  open_shen.common.MailBody mail = 1; uint64 begin_at_ms = 2; uint64 end_at_ms = 3;
  uint64 created_before_ms = 4;
}
message SendGlobalMailRsp { int32 retcode = 1; uint32 id = 2; }
message RevokeGlobalMailReq { uint32 id = 1; }
message RevokeGlobalMailRsp { int32 retcode = 1; }
```

`GlobalMailBin` is in multi's `store.proto` (package `open_shen.multi`); the requests are in
`open-shen-transport`'s `multi.proto`, since game and admin send them. `MailBody` and its parts
are used by both packages' schemas, so 010 puts them in `open_shen/common.proto`; both files
import it, so multi depends on `open-shen-common`.

A send with `from_offline_op_seq` goes through `insert_from_op`; `duplicate` answers a seq
already inserted. This is how `OfflineOpKind::SendMail` (4) is applied: multi consumes queue rows
only through the recipient's game and never reads the `offline_op` table itself.

- The recipient's game runs 015's queue as for every kind. `SendMail` has no `OfflineOpHandler`
  (a handler is synchronous and cannot wait on multi); the runner's apply closure answers it
  `OpOutcome::Handoff`, so `run` stops before the row as it stops before a rejected one.
- The game glue sends `SendMailReq { to_uid, mail: op.send_mail.mail, from_offline_op_seq: seq }`
  to the recipient's partition (`of_uid`) and returns the world task; no transaction is held
  open while it waits.
- `SUCC` or `duplicate`: on the world task, `OfflineOpCursor` moves to `seq` and `run` is called
  again for the rest. `MAIL_FULL`, `MAIL_ITEM_NUM_EXCEED` or a `MAIL_*_LEN_EXCEED` (not
  `PLAYER_NOT_EXIST`, which holds like a broker failure): the row is parked with the retcode as its reason (015's park step, then the cursor moves). A broker failure: the cursor stays before the
  row and the run ends; 015's next push, login or 60 s world timer retries it, and later rows wait
  behind it.
- The body is 065's `SendMail { MailBody mail = 1; }` in `offline_op.proto`, field 4 of
  `OfflineOp`; `MailBody` is common's `open_shen.common.MailBody` above.

Claim flow (`R.multi.mail.claim`), the only path that grants items:

1. Lock the mailbox, `claim(ids, now, OfflineOpRequestId::random())`; nothing claimed replies
   `{ claimed: [] }`. A mail already `Claiming` keeps its earlier request id.
2. Save the mailbox with the mails `Claiming`. Failure: reply error, nothing granted.
3. `offline::append(uid, request, OfflineOp::grant_items { items, reason })` through dbgate,
   getting `seq`: one per item limit type and reason (the mails' `MailBody.reason_type`, read as
   `GrantReason`, `MAIL_ATTACHMENT` when 0 as official `takeMailAttachment`, or past `i32`). A broker `Timeout` retries the same append with the same
   `request` (agent: three tries, 1 s apart); a duplicate answers the original `seq`.
4. `APPENDED` or `DUPLICATE`: `confirm(request)` and save. A definite refusal (`NoSuchPlayer`,
   `QueueFull`, `TooLarge`): `unclaim(request)`, save, reply error. Still timing out after the
   retries: keep `Claiming`, reply error, and hand the mailbox to the retry task (below), so the
   items are granted exactly once whatever failed.
5. Reply `{ claimed, seq, op }`. No push: the caller applies the op from the reply.

The grant reaches the player through 015's offline op path, so it is exactly once: if the game
dies before saving, the op is still queued and applied at next login.

Stuck claims (`mail/retry.rs`): each mail partition keeps a set of uids whose mailbox holds a
`Claiming` mail, filled at step 4 and when a loaded mailbox has one (a crash mid-claim). A
background task, one per partition, walks the set every `mail.claim_retry_ms` (30 s, agent):
under the mailbox lock it re-sends the append of each `Claiming` request with its stored id, then
`confirm`s or `unclaim`s as in step 4 and saves; a mailbox whose revert save failed is retried
the same way. A uid leaves the set when its mailbox holds no `Claiming` mail. The player's next
claim still takes the same path, so a stuck claim settles whichever comes first; the task pushes
`NewMailNotify` with the settled mails so an online client's mailbox updates, and the grant
reaches the player through the offline op it appended.

Global mail follows the official rule. The 3.4 server stores no global mail: the operator
tool's `sendMail` (muipserver `RequestHandler::sendMail`, multiserver
`MailHandler::addRedisMailByMuip`) addresses one uid per call, with an `effective_time`, an
`expire_time` and a `ticket` that de-duplicates a resend, so a mail reaches the accounts that
existed when the operator sent it and none created later. Open Shen keeps one stored record
instead of a write per player and applies the same filter:

- `R.multi.{part}.mail.global.send` (admin, partition 0) stores `GlobalMail { id, mail,
  begin_at, end_at, created_before }` under `BlobKind::GlobalMail`; `created_before` defaults to
  the send time and admin may set it (035 exposes it as the command's filter). It then publishes
  `R.multi.mail.global.changed` (fan-out to every mail partition, which reloads the list) and
  `R.game.mail.global` (`GlobalMailNotify { id }`).
- A mailbox receives it on its next `list`, `update` or `claim` when the player was created
  before `created_before` and `now` is inside `begin_at..end_at`. The delivered copy expires at
  `end_at`, the official `expire_time`. The official `effective_time` is a lifetime, not a start
  (`expire_time = send_time + effective_time`, one of the two required); `begin_at` is an Open
  Shen addition, and the body's `expire_days` is not read for a global mail. The game sends the creation time with each mailbox call (`created_ms` on
  `GetMailsReq`, `ClaimMailsReq` and `UpdateMailsReq`, from 031); a send carries none and leaves
  global delivery to the next of those.
- `R.multi.{part}.mail.global.revoke` (partition 0) keeps the record as a tombstone
  (`GlobalMailBin.revoked`, body cleared) that no mailbox receives (agent), so its id is never
  handed out again. A mailbox drops every copy it holds on its next `list`, `update` or `claim`,
  read, claimed or not, as official muip's delete by ticket (`MAIL_DEL_OP_MUIP_BY_TICKET`,
  multiserver `delRedisMailByTicketByMuip`) deletes each copy sent under the ticket; a copy
  being claimed waits until its claim settles, then leaves on the player's next mailbox call. The
  revoke publishes `R.game.mail.global` as a send does, so each game refetches its mailboxes and
  tells an online client of the dropped copies in `MailChangeNotify.del_mail_id_list`, the
  official `notifyRedisMailChange`; an offline player's next login fetch no longer lists them
  (065). A copy an `update` or `claim` drops (the refetch was lost, or the copy was still being
  claimed) goes to the game in `NewMailNotify.dropped_ids`, since those replies answer only the
  ids they changed.
- Each process clears its global list on `mail.global.changed`, which a peer process's games may
  have refetched against first. A process that sees a peer's change (a sender id other than its
  own) publishes `R.game.mail.global` again once its list is cleared, so the last refetch of
  every game reads the new list; with one multi process, the only notice is the revoking or
  sending process's own (agent).
- Known gap: a player whose entity moves between worlds (a co-op enter or leave) while the
  revoke is announced gets a fresh cache in the new world, whose first fetch reports no drops. If
  the 7.2 client keeps its mail list across the move without asking for it again, it shows the
  revoked copy until a relog or its next mailbox action; not built, as the client's behaviour on
  the move is unverified.

Mail slice shapes and picks (agent, from slice B):

- One mail is `open_shen.common.MailBin`, in common because `store.proto` stores it and
  transport's replies and `NewMailNotify` carry it: `{ id, MailBody body, sent_at_ms,
  expire_at_ms, read, MailAttachmentState attachment, fixed64 claim_request, collect_state (the
  client's MailCollectState), MailSource source, global_id }`; the star is `body.importance`.
  `MailboxBin { last_id, global_cursor, repeated globals_above_cursor, applied_op_seq,
  repeated MailBin mails }` is multi's.
- `multi.proto`: `GetMailsReq { uid, created_ms }` to `{ retcode, mails }`;
  `UpdateMailsReq { uid, created_ms, MailUpdateOp op, mail_ids }` to `{ retcode, mail_ids,
  mails }` (the ids changed or deleted, and the changed mails as now stored);
  `ClaimMailsReq { uid, created_ms, mail_ids }` to `{ retcode, claimed, seq, op }` (the highest
  seq this claim settled and its op; `apply_through` fetches lower ones);
  `NewMailNotify { uid, mails, dropped_ids }`, `GlobalMailNotify { id }`,
  `GlobalMailChangedNotify { id }`.
- "`MAIL_FULL`" is `Retcode::MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH` (1318), what the official
  multiserver's `addRedisMailByGame` and `addRedisMailByMuip` answer when
  `ensureSpaceForNewMail` fails; the 7.2 retcodes have no `MAIL_FULL`.
  `PLAYER_NOT_EXIST` (7002) comes from dbgate's `player.exists`, official muip's `isUidExist`
  (`selectPlayerUidByUid`), so a player allocated a uid but not yet saved gets the mail, asked
  only when the mailbox
  was never stored and the send is not an offline op's (that op's append already found the uid's
  `player_uid` row); the game holds a relayed op on it rather than parking it.
- A `Claiming` mail is never removed by expiry or to make room, so a refused append can still
  put it back.
- Every mail is `NotCollectible` for now: the 7.2 `MailExcelConfigData` collectible flag is under
  an unrecovered field name. The cap is slot 0 of the pack's `CONST_VALUE_MAIL_MAX_NUM` (7.2:
  1000). Multi reads no template row: the game's `SendMail` executor fills a template mail's
  `expire_days` and star from its `MailExcelConfigData` row (065), so a body still without
  `expire_days` lives `mail.default_expire_days`.
- A global mail whose window has not opened stays pending: `global_cursor` only passes settled
  ids and `globals_above_cursor` holds the settled ones above it, so a newer mail delivered first
  never makes the older one skip. Global ids are `max(highest stored + 1, unix seconds at send)`,
  revoked tombstones included, so an id is never reused after a restart.
- The global list is loaded on first need and dropped on `mail.global.changed`, not loaded at
  start; a failed load answers `Unavailable` and the next call retries.
- A claim first resends the pending claims among its ids with their stored request ids, then
  claims the rest under a fresh one. A claim is put back only on a definite "not appended":
  `NO_SUCH_PLAYER`, `QUEUE_FULL`, an op over the broker's payload limit, or a `BadRequest` from
  dbgate. Anything else keeps it `Claiming` for the retry task.
- One mail service per process, shared by its partitions (slots are keyed by uid). Store
  failures answer `Unavailable` when dbgate was unreachable, `Internal` otherwise. A plain send
  and a global mail delivered or a revoked copy dropped during an update or claim push
  `NewMailNotify`; a list does not.
- In-flight requests are dropped on shutdown, not drained: a claim cut short stays `Claiming`
  in the store and the retry task settles it after the restart.
- Exactly once rests on dbgate deduplicating a request id after its op was applied and trimmed
  (agent pick, recorded in 029 too): 029's trim keeps each trimmed `(uid, request_id, seq)` in
  014's `offline_op_trimmed_request` (0010) until the player purge, so a claim resent by the
  retry task or after a restart answers `DUPLICATE` with the original seq. No multi-only fix is
  sound: multi cannot tell its own trimmed op from another op the game trimmed after it.
- A claim any of whose appends was refused or left unsettled fails, even when another append
  confirmed its mails, as official answers a claim one of whose checks fails (065). The game's
  lost-claim path then refetches the mailbox and lists the offline ops, so a confirmed grant
  still applies (agent; until 11-28 it answered `{ claimed, seq, op }` for what it confirmed).
- A grant the retry task settles is pushed as `OfflineOpNotify { uid, seq }` on
  `game::PUSH_OFFLINE_OP` (015 step 2), next to the `NewMailNotify`.
- A global send whose save reply was lost (a broker failure) still drops the cached list and
  publishes `mail.global.changed` and `GlobalMailNotify`, since the record may be stored. The
  official muip `ticket` that de-duplicates an operator's resend has no field in
  `SendGlobalMailReq` (035 defines none), so a resend after such a failure can store the mail
  twice; not built.
- Each mailbox call is refused with `BadRequest` when `of_uid(uid)` is not the partition it
  arrived on, so a caller with a stale partition count never makes a second writer.
- A global send whose copy would not fit an empty mailbox (a template argument past the byte
  budget) is answered `MAIL_FULL` and not stored, since every mailbox would keep it pending.
- Every `R.dbgate.*` call the fake dbgate serves refuses a caller kind outside dbgate's own list
  for that subject, as dbgate does.

### Social service

State: `Slots<Uid, SocialRecord>`, `Slots<Uid, PlayerBrief>`, `Slots<ChatKey, Conversation>`.

```rust
pub struct SocialRecord {
    pub friends: BTreeMap<Uid, Friendship>,
    pub asks_in: BTreeMap<Uid, UnixMillis>,      // who asked this player
    pub blacklist: BTreeSet<Uid>,
    pub chat_peers: BTreeSet<Uid>,               // conversations that exist
}
pub struct Friendship { pub since: UnixMillis, pub remark: String }

pub struct SocialLimits {
    pub max_friends: usize,       // CONST_VALUE_SOCIAL_CONFIG slot 0 (7.2: 200), or config
    pub max_asks: usize,          // slot 1 (50), or config social.max_asks
    pub max_blacklist: usize,     // slot 2 (50), or config; "unlimited" is usize::MAX
    pub friend_caps_at_ask: bool, // config social.friend_caps_at_ask, false
}

/// One record's part of a pair operation (slice C picks below).
pub enum Half { Ask, Asked { at: UnixMillis }, Accept { at: UnixMillis },
    Accepted { at: UnixMillis }, Reject, Delete, Deleted, Block, Blocked, ChatPeer }
pub enum Applied { Unchanged, Changed, Unfriended }
impl SocialRecord {
    pub fn apply(&mut self, other: Uid, half: Half, limits: &SocialLimits)
        -> Result<Applied, SocialError>;
    /// A resent half already in force answers as its applied first try did.
    pub fn apply_resent(&mut self, other: Uid, half: Half, limits: &SocialLimits)
        -> Result<Applied, SocialError>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SocialError {
    #[error("cannot target yourself")] SelfTarget,
    #[error("no such player")] NoSuchPlayer,
    #[error("already friends")] AlreadyFriends,
    #[error("target is in your blacklist")] TargetBlocked,
    #[error("you are in the target's blacklist")] BlockedByTarget,
    #[error("already asked that player")] AlreadyAsked,
    #[error("your friend list is full")] OwnListFull,
    #[error("target's friend list is full")] TargetListFull,
    #[error("target has too many pending requests")] TargetAsksFull,
    #[error("no request from that player")] NoRequest,
    #[error("not friends")] NotFriends,
    #[error("your blacklist is full")] BlacklistFull,
    #[error("already in your blacklist")] AlreadyBlocked,
}
```

`SocialError` maps to client retcodes in the reply (`Retcode` values from the base `retcode.proto`
chosen by 066). A player "exists" for social purposes once a brief is stored, which happens at
their first login (agent).

The official limits are data: `SocialHandler` reads them from `CONST_VALUE_SOCIAL_CONFIG` through
`getFriendLimitNum`, `getAskFriendLimitNum` and `getPlayerBlacklistNum`, whose bodies are not in
hk4e-sources. Human answer (2026-11-19): "200 is the in-game displayed friends limit. 200/50/50
seems appropriate. Blacklist may be unlimited potentially, but unsure. You might be able to make
it configurable." So the friend cap is slot 0, the ask cap slot 1 and the blacklist cap slot 2 of
the 7.2 row (`200, 50, 50, 30, 50, 10`), read by `limits.rs` from the pack at start; each of
`[multi.social] max_friends`, `max_asks` and `max_blacklist` replaces its slot when set (the slot
is then not read), and `max_blacklist = "unlimited"` lifts that cap. A slot needed and missing,
or 0, refuses the start (`MultiError::Limits`).

Friend operations lock both records in ascending uid order, the lower one saved last. The request is
served by the partition of the lower uid (the game addresses it there), which locks its record,
then applies the higher uid's half itself when it owns that uid too, or asks the higher uid's
partition with `R.multi.{part}.social.peer.apply` (`PeerEditReq`, resent on a timeout, slice C
picks below), which locks the other record. Locks are always taken low then high, so two players
acting on each other never deadlock, and the lower record is saved last as below.

- Ask (`social.friend.ask`): the asker's `Ask` half refuses a friend (`AlreadyFriends`) and a
  uid it blocks (`TargetBlocked`); the target's `Asked` half follows official 3.4's
  `onServerAskAddFriendReq`: the target blocking the asker is `BlockedByTarget`
  (`IN_TARGET_BLACKLIST`), then its ask cap `TargetAsksFull`, then a repeat ask `AlreadyAsked`
  (`ALREADY_SENT_ADD_REQUEST`); insert into `to.asks_in`; save `to`; push `FriendAsked { from:
  brief }` to `to`. Friend caps are checked at accept only, as official; `friend_caps_at_ask`
  (off by default) also refuses an ask on either side's cap.
- Deal (`social.friend.deal`, accept or reject): reject removes the ask, saves, pushes nothing.
  Accept is the accepter's `Accept` half (needs the ask, own cap `OwnListFull`) and the asker's
  `Accepted` half (its cap `TargetListFull`); both add the friendship and drop asks both ways,
  the lower uid's half checked on a copy, the higher one applied (locally or through
  `peer.apply`), then the lower one saved, so a refusal on either side writes nothing. Push
  `FriendAdded { brief }` to the asker.
- Delete (`social.friend.delete`): remove both sides; push `FriendRemoved { uid }` to the other.
- Block (`social.block.add`): a full blacklist is `BlacklistFull` (`PLAYER_BLACKLIST_FULL`), then a
  uid already in it `AlreadyBlocked` (`ALREADY_IN_BLACKLIST`), as official 3.4's
  `onServerAddBlacklistReq`; delete the friendship if any (with its push), drop asks both ways,
  add to the blacklist. `social.block.remove` only edits the caller.
- Remark (`social.friend.remark`): edits the caller's `Friendship.remark`.

Briefs: the game publishes `UpdatePlayerBriefNotify { uid, brief }` (topic, queue group multi) on
login, logout and every change to a field below. Multi saves it write-through under the brief
slot, and drops one whose `last_active_ms` is older than the stored brief's, so a publish that
raced a newer one cannot overwrite it (066's fix review). The notify also carries `show_avatars`,
each shown avatar's `ShowAvatarInfo` in base encoding (066), stored beside the brief as
`BriefBin.show_avatars` and never decoded here. Both fields are common's `ShowAvatarBlobs`
message, not a bare repeated field, so a publish from a game before them, or a row stored before
them, reads as absent: such a publish keeps the stored list, and such a row has none.
`social.brief.avatars` (`GetShowAvatarsReq { uid }`, the shown player's partition) answers them as
official `onServerGetFriendShowAvatarInfoReq`: `PLAYER_NOT_EXIST` without a stored brief,
`PLAYER_NOT_SHOW_AVATAR` when the brief's `SHOW_AVATAR_DETAILS` stat is 0, `FAIL` when the row
holds no list (official's answer when its show avatar read fails), else the stored list.
The brief's `home` is official `PlayerHomeBriefData` as far as a visit to an offline owner reads
it (033): the friend entry option, republished by the game on each option change. A publish
without it, from a game without the home feature, keeps the stored one; the judging game reads it
with `brief.peek`.

```proto
// stored as BriefBin; sent as PlayerBrief
message PlayerBrief {
  uint32 uid = 1; string nickname = 2; uint32 level = 3; uint32 world_level = 4;
  string signature = 5; uint32 name_card_id = 6;
  uint32 head_avatar_id = 7; uint32 head_costume_id = 8;
  repeated ShowAvatar show_avatars = 9; repeated uint32 show_name_cards = 10;
  uint32 birthday_month = 11; uint32 birthday_day = 12;
  uint64 last_active_ms = 13;
  MpSetting mp_setting = 14;          // enter freely, ask, refuse
  repeated BriefStat stats = 15;      // achievements, abyss and theater records, by kind
  bool mp_available = 16;             // co-op availability at publish (066)
  uint32 head_picture_id = 17;        // the worn profile picture (054)
  PlayerHomeBrief home = 20;          // absent from a game without the home feature (033)
}
message PlayerHomeBrief { uint32 enter_option = 1; }    // FriendEnterHomeOption
message ShowAvatar { uint32 avatar_id = 1; uint32 level = 2; uint32 costume_id = 3; }
message BriefStat { uint32 kind = 1; uint32 value = 2; }   // kinds enumerated by 066
```

`BriefStat` keeps multi's schema stable while 066 adds profile fields (agent); `SocialDetail`
fields beyond the named ones are filled from it by 066.

`social.brief.get` (`GetPlayerBriefsReq { viewer, uids }`, at most 100), served by the viewer's
partition: stored briefs (its own, and the others' through `R.multi.{part}.social.brief.peek`,
one request per partition holding some), one `locate` for online state, and for each uid the
viewer's relation (`friend`, `blocked`, remark). Unknown uids are omitted. This serves profiles
of offline players.

Private chat:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChatKey { low: Uid, high: Uid }              // ChatKey::new sorts the pair
pub struct ChatSeq(pub u32);
pub struct ChatMessage { pub seq: ChatSeq, pub from: Uid, pub at: UnixMillis, pub body: ChatBody }
pub enum ChatBody { Text(String), Icon(u32) }
pub struct Conversation {
    next_seq: u32,
    messages: VecDeque<ChatMessage>,     // ring of social.chat_history (100)
    read_low: ChatSeq, read_high: ChatSeq,   // last seq each side has read
}
impl Conversation {
    pub fn append(&mut self, from: Uid, body: ChatBody, now: UnixMillis, keep: usize) -> ChatSeq;
    pub fn page(&self, before: Option<ChatSeq>, count: usize) -> Vec<&ChatMessage>;
    pub fn mark_read(&mut self, reader: Uid, key: ChatKey);
    pub fn unread_for(&self, reader: Uid, key: ChatKey) -> u32;
}
```

`social.chat.send` (`SendPrivateChatReq { from, to, body }`), served by the partition of the
pair's lower uid: both must be friends and neither in the other's blacklist; a text is checked
with common's `check_chat_text`, the game's own check (066; official 3.4 checks only on the game,
the multiserver's `onServerPrivateChatReq` checks friendship alone), so the two agree. Append, save the conversation; on the
first message also add each to the other's `chat_peers` (two more writes, once per pair, the
higher uid's through `peer.apply`). Reply `{ seq, at }`; push `ChatReceived { message }` to `to`
if online. The sender's game echoes `PrivateChatNotify` to the sender itself (066). This is how
chat crosses game servers: sender's game, multi, recipient's game. Chat addressed to the built-in
command contact never leaves the game (034).

History follows the official rule (`RedisOpSocialData::appendPrivateChat`): each message is
pushed onto the pair's list, which is trimmed to the newest 100, with no expiry set; the official
server also keeps each side's own list trimmed the same way. `social.chat_history` (100) is that
count, and no age limit applies.

`social.chat.pull` pages one conversation; `social.chat.recent` returns the last message and
unread count of each `chat_peers` entry; `social.chat.read` (topic) marks read.

Social slice shapes and picks (agent, from slice C):

- Shapes carried by both multi's store and transport's replies are common's (010):
  `PlayerBrief`, `ShowAvatar`, `BriefStat`, `FriendBin { uid, since_ms, remark }`,
  `FriendAskBin { uid, at_ms }` and `ChatMessageBin { seq, from, at_ms, oneof body { text, icon }
  }`. `PlayerBrief.mp_setting` is a `uint32` holding the client's `MpSettingType`, as
  `MailBin.collect_state` holds `MailCollectState`. Multi's `store.proto` adds `SocialBin
  { friends, asks_in, blacklist, chat_peers }`, `BriefBin { brief }` and `ChatBin { last_seq,
  messages, read_low, read_high }`.
- Each pair operation is two halves, one per record (`record::Half`): `Ask`/`Asked`,
  `Accept`/`Accepted`, `Reject`, `Delete`/`Deleted`, `Block`/`Blocked`, `ChatPeer`.
  `SocialRecord::apply(other, half, &SocialLimits) -> Result<Applied, SocialError>` checks the
  half against its own record, then edits it, and answers what changed (`Unchanged`, `Changed`,
  `Unfriended`). Across partitions neither side holds the other's record, so each side checks its
  own half (`Asked` checks the target's blacklist and asks, `Accepted` the asker's cap).
- The lower uid's partition serves a pair operation: it locks its record, applies the lower half
  to a copy, then applies the higher half under the higher record's lock, itself when it owns
  that uid or through `peer.apply`, and saves the lower record last, so a refusal on either side
  writes nothing and nothing is reverted. A check-only higher `Ask` runs before the lower
  `Asked`, so the asker's own refusal wins as in official 3.4, where the game checks the asker
  before multi checks the target. One path serves both cases, so `lock_pair` is not used. A
  timed-out `peer.apply` is resent (three tries) while the lower lock is still held, with
  `PeerEditReq { uid, other, kind, at_ms, resend }` set on tries two and three. Its first try
  may have applied with the reply lost, so a resent half whose end state already holds (`Asked`
  or `Accept` with the same `at` stored, `Reject` with no ask, `Delete` with no friendship,
  `Block` with the uid blocked) answers as that first try did (`apply_resent`) and is not
  refused; anything else is checked as a first try.
  `FriendRemoved` goes out when either half ended a friendship, since a resent `Block` cannot
  tell. A higher half still unanswered after the tries, or a failed last save of the lower
  record, answers `Unavailable` with the lower record unwritten; the higher record may keep its
  half until the next operation on that pair rewrites it.
- An `Asked` half also needs the target's stored brief (`NoSuchPlayer` without one), read by the
  partition that applies it.
- `friend.remark` and `block.remove` edit only the caller and go to the caller's partition;
  `friend.ask`, `friend.deal` (both results), `friend.delete` and `block.add` go to the lower
  uid's.
- `SocialError::BlacklistFull` and `AlreadyBlocked` are variants the design lacked; removing a
  uid not blocked is `Ok`.
- A block ends the friendship on both sides and an accept needs a live ask, which a block drops
  both ways, so friends are never blocked. `chat.send` therefore checks only the lower uid's
  friendship and is refused `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND`; an empty text is
  `RPIVATE_CHAT_INVALID_CONTENT_TYPE`, and the rest of common's `check_chat_text` answers its
  retcodes. The first message adds the higher uid's `chat_peers` entry
  through `peer.apply` before the lower one, so a failed peer half is retried by the next
  message. `chat.pull` between non-friends is refused `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND` and a
  `chat.read` between them is dropped (a topic has no reply for official 3.4's
  `PRIVATE_CHAT_READ_NOT_FRIEND`), checking the lower uid's record the same way.
- `chat.recent` reads conversations in other partitions with `R.multi.{part}.social.chat.peek`
  (`PeekChatsReq { viewer, peers }`, one request per partition holding some), as `brief.get`
  does with `brief.peek`. `chat.pull` and `chat.read` go to the pair's lower uid.
- Lock order: social records ascending by uid, then a conversation. `chat.send` holds the lower
  record across the conversation append and the higher uid's `ChatPeer` `peer.apply`; nothing
  takes a record while holding a conversation, and `chat.recent` copies `chat_peers` and drops
  its lock before peeking.
- `SocialError` answers in the reply's retcode with 066's table; a multi reply is `Fail` only for
  store and broker failures and a uid another partition owns. Pushes ride
  `R.game.{id}.push.social` (`SocialPushNotify { uid, oneof { asked, added, removed, chat } }`):
  `FriendAsked` and `FriendAdded` carry the other player's brief when one is stored.
- The friend list (`social.friend.list`) answers the record (friends with remarks, asks,
  blacklist); briefs come from `brief.get`.
- `brief.update` and `chat.read` are queue-group topics served under the in-flight cap, waiting
  for a permit instead of dropping.
- Unit tests: the halves, the conversation ring, read marks and paging, the text checks, the
  partition of a pair, the bin round trips and golden bytes, resent halves. Service tests on the
  in-process broker: same-partition and cross-partition accepts, a refused, an unanswered and an
  applied but unanswered peer half, concurrent mutual accepts, briefs peeked once per partition,
  chat to an offline friend, chat pull and read after a delete, the partition owner check.
  Friend lists, requests and chat as the client sees them are in-game checks.

### Offline operation service

One queue (015's `offline_op` table, served by dbgate) carries both what the official server
split into OfflineMsg (operator edits) and OfflineOp (player-to-player effects, GCG settle). So
`MultiService::Offline` is one service and there is no separate offline message store (agent).

```rust
/// 029's `request_id`; random, never 0, reused on every retry of one logical append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OfflineOpRequestId(NonZeroU64);

/// Appends through dbgate; shared by the offline service, mail claims and gcg settles.
pub async fn append(dbgate: &Broker, uid: Uid, request: OfflineOpRequestId, op: &OfflineOp)
    -> Result<OfflineOpSeq, AppendError>;

#[derive(Debug, thiserror::Error)]
pub enum AppendError {
    #[error("op is {0} bytes, over 64 KiB")] TooLarge(usize),
    #[error("uid {0} has no player")] NoSuchPlayer(Uid),
    #[error("queue for uid {0} is full")] QueueFull(Uid),
    #[error("broker: {0}")] Broker(#[from] BrokerError),
}
```

```proto
message AddOfflineOpReq {
  uint32 uid = 1; OfflineOp op = 2;
  fixed64 request_id = 3;   // 0: multi draws one; a dead-letter replay passes replay_request
}
message AddOfflineOpRsp { int32 retcode = 1; uint64 seq = 2; bool duplicate = 3; }
```

`offline_op.add`: `append` with the given `request_id` (a fresh random one when 0), reply
`{ retcode, seq, duplicate }`, and push `OfflineOpNotify { uid, seq }` to an online player in a
task the service owns. A replay of a
parked op (015, admin) reuses the dead row's `replay_request`, so a retried replay is deduplicated
by 029's unique `(uid, request_id)` and appends once; `duplicate` reports it. Reading and trimming
the queue is the game's, straight to dbgate (`R.dbgate.offline_op.list` and `.trim`): it is part
of the login load, and routing it through multi would add a hop and a dependency to every login
(agent).

Slice D answers (agent): a uid another partition owns and an empty `op` are `BadRequest`;
`QUEUE_FULL` answers `OFFLINE_OP_FULL_LENGTH` (2013), as official `sendOfflineOp` does for a full
queue; `NO_SUCH_PLAYER` answers `PLAYER_NOT_EXIST`; an append dbgate refused (`BadRequest`, over
64 KiB) is `BadRequest`, one it may have queued (a timeout, another result) is `Unavailable`. The
handler tries dbgate once with a 2 s timeout, so its answer lands inside the caller's own 5 s
request timeout and a resend under the caller's `request_id` stays the caller's job. The push runs
in a task set the service owns, so the reply never waits on node's locate and dropping the
service aborts it. A duplicate is pushed again; the game's cursor skips a seq it
already applied.
`append` keeps the `Appended` answer the mail claims built on; the handler reads dbgate's reply
itself, since it needs the duplicate flag and the refusal kind.

### Calendar and activity service

The region calendar holds every time window an operator controls at runtime (001): activity
schedules (062), gacha banner windows (063) and battle pass seasons (064). Multi stores and
serves the entries; the owning plan gives each kind its meaning.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u32)]
pub enum CalendarKind { Activity = 1, GachaBanner = 2, BattlePassSeason = 3 }

/// One condition; `kind` and `params` are read only by the kind's owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryCondition { pub kind: u32, pub params: Vec<u32> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEntry {
    pub kind: CalendarKind,
    /// The schedule id: activity schedule, banner schedule (`gacha_schedule_id`) or season id.
    pub id: u32,
    /// The activity id, the `GachaBanner` row or the `BattlePassScheduleExcelConfigData` row.
    pub ref_id: u32,
    pub begin: UnixMillis, pub end: UnixMillis,
    /// Empty opens the entry for everyone; every condition must hold.
    pub conditions: Vec<EntryCondition>,
    /// Opaque bytes: 063's `BannerOverridesBin` on a `GachaBanner` entry, else empty.
    pub payload: Vec<u8>,
    pub origin: Origin,
}
pub enum Origin { Pack, Operator }

pub struct Calendar { revision: u64, entries: Vec<CalendarEntry> }
impl Calendar {
    /// Operator entries replace pack entries with the same kind and id.
    pub fn merge(pack: &[CalendarEntry], operator: &[CalendarEntry]) -> Self;
    pub fn open_at(&self, kind: CalendarKind, now: UnixMillis)
        -> impl Iterator<Item = &CalendarEntry>;
}
```

Per kind (the owners' rules, recorded here so multi's data has one description):

| Kind | `id` | `ref_id` | Conditions | Payload | Sources |
|---|---|---|---|---|---|
| `Activity` | activity schedule id | activity id | 3.4 `NewActivityCondType` codes (062) | none | pack and operator |
| `GachaBanner` | banner schedule id | `GachaBanner` row | 3.4 `NewActivityCondType` codes (063) | 063's `BannerOverridesBin` or empty | operator only |
| `BattlePassSeason` | season id | `BattlePassScheduleExcelConfigData` row | none | none | operator only |

- Pack entries (`Origin::Pack`), loaded from the pack at start, come only from
  `Server/ActivitySchedule` (`scheduleId` as `id`, `activityId` as `ref_id`, `beginTime`,
  `endTime`; no 7.2 rows). They are rebuilt at every start and never stored: `activity.global.get`
  serves the stored operator entries, then each pack entry no operator entry shares a kind and
  id with, so an operator entry on a pack schedule id replaces the row (an ended one closes it)
  and removing it restores the row, as 063 does for permanent banners (agent). A row whose
  activity the pack's excel lacks or whose end is not after its begin is dropped with a warning
  (062's `UnknownActivity` and `EmptyWindow`); the game's `normalise` checks the rest (client
  code, overlap) as it does operator entries. A changed pack keeps the stored revision, so a
  world that holds that revision keeps its copy until the next change or a game restart. `GachaBanner` rows define banners and carry no window (063), and no
  data holds a battle pass season window (064), so those two kinds are operator entries only. With
  no rows the calendar is empty and nothing opens until an operator adds entries.
- Operator entries (`Origin::Operator`) are runtime settings, stored as `BlobKind::Calendar`, set
  and removed by `activity.calendar.set` and `activity.calendar.remove` (admin, 035). The set
  forces each entry's `origin` to operator and replaces an entry with the same kind and id,
  including a pack entry, so an operator can end an activity early, extend it or reopen it. The
  set checks only the window (`begin < end`) and a known kind. Conditions and payloads are the
  owner's to check when it applies the calendar (062, 063, 064), logging and skipping an entry it
  cannot use: 064 skips a `BattlePassSeason` entry carrying either.
- Each change bumps `revision` and publishes `R.game.activity.changed` (fan-out,
  `ActivityChangedNotify { revision }`); each game process refetches once with
  `activity.global.get`, splits the entries by kind and calls, on each world, with each entry's
  `id`, `ref_id`, `begin`, `end`, conditions as `(kind, params)` pairs and `payload` (`kind` and
  `origin` dropped): `feature_activity::apply_calendar(world, revision, ..)` with the `Activity`
  entries as `RawActivityEntry`, `feature_gacha::apply_banner_windows(world, revision, ..)` with
  the `GachaBanner` entries as `RawBannerEntry`, and
  `feature_shop::apply_battle_pass_windows(world, revision, ..)` with the `BattlePassSeason`
  entries as `RawSeasonEntry`.
- Global activity data mirrors the official `t_activity_data`: one opaque blob per
  `(activity_id, schedule_id)`, owned by 062's schema, read by `activity.data.get` and written by
  `activity.data.update` with compare-and-set on its `data_version` (stale replies
  `stale = true` with the stored blob, so the caller retries on fresh data).
- The calendar and activity data are region-wide, served on partition 0 by every multi from its
  own copy (095 phase 10).
- Slice D (agent): the service holds the stored `CalendarBin` and checks entries on set, so
  `calendar.rs` works on `CalendarEntryBin` and needs no Rust mirror of it; `CalendarKind` is the
  known kind check. A set with any entry failing the window or kind check is refused whole with
  `BadRequest`; inside one set a later entry with the same kind and id wins. A set or remove that
  changes nothing keeps the revision and publishes nothing. A calendar over the 1 MiB blob cap is
  `BadRequest`. The calendar loads on first use and stays cached; a failed load is retried on the
  next call, and a save failing on the broker (its reply may be lost after
  dbgate stored it) evicts it and publishes `activity.changed`, as mail's global send does.
  Since 095 phase 10 each multi's copy follows `R.game.activity.changed` as a fanout and drops
  itself on a revision newer than its own, and reloads after 60 s in case a notice was lost. A
  stale save (a peer saved first) reloads and applies the edit again, up to three saves, then
  evicts and answers `Internal`. A failed `activity.changed` publish is logged and the change
  stands. `ActivityChangedNotify { uint64 revision = 1; }` lives in `multi.proto`.
- Not built in slice D: `Calendar::open_at`, which nothing in multi reads (the game splits the
  calendar by kind in `src/open-shen-game/src/multi/calendar.rs` and each owner checks its own
  window, as `crates/open-shen-feature-activity/src/calendar.rs`'s `ActivityCalendar::open_at`
  does); `activity.data.get` and `.update`, whose messages no plan defines. Pack entries and the
  merge are built (Progress, 11-27).

```proto
// common.proto: transport's requests and multi's CalendarBin both carry these
message EntryConditionBin { uint32 kind = 1; repeated uint32 params = 2; }
message CalendarEntryBin {
  uint32 kind = 1; uint32 id = 2; uint32 ref_id = 3;
  uint64 begin_ms = 4; uint64 end_ms = 5;
  repeated EntryConditionBin conditions = 6;
  bytes payload = 7;              // the owner's message; multi never decodes it
  uint32 origin = 8;              // 1 pack, 2 operator
}
// multi.proto in open-shen-transport: admin and the game send and read these
// admin -> multi on partition 0; multi sets origin to operator
message SetCalendarEntriesReq { repeated open_shen.common.CalendarEntryBin entries = 1; }
message CalendarKeyBin { uint32 kind = 1; uint32 id = 2; }
message RemoveCalendarEntriesReq { repeated CalendarKeyBin keys = 1; }
// SetCalendarEntriesRsp and RemoveCalendarEntriesRsp: { int32 retcode = 1; uint64 revision = 2; }
message GetGlobalActivityReq {}
message GetGlobalActivityRsp { int32 retcode = 1; uint64 revision = 2;
                               repeated open_shen.common.CalendarEntryBin entries = 3; }

// store.proto
message CalendarBin {
  uint64 revision = 1; repeated open_shen.common.CalendarEntryBin entries = 2;
}
```

`CalendarBin` stores the operator entries only; pack entries are rebuilt from the pack at start.
`CalendarEntryBin` is persisted inside it, so common's lock file covers it.

### Blueprint share-code index

075 saves its own slots; this service only maps a share code to a published layout, so a friend
or a stranger can look one up (official `HomeSearchBlueprint` and preview flows).

```rust
/// Ten decimal digits, the client's share code shape; parses back to the record key.
pub struct ShareCode(u32);
impl ShareCode {
    pub fn parse(text: &str) -> Option<Self>;   // exactly ten ASCII digits
    pub fn to_text(self) -> String;             // zero padded
}
```

```proto
message BlueprintBin {          // common.proto, BlobKind::Blueprint
  uint32 owner_uid = 1; uint32 module_id = 2; uint32 scene_id = 3;
  bytes arrangement = 4;        // HomeSceneArrangementInfo, base encoding, never decoded here
  uint64 published_at_ms = 5;
  uint32 block_id = 6;          // the exterior block the layout fills, 0 for a room
  bool deny_copy = 7;           // the owner's slot option; absent is official's default, allowed
}
message PublishBlueprintReq { uint32 uid = 1; uint32 module_id = 2; uint32 scene_id = 3;
                              bytes arrangement = 4; uint32 block_id = 5; }
message PublishBlueprintRsp { int32 retcode = 1; string share_code = 2; }
message LookupBlueprintReq { uint32 uid = 1; string share_code = 2; }
message LookupBlueprintRsp { int32 retcode = 1; open_shen.common.BlueprintBin blueprint = 2; }
message DeleteBlueprintReq { uint32 uid = 1; string share_code = 2; }
message DeleteBlueprintRsp { int32 retcode = 1; }
message UpdateBlueprintReq { uint32 uid = 1; string share_code = 2; bool deny_copy = 3; }
message UpdateBlueprintRsp { int32 retcode = 1; }
```

- `publish`: draw a random `u32` key with `rand` until `load_multi_blob` finds none (agent: with
  2^32 codes a retry is rare), save with `data_version` 1, answer the code. A
  layout over 256 KiB is refused with `FAIL` (agent).
- `lookup`: an unparsable or unknown code answers `HOME_BLUEPRINT_NOT_EXIST`; otherwise the record.
  Whether a friend may copy it is 075's check, from the owner uid in the record.
- `delete`: only the owner (`uid == owner_uid`), else `FAIL`; an unknown code is `SUCC`, and so
  is an unparsable one, which no record can have (agent).
- `update` (075's slot option, official `ServerHomeUpdateBlueprintBriefDataReq`): an unparsable
  or unknown code answers `HOME_BLUEPRINT_NOT_EXIST` (official 9803 on this path), another
  owner's `FAIL`; otherwise the record's `deny_copy` is saved.
- No cache (lookups are rare); every call goes to dbgate.
- `publish` draws at most 8 keys; eight taken keys answer `HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL`
  (9812), so a full or broken index never loops (agent). The 256 KiB cap is on `arrangement`.
- A `publish` whose save fails with anything but `Stale` deletes its key, best effort, before
  answering the failure: a lost reply may have stored a record whose code nobody was told. With
  several dbgate instances the delete can overtake the lost save, so the record can still be left
  (agent).
- Official 3.4 (agent): the index lives in multiserver's activity service, in Redis. A search for
  a missing or not-copyable code gets an empty brief list from multiserver, which the game sends
  the client as `HOME_BLUEPRINT_SHARE_CODE_INVALID` (9802); searching one's own code is 9801, and
  only the detail and update paths answer 9803. So 075 maps `Lookup`'s `HOME_BLUEPRINT_NOT_EXIST`
  to 9802 on `HomeSearchBlueprintRsp`. Its share code is the decimal
  `(blueprint_guid_idx << 32) | uid`, the per-player index bumped by the game, so 10 to 20 digits
  and unique by construction; 9812 is the game's answer once word-filter regenerations pass
  `HomeBlueprintGenShareCodeRetryTimes`, not a key collision. Multi's ten-digit random `u32` code
  and its 8-draw 9812 are deliberate departures: the official code needs per-player game state
  multi does not hold. Before `Lookup`, 075 answers 9802 only for a code that does not parse as
  multi's ten-digit `ShareCode`; official's zero-`guid_idx` check must not be ported, since every
  multi code has a zero high dword.

### Subjects

Lines for 011's catalogue. Delivery `Q` is the multi queue group of the partition. `{part}` is
the partition token, rendered `p<n>` (011): `of_uid` of the record's owner for the player-keyed
rows (the lower uid of the pair for friend operations and chat), partition 0 (`p0`) for the rows
marked `(0)`. Routes come from 011's `PartitionRpc` and `PartitionTopic`. New lines are marked
`+`.

```
  R.multi.{part}.<svc>.alive               rpc    Q  multi -> multi       ServiceAliveReq
  R.multi.{part}.mail.list                 rpc    Q  game -> multi        GetMailsReq
  R.multi.{part}.mail.send                 rpc    Q  game,admin -> multi  SendMailReq
  R.multi.{part}.mail.update               rpc    Q  game -> multi        UpdateMailsReq
  R.multi.{part}.mail.claim                rpc    Q  game -> multi        ClaimMailsReq
  R.multi.{part}.mail.global.send          rpc    Q  admin -> multi       SendGlobalMailReq (0)
  R.multi.{part}.mail.global.revoke        rpc    Q  admin -> multi       RevokeGlobalMailReq (0)
+ R.multi.mail.global.changed              topic  F  multi -> multi       GlobalMailChangedNotify
  R.multi.{part}.social.friend.list        rpc    Q  game -> multi        GetFriendsReq
  R.multi.{part}.social.friend.ask         rpc    Q  game -> multi        AskFriendReq
  R.multi.{part}.social.friend.deal        rpc    Q  game -> multi        DealFriendReq
  R.multi.{part}.social.friend.delete      rpc    Q  game,admin -> multi  DeleteFriendReq
  R.multi.{part}.social.friend.remark      rpc    Q  game -> multi        SetFriendRemarkReq
  R.multi.{part}.social.block.add          rpc    Q  game -> multi        AddBlacklistReq
  R.multi.{part}.social.block.remove       rpc    Q  game -> multi        RemoveBlacklistReq
+ R.multi.{part}.social.peer.apply         rpc    Q  multi -> multi       PeerEditReq
  R.multi.{part}.social.brief.get          rpc    Q  game -> multi        GetPlayerBriefsReq
+ R.multi.{part}.social.brief.peek         rpc    Q  multi,game -> multi  PeekBriefsReq
  R.multi.{part}.social.brief.avatars      rpc    Q  game -> multi        GetShowAvatarsReq
  R.multi.{part}.social.brief.update       topic  Q  game -> multi        UpdatePlayerBriefNotify
  R.multi.{part}.social.chat.send          rpc    Q  game -> multi        SendPrivateChatReq
  R.multi.{part}.social.chat.pull          rpc    Q  game -> multi        PullPrivateChatReq
  R.multi.{part}.social.chat.recent        rpc    Q  game -> multi        PullRecentChatReq
  R.multi.{part}.social.chat.read          topic  Q  game -> multi        ReadPrivateChatNotify
+ R.multi.{part}.social.chat.peek          rpc    Q  multi -> multi       PeekChatsReq
  R.multi.{part}.offline_op.add            rpc    Q  game,admin -> multi  AddOfflineOpReq
  R.multi.{part}.activity.global.get       rpc    Q  game -> multi        GetGlobalActivityReq (0)
+ R.multi.{part}.activity.calendar.set     rpc    Q  admin -> multi       SetCalendarEntriesReq (0)
+ R.multi.{part}.activity.calendar.remove  rpc    Q  admin -> multi       RemoveCalendarEntriesReq (0)
  R.multi.{part}.activity.data.get         rpc    Q  game -> multi        GetActivityDataReq (0)
  R.multi.{part}.activity.data.update      rpc    Q  game -> multi        UpdateActivityDataReq (0)
  R.multi.{part}.blueprint.publish         rpc    Q  game -> multi        PublishBlueprintReq (0)
  R.multi.{part}.blueprint.lookup          rpc    Q  game -> multi        LookupBlueprintReq (0)
  R.multi.{part}.blueprint.delete          rpc    Q  game -> multi        DeleteBlueprintReq (0)
+ R.multi.{part}.blueprint.update          rpc    Q  game -> multi        UpdateBlueprintReq (0)
  R.game.{id}.push.mail                    topic  F  multi -> game        NewMailNotify
  R.game.{id}.push.social                  topic  F  multi -> game        SocialPushNotify
  R.game.{id}.push.offline_op              topic  F  multi -> game        OfflineOpNotify
  R.game.mail.global                       topic  F  multi -> game        GlobalMailNotify
  R.game.activity.changed                  topic  F  multi -> game        ActivityChangedNotify
```

`activity.calendar.set` replaces 011's `activity.schedule.set` and carries any entry kind. Prose
here and in the feature plans names a multi subject without its `{part}` word
(`R.multi.mail.send`); the caller always adds it.
Removed from 011's catalogue: `R.multi.offline_msg.fetch` and `R.multi.offline_op.fetch` (reads go
to dbgate, above). `SocialPushNotify` is a oneof of `FriendAsked`, `FriendAdded`,
`FriendRemoved`, `ChatReceived`. `NewMailNotify { uid, repeated Mail mails, repeated uint32
dropped_ids }` carries the mails, and the revoked copies dropped, so the cache changes without a
refetch. Every `Rsp` starts with `int32 retcode = 1` (010).

### Game side

Logic crates never see the broker, so each feature pushes an intent and the game executes it
(032 mechanism 2). The glue lives in `src/open-shen-game/src/multi/` (agent; specified here
because its contract is multi's, reconciled with 032 when 065, 066 and 062 are written):

```rust
/// Multi calls from one world, inserted by its task; the replies come back to that world.
#[derive(Resource, Clone)]
pub(crate) struct ServerCalls { broker: Broker, world: WorldHandle, tasks: TaskTracker }

impl ServerCalls {
    /// Sends now to `owner`'s partition, then runs `then` on this world with the reply.
    pub(crate) fn call<Q, R>(&self, rpc: &'static PartitionRpc<Q, R>, owner: Uid, request: Q,
        then: impl FnOnce(&mut WorldCx<'_>, Result<R, String>) + Send + 'static)
    where Q: Message + Send + Sync + 'static, R: Message + Send + 'static;
    /// Runs `task` off the world, then `then` on this world with its output.
    pub(crate) fn spawn_then<T: Send + 'static>(&self, task: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut WorldCx<'_>, T) + Send + 'static);
    /// `request` to the partition that owns `owner`, as that player's context.
    pub(crate) async fn request<Q: Message, R: Message>(&self, owner: Uid,
        rpc: &PartitionRpc<Q, R>, request: &Q) -> Result<R, String>;
    /// `request` to the partition that owns `owner`, as `caller`'s context.
    pub(crate) async fn request_as<Q: Message, R: Message>(&self, caller: Uid, owner: Uid,
        rpc: &PartitionRpc<Q, R>, request: &Q) -> Result<R, String>;
    /// `message` on `topic` of the partition that owns `owner`, as `caller`'s context.
    #[cfg(feature = "feature-social")]
    pub(crate) async fn publish<M: Message>(&self, caller: Uid, owner: Uid,
        topic: &PartitionTopic<M>, message: &M) -> Result<(), String>;
}
```

- Shape picks (agent, from the glue slice): `then` takes the `WorldCx`, since a claim's grant
  goes through 015's `apply_through(cx, ..)`; the error is the glue's text (a node or broker
  failure), since a missing partition count is no `BrokerError`; the tasks are the login
  service's, which shutdown waits for before it stops the worlds. `publish` and `request_as` came
  with 066's brief publish, chat read and pair calls, which trace as the caller while a pair's
  lower uid picks the partition; no region-wide (partition 0) call yet, since no caller needs one.
- Executor shape: `fn claim_mails(world: &mut World, intent: ClaimMails)` reads
  `ServerCalls`, sends, and in `then` resolves the uid through `PlayerIndex`; a player who left
  this world is dropped at `debug!`. A claim whose grant has a gap waits for 015's list with
  `spawn_then` before it answers.
- `ServerCalls` addresses each call with the `PartitionMap` it reads from node's server list:
  `of_uid` of the owning uid, the lower uid for pair operations. Agent pick: the list is asked
  per call, not cached, so a count changed by a stop-the-region restart is never read stale. A
  send or relay that runs off the world (the offline `SendMail` relay, a mail without items) takes
  the world's `ServerCalls` with it and calls `request`, so there is one lookup path.
- Pushes: one subscription per game process on each `R.game.{id}.push.*` subject;
  `PlayerLocator::world_of(uid)` (031) then `WorldHandle::run` into the feature's apply function.
  `push.mail` and `mail.global` are `src/open-shen-game/src/multi/push.rs`, started before the
  game registers with node: `NewMailNotify` goes to `reply::on_new_mail` for a player here with a
  mailbox cache (one without is still to fetch it on spawn, and one who left is skipped);
  `GlobalMailNotify` runs `reply::on_global_mail` once in every world with a player online.
  `push.offline_op` stays in the presence task (015). `push.social` is subscribed and decoded in
  the same task and goes to 066's `on_social_push` for a player here with a `SocialCache`
  (`multi/social.rs`, with the `feature-social` feature); without the feature each push is
  dropped at `debug!` with its uid and oneof arm.
- What each feature caches (none of it is saved; all of it is refetched on
  `PlayerPhase::Spawned`): 065 `MailboxCache` (the mail list as last fetched, kept current by
  `NewMailNotify` and its own replies); 066 `SocialCache` (friend and blacklist uid sets for co-op,
  match and chat checks, asker uids; briefs are fetched per request, never cached); 062
  `ActivityCalendar`, 063's `BannerWindows` and 064's `BattlePassWindows` (one copy per world of
  their kind's entries at the latest revision, filled by the calls above).
- Calendar glue (agent, as built): `multi/calendar.rs`, behind `feature-gacha` while 063 is the
  only built owner. A new world and each player's `PlayerPhase::Spawned` (the seam's world init
  and spawn hook, through the world's `ServerCalls`) fetch `activity.global.get` on partition 0
  as the world owner's context and apply the reply to that world; `activity.changed` (`push.rs`)
  fetches once per game process and applies the reply in each world of a player here; the game
  also fetches once at start. Every landed fetch is offered to the game's `LatestCalendar`, which
  keeps the newest revision, and a world's refresh applies that copy at once when the world's
  own is older, so a new world's first login burst sees the running seasons. The spawn
  refetch covers a sleeping world reused for a returning player and a world whose player
  attached after the push listed the worlds. The kind code is a constant pinned by a test to
  multi's `CalendarKind`, not a game-side kind enum, since only one kind is split. Each
  world's `apply_banner_windows` drops an older revision, so a late reply never rolls it back. A
  failed fetch is retried after pauses doubling from 1 s to 60 s (`warn!` on the first and every
  power-of-two failure), until it lands, its world stops, the game shuts down or a newer fetch
  for the same world replaces it; the world keeps what it had meanwhile.
- Offline queue: the glue's part of 015's runner forwards each `SendMail` handoff to
  `mail.send` and resumes the run on the reply (above).
- A request handler that waits on multi registers with `on_notify`, keeps the `HandlerCtx`, and
  answers later with `Outbox::respond` (020), so the client's response still carries its
  `client_seq`.

### Configuration

```rust
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MultiConfig {                 // [multi]
    pub services: Vec<MultiService>,
    pub partitions: u16,                 // region-wide count, 1
    pub serve: Vec<Partition>,           // empty: every partition
    pub cache_idle_ms: u64,
    pub max_inflight: usize,
    pub mail: MailConfig,                // [multi.mail]
    pub social: SocialConfig,            // [multi.social]
    pub r#match: MatchConfig,            // [multi.match], 037
    pub gcg: GcgConfig,                  // [multi.gcg], 037; operation_timers (076), default none
    #[serde(skip)]
    pub heartbeat_interval: Duration,    // [broker] heartbeat_interval_ms, as dbgate reads it
    #[serde(skip)]
    pub resources: ResourcesConfig,      // [resources], the game's pack
}
pub fn load_config(doc: &ConfigDoc) -> Result<MultiConfig, ConfigError>;   // 022's loader shape
```

```toml
[multi]
services = ["mail", "social", "offline", "activity", "blueprint", "mp", "match", "gcg"]
partitions = 1
serve = []
cache_idle_ms = 600000
max_inflight = 256

[multi.mail]
default_expire_days = 30
claim_retry_ms = 30000
strict_delete = false    # official deletes unclaimed and starred mails too

[multi.social]
# max_friends = 200      unset: CONST_VALUE_SOCIAL_CONFIG slot 0 of the pack
# max_asks = 50          unset: slot 1
# max_blacklist = 50     unset: slot 2; a count or "unlimited"
chat_history = 100      # official appendPrivateChat trim
friend_caps_at_ask = false  # official checks friend caps at accept only
```

Mail caps are read from `ConstValueExcelConfigData` (`CONST_VALUE_MAIL_MAX_NUM`), which 017 loads
as `ConstValues` in `Area::Item`, so multi reads the game's `[resources]` and `run` loads
`Area::Item` and `Area::Dungeon` on a blocking thread, after the twin and partition count checks;
the social caps come from the same table (above), and the dungeon area gives 037's match sizes
(`MatchSizes`: 2 for `DUNGEON_CHESS`, the mp play and general match rows). Multi does not load
`MailExcelConfigData` (017's `Drop` area); the game sends a template's `expireDays` in the body
(065). Services take their caps
as arguments (`MailService::new(broker, config, caps)`, `SocialService::new(broker, config,
limits)`), so their tests pass caps directly. Not loaded yet, though the human answer names them:
the rest of the match rules (037's dungeon sub types and `MatchNewRuleExcelConfigData`, whose
field names are unconfirmed). `run` also loads `Area::Activity` for the
`Server/ActivitySchedule` rows (017's `ActivityTables::schedules`, checked against its
`activities`).

### Metrics

Through the bootstrap crate's `/metrics` (022, 030), labelled by service and partition:
requests and failures per subject, in-flight requests, cached slots, slot loads and evictions,
stale saves, claims settled by the retry task and uids waiting in it, offline appends and their
retries, pushes delivered and dropped, the calendar revision. 037 adds its pool and room gauges.

Built in `metrics.rs` on the `metrics` recorder the bootstrap installs (agent picks):

```
open_shen_multi_requests_total{service,partition}          every request or topic message
open_shen_multi_request_failures_total{service,partition}  failed statuses, busy refusals included
open_shen_multi_inflight_requests{service,partition}
open_shen_multi_request_seconds{service}                   histogram, a request's or message's handling
open_shen_multi_cached_slots{service}                      slot entries, every cache of the service
open_shen_multi_slot_loads_total{service}
open_shen_multi_slot_evictions_total{service}
open_shen_multi_stale_saves_total{service}                 by the blob kind's service
open_shen_multi_mail_retry_settled_total                   uids whose claims all settled
open_shen_multi_mail_retry_waiting_uids                    after each retry round
open_shen_multi_offline_appends_total{service,partition}   mail claims and `offline_op.add`
open_shen_multi_offline_append_retries_total{service,partition}  resends after a timeout
open_shen_multi_pushes_delivered_total{service}
open_shen_multi_pushes_dropped_total{service}              locate refused or failed, publish failed
open_shen_multi_calendar_revision
```

- Per subject: requests received come from multi's own `broker_received_total` (by operation);
  failures per subject only from the caller's `broker_request_failures_total{reason="remote"}`,
  since the broker counts failures on the requesting side. Multi's failure counter stops at
  service and partition (agent).
- Slot, push and stale save metrics carry no partition: one service instance, its caches and its
  `Pusher` serve every partition of the process. A player found offline is not a dropped push.

## Persistence

`multi_blob` (above), migration `0003_multi_blob.sql` for SQLite and Postgres. Blob payloads, all
in `src/open-shen-multi/proto/store.proto`, package `open_shen.multi`, each with a golden test
and an entry in 010's lock file: `MailboxBin` (with `applied_op_seq`), `GlobalMailBin`,
`SocialBin`, `BriefBin`, `ChatBin`, `CalendarBin`, and 037's `RoomBin`. Shapes shared with other
packages (`ItemCount`, `MailBody`, `CalendarEntryBin`, `BlueprintBin`) come from 010's shared
internal package, which holds their golden tests.
`ActivityData` blobs are opaque here. Offline ops are 015's `offline_op` rows. Nothing in a player
save changes.

## Events and intents

Multi has no ECS. Game side: features push intents (`FetchMailbox`, `ClaimMail`, `SendFriendAsk`,
`SendPrivateChat`, ... named by 065, 066, 062) executed by the game through `ServerCalls`; replies
and pushes re-enter the world through `WorldHandle::run` as direct calls into the feature
(mechanism 2, then a plain call on the same side).

## Packets

None from multi. Client packets are 065, 066 and 062's. Ordering this plan fixes: a mail claim's
items are granted (item change notifies) before `GetMailItemRsp`, because the game applies the op
before the feature responds.

## Data

`ConstValueExcelConfigData` (`CONST_VALUE_MAIL_MAX_NUM`), `MailExcelConfigData` (`expireDays`,
text hashes for template mails); both exist for 7.2 with real field names.
`CONST_VALUE_SOCIAL_CONFIG` (7.2 `200, 50, 50, 30, 50, 10`): slots 0 to 2 are the friend, ask
and blacklist caps (human answer); the other three are not read.
`CONST_VALUE_MP_CHAT_PARAM` (7.2 `100, 80, 1, 8, 8, 60`): slot 1 is `MpChatTextMaxLen` (agent
reading of official 3.4: `ConstValueExcelConfigMgr` keeps `mp_chat_cached_max_count_`,
`mp_chat_text_max_len_`, an unnamed field, `mp_chat_check_interval_`, `mp_chat_check_num_` and
`mp_chat_check_cd_` in that order, and 100 matches the 100-line chat trim), common's
`CHAT_TEXT_MAX_CHARS`, which `limits.rs`'s real-pack test pins.
Calendar: `Server/ActivitySchedule` (overlay, no 7.2 rows) is the only pack source. Gacha
banner windows and battle pass seasons have no data source (063, 064) and are operator entries.
Sign-in and op activity schedules (`Server/SignInSchedule`, `Server/OpActivitySchedule`) are no
calendar kind: the game reads them from the pack (062 "Operation activities", agent; 062 Open
questions asks whether operators should set them here).

## Tests

Unit tests (pure modules):

- `mailbox_ids_increase_and_are_never_reused_after_delete`
- `making_room_removes_the_soonest_expiring_mail_without_unclaimed_items`
- `a_mailbox_of_unclaimed_items_at_the_cap_refuses_a_new_mail_with_full`
- `a_mail_past_the_byte_budget_makes_room_or_is_full`
- `a_text_over_the_byte_limits_is_refused`
- `claiming_a_mail_marks_it_read_unless_starred`
- `a_delivered_global_mail_expires_when_its_window_ends`
- `a_revoked_global_mail_is_settled_without_a_copy`
- `a_revoked_global_mail_drops_every_copy_but_one_being_claimed`
- `collectible_mails_count_against_their_own_cap`
- `expired_mails_are_removed_even_with_unclaimed_items`
- `delete_removes_any_mail_but_one_being_claimed`
- `the_strict_delete_keeps_unclaimed_and_starred_mails`
- `claim_merges_items_by_id_and_marks_only_unclaimed_unexpired_mails`
- `claiming_a_collectible_mail_marks_it_collected`
- `global_mail_is_delivered_once_and_only_inside_its_window`
- `global_mail_skips_players_created_after_its_filter`
- `an_offline_send_mail_op_is_inserted_once_per_seq`
- `asking_a_full_target_fails_with_target_list_full`
- `asking_someone_who_blocked_you_reports_success_and_stores_nothing`
- `accepting_without_a_request_fails_with_no_request`
- `blocking_a_friend_removes_the_friendship_on_both_sides`
- `chat_key_orders_the_pair_so_both_sides_share_one_conversation`
- `conversation_keeps_only_the_newest_history_messages`
- `unread_count_drops_to_zero_after_mark_read`
- `operator_entries_replace_pack_entries_with_the_same_kind_and_id`
- `only_activity_schedule_rows_become_pack_entries`
- `a_set_entry_with_end_before_begin_or_an_unknown_kind_is_refused`
- `conditions_and_payload_round_trip_unread`
- `calendar_open_at_includes_begin_and_excludes_end`
- `calendar_open_at_returns_only_the_asked_kind`
- `uids_spread_over_partitions_by_modulo_and_partition_zero_holds_region_records`
- `a_chat_lives_in_the_partition_of_its_lower_uid`
- `every_store_blob_encoding_matches_the_golden_bytes`
- in `open-shen-common`: `mail_body_encoding_matches_the_golden_bytes` (each `content` arm, every
  field set), `calendar_entry_bin_encoding_matches_the_golden_bytes`,
  `blueprint_bin_encoding_matches_the_golden_bytes`
- `share_codes_are_ten_digits_and_parse_back_to_their_key`
- `a_share_code_that_is_not_ten_digits_does_not_parse`

Service tests on the in-process broker with a fake dbgate serving `R.dbgate.multi.*` from a map
and the offline op subjects (time paused):

- `a_failed_save_leaves_the_cached_mailbox_unchanged`
- `a_claim_whose_append_is_refused_reverts_the_mailbox`
- `a_timed_out_append_is_retried_with_the_same_request_id_and_grants_once`
- `a_claim_left_claiming_resends_its_stored_request_id`
- `the_retry_task_settles_a_stuck_claim_without_a_player_request`
- `a_publish_keeps_the_layouts_block`, `an_update_by_its_owner_sets_the_copy_flag`,
  `an_update_of_an_unknown_or_unowned_code_is_refused`
- `a_mailbox_loaded_with_a_claiming_mail_joins_the_retry_set`
- `a_claim_over_two_item_limit_types_appends_one_grant_per_type`
- `a_claim_that_settles_part_of_its_mails_answers_the_failure`
- `a_mail_over_a_limit_is_answered_with_its_retcode_so_the_op_parks`
- `a_revoke_removes_delivered_copies_and_tells_every_game_to_refetch`
- `an_update_pushes_the_revoked_copies_it_drops_to_the_game`
- `a_peers_global_change_is_told_to_the_games_once_this_cache_forgets`
- `its_own_global_change_is_not_told_to_the_games_twice`
- `a_revoked_global_mail_id_is_never_handed_out_again_after_a_restart`
- `a_global_mail_whose_save_reply_is_lost_is_still_announced`
- `a_uid_another_partition_owns_is_a_bad_request`
- `two_players_accepting_each_other_at_once_end_as_one_friendship`
- `an_accept_across_two_partitions_applies_both_halves_once`
- `a_refused_peer_half_leaves_the_first_record_unwritten`
- `a_bogus_accept_from_the_higher_uid_writes_nothing`
- `a_higher_asker_hears_its_own_refusal_before_the_target_s`
- `a_peer_half_nobody_answers_writes_nothing_and_is_unavailable`
- `a_peer_half_applied_with_its_reply_lost_is_resent_and_kept`
- `pulling_or_reading_a_chat_after_a_delete_is_refused`
- `a_stale_blob_evicts_the_slot_and_answers_internal`
- `idle_slots_are_swept_and_reloaded_on_next_use`
- `a_second_multi_serving_the_same_mail_partition_refuses_to_start`
- `a_multi_with_another_partition_count_refuses_to_start`
- `briefs_of_uids_in_other_partitions_are_peeked_once_per_partition`
- `offline_add_pushes_to_the_game_that_node_reports`
- `a_pending_or_save_wait_player_is_not_pushed`
- `an_offline_add_replayed_with_the_same_request_id_appends_once`
- `a_send_mail_handoff_moves_the_cursor_only_after_multi_replies`
- `a_send_mail_handoff_refused_with_mail_full_is_parked`
- `the_game_glue_hands_each_calendar_kind_to_its_owner`
- `chat_to_an_offline_friend_is_stored_and_not_pushed`

Data crate: `multi_blobs_load_all_keys_of_one_owner_in_key_order`,
`a_multi_blob_save_writes_only_one_past_the_stored_version`.

In-game checks live in `docs/CATALOGUE.md` (13.7 Region services in multi) under the feature
each proves: MP-45 (mail to an online player), MP-50 (a claim across a game kill), MP-47 (global
mail), MP-52 (friend requests), MP-53 (private chat), MP-54 (offline profile), MP-55 (blocking),
MP-56 (two partitions).

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `multiserver/src/multiserver_app.cpp`, `multiserver/src/service/*_service.cpp`
  (config-selected services, `Root.ServiceList`); `multiserver/src/handler/mail_handler.cpp`
  (`ensureSpaceForNewMail`, `takeMailAttachment`, `addRedisMailByMuip`);
  `multiserver/src/handler/social_handler.cpp` (`onServerAskAddFriendReq`,
  `onServerDealAddFriendReq`, `onServerAddBlacklistReq`, `onServerPrivateChatReq`,
  `fillFriendBriefData`, `getPlayerOnlineStatus`, `onSyncPlayerBriefNotify`; the limits through
  `getFriendLimitNum`, `getAskFriendLimitNum`, `getPlayerBlacklistNum`);
  `muipserver/src/handler/request_handler.api.hpp` (`RequestHandler::sendMail`: one uid per call,
  `effective_time`, `expire_time`, `ticket`);
  `multiserver/src/handler/offline_msg_handler.cpp`, `offline_op_handler.cpp` (two queues merged
  here); `multiserver/src/handler/activity_handler.cpp` (also the blueprint index:
  `onServerHomeSaveBlueprintDataReq`, `onServerHomeDeleteBlueprintDataReq`,
  `onServerHomeGetBlueprintDetailDataReq`, `onServerHomeGetBlueprintBriefDataReq`: an empty list
  for a missing code).
- hk4e-sources: `hk4e_common/src/redis_op_home.cpp` (the blueprint records in Redis);
  `gameserver/src/home/home_blueprint/home_blueprint_comp.cpp` (`onSearchBlueprintReq`: 9802 for
  a bad code, 9801 for one's own; `onServerHomeGetBlueprintBriefDataRsp`: 9802 for an empty or
  not-copyable list); `gameserver/src/player/home/player_home_comp.cpp` (`getNextBlueprintGuid`,
  `handleCreateBlueprintReq`: the share code and its 9812).
- hk4e-sources: `hk4e_proto/src/server_only/cmd_mail.server.pb.cc`, `cmd_social.server.pb.cc`,
  `cmd_offline_op.server.pb.cc`, `bin_common.server.pb.cc` (`MailBin`, `OfflineMsgBin`,
  `OfflineOpBin`), `enum.server.pb.cc` (`MailUpdateOpType`).
- hk4e-sources: `hk4e_common/src/redis_op_mail_data.cpp`, `redis_op_social_data.cpp`
  (`appendPrivateChat`: RPUSH, LTRIM to the newest 100, no expiry), `redis_op_offline_op.cpp`
  (what the official state is keyed by); `hk4e_data/src/txt_data_auto/ConstValueExcelConfig.gen.cpp`
  (`CONST_VALUE_SOCIAL_CONFIG`).
- hk4e-sources: `gameserver/src/player/mail/player_mail_comp.cpp`,
  `gameserver/src/player/social/player_social_comp.cpp`,
  `gameserver/src/player/player_offline_op_comp.cpp` (game-side caches and call sites).
- Grasscutter: `src/main/java/emu/grasscutter/game/mail/Mail.java`, `MailHandler.java`;
  `src/main/java/emu/grasscutter/game/friends/FriendsList.java`, `Friendship.java`,
  `PlayerProfile.java`; `src/main/java/emu/grasscutter/game/chat/ChatSystem.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_mail.proto` (`MailData`),
  `cmd_social.proto` (`FriendBrief`, `SocialDetail`, `ChatInfo`), `define.proto`
  (`MailCollectState`).
- animegamedata2: `ExcelBinOutput/ConstValueExcelConfigData.json`,
  `ExcelBinOutput/MailExcelConfigData.json`.

## Tasks

- [x] Report to the lead: 011 catalogue lines above in their partitioned form (added, renamed and
  removed), `R.dbgate.multi.*` for 029, the `ServerCalls` glue for 032, the `partitions` endpoint
  for 028, the calendar subjects, the global mail filter and the partition addressing for 035,
  the creation time on the loaded player for 031, `OpOutcome::Handoff` for 015.
- [x] `open_shen_transport::multi`: `Partition`, `PartitionMap` and `from_servers`, tests first;
  then multi's `partition.rs` count check and the per-partition guard in `service.rs`.
- [x] `open-shen-data`: `0003_multi_blob.sql` (both backends), rows and `Store` methods, tests
  first against SQLite.
- [x] `multi.proto` and `dbgate.proto` additions in `open-shen-transport`; `store.proto` with
  golden tests.
- [x] Crate skeleton: `config.rs`, `service.rs` with the per-partition guard test, `run`.
- [x] `blobs.rs` and `slots.rs` with a fake dbgate; failing tests first.
- [x] `push.rs` against a fake node serving `R.node.player.locate`.
- [x] `mail/mailbox.rs` and `mail/global.rs` tests with `todo!()` bodies, then implement.
- [x] `mail/service.rs`, including the claim flow, its revert test and its retry test, and
  `insert_from_op` for 065's durable mails.
- [x] `mail/retry.rs`: the stuck-claim task, tests first.
- [x] Load `Area::Item` in `run` (`MultiError::Resources`) and build `MailCaps` from
  `CONST_VALUE_MAIL_MAX_NUM`; multi reads `[resources]` and its services take caps directly.
- [x] `social/record.rs`, `brief.rs`, `chat.rs` tests, then implement.
- [x] `social/service.rs`, with `peer.apply` and `brief.peek` across partitions.
- [x] Recover which `CONST_VALUE_SOCIAL_CONFIG` param is the friend cap, the request cap and the
  blacklist cap from the 7.2 client; make the table the default source once mapped (human answer:
  slots 0, 1 and 2).
- [x] `offline.rs`: `append` and the add handler.
- [x] `activity/calendar.rs` tests, then `activity/service.rs` with the calendar kinds, operator
  entries, `activity.global.get`, `.calendar.set` and `.calendar.remove`.
- [x] The glue's `GachaBanner` split into 063's raw entries, `feature_gacha::apply_banner_windows`
  at world creation, on each player's spawn and on `activity.changed`
  (`src/open-shen-game/src/multi/calendar.rs`).
- [x] The `ActivitySchedule` pack entries: `calendar::pack_entries`, `calendar::merged`, served by
  `activity.global.get` (Progress, 11-27-2026, PLT-288).
- [x] The glue's `BattlePassSeason` split into 064's `feature_shop::apply_battle_pass_windows`,
  beside the banners in `multi/calendar.rs`'s `split`.
- [x] The glue's `Activity` split into 062's `feature_activity::apply_calendar`.
- [x] `metrics.rs` on the bootstrap registry. Duplicate of the ticked line below; built:
  `src/open-shen-multi/src/metrics.rs`.
- [x] `blueprint/index.rs` tests, then `blueprint/service.rs`; the game executor of 075's
  `BlueprintCall` in the multi glue (032 lists it). Duplicate of the ticked line below; built:
  `src/open-shen-game/src/multi/blueprint.rs`.
- [x] Game glue `src/open-shen-game/src/multi/`: `ServerCalls`, push subscriptions (with 031);
  `push.social` is subscribed and decoded, its delivery comes with 066's feature-social hook.
- [x] `metrics.rs` on the bootstrap registry.
- [x] `blueprint/index.rs` tests, then `blueprint/service.rs`.
  - [x] The game executor of 075's `BlueprintCall` in the multi glue (032 lists it), with
    `blueprint.update` for the slot copy option and the layout's block on `BlueprintBin`.
- [x] Game glue `src/open-shen-game/src/multi/`: `ServerCalls`, push subscriptions (with 031).
  Duplicate of the ticked line above; built: `src/open-shen-game/src/multi/mod.rs`.
- [x] Create `src/open-shen-multi/INDEX.md` with the in-game items. The file exists with the
  `run` check; each feature's items come with its slice.
- [x] Full gate from `rust.md`.

## Open questions

1. ~~Where `GlobalMailBin` and `CalendarBin` find `MailBody` and `CalendarEntryBin`.~~ Answered
   by 010: shapes two crates' schemas use go to `open_shen/common.proto`, so `MailBody` (with its
   parts) and `CalendarEntryBin` (with `EntryConditionBin`) moved there, and the stored records
   stay in multi's `store.proto`.
2. ~~Where transport's `LookupBlueprintRsp` finds `BlueprintBin`.~~ Answered by 010, as 1:
   `BlueprintBin` moved to `open_shen/common.proto`, `BlobKind::Blueprint` stores common's message
   and `LookupBlueprintRsp` names it.

## Progress

- [11-17-2026] (22:01:52) 028 knock-on (the 028 answer on pending presence): `Pusher::locate`
  counts a `PLAYER_PRESENCE_PENDING` entry as offline, as it was while `locate` omitted such
  entries; the login it belongs to lists the offline op queue and re-fetches caches on spawn.
- [11-19-2026] (11:41:10) Slice A built: `open_shen_transport::multi` (`Partition`,
  `PartitionMap`, the `partitions` endpoint written as `"<count>:0,1"`), `multi_blob` (0003, both
  backends) with its four `Store` methods, the `multi.proto` messages for the alive guard, mail
  sends, offline op add and calendar (not yet the blueprint ones) and the `MultiBlob` dbgate
  messages with `dbgate::MULTI_LOAD`, `MULTI_SAVE` and `MULTI_DELETE`, and the crate: `config.rs`,
  `partition.rs`, `service.rs` (`MultiService`, the `alive` guard), `run` (registers once the
  `alive` subjects are served), `blobs.rs`, `slots.rs` and `push.rs`. Agent picks recorded above:
  `ServiceAliveRsp`, `MultiError::{ServerList, Superseded}`, `StoreError::Refused`, the own-id
  skip in the count check, a region-wide service skipped with a `warn!` off partition 0,
  `lock_pair` taking `Fn(K)`. Not built: `store.proto` (open question 1); the `MailboxBin`,
  `SocialBin`, `BriefBin`, `ChatBin` layouts and `PlayerBrief` (its `MpSetting` is unnamed) are
  left to the mail and social slices. Left for later slices: mail, social, offline, the calendar,
  metrics, blueprints and the game glue; `run` serves only the `alive` subjects of the enabled
  services until then. dbgate's `R.dbgate.multi.*` handlers are 029's, so nothing serves
  `BlobStore` outside tests yet. The facade's `multi` feature (in `all-servers`) came with the
  library, as its feature test requires; the all-in-one does not start multi yet. Every test was
  seen failing on `todo!()` first. One in-game check added, unrun.
- [11-19-2026] (12:25:58) Slice A review fixes: open question 1 answered by 010, so `MailBody`
  (with `MailAttachment`, `MailTemplate`, `MailText`, `MailImportance`) and `CalendarEntryBin`
  (with `EntryConditionBin`) moved to `open_shen/common.proto`, and multi's `store.proto` holds
  `GlobalMailBin`, `CalendarBin` and `BlueprintBin` with golden tests. `multi.proto` gained the
  five blueprint messages that name no stored record (publish, lookup request, delete);
  `LookupBlueprintRsp` waits on open question 2. `run` refuses a service list left empty once
  region-wide services are skipped, and stops with `MultiError::ServiceStopped` when an `alive`
  task ends. `BlobStore::save` refuses a record at `u32::MAX` with `StoreError::VersionExhausted`.
  The catalogue test checks the `multi_blob` dbgate subjects. `MultiError::Config` and `Resources`
  stay out until a slice uses them.
- [11-19-2026] (12:35:39) Second review fixes: open question 2 answered by 010 like 1, so
  `BlueprintBin` moved to `open_shen/common.proto` and `multi.proto` gained `LookupBlueprintRsp`.
  `open-shen-common` pins `MailBody` (both `content` arms), `CalendarEntryBin` and `BlueprintBin`
  with golden tests, every field set. The `run` and `serve_alive` docs name a stopped task.
- [11-19-2026] (15:00:42) 029 now serves `R.dbgate.multi.{load,save,delete}`, so `BlobStore` has
  a real dbgate behind it, one lane per `(kind, owner)`.
- [11-19-2026] (15:12:54) Slice B built, the mail service: common's `MailBin` (with
  `MailAttachmentState` and `MailSource`), `MailboxBin` in `store.proto`, the mailbox calls and
  pushes in `multi.proto` with `catalogue::multi` and `game::{PUSH_MAIL, MAIL_GLOBAL}`,
  `Retcode::{MAIL_MAX_NUM, PLAYER_NOT_EXIST}`, `[multi.mail]`, `mail/` (`mailbox.rs`,
  `global.rs`, `bin.rs`, `service.rs`, `retry.rs`), `offline::append`, and `run` serving the mail
  subjects of each served partition (global send and revoke on partition 0). Agent picks are
  listed under the Mail service design. Not built: collectible mails and the collected cap (the
  7.2 collectible flag is unrecovered, so `collectible_mails_count_against_their_own_cap` and
  `claiming_a_collectible_mail_marks_it_collected` are not written); caps and template
  `expireDays` from the pack (multi loads no pack and `MailExcelConfigData` is not one of 017's
  tables); the mail metrics (`metrics.rs` task); dbgate's `R.dbgate.multi.*` handlers (029) and
  the game glue, so nothing serves the mail outside tests yet. `GrantItems` carries counts only,
  so a claimed attachment's level and promote level are dropped until 015 widens it. The pure and
  service tests were seen failing on `todo!()` first. Three in-game checks added, unrun.
- [11-19-2026] (15:46:29) Slice B review fixes: dbgate's request id deduplication now survives a
  trim (014's 0010 `offline_op_trimmed_request`, 029 agent pick), so a claim resent after its
  grant was trimmed is a duplicate; `player.find` admits multi and the fake dbgate refuses callers
  outside dbgate's lists; making room follows the official `ensureSpaceForNewMail`; a confirmed
  claim marks the mail read unless starred; a delivered global copy expires at `end_at`; mail
  limits (item count, official text lengths, a 960 KiB mailbox budget) answer retcodes the
  handoff parks (`Retcode::{MAIL_ITEM_NUM_EXCEED, MAIL_*_LEN_EXCEED}`); a partly settled claim
  answers what it confirmed; the retry task pushes `OfflineOpNotify`; a revoked global mail stays
  as a tombstone (`GlobalMailBin.revoked`); a global save whose reply was lost still reloads and
  announces; a mailbox call on a partition that does not own the uid is refused. Not built: the
  admin `ticket` (no field defined) and loading caps from the pack (new task). New tests were seen
  failing first. The in-game checks are unchanged and unrun.
- [11-19-2026] (16:02:01) Second review fixes: making room picks every mail it removes before
  removing any, so a `Full` insert (a global copy kept pending among them) deletes nothing;
  `MAIL_FULL` is now the official `Retcode::MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH` (1318), replacing
  `MAIL_MAX_NUM`; a global mail no empty mailbox can hold is refused before it is stored. The
  `Collected` claim rule is written down for when collectible mails are built. New tests were
  seen failing first. One in-game check added for the read mark after a claim, unrun.
- [11-19-2026] (16:34:05) 065 built the mail part of the game glue that sends: the `SendMail` and
  `SendOverflowMail` executors and the offline `SendMail` relay in
  `src/open-shen-game/src/multi/mail.rs`, addressed with `partition_of` (`multi/mod.rs`, node's
  `server.list` per call). Still open in the glue task: `ServerCalls`, the `FetchMailbox`,
  `UpdateMails` and `ClaimMails` executors (with `apply_through` before `on_mails_claimed`), the
  `MailBin` to `MailData` conversion and the `push.mail` and `mail.global` subscriptions, so the
  client's mailbox is not served yet.
- [11-19-2026] (17:19:21) 065 built more of the glue task: the `FetchMailbox`, `UpdateMails` and
  `ClaimMails` executors and the `MailBin` to `MailData` conversion in
  `src/open-shen-game/src/multi/mailbox.rs` (a claim's grant through `apply_through` before
  `on_mails_claimed`), so the client's mailbox is served. Multi's `mail.send` skips `player.find`
  when `from_offline_op_seq` is nonzero (an op's recipient may not be saved yet), and the game
  holds a relayed `PLAYER_NOT_EXIST` instead of parking it. Still open in the glue task:
  `ServerCalls` and the `push.mail` and `mail.global` subscriptions. The two Design paragraphs on
  the game glue and the send's player check were reworded by 065's branch, not by this plan's
  owner.
- [11-19-2026] (16:44:55) Slice C built, the social service: common's `PlayerBrief` (with
  `ShowAvatar`, `BriefStat`), `FriendBin`, `FriendAskBin` and `ChatMessageBin`; `SocialBin`,
  `BriefBin` and `ChatBin` in `store.proto`; the social calls, `PeerEditReq`, the peeks and
  `SocialPushNotify` in `multi.proto` with `catalogue::multi::SOCIAL_*` and `game::PUSH_SOCIAL`;
  the 066 retcodes in `Retcode`; `[multi.social]`; `social/` (`record.rs`, `chat.rs`, `brief.rs`,
  `bin.rs`, `service.rs`) and `run` serving the social subjects of each served partition. Agent
  picks are listed under the Social service design; the ones that change it: per-record halves
  in place of `check_ask` and `check_accept`, idempotent by value instead of a request id, one
  path for local and remote higher halves (no `lock_pair`), `SocialError::BlacklistFull`, and
  `R.multi.{part}.social.chat.peek` for `chat.recent` across partitions. `CONST_VALUE_SOCIAL_CONFIG`
  is not mapped: the 7.2 pack row (and AstaPS-Resource's) is `200, 50, 50, 30, 50, 10`, const id
  158 in hk4e-sources' 3.4 `ConstValueExcelConfig.gen.cpp`; the 3.4 multiserver reads it only
  through `getFriendLimitNum`, `getAskFriendLimitNum` and `getPlayerBlacklistNum`, whose bodies
  are in neither `txt_data_manual/ConstValueExcelConfig.cpp` nor its header, and the call sites
  only compare their results with counts; AstaPS hardcodes 60 friends and 50 requests, not read
  from the table. So the caps stay the config defaults (45, 50, 50), as this plan says until the
  mapping is recovered, and an in-game check asks the 7.2 client's friend list for its cap. Not
  built: the table as the default source, the social metrics (`metrics.rs` task) and the game
  glue (066's `SocialCall` executor, push subscription, brief publish), so nothing calls the
  service outside tests yet. The pure tests were seen failing on `todo!()` first; the service
  tests were written after a first implementation and seen failing against `todo!()` bodies
  before it was restored. Six in-game checks added, unrun.
- [11-19-2026] (17:23:27) Slice C review fixes: a timed-out `peer.apply` is resent with
  `PeerEditReq.resend`, and `apply_resent` answers a half already in force as its applied first
  try did, so a lost reply no longer reverts the lower half or drops the push; `FriendRemoved`
  goes out when either half ended a friendship. Ask and block follow official 3.4's
  `onServerAskAddFriendReq` and `onServerAddBlacklistReq` (`IN_TARGET_BLACKLIST`,
  `ALREADY_SENT_ADD_REQUEST`, `ALREADY_IN_BLACKLIST`, added to `Retcode`), and friend caps are
  checked at accept only unless `[multi.social] friend_caps_at_ask` (off) is set. `chat.pull`
  between non-friends answers `PRIVATE_CHAT_TARGET_IS_NOT_FRIEND` and `chat.read` is dropped. The
  concurrent accept test is named for what it checks, and the design block, bullets, lock order
  and test names above match the code. Not built: tracking outgoing asks so a bogus accept by the
  higher uid writes nothing on the lower record (needs a design pick). Plan 066's table still
  maps `BlockedByTarget` to a success answer, says the list reply carries briefs and gives
  `PullRecent` a `count`; 066 owns those lines. New tests were seen failing first. One in-game
  check added and one reworded, both unrun.
- [11-19-2026] (17:38:45) Slice C second review fixes, design pick (a) of the first round: a
  pair operation checks the lower half on a copy, applies the higher half, then saves the lower
  record, so a bogus accept by the higher uid (or any refusal) writes nothing and the revert path
  is gone. A higher asker's check-only `Ask` runs before the target's `Asked`, so its own
  `TargetBlocked` or `AlreadyFriends` wins over the target's refusals, as official 3.4 orders
  them. New tests were seen failing first; no in-game check added.
- [11-19-2026] (17:31:39) Slice D built, offline ops and the calendar: `offline_op.add`
  (`OfflineService`, the retcodes and failures under the Offline operation service design, the
  `OfflineOpNotify` push, `append` now over a shared `send`), `catalogue::multi::{OFFLINE_OP_ADD,
  ACTIVITY_GLOBAL_GET, ACTIVITY_CALENDAR_SET, ACTIVITY_CALENDAR_REMOVE}`,
  `game::ACTIVITY_CHANGED` with `ActivityChangedNotify`, and `activity/` (`calendar.rs` over
  `CalendarBin`, `service.rs`, `start` on partition 0), wired into `run`. Agent picks are listed
  under both designs. Not built: the pack entries, `Calendar::merge` and `open_at` (so
  `operator_entries_replace_pack_entries_with_the_same_kind_and_id`,
  `only_activity_schedule_rows_become_pack_entries` and the two `open_at` tests are not
  written); `activity.data.*`; the game glue's split by kind (its targets,
  `feature_activity::apply_calendar`, `feature_gacha::apply_banner_windows` and
  `feature_shop::apply_battle_pass_windows`, wait on 062, 063 and 064, which are not built); admin's calls of the new subjects (035). Every
  new test was seen failing on `todo!()` first. Three in-game checks added, unrun.
- [11-19-2026] (17:48:10) Slice D review fixes: a full queue answers `OFFLINE_OP_FULL_LENGTH`
  (2013) as official does, not -1; `offline_op.add` tries dbgate once and pushes detached, so it
  answers inside the caller's timeout; a calendar save failing on the broker evicts the cache and
  announces, so a stored change with a lost reply is neither hidden nor overwritten. Tests cover
  the lost reply, an oversized calendar and a failed first load; the lost-reply, detached-push and
  single-try tests were seen failing first, the other two were checked by breaking the code. The
  charge-back in-game check is replaced by an audit result one, since the stock game has no
  `ChargeBack` handler; unrun.
- 2026-11-19: final review fixes. `offline_op.add` tries dbgate once under a 2 s timeout, the
  pushes live in a `JoinSet` the service owns, the oversized-calendar test fails a reload so it
  pins the kept cache, and the `change` comment names the announced maybe-stored save.
- [11-19-2026] (17:43:04) The glue task is built: `ServerCalls` (`call`, `spawn_then`,
  `request`) is inserted into every world by its task with the world's own handle and the login
  service's tasks, and owns the partition lookup that `partition_of` and `request_part` held; the
  mailbox executors answer on the calling world through it, and the mail send and the offline
  `SendMail` relay call `request` on the world's copy. `multi/push.rs` subscribes `push.mail`
  (`reply::on_new_mail` through `PlayerIndex`, a player who left skipped) and `mail.global`
  (`reply::on_global_mail` in every world with a player online). Agent picks are under Game side.
  Not built: `push.social` delivery (subscribed and decoded; delivery waits for 066's
  feature-social hook), `publish` and region-wide calls (no caller). The push tests were seen
  failing on `todo!()` first, and so were the mailbox tests once they ran through the stubbed
  `spawn_then`.
  Two in-game checks added on the `src/multi/` entry of the game's index, unrun.
- [11-19-2026] (19:55:30) Glue review fixes, with main merged: the push task has its own stop
  token, cancelled before shutdown waits for it, so an accept loop that ends on its own no longer
  hangs `GameServer::run`; `push.social` is subscribed and decoded, each push dropped at `debug!`
  until 066's feature-social hook exists. New tests: a social push dropped without holding up the
  mail pushes (seen failing on `todo!()` first), a push to a player without a mailbox cache, a
  global mail across two worlds, and a claim whose grant waits on a held offline op list; the
  last three were checked by breaking the code. The two mail push in-game checks now name a path
  that exists (the bag overflow mail) or wait on 035's global mail command; unrun.
- [11-19-2026] (21:45:00) Second game glue review fixes: the social push test is renamed
  `a_social_push_leaves_the_mail_pushes_running`, since it proves only that a social push leaves
  the mail pushes flowing (the drop is a `debug!` line, so the `push.social` subscription itself
  stays an in-game matter for 066); the push-only badge check now waits on 035's mail command, as
  the overflow path refetches the mailbox itself; the runtime `testing.rs` index entry is rewrapped.
- [11-19-2026] (20:00:30) Metrics and the blueprint index built: `catalogue::multi::BLUEPRINT_*`,
  `Retcode::{HOME_BLUEPRINT_NOT_EXIST, HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL}` (9803 and 9812, from
  the client's enum), `blueprint/` (`ShareCode`, publish, lookup, delete over
  `BlobKind::Blueprint`) served by `run` on partition 0, and `metrics.rs` with the names under
  Metrics; `Slots::new` and `Pusher::new` take the service for their labels. Agent picks are
  listed under the Blueprint and Metrics designs. Not built: the game executor of 075's
  `BlueprintCall` (075 has not built it; the game's `multi/` glue exists), so nothing calls the
  index outside tests yet; a partition label on slot, push and stale save metrics and a service
  label on offline appends (see Metrics). The blueprint tests were seen failing on `todo!()`
  first; the metrics wiring computes nothing and has no unit test. One in-game check added,
  unrun.
- [11-19-2026] (20:19:32) Metrics and blueprint review fixes: a push whose locate node refuses
  counts as dropped (social's multi-uid locate still reads it as nobody online); a blueprint
  publish whose save fails with anything but `Stale` deletes its key, best effort; offline
  appends carry service and partition. The Blueprint design now records official 3.4's index,
  share code shape, 9812 and 9802 with their References, and Metrics says per-subject failures
  are counted on the caller's broker only. The lost-reply publish test was seen failing first;
  the metric changes compute nothing and have no unit test. No in-game check added.
- [11-19-2026] (20:48:01) 066 built the social part of the game glue: `multi/social.rs` executes
  066's `SocialCall` (pair calls to the lower uid's partition, `brief.get` in chunks of 100,
  `chat.read` published), publishes the brief on `social.brief.update` through the new
  `ServerCalls::publish`, and `push.social` is delivered to 066's `on_social_push`. The Game side
  paragraph on `push.social` was reworded by 066's branch, not by this plan's owner.
- [11-19-2026] (21:15:12) 066's fix review: the Game side's `ServerCalls` block gains `publish`
  and `request_as` (a pair call traces as its caller, the lower uid only picks the partition), the
  shape-picks sentence no longer says no `publish` exists, and `SocialCache` holds asker uids, not
  a pending ask count. `brief.update` now drops a brief older (by `last_active_ms`) than the
  stored one; the game publishes at most once per react pass, each publish stamped past the last.
- [11-19-2026] (22:40:00) Second metrics and blueprint review fixes: the official note now says a
  search for a missing code reaches the client as 9802 (075 maps `HOME_BLUEPRINT_NOT_EXIST` to
  it) and that the zero-`guid_idx` check must not be ported; the publish cleanup is recorded as
  best effort, since with several dbgate instances the delete can overtake the lost save.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#activity-schedules-and-conditions`, `079#sign-in-bonus-and-op-activity-schedules`,
  `079#gacha-banners-and-pools`, `079#battle-pass-seasons`.
- [11-19-2026] (22:37:11) From 022: the all-in-one now starts multi in its `Services` stage with
  `load_config` and `run` as they are; nothing in this crate changed.
- [11-20-2026] (01:03:16) Answer batch (human, 2026-11-19): multi reads `[resources]` and `run` loads
  `Area::Item` (`limits.rs`, `MultiError::{Resources, Limits}`): the mail cap from
  `CONST_VALUE_MAIL_MAX_NUM` and the friend, ask and blacklist caps from slots 0 to 2 of
  `CONST_VALUE_SOCIAL_CONFIG` (200, 50, 50), each overridable in `[multi.social]`,
  `max_blacklist = "unlimited"` lifting its cap; services take caps directly. `chat.send` runs
  common's `check_chat_text`, the game's own official 3.4 check (80 characters, no control
  character or emoji), and `chat_text_max_bytes` is gone. Admin and global mails carry at most 20
  items (official muip), game mails 50. The mail send's player check is dbgate's new
  `player.exists` (the `player_uid` row, official `isUidExist`), so a plain send to a player not
  yet saved succeeds as official; `player.find` is admin's alone again. A delivered global mail
  already expired at its window's end. The compose files mount the pack in multi. Not built:
  the match rules and the activity schedule overlay (no tables to load). New tests were seen
  failing first; three in-game checks added, unrun.
- [11-20-2026] (01:52:14) Fix review: a stored global mail loads under the old 50-item cap
  (`send_global` keeps the admin 20), so one stored before the cap dropped is still delivered;
  multi also loads `Area::Dungeon` for 037's `DUNGEON_CHESS` match cap; `R.dbgate.player.exists`
  is in 011's catalogue and the removed `chat_text_max_bytes` in the changelog. New tests were
  seen failing first.
- [11-20-2026] (19:20:16) On `feat/multi-coop-listing-match-tables`: multi's dungeon area now
  also gives 037's `MatchSizes` the `MatchExcelConfigData` and `MpPlayMatchExcelConfigData` rows
  (`DungeonTables::{matches, mp_play_matches}`), so the mp play and general pools open; the
  match sizes paragraph above says so.
- [11-21-2026] (02:28:59) Calendar glue, `GachaBanner` part:
  `src/open-shen-game/src/multi/calendar.rs` splits `activity.global.get` by kind and hands the
  `GachaBanner` entries to `feature_gacha::apply_banner_windows` in each new world and, on
  `activity.changed`, in each world of a player here (Game side, "Calendar glue").
  `the_game_glue_hands_each_calendar_kind_to_its_owner` is a unit test of the split, not a service
  test. Left open: the `Activity` and `BattlePassSeason` splits (062 and 064 are not built) and the
  pack entries. In-game checks are recorded unticked on `src/open-shen-game/INDEX.md`'s `src/multi/`
  entry.
- [11-21-2026] (03:05:43) Calendar glue review fixes: a failed fetch, at world creation, on a
  spawn or after `activity.changed`, is retried with pauses doubling from 1 s to 60 s until it
  lands or its world or the game stops (`fetch_retrying`, tested on paused time), and each
  player's `PlayerPhase::Spawned` refetches, so a sleeping world reused for a returning player
  and a world attached after the push catch up. 032's calendar glue text now names `CalendarKind`
  rather than `ScheduleKind`, and 063's wish step 5 names `report_with`.
- [11-21-2026] (03:20:56) Each world holds one calendar fetch in flight: a newer `refresh` cancels
  the world's earlier retry loop, so an outage no longer stacks a loop per spawn (paused-time test
  `a_refresh_ends_the_world_s_earlier_calendar_retries`). 036's Game side no longer points at 032's
  removed `ScheduleKind`.
- [11-21-2026] (07:06:18) On `feat/feature-shop`: the glue's `BattlePassSeason` split is built
  into 064's `apply_battle_pass_windows`; only the `Activity` split stays open.
- [11-21-2026] (08:42:22) On `feat/feature-activity`: the glue's `Activity` split (kind 1) is built in
  `multi/calendar.rs`, with `activity_entries_go_to_the_activity_crate` and
  `the_activity_kind_matches_multi_s_calendar_kind`.
- [11-22-2026] (11:13:21) Task boxes synced with main: the two stale duplicate lines ticked,
  `metrics.rs` (`src/open-shen-multi/src/metrics.rs`) and the game glue
  (`src/open-shen-game/src/multi/mod.rs`), each already ticked in its other copy. Left open: the
  `ActivitySchedule` pack entries, the unduplicated blueprint line and its sub item (075's
  `BlueprintCall` executor is not built), the multi `INDEX.md` task and the full gate. Docs only.
- [11-22-2026] (20:58:12) 063's permanent banners (`permanentScheduleId` rows) open without a
  calendar entry, so the `GachaBanner` kind stays operator only; a `GachaBanner` entry whose id is
  a permanent schedule id is skipped by 063 (`feat/feature-gacha-permanent-banners`).
- [11-22-2026] (22:28:19) 063 now lets a `GachaBanner` entry on a permanent schedule id replace
  that banner's always-open default (an ended entry closes it, removing it restores it); multi is
  unchanged (`feat/feature-gacha-calendar-control`).
- [11-23-2026] (02:42:27) From 066 (`feat/feature-social-friend-show-avatar`): `BriefBin` gains
  `show_avatars` (field 2) from `UpdatePlayerBriefNotify.show_avatars` (field 3), served by the
  new `social.brief.avatars` with official 3.4's `PLAYER_NOT_EXIST` and 7034 refusals; the brief
  slot holds `StoredBrief`. Tests `show_avatars_need_a_brief_then_shown_details` and
  `show_avatars_answer_the_published_details_unless_unknown_or_hidden`, seen failing on `todo!()`
  first; the `BriefBin` golden bytes and both schema locks updated.
- [11-23-2026] (03:45:00) From 066's fix review: `UpdatePlayerBriefNotify.show_avatars` and
  `BriefBin.show_avatars` are common's `ShowAvatarBlobs` (field numbers kept, branch locks
  re-blessed), so an absent list is told from an empty one: a publish without it keeps the stored
  list, a row without it answers `FAIL`. The pre-change `BriefBin` encoding `0a 02 08 07` still
  decodes; tests seen failing first.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: multi follows the region's admin clock
  (`clock/<region>`) through transport's `follow_clock`, and mail, social, blueprint, match and gcg
  read wall time through its `ClockOffset`; sdk lets multi list settings. Test for the pure part in
  transport's `region_clock.rs`; failed first and passed the gate. In-game check recorded in
  `INDEX.md`, not run.
- [11-24-2026] (04:32:10) With 075's stage 2 blueprints: `BlueprintBin` gains `block_id` (6) and
  `deny_copy` (7), `PublishBlueprintReq` the block (5), and `blueprint.update`
  (`UpdateBlueprintReq`, owner only, `HOME_BLUEPRINT_NOT_EXIST` for an unknown code) carries the
  slot copy option; the game's `multi/blueprint.rs` executes 075's `BlueprintCall`. Tests
  `a_publish_keeps_the_layouts_block`, `an_update_by_its_owner_sets_the_copy_flag` and
  `an_update_of_an_unknown_or_unowned_code_is_refused`, seen failing on `todo!()` first.
- [11-25-2026] (12:15:42) `MailExcelConfigData` now loads in 017's `Drop` area as
  `DropTables.mails` (`id`, `rewardId` only), for the game's template reward attach (065). Multi
  still loads only `Area::Item` and `Area::Dungeon`, so template `expireDays` is still not read.
- [11-25-2026] (18:16:28) 066's L11-5 fix on `fix/multi-brief-login-generation`: `brief.update`
  drops a brief only when its `(login_epoch, sequence)` is below the stored one's, no longer by
  `last_active_ms`, superseding the "Briefs" paragraph's drop rule. `PlayerBrief` gains
  `login_epoch = 18` (fixed64) and `sequence = 19`; a row stored before them reads (0, 0) and
  loses to any versioned publish.
- [11-25-2026] (19:00:35) From 033 (`feat/multi-brief-home-option`): `PlayerBrief` gains `home`
  (field 20, common's `PlayerHomeBrief { enter_option }`, official `PlayerHomeBriefData`'s
  option); `brief_update` goes through `brief::merge`, which keeps the `(login_epoch, sequence)`
  drop rule and where a publish without `home` keeps the stored one as `show_avatars` does, and
  the game judging a visit to an offline owner's home calls `brief.peek`. Common's schema lock re-blessed; tests seen failing on `todo!()` first.
- [11-27-2026] (21:01:37) Pack calendar entries on `feat/multi-pack-activity-schedule`: 017's
  optional `Server/ActivitySchedule.json` (`ActivityScheduleRow`, UTC times, keyed by
  `scheduleId`) in `ActivityTables::schedules`; multi loads `Area::Activity`, turns each row into a
  pack `Activity` entry (`calendar::pack_entries`, dropping 062's `UnknownActivity` and
  `EmptyWindow` rows with a warning) and serves them after the operator entries, an operator
  entry on the same kind and id replacing the row (`calendar::merged`). The pack side is format
  2.17 on the pack repository's `feat/pack-activity-schedule`, the table seeded empty. Tests seen
  failing on `todo!()` first.
- [11-27-2026] (23:08:33) 062 knock-on, nothing built here: the sign-in and op activity schedule
  overlays (pack format 2.18) are read by the game, as official gameservers read their schedule
  tables, so the calendar gains no kind; whether they become operator calendar kinds is 062's
  open question (Configuration).
- [11-28-2026 (09:17:00)] Coverage sweep of the 8 open items against main
  (`docs/plan-sweep-015-045-040-029-005-051-036`). No GAP, so no code changed.
  - STALE, the 8 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under MP-45, MP-47, MP-50 and MP-52 to MP-56, where their state lives (MP-52's
    cross-server friend request is ticked there; none was run in this task). The list now names
    the catalogue features.
- [11-28-2026] (20:26:34) `feat/feature-mail-item-limit-types`: `MailBody.item_limit_type` (6),
  stored on `Mail` and `NewMail` and round-tripped through `MailBin`; `Mailbox::claim` makes one
  claim per item limit type (`a_claim_takes_one_request_per_item_limit_type`), and `grant_op`
  sets `GrantItems.item_limit_type` (`a_claim_grants_under_the_item_limit_type_the_mail_was_sent_with`),
  as official `takeMailAttachment` grants each mail under its type (065). Said seen failing on a
  `todo!()` stub first, but the branch's commits hold no stub, so the history shows only the
  finished tests. No in-game check of its own (065's FEA-72).
- [11-28-2026] (20:48:04) Review fixes, same branch: a claim any of whose appends fails now fails
  whole (rules above; `a_claim_that_settles_part_of_its_mails_answers_what_it_confirmed` becomes
  `a_claim_that_settles_part_of_its_mails_answers_the_failure`), and
  `a_claim_over_two_item_limit_types_appends_one_grant_per_type` pins a mixed claim's two appends.
  Neither was seen failing first. No in-game check of its own (065's FEA-72).
- [11-29-2026] (00:06:35) `feat/player-item-limit-type-sources`: `MailBody.reason_type` (7), stored
  on `Mail` and `NewMail`; `Mailbox::claim` makes one claim per item limit type and reason, and
  `grant_op` grants under the mails' reason, `MAIL_ATTACHMENT` when it is 0, as official
  `takeMailAttachment` (`a_claim_grants_under_the_reason_the_mail_was_sent_with`, written with the
  change and not seen failing first). No in-game check of its own (065's FEA-72).
- [11-29-2026] (01:39:59) Fixes on the same branch: the reason is a `GrantReason`, read once from
  the body or the saved bin; 0, or a code past `i32` the game's executor would park (logged),
  reads as `MAIL_ATTACHMENT`, so `grant_op` passes it through. The reason test now claims each
  mail alone instead of leaning on claim order. The new mailbox and bin tests were seen failing
  on a `todo!()` stub first.
- [12-06-2026] `fix/player-core-global-mail-revoke` (D-32, PLT-208): a revoke left the delivered
  copies in every mailbox. Official 3.4's muip deletes a mail by its ticket in each mailbox
  (`MAIL_DEL_OP_MUIP_BY_TICKET`), read, claimed or not, and tells the online game
  (`notifyRedisMailChange`). `Mailbox::drop_revoked` now drops each copy of a revoked global mail
  on the mailbox's next `list`, `update` or `claim` (a copy being claimed waits for its claim),
  and the revoke publishes `R.game.mail.global` as a send does (Global mail above). Tests seen
  failing on a `todo!()` stub first: `a_revoked_global_mail_drops_every_copy_but_one_being_claimed`,
  `a_revoke_removes_delivered_copies_and_tells_every_game_to_refetch`. PLT-208's check stays
  unticked for a rerun.
- [12-06-2026] Review fixes, same branch: a copy an `update` or `claim` drops now reaches the game
  in `NewMailNotify.dropped_ids` (transport field 3), and a process that sees a peer's
  `mail.global.changed` tells the games again once its list is cleared, so a refetch that read a
  stale list is followed by one that reads the new one (Global mail above). The co-op move gap is
  recorded there and in `docs/release/KNOWN_ISSUES.md`. Tests seen failing first (no push, and a
  `todo!()` stub): `an_update_pushes_the_revoked_copies_it_drops_to_the_game`,
  `a_peers_global_change_is_told_to_the_games_once_this_cache_forgets`,
  `its_own_global_change_is_not_told_to_the_games_twice`.
- [12-13-2026] (00:40:00) 095 phase 10 (`feat/multi-region-wide-services`, PLT-366): activity,
  blueprint and mp are replicated on every multi, match is partitioned by match id (Services and
  startup, Calendar and activity service). `serve_topic_in_order` takes its `Delivery`, the mp
  topics a fanout. Tests seen failing first: lease
  `a_replicated_service_is_served_by_every_multi_at_once_without_a_lease`, activity
  `a_peers_save_first_reloads_and_applies_the_edit_again`,
  `a_peers_set_reaches_this_copy_through_its_notice`,
  `a_copy_that_missed_a_notice_reads_the_calendar_again_after_a_minute`, mp
  `every_copy_hears_each_listing_so_either_answers_alone`,
  `a_copy_joining_a_live_one_answers_only_after_a_refresh_and_with_what_it_heard`,
  `a_warming_copy_answers_at_once_when_node_drops_the_live_one`, lib
  `two_multis_answer_the_region_services_alike_and_split_the_match_pools`, run
  `two_multis_on_jetstream_share_the_directory_and_split_the_match_pools`.
- [12-24-2026] (03:55:00) Saves whose answer is lost (`fix/multi-lost-save-reply`, PLT-122). A brief
  save took the database 12 s: multi gave up after 5, dbgate still wrote version 118, and multi kept
  117, so the next brief was sent as 118 too and refused as stale. `BlobStore::save` now sends the
  same bytes again on a timeout, `save_record` evicts the slot of a stale or unanswered save, and
  `edit_record` reloads and edits again on a conflict; mail and social go through it. The player,
  block and home saves were sound already: every save has a version of its own, an equal one is
  written again, and a stale answer at or below the highest version sent counts as saved.
