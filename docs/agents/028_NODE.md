# Human - Node

"New `node` binary, registry only"

"`multi` should emulate the `multiserver`. You will need to add your own `nodeserver`."

"make a best judgement call"

"Official transfer"

"Multi-region by design"

---

# Agent - Node

## Scope

Builds `src/open-shen-node` (library plus thin `main.rs`), one per region, and the `presence`
client helper in `crates/open-shen-transport` that every regional server runs against it, and
that sdk and dispatch run once per region they serve. Node holds (in memory until 095 phase 11,
now in the region's JetStream bucket; see "State in the region's bucket"):

- the server registry: every regional server instance, its endpoints, load and liveness, plus
  listing-only entries for the global servers (sdk, dispatch) that register with every region's
  node they serve;
- the region's command table: the custom commands each game server reports with its
  registration (034);
- the online map: uid to game server, with login state and the login epoch;
- the home map: home owner uid to the game server hosting that home;

and decides: login race arbitration (the replacement of the official `login_rand`
compare-and-set), which game server a new login or a transfer goes to, where a kick goes, and how
the maps are rebuilt after node restarts. It also holds logins of one uid on request (raw save
import). Servers built from different protocol revisions register side by side: command ids are
stable across builds (`008_PROTO_REPO`), so node compares no schema. The bootstrap may host the
socket hub in node's process (`012_TRANSPORT_BACKENDS`, `022_SERVER_FACADE`).

Human decisions this plan follows, in the ledger's words: node is a registry only (service
registration, the uid and home to game server online map, login race arbitration, game choice
for the gate) and routing itself is the broker; multi emulates the official multiserver, and Open
Shen adds its own nodeserver; shared state was delegated, so node holds it in memory with no
Redis; a co-op transfer saves the guest and re-points the gate session at the host's game; every
regional server belongs to a region and subjects are prefixed by it.

Left to other plans: the broker and subject grammar (`011_TRANSPORT_BROKER`); the gate's use of
these answers (`027_GATE_ROUTING`); the game's login, save-wait and logout sequence that sends the
status updates (`031_GAME_LOGIN_SAVE`); transfer and home visits (`033_GAME_COOP_TRANSFER`);
config loading and logging bootstrap (`022_SERVER_FACADE`).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Identity`, `ServerId`, `Incarnation`, `ServiceKind`,
  `Scope`, `Region`, `Rpc`, `Topic`, `Delivery`, `Context`, the catalogue's `R.node.*`,
  `R.<kind>.{id}.server.ping` and `R.game.{id}.player.kick` entries.
- `012_TRANSPORT_BACKENDS`: `BrokerConfig` (`heartbeat_interval_ms`); the hub is served by the
  bootstrap (022), not by node's code, and admits only clients that pass its shared-secret
  handshake (`broker.hub.secret_file`).
- `013_TRANSPORT_TUNNEL`: `SessionId`, `CloseReason`.
- `003_TYPES`: `Uid` (assumed newtype over `u32`).
- `022_SERVER_FACADE`: `ConfigDoc`, `ConfigError`, `open_shen_bootstrap::main`, the
  `load_config` and `run(config, broker, shutdown)` shape; the bootstrap serves the hub for node
  when `broker.hub.serve` is set, and serves `/metrics` from the process recorder.
- `010_INTERNAL_MESSAGES`: `node.proto` layout (package `open_shen.transport`), the rule that a
  shape only `open-shen-transport` schemas use stays in that crate rather than in
  `open-shen-common` (`Endpoint`, `ServerStatus` here), and the checked-in lock file of message,
  field number and type that a test compares.
- `003_TYPES`: `Retcode` (`SUCC`, `ANOTHER_LOGIN`).
- `034_GAME_COMMANDS`: the custom command list a game reports at registration; its
  `CommandInfo { name, aliases, usage, node, target }` maps one to one onto `node.proto`'s
  `CommandInfo` (below), which is the type node and `Presence` hold.
- `036_MULTI_SERVICES`: the `services` and `partitions` endpoints multi registers; node stores
  them verbatim.

## Design

### Crate layout

```
src/open-shen-node/
  Cargo.toml
  src/main.rs       open_shen_bootstrap::main(ServiceKind::Node, load_config, run) (022)
  src/lib.rs        load_config, pub async fn run, NodeConfig, NodeError
  src/config.rs     NodeConfig and validation
  src/store.rs      NodeStore: the only holder of node state; synchronous, takes `now`
  src/registry.rs   ServerRegistry (owned by the store)
  src/online.rs     PlayerTable and login arbitration (owned by the store)
  src/homes.rs      HomeTable (owned by the store)
  src/chooser.rs    game server choice
  src/epoch.rs      EpochClock
  src/service.rs    broker wiring: subscriptions, the select loop, timers, probes, replies
crates/open-shen-transport/src/presence.rs
```

`store.rs` is the one module that holds state (agent, per the shared-state decision). Handlers in
`service.rs` translate messages into `NodeStore` calls and results back into messages; they never
keep state of their own. A shared backend later replaces `store.rs` and nothing else. It is a
struct, not a trait, because there is one implementation.

### Process model

One task owns the `NodeStore` and handles every request, notify and timer in sequence (agent).
Sequential handling makes every store operation atomic, which is what the official server needed
Redis transactions for. The task never awaits a slow call while holding a decision: replies and
the kick publish are awaited inline (they only enqueue), and liveness probes run as child tasks
in a `JoinSet` that report back through an internal channel.

```rust
pub async fn run(config: NodeConfig, broker: Broker, shutdown: CancellationToken)
    -> Result<(), NodeError>;
```

`run`:

Since 095 phase 11 the steps below run once per lease term (see "State in the region's
bucket"); step 1 runs only when node keeps its state in its own process, and step 2 reads the
store back from the bucket when it holds one.

1. Refuse to start if another node already serves this region (one node per region; agent,
   accepted): request `R.node.server.list` with
   an `another_node_timeout_ms` timeout (5 s); any reply means a live node, fail with `NodeError::AnotherNode`. Only
   `NoResponders` or `Timeout` lets startup continue.
2. Build the store with a fresh `Incarnation`, in `Mode::Recovering`, its epoch clock seeded
   from wall-clock microseconds. A wall clock before 1970 fails with
   `NodeError::ClockBeforeEpoch` (agent): a clock seeded at 1 would refuse every re-announced
   epoch.
3. `serve` every `R.node.*` rpc and `subscribe` every `R.node.*` topic with
   `Delivery::Queue(node)`.
4. Publish `R.node.started` (`NodeStartedNotify`).
5. Loop on `tokio::select!` over every service and subscription, a 1 s `interval` that calls
   `store.expire(now)` and refreshes the gauges, the probe result channel, and `shutdown`. A
   tick over 3 s after the last one means node itself stalled (in the all-in-one every heartbeat
   stalls with it): `store.forgive_stall` first adds the gap less the 1 s interval to each
   record's `forgiven`, capped at its silence and at twice the TTL, and `forgiven` is left out of
   the silence until the next heartbeat (agent). Only heartbeats are forgiven: pending-login
   deadlines, holds and `Mode::Recovering` still count the stall (agent). A
   subscription that ends means the broker closed: `run` returns `NodeError::Broker(Closed)`
   (agent).

### Types

```rust
/// Per-uid login generation; replaces login_rand. Monotonic across node restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoginEpoch(NonZeroU64);

/// Per-owner hosting generation for homes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeEpoch(NonZeroU64);

pub struct EpochClock { next: u64, lead_limit: u64 }

impl EpochClock {
    /// Seeded from wall-clock microseconds so a restarted node never reissues an old epoch.
    pub fn new(wall_micros: u64) -> Self;
    pub fn issue(&mut self) -> u64;
    /// 2^32 above the clock as it started, fixed so no re-announce order can move it.
    pub fn lead_limit(&self) -> u64;
    /// Called with every re-announced epoch so new ones stay above them; false, changing
    /// nothing, for an epoch past `lead_limit`.
    pub fn observe(&mut self, seen: u64) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerState {
    Live,
    Draining,          // no new logins or homes are chosen here
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    pub current: u32,  // online players plus pending logins, as the game counts them
    pub max: u32,      // 0 = no limit
}

pub struct ServerRecord {
    pub identity: Identity,
    pub endpoints: Vec<Endpoint>,
    pub commands: Vec<CommandInfo>,   // game servers only (034); empty for every other kind
    pub load: Load,
    pub optimistic: u32,          // logins chosen here since its last heartbeat
    pub state: ServerState,
    pub last_seen: Instant,
}

/// Names in use: "kcp" (gate), "tunnel" (game), "services" and "partitions" (multi, 036).
pub struct Endpoint { pub name: String, pub address: String }
```

A gate's `kcp` address is `ip:port`, `[v6]:port` (bracketed IPv6 preferred; dispatch splits a
bare one on its last `:`) or `name:port` with a name of letters, digits, `-`, `.` and `_`;
dispatch skips anything else (025, 027).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    Pending,      // node granted a login; the game has not committed it yet
    Online,
    SaveWait,     // logged out, the game still holds unsaved data
}

pub struct PlayerEntry {
    pub state: PlayerState,
    pub epoch: LoginEpoch,
    pub game: ServerId,
    pub gate: Option<(ServerId, SessionId)>,
    pub pending: Option<PendingLogin>,
}

pub struct PendingLogin {
    pub deadline: Instant,
    pub previous: Option<Box<PlayerEntry>>,   // restored if the login never commits
}

pub struct HomeEntry { pub game: ServerId, pub epoch: HomeEpoch }

pub enum Mode {
    Recovering { until: Instant },
    Serving,
}
```

### Store API

`StoreConfig` holds the `[node]` durations as `Duration`s; `NodeConfig::store()` builds it.

```rust
pub struct NodeStore {
    incarnation: Incarnation,
    region: Region,
    config: StoreConfig,
    mode: Mode,
    servers: ServerRegistry,
    players: HashMap<Uid, PlayerEntry>,
    homes: HashMap<Uid, HomeEntry>,
    holds: HashMap<Uid, Instant>,      // uid -> hold expiry, independent of PlayerEntry
    epochs: EpochClock,
}

impl NodeStore {
    pub fn new(region: Region, incarnation: Incarnation, config: StoreConfig, now: Instant,
        wall_micros: u64) -> Self;

    pub fn register(&mut self, identity: Identity, endpoints: Vec<Endpoint>,
        commands: Vec<CommandInfo>, now: Instant) -> Vec<StoreChange>;
    pub fn heartbeat(&mut self, sender: &Sender, load: Load, state: ServerState, now: Instant)
        -> HeartbeatOutcome;
    pub fn unregister(&mut self, sender: &Sender) -> Vec<StoreChange>;
    pub fn mark_down(&mut self, id: ServerId, kind: ServiceKind, incarnation: Incarnation,
        reason: DownReason) -> Vec<StoreChange>;
    pub fn expire(&mut self, now: Instant) -> Vec<StoreChange>;
    pub fn list(&self, kind: Option<ServiceKind>) -> Vec<&ServerRecord>;
    /// The region's merged custom command table, one row per name.
    pub fn commands(&self) -> Vec<RegisteredCommand<'_>>;
    /// Live game servers that registered `name`, as a name or an alias, lowest id first.
    pub fn command_servers(&self, name: &str) -> Vec<ServerId>;

    pub fn login_begin(&mut self, gate: ServerId, session: SessionId, uid: Uid,
        intent: LoginIntent, now: Instant) -> Result<LoginGrant, LoginRefusal>;
    pub fn login_commit(&mut self, game: ServerId, uid: Uid, epoch: LoginEpoch)
        -> Result<(), CommitRefusal>;
    pub fn login_abort(&mut self, uid: Uid, epoch: LoginEpoch);
    pub fn player_status(&mut self, game: ServerId, updates: &[StatusUpdate]);
    pub fn reannounce(&mut self, game: &Sender, players: &[AnnouncedPlayer],
        homes: &[AnnouncedHome]) -> ReannounceOutcome;
    pub fn locate(&self, uid: Uid) -> Option<&PlayerEntry>;
    /// What `player.locate` answers: a pending relogin shows the entry it would replace.
    pub fn located(&self, uid: Uid) -> Option<&PlayerEntry>;
    pub fn hold(&mut self, uid: Uid, hold: Duration, now: Instant) -> Result<(), HoldRefusal>;

    pub fn home_claim(&mut self, game: ServerId, owner: Uid) -> HomeClaim;
    pub fn home_release(&mut self, game: ServerId, owner: Uid, epoch: HomeEpoch);
    pub fn home_locate(&self, owner: Uid) -> Option<ServerId>;

    pub fn online_count(&self) -> OnlineCount;
}

pub enum LoginIntent {
    Fresh,
    TransferToPlayer(Uid),
    TransferToHome(Uid),
}

pub struct LoginGrant { pub game: ServerId, pub epoch: LoginEpoch }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginRefusal {
    Recovering,
    NoGameServer,
    TargetOffline,
    StillOnlineElsewhere(ServerId),
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldRefusal { Online }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitRefusal {
    Superseded { current: LoginEpoch },
    NotPending,
}

pub enum HeartbeatOutcome { Known, Unknown, Superseded }

pub enum StoreChange {
    ServerUp(Identity),
    ServerDown { identity: Identity, reason: DownReason, players_purged: u32, homes_purged: u32 },
    RecoveryFinished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownReason { Unregistered, HeartbeatMissed, ProbeFailed, Restarted }

pub struct StatusUpdate { pub uid: Uid, pub state: ReportedState, pub epoch: LoginEpoch }
pub enum ReportedState { Online, SaveWait, Offline }

pub struct AnnouncedPlayer {
    pub uid: Uid,
    pub state: ReportedState,          // Online or SaveWait
    pub epoch: LoginEpoch,
    pub gate: Option<(ServerId, SessionId)>,
}
pub struct AnnouncedHome { pub owner: Uid, pub epoch: HomeEpoch }
pub struct ReannounceOutcome {
    pub conflicting_players: Vec<Uid>,
    pub conflicting_homes: Vec<Uid>,
    pub displaced_players: Vec<(ServerId, Uid)>,   // won from another game, kicked there
    pub displaced_homes: Vec<(ServerId, Uid, HomeEpoch)>,   // the loser's epoch, dropped there
}

pub enum HomeClaim {
    Granted(HomeEpoch),
    HostedElsewhere(ServerId),
}

pub struct RegisteredCommand<'a> { pub info: &'a CommandInfo, pub servers: Vec<ServerId> }
```

### Server registry

- `register(identity)`: nothing about the sender's protocol revision is compared, so a rolling
  upgrade runs old and new gates and games side by side (008's stable command ids).
  - A global identity (`Scope::Global`: sdk, dispatch) is accepted on `server.register` and
    `server.heartbeat` like a regional one, and is a listing-only entry: it appears in `list`
    (`server.list`) and `ServerChangedNotify`, is never chosen, never a kick or locate target,
    never probed with `server.ping` (011: global servers have no instance subjects), and goes
    down only on a missed heartbeat or `server.unregister`.
  - `commands` are kept for a game identity and replace the previous list on every register;
    any other kind sending a non-empty list gets it ignored with a `warn!`.
  - New id for that kind: insert, `ServerUp`.
  - Same id and incarnation: refresh endpoints and `last_seen` (a retry), no change emitted.
  - Same id, higher incarnation: the old incarnation is treated as dead (a restart is far more
    likely than a duplicate id); emit `ServerDown { reason: Restarted }` for the old one, purging
    its players and homes, then `ServerUp` for the new one. Log `warn!` naming both
    incarnations, so a real duplicate id shows up as repeated restarts in the log.
  - Same id, lower incarnation: the sender started before the registered process (011:
    incarnations are time-ordered), so node keeps the registered entry, changes nothing and still
    answers `SUCC`; the sender's first heartbeat gets `Superseded` and it stops (human). This is
    the node restart case where an old process and its replacement both re-register. A host
    clock stepped back between two starts gives the newer process the lower incarnation, so it
    is the one superseded; accepted risk (agent): a restart outlasts any NTP step, and the
    operator sees the `Superseded` shutdown in the log.
- `heartbeat(sender)`, compared with the registered incarnation for that id:
  - unknown id: `Unknown` (the sender re-registers).
  - lower incarnation: `Superseded` (the sender shuts itself down rather than leave two processes
    fighting over one id, see presence).
  - higher incarnation: `Unknown` (agent), so the newer process re-registers and its register
    replaces the old record; recording its load against the old record would hide the restart.
  - equal: record load and state, reset `optimistic`, `Known`.
- `expire(now)`: servers whose `last_seen` is older than `server_ttl` (15 s) go down with
  `HeartbeatMissed`. Pending logins past their deadline are rolled back. `Recovering` whose
  `until` has passed becomes `Serving` with `RecoveryFinished`.
- Every `ServerDown` of a game purges every `PlayerEntry` and `HomeEntry` whose game is that
  server. `service.rs` publishes `ServerChangedNotify` for every `ServerUp` and `ServerDown`.

### Login arbitration

Official behaviour, which this replaces: the gate read the player's status from Redis, picked the
game server (reusing the recorded one when the player was online), stamped a random `login_rand`,
and the game server applied a compare-and-set on `login_rand` before loading. A failed set failed
the login. Status was deleted only after the save finished, so a player was never loaded twice.

Here node is the single serialised owner of the map, so a race is settled when the request
arrives, and the epoch carries the result to the game.

`login_begin(gate, session, uid, intent, now)`:

1. `Mode::Recovering` refuses with `Recovering`. A live hold on `uid` refuses with `Held`; the
   gate answers it `WAIT_OTHER_LOGIN`.
2. Drop the existing entry if its game is not a live registered server.
3. Pick the target game:
   - `Fresh` with an entry in any state: the entry's game. Online means a relogin the game
     resolves itself (it disconnects the old session with `CloseReason::ServerRelogin`); SaveWait
     means the game loads from its save-wait cache; Pending means a second login racing the
     first, and both go to one game.
   - `Fresh` without an entry: `chooser.choose()`, or `NoGameServer`.
   - `TransferToPlayer(host)`: the host must have an `Online` entry, else `TargetOffline`. If the
     guest has an `Online` or `SaveWait` entry on a different game, refuse with
     `StillOnlineElsewhere(that game)`: its data is not saved yet and loading it on the host's
     game would load stale data. A `Pending` guest is checked through its `previous` entry, the
     unsaved data a relogin has not replaced yet (agent). The guest's game sends its `Offline`
     status after the save, then tells the gate to transfer (`033_GAME_COOP_TRANSFER`).
   - `TransferToHome(owner)`: the home's game if hosted; else the owner's game if the owner is
     `Online`; else `chooser.choose()`. The same `StillOnlineElsewhere` check applies.
4. `epoch = epochs.next()`. Replace the entry with `Pending` on the target game and this gate
   session, keeping the old entry as `previous`, deadline `now + pending_login_ttl` (60 s, long
   enough for a dbgate load).
5. Add 1 to the target's `optimistic` load. Return `LoginGrant`.

`login_commit(game, uid, epoch)`:

- `Pending` with this epoch and this game: becomes `Online`, `pending` cleared. `Ok`.
- `Online` with this epoch and this game: `Ok` (a retried commit).
- Any other entry: `Superseded { current }`. No entry: `NotPending`. The game abandons that login
  and closes its session with `CloseReason::ServerRelogin`.

`login_abort(uid, epoch)` from the gate (client left mid-login) or the game (load failed): if the
entry is `Pending` with that epoch, restore `previous` or remove the entry.

`player_status(game, updates)`: each update applies only if the entry's epoch and game match;
stale updates are ignored at `debug!`. `Online` and `SaveWait` set the state; `Offline` removes
the entry. An update matching a `Pending` entry's `previous` applies to `previous` instead, so an
abort or expiry restores what the old session is now, not a ghost of it (agent).

Pending expiry restores `previous` (or removes the entry) exactly like an abort.

State machine for one uid:

```
(none)    --begin--> Pending
Pending   --commit(epoch)--> Online
Pending   --abort(epoch) | deadline--> previous entry, or (none)
Pending   --begin--> Pending (new epoch, same game)
Online    --begin--> Pending (new epoch, same game, previous = Online)
Online    --status SaveWait--> SaveWait
SaveWait  --begin--> Pending (same game, previous = SaveWait)
SaveWait  --status Offline--> (none)
Online    --status Offline--> (none)
Pending   --status(previous epoch)--> Pending, previous updated or dropped
any       --its game goes down--> (none)
```

### Game server choice

`Chooser` picks the live, non-draining game server with the lowest `current + optimistic`, below its
`max` when `max > 0`, ties broken by the lowest `ServerId` (agent, accepted). The official balancer
bucketed servers by two load thresholds and picked randomly inside the lowest bucket, adding a fixed
load per pick until the next report. Least-loaded with the same optimistic add spreads a login burst
evenly without randomness, which keeps tests deterministic.

```rust
pub(crate) fn choose(servers: &ServerRegistry) -> Option<ServerId>;
```

### Kick routing

`R.node.player.kick` (`KickPlayerReq { uid, reason }`): if the uid has an entry in any state,
publish `KickPlayerNotify { uid, reason }` to `R.game.{entry.game}.player.kick` and reply
`KICKED`; else reply `NOT_ONLINE`. The game closes the session on its tunnel with the reason and
later reports `Offline`. Every kick goes through node, so admin, sdk and game never look a player
up first and never need to know where a player is to kick them.

An account ban or delete needs no node step: sdk publishes `G.sdk.account.changed`, each game
kicks its own online players of that account and each gate closes the sessions not yet in a game
(023, 027, 031). Node does not know accounts.

`R.node.player.hold` (`HoldLoginsReq { uid, hold_ms }`, queue group node) from admin and dbgate's
import path (029, 035): an `Online`, `SaveWait` or `Pending` entry refuses with
`HoldRefusal::Online` (`ANOTHER_LOGIN`); otherwise the uid is held until `now + min(hold_ms, 60 s)`
and `SUCC`. A second hold extends it. `expire(now)` drops passed holds.

Locating, for pushes and co-op applies: `R.node.player.locate` takes a list of uids and returns
the entries it has, a `Pending` one as `PLAYER_PRESENCE_PENDING` (human). A pending relogin
answers with the entry it would replace (its presence, game, gate and session) while that entry
exists, so a player still in its world reads as online until the relogin commits; only a login
with no previous entry is `PENDING` (human, open question 3). Node never forwards a push itself.

### Command table

Composed game servers may carry different custom commands, and a rolling upgrade mixes builds
(008), so each game reports its custom `CommandInfo` list in `RegisterServerReq.commands` (034;
stock commands are on every game and are not reported). Node keeps the list on the game's record
and drops it with the record when the game goes down.

- `R.node.commands.list` (`ListCommandsReq {}`): the region's merged table, one row per name with
  every live game that registered it, for 034's `RemoteCommands`, which the console refreshes
  from it every 30 s. When two games report the same name with different info (a rolling upgrade
  changed its usage), the row carries the info of the lowest server id and node logs a throttled
  `warn!` naming both (agent).
- `R.node.command.servers` (`CommandServersReq { name }`): the live game servers that registered
  `name` as a name or an alias, lowest id first, for 035's router; an empty list means no game has
  it.

### Homes

`home_claim(game, owner)`: no entry, or an entry whose game is down: grant to `game` with a new
`HomeEpoch`. Entry on `game` already: grant again at a new epoch, so a release that game sent
before this claim can't match it. Entry elsewhere: `HostedElsewhere`. `home_release` removes
the entry when game and epoch match.

### State in the region's bucket (095 phases 11 and 12)

Human, 2026-12-12: all node state moves into JetStream KV, reopening 001's "no Redis" decision
(095 section 11), and node scales by uid partitions over leases (64 by default, 1 in the
all-in-one; a failover of about 15 s is accepted).

- **Placement.** The in-process broker keeps the bucket on its bus, with the local lease: the
  all-in-one behaves as before. The hub broker, or NATS without `jetstream_domain`, keeps a bucket
  of its own process (`StateKv::in_memory`), with the local lease and the one-node check, and logs
  a warning that no second node is possible. NATS with `jetstream_domain` opens `[node] buckets`
  state buckets (`<region>_node`, then `<region>_node_1` on; at most one per partition) and the
  lease bucket `<region>_node_leases` (`[broker.nats] lease_ttl_ms`), and every node runs
  `Leases::split` for service `uid` over `[node] partitions` partitions (`PartitionMap::of_uid`,
  uid modulo the count). Partition k's keys and its lease fence live in bucket `k % buckets`.
  Every node of a region must set the same count and buckets; the region compose file sets 64
  partitions and keeps the default of one bucket, as eight measured no faster on one NATS server
  (095 progress). A local lease wins every partition at once.
- **Layout check.** `meta` (bucket 0) names the partition and bucket counts it was written for. A
  node refuses to serve (`NodeError::Refused`, the process exits) when they differ from its config,
  and when `lease.node.0` is live in the lease bucket under a numeric owner: that is a node from
  before partitions, which serves every uid. It checks at start, every 2 s, and when it takes
  partition 0. Partition 0's owner holds `lease.node.0` itself, as `uid-<id>-<incarnation>`, reading
  it each lease tick and refreshing one any partition 0 owner left, so an old node started later
  stands by instead of stopping every new one. A `meta` from before partitions (no count) is taken
  over, never refused.
- **Partitions.** A node owns the uid state (`online`, `home`, `hold`) of the partitions it
  leases and keeps only those in its `NodeStore`. On `Won` it reads that partition off the loop
  (`NodeKv::load` in a task, 8 at once; one scan of `p<k>.`, entries under another partition's
  uid skipped) while its served partitions keep answering, then puts the entries in the store,
  subscribes `R.node.p<k>.relay` and serves it. On `Lost` it stops a read in flight, or drops the
  relay subscription and forgets the partition's entries without writing them. A failed write
  drops the partition and reads it back under the same tenure, or drops it for good once
  `Fenced`. A partition read three times without success, or a `meta` that cannot be decoded,
  gives every lease up (`Ended::GiveUp`): the runner releases them, waits one lease ttl so
  another node can win, then contends again. A corrupt `meta` is refused rather than replaced,
  since a fresh `epoch_base` could hand out epochs games already hold.
- **Recovery per partition.** A partition read back empty refuses logins for its uids alone
  (`NODE_RECOVERING`) for `recovery_window` from the moment node asks games for them:
  `R.node.reannounce.ask` (`NodeReannounceNotify`, the partition count and the partitions).
  Takeovers within 200 ms share one ask, one `node.resync` and one `node.started`.
- **Routing.** Callers are unchanged: every uid request stays on the node queue group. The node
  that gets one answers it when it owns the uid's partition, and otherwise relays it to
  `R.node.p<k>.relay` (`NodeRelayReq`: the original sender, the operation and its body), whose
  owner answers as if the sender had asked it, through `NodeRelayRsp`, or with the envelope's
  status for a refusal. The relaying node answers the caller from a spawned task, so the extra hop
  is one round trip between nodes and never blocks its loop. No owner gives `NoResponders`, which
  the caller gets as `Unavailable` ("partition is moving, retry"). A request a node got relayed
  is answered there or refused, never relayed on for itself; the one further ask is a transfer's
  lookup of its target, below. The uid notifies (`login.abort`, `player.status`,
  `player.nickname`, `home.release`) fan out to every node, each applying the uids it owns, so a
  game's batch of statuses needs no splitting.
- **Scatter-gather.** `player.locate`, `player.count`, `player.online` and `player.reannounce`
  answer the node's own partitions and ask every other node once, on its `R.node.<id>.gather` with
  the partitions its leases hold (read from the lease bucket every lease tick). That node answers
  for each of them it serves in one reply (`NodeRelayRsp.partitions`), walking its store once. A
  partition left unanswered (mid-move, owner unknown) is asked again 150 ms later on its own relay
  subject. The whole gather ends by half the broker's `request_timeout_ms`, so a node that never
  answers leaves its partitions unanswered instead of timing the caller out. One nobody answers is
  left out of a count, list or re-announce and named in the reply's `missing_partitions`; a game
  re-announces those uids again later. A locate naming a uid in one fails `Unavailable` instead,
  since its callers would read the uid as offline. The parts are merged once the local part's batch
  is saved.
- **Transfers across partitions.** A login transferring to a host or home in a partition another
  node owns asks that owner first (`player.locate`, plus `home.locate` for a home) in a spawned
  lookup, then begins with the answer (`Remote`): the host's game while online, else the home's
  game, the owner's game, then the chooser. The guest's own entry is still decided in its own
  partition, serially. The lookup is a read, not fenced on the target's partition: if that
  partition moved to this node meanwhile the begin decides from its own store; if the host moves
  after the answer, its game refuses the transfer as it would one to a host who just logged off.
- **Registry.** Region-wide, kept by every node. `server.register`, `server.heartbeat` and
  `server.unregister` fan out to every node, each applying them to its own copy, so the chooser runs
  against live loads everywhere. Liveness is decided by partition 0's owner alone: only it expires
  silent servers and probes on `server.unreachable`, answers registrations and heartbeats (the
  others `Responder::pass`), writes `server.*` under partition 0's tenure, and publishes
  `node.server.changed` and `node.sdk.back`. Every other node applies each down it publishes
  (`NodeStore::apply_down`, the incarnation checked), purging that game's entries in its own
  partitions, so a node that missed heartbeats never purges a live game. A server silent past
  `server_ttl` on another node is checked against its stored record once per ttl, and dropped there
  only once partition 0's owner deleted or replaced that record (a down notify it missed). Taking
  partition 0 compares its copy with the stored records: a stored incarnation the copy holds no
  newer one of is taken as stored (a registration or restart the copy missed, a restart purging the
  old process's entries), one the copy holds newer is published down, and each server registered
  meanwhile is published up; then the copy is written over them. A node reads the stored records
  once at start, after subscribing, each heard a third of `server_ttl` before; one that hears a
  heartbeat from a server its copy never saw register (or a login commit from one) reads that
  server's record from the bucket; a newer incarnation replaces the held one and purges only the old
  process's entries, those committed before the read began. Considered and set aside: a watch on
  `server.>`, which would need a heartbeat written per server every 5 s for the loads, and each node
  writing its own servers' entries with compare-and-set, which leaves no single writer for the
  expiry.
- **Keys** (values in transport's `kv.proto`; times are wall-clock unix ms; `k` is the uid's
  partition, stored in bucket `k % buckets`):

  | Key | Value | Written by |
  |---|---|---|
  | `meta` | `NodeMetaBin`: node incarnation, partition and bucket counts | partition 0's owner, when missing |
  | `server.<kind>.<id>` | `NodeServerBin`: incarnation, endpoints, commands, status, load | partition 0's owner |
  | `p<k>.meta` | `NodeMetaBin`: `epoch_base`, `epoch_floor` | partition k's owner, at every load |
  | `p<k>.online.<uid>` | `NodePlayerBin` with `pending_until_ms`, a replaced entry as `NodePreviousBin` | partition k's owner |
  | `p<k>.home.<uid>` | `NodeHomeBin`: game, epoch | partition k's owner |
  | `p<k>.hold.<uid>` | `NodeHoldBin`: `until_ms` | partition k's owner |

  A delete writes a marker JetStream drops after `DELETE_MARKER_TTL` (1 s, per-message ttl), so
  the takeover scan reads live keys only. Each scan step has its own timeout, so a large scan that
  keeps moving is never cut off. Phase 11's unpartitioned keys are ignored: its `meta` names no
  partition count, so the first partition 0 owner writes a new incarnation and games re-announce.
  Every other partition loads only once `meta` names this node's partition and bucket counts: it
  waits while `meta` is missing or from phase 11, and refuses other counts, so two layouts never
  serve side by side. It waits before taking one of the 8 load slots, so partition 0's own read
  never queues behind the partitions waiting on it.
- **Group commit.** The store stays the synchronous `NodeStore`; messages still apply one at a time.
  The loop takes every message ready at once (up to `MAX_BATCH`, 1024) into a batch, then
  `kv::write_owned` writes the changed keys of every owned partition, each numbered by its first
  change, oldest first, in atomic batches of `BATCH_WRITES` (500, enforced by
  `StateKv::write_grouped`) that carry one fence check per partition they touch, each state bucket
  on its own and all buckets at once, and only then sends what the batch's messages held back:
  server changes and kicks, then each reply. A write that would store the bytes already stored is
  skipped (`NodeKv::stored`), which drops refused commits, stale statuses and unchanged nicknames.
  That cache holds every key of the partition, read at load even when it opened empty, so a delete
  is skipped only for a key that isn't there. A fenced batch hands the rest to each partition's own
  write, 8 at once, tried twice more (200 and 400 ms later, never after `Fenced`), all cut off 2 s
  on; any other failure is JetStream's, so the batch is tried twice more the same way, then every
  partition of that bucket fails at once and is read back. Then every message whose partition's
  changes landed up to its own is answered as saved, the rest `Unavailable`. A message reading or
  changing every owned partition (reads, the registry's purges) waits for all of them, and fails
  when any partition was lost after it was handled. A single message changing more than 500 keys (a
  game's purge, a big re-announce) can still land in part. A `Lost` already sent by the lease guard
  (its local deadline, half a ttl after the last renew) fails that partition's replies and every
  read handled before it, so an old owner answers nothing past its deadline.
- **A commit answered `Unavailable` may have landed.** The game then aborts the login, so an
  abort from the game holding the entry drops it even once committed; a gate's abort still only
  rolls back a pending login. Within one epoch a status never moves back (a resent online after a
  save-wait is ignored).
- **Wall clock in the bucket.** Pending deadlines and holds store their wall-clock end, so a
  failover does not stretch them; node hosts need NTP (DEPLOYING). Server liveness is not stored:
  every server read back, at start or adopted by partition 0's next owner, counts as heard a
  third of `server_ttl` before the read, as its heartbeats may have gone unanswered, and the
  first expiry runs one tick after a node starts. A live server heartbeats again well inside the
  two thirds left; one that died or unregistered while no node kept the registry stays listed for
  them unless a probe takes it down.
- **Epochs.** Each partition keeps its own `epoch_base`, the wall clock in microseconds when its
  `p<k>.meta` is first written, so new epochs stay above the wall-clock ones games hold, and a uid
  never changes partition. Each load first rewrites `p<k>.meta`, whose revision tops every
  earlier write in its bucket, and raises the node's one clock to `epoch_base + revision + 1`,
  the stored `epoch_floor` and every stored epoch of the partition plus one. After each commit
  the clock is raised to `epoch_base + newest revision + 1`. A batch can issue more epochs than
  it writes keys, a re-announced epoch can run the clock past the revisions, and another
  partition's later base or busier bucket runs the shared clock ahead of this one's; in each case
  the commit stores `epoch_floor` 2^20 above the clock in that partition's meta before any reply
  carries those epochs. So a partition's next owner issues epochs above every one its former owner
  issued.
- **Node incarnation.** Stored in `meta` and kept while the bucket lives, so a takeover publishes
  `node.started` under the same incarnation and no server re-registers or re-announces. A missing
  `meta` gets a new incarnation (the node's own on its first, a random one after it announced),
  and the re-announce of the next section repairs every partition, each read back empty and
  recovering.
- **Resync.** Status, abort and home release are notifies nobody acknowledges, so one sent while
  no node owns the uid's partition, or held in a batch whose write failed, is lost, and the game
  never re-announces under the kept incarnation. Partitions read back from stored state publish
  `R.node.resync` (`NodeResyncNotify`, the partition count and those partitions); a game resends
  what it sent in the last 60 s for uids in them (`login::resend`), each player's newest status
  only. Every resent notify carries its epoch, so node ignores the ones it already applied. A
  gate's abort is not resent: the pending login it leaves expires.
- **Plugins.** `Presence` raises online and offline per node from its own partitions; a lost
  partition's players are dropped without an offline event, and its new owner raises them online
  again.

### Recovery after node restarts

This section now covers a node that starts without stored state (the all-in-one, the hub broker,
NATS without `jetstream_domain`, or a lost bucket).

1. Each partition opened empty refuses logins for its uids with `Recovering` for
   `recovery_window` (10 s, twice the heartbeat interval; agent, accepted) from node's
   re-announce ask; the gate shows the client a retry. A transfer to a host or home in it is
   refused the same way, and a home claim or lookup for its uids fails `Unavailable`, as its
   empty state would hand a home another game still hosts to a new one; so does a locate naming
   one of its uids, which would read as offline. Every other operation works.
2. When the incarnation is new it publishes `R.node.started` alone, since every game then
   re-announces everything; otherwise it publishes `R.node.reannounce.ask` naming the empty
   partitions, once more halfway through their window for a game that missed it. Every presence
   client re-registers when it sees a new node incarnation on `node.started`, or on any heartbeat
   answered `Unknown`, and reports a restart on a `Known` heartbeat naming a new incarnation.
3. Each game, on `PresenceEvent::NodeRestarted` (a node restart, or node expiring this server
   past `server_ttl`) or an ask, sends `ReannounceReq` with every player it holds in the asked
   partitions (Online and SaveWait, with epochs and gate sessions) and every home it hosts there,
   in one request. Partitions the answer names in `missing_partitions` are
   announced again after 1 s, then 2, 4 and on up to 30 s, until every one answered; a new ask
   joins what is still owed and goes out at once.
4. A re-announce from a game this node hasn't seen register (unknown, or a newer incarnation)
   takes nothing and names its partitions in `missing_partitions`, so the game sends them again;
   one from an older incarnation is superseded and answered with nothing missing.
   `reannounce` inserts missing entries and calls `epochs.observe` on each epoch, `Offline`
   players' included. An epoch more than 2^32 above node's clock is refused and logged (human),
   every entry measured against the clock as node started (`EpochClock::lead_limit`), so neither
   entry order nor the order of games can change the outcome (agent). A refused epoch
   does not move the clock, and its uid comes back in `conflicting_players` (or the owner in
   `conflicting_homes`) so the game kicks it, or unloads the home once 033 settles how, rather
   than hold what node does not know (agent). A refused `Online` or `SaveWait` player is
   recorded `SaveWait` on the announcer at the refused epoch, with no gate, unless a pending
   login or another live game holds the uid (agent): the kicked player's save is in flight, so
   no other game may load it, and the game's `SaveWait` and `Offline` statuses carry that epoch.
   A refused home the announcer holds is dropped; a refused `Offline` player is only left
   unobserved. One `warn!` per re-announce counts the refused entries and
   names the first 16 uids and the first 16 home owners (agent). If an entry
   already exists for another game (two games both claim a uid), the higher epoch wins and the
   loser's uids come back in `conflicting_players`; that game kicks them with
   `CloseReason::ServerRelogin`. When the announcer wins over another live game, that game is not
   the one replied to, so node publishes `KickPlayerNotify` with `ServerRelogin` to its
   `R.game.{id}.player.kick` for each displaced uid (agent). Homes are resolved the same way; a
   home taken from another live game is announced to that game with `DropHomeNotify` on
   `R.game.{id}.home.drop`, carrying the loser's own epoch (human). Node only hands lost homes
   back, as `conflicting_homes` or `DropHomeNotify`; how the game unloads them is blocked on
   033's open questions 1 and 2 (a save before the unload, and where the players inside go).
5. When a partition's window ends node serves its logins. A game that re-announces late still
   merges, with the same conflict rule.

Gates and other servers hold no state in node beyond their registration, so re-registering is all
they do.

### Liveness probes

`R.node.server.unreachable` (`ServerUnreachableNotify { kind, server_id, incarnation }`) from a
gate or game that just failed to reach a peer: a report naming a global identity is ignored at
`debug!` (it has no instance subject to probe). Incarnation 0 means whichever incarnation node has
registered for that id (human): a gate whose `tunnel.open` met `NoResponders` never learned it
(013). Otherwise, if that incarnation is registered and no probe is already running for it, spawn
a probe that requests `R.<kind>.{id}.server.ping` with
`probe_timeout` (2 s), up to `probe_attempts` times (3). Each attempt takes at least the timeout.
`NoResponders` or `Timeout` on every attempt sends `ProbeFailed` back to the node task, which
calls `mark_down(.., ProbeFailed)`. A reply ends the probe with no change. This removes a dead
game from the map within about 4 to 6 s of the first gate noticing, instead of after the 15 s
heartbeat TTL.

### Presence helper (in `open-shen-transport`)

```rust
pub struct Presence { task: JoinHandle<()>, shutdown: CancellationToken }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceEvent {
    Registered { node: Incarnation },
    NodeRestarted { node: Incarnation },
    Superseded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadReport { pub load: Load, pub state: ServerState }

impl Presence {
    pub fn start(
        broker: Broker,
        region: Region,                   // whose node; a global server runs one per region
        endpoints: Vec<Endpoint>,
        commands: Vec<CommandInfo>,       // a game's custom commands (034); empty elsewhere
        load: watch::Receiver<LoadReport>,
        heartbeat_interval: Duration,
    ) -> (Self, mpsc::Receiver<PresenceEvent>);
    /// Waits for the task to publish UnregisterServerNotify; a superseded one publishes nothing.
    pub async fn stop(self);
}
// Drop cancels the task, which still unregisters on its way out (agent).
```

`Load`, `ServerState` and `Endpoint` are defined in `open-shen-transport` next to `Presence`,
since both node and every client use them; node re-uses them (the type blocks above show them for
reading order).

Loop: register (retry every heartbeat interval until a reply), emit `Registered`; then every
interval send a heartbeat with the latest `LoadReport`. Every register reply carries node's
`server_ttl_ms`; a heartbeat interval over half of it is logged at `error!` naming both keys, on
every server (027's open question 1, human). The server keeps running (agent): node, not the
server, decides when it is down, and a 0 TTL (node said none) is not checked.

- `Known`: nothing.
- `Unknown`: re-register, and once node answers emit `NodeRestarted`, even when its incarnation
  is unchanged (human): `Unknown` always means node dropped this server's players and homes,
  after a restart or after expiring it past `server_ttl`, so a game must re-announce. The event
  keeps its name rather than gaining a variant (agent), since both cases ask the game for the same
  re-announce. The event stays owed until either the register reply or the next `Known`
  heartbeat arrives (agent), since a lost reply to a register node did apply is followed by
  `Known`, never another `Unknown`.
- `Superseded`: emit `Superseded` and stop. The server logs `error!` and shuts down: a newer
  process owns its id.
- `NoResponders` or `Timeout`: throttled `warn!`, keep going.

Events never block the loop (agent): one the full channel cannot take is dropped with a `warn!`,
since a server that keeps the receiver but never reads it would otherwise stop the heartbeats.
A stop during the first register still publishes the unregister, as a register whose reply timed
out may have reached node.

It also subscribes to `R.node.started` (fan-out) and re-registers at once on a new incarnation;
a notify naming the incarnation it already knows changes nothing.

The loop's `select!` is `biased` in the order shutdown, `R.node.started`, tick (agent): when every
heartbeat waits out the request timeout the tick is due on every pass, so anything ordered after
it, or picked at random against it, can wait forever.
A global server (sdk, dispatch) runs one `Presence` per region it serves (dispatch: its configured
regions; sdk: the config key `sdk.regions`, 023), each against that region's node, with its
`Scope::Global` identity in the envelope (011). It registers for the listing only; nothing ever
addresses it by instance, every global subject being served by its queue group.

### Messages (`node.proto`, layout per `010_INTERNAL_MESSAGES`)

The sender's identity always comes from the envelope, never from a body field.

Everything below is `node.proto`, package `open_shen.transport`. `Endpoint` and `ServerStatus`
stay here too: only `open-shen-transport` schemas use them, and `open-shen-common` holds shapes
several crates share (001, 010).

```proto
// node.proto
message Endpoint { string name = 1; string address = 2; }
enum ServerStatus { SERVER_STATUS_NONE = 0; SERVER_STATUS_LIVE = 1; SERVER_STATUS_DRAINING = 2; }

message ServerInfo {
  uint32 kind = 1; uint32 server_id = 2; fixed64 incarnation = 3;
  repeated Endpoint endpoints = 4; uint32 load = 5; uint32 max_load = 6; ServerStatus status = 7;
}
message RegisterServerReq {
  repeated Endpoint endpoints = 1;
  repeated CommandInfo commands = 2;   // game servers only
}
enum CommandTargetRule {             // 034's TargetRule
  COMMAND_TARGET_RULE_NONE = 0; COMMAND_TARGET_RULE_SERVER = 1;   // SERVER is TargetRule::None
  COMMAND_TARGET_RULE_PLAYER = 2; COMMAND_TARGET_RULE_ONLINE = 3;
}
message CommandInfo {
  string name = 1; repeated string aliases = 2; string usage = 3;
  string node = 4;                     // permission node
  CommandTargetRule target = 5;
}
message RegisterServerRsp { int32 retcode = 1; fixed64 node_incarnation = 2; uint64 server_ttl_ms = 3; }
message ServerHeartbeatReq { uint32 load = 1; uint32 max_load = 2; ServerStatus status = 3; }
enum HeartbeatResult {
  HEARTBEAT_RESULT_NONE = 0; HEARTBEAT_RESULT_KNOWN = 1; HEARTBEAT_RESULT_UNKNOWN = 2;
  HEARTBEAT_RESULT_SUPERSEDED = 3;
}
message ServerHeartbeatRsp {
  int32 retcode = 1; HeartbeatResult result = 2; fixed64 node_incarnation = 3;
}
message UnregisterServerNotify {}
message ListServersReq { uint32 kind = 1; }               // 0 = every kind
message ListServersRsp { int32 retcode = 1; repeated ServerInfo servers = 2; }
enum ServerChange { SERVER_CHANGE_NONE = 0; SERVER_CHANGE_UP = 1; SERVER_CHANGE_DOWN = 2; }
message ServerChangedNotify {
  ServerInfo server = 1; ServerChange change = 2; uint32 down_reason = 3;
}
message NodeStartedNotify { fixed64 node_incarnation = 1; }
message ServerUnreachableNotify {
  uint32 kind = 1; uint32 server_id = 2;
  fixed64 incarnation = 3;             // 0: whichever incarnation node has registered for that id
}
message ListCommandsReq {}
message RegisteredCommand { CommandInfo info = 1; repeated uint32 server_ids = 2; }
message ListCommandsRsp { int32 retcode = 1; repeated RegisteredCommand commands = 2; }
message CommandServersReq { string name = 1; }
message CommandServersRsp { int32 retcode = 1; repeated uint32 server_ids = 2; }

message LoginBeginReq {
  uint32 uid = 1; uint32 session_id = 2;
  oneof intent { bool fresh = 3; uint32 transfer_to_player = 4; uint32 transfer_to_home = 5; }
}
enum LoginOutcome {
  LOGIN_OUTCOME_NONE = 0; LOGIN_OUTCOME_GRANTED = 1; LOGIN_OUTCOME_NODE_RECOVERING = 2;
  LOGIN_OUTCOME_NO_GAME_SERVER = 3; LOGIN_OUTCOME_TARGET_OFFLINE = 4;
  LOGIN_OUTCOME_STILL_ONLINE_ELSEWHERE = 5; LOGIN_OUTCOME_HELD = 6;
}
message LoginBeginRsp {
  int32 retcode = 1; LoginOutcome outcome = 2; uint32 game_server_id = 3; fixed64 login_epoch = 4;
}
message LoginCommitReq { uint32 uid = 1; fixed64 login_epoch = 2; }
enum CommitOutcome {
  COMMIT_OUTCOME_NONE = 0; COMMIT_OUTCOME_COMMITTED = 1; COMMIT_OUTCOME_SUPERSEDED = 2;
  COMMIT_OUTCOME_NOT_PENDING = 3;
}
message LoginCommitRsp { int32 retcode = 1; CommitOutcome outcome = 2; fixed64 current_epoch = 3; }
message LoginAbortNotify { uint32 uid = 1; fixed64 login_epoch = 2; }

enum PlayerPresence {
  PLAYER_PRESENCE_NONE = 0; PLAYER_PRESENCE_ONLINE = 1; PLAYER_PRESENCE_SAVE_WAIT = 2;
  PLAYER_PRESENCE_OFFLINE = 3; PLAYER_PRESENCE_PENDING = 4;
}
message PlayerStatus {
  uint32 uid = 1; PlayerPresence presence = 2; fixed64 login_epoch = 3;
  uint32 gate_id = 4; uint32 session_id = 5;
}
message PlayerStatusNotify { repeated PlayerStatus players = 1; }
message AnnouncedHomeBody { uint32 owner_uid = 1; fixed64 home_epoch = 2; }
message ReannounceReq { repeated PlayerStatus players = 1; repeated AnnouncedHomeBody homes = 2; }
message ReannounceRsp {
  int32 retcode = 1; repeated uint32 conflicting_uids = 2; repeated uint32 conflicting_homes = 3;
}

message LocatePlayersReq { repeated uint32 uids = 1; }
message LocatePlayersRsp {
  int32 retcode = 1;
  repeated PlayerLocation players = 2;   // unknown uids are omitted
}
message PlayerLocation {
  uint32 uid = 1; PlayerPresence presence = 2; uint32 game_id = 3;
  uint32 gate_id = 4; uint32 session_id = 5;
}
message KickPlayerReq { uint32 uid = 1; uint32 reason = 2; }        // CloseReason
enum KickOutcome { KICK_OUTCOME_NONE = 0; KICK_OUTCOME_KICKED = 1; KICK_OUTCOME_NOT_ONLINE = 2; }
message KickPlayerRsp { int32 retcode = 1; KickOutcome outcome = 2; }
message KickPlayerNotify { uint32 uid = 1; uint32 reason = 2; }
message HoldLoginsReq { uint32 uid = 1; uint32 hold_ms = 2; }      // capped at 60000
message HoldLoginsRsp { int32 retcode = 1; }   // SUCC, or ANOTHER_LOGIN if online
message OnlineCountReq {}
message OnlineCountRsp {
  int32 retcode = 1;
  uint32 total = 2;
  message PerGame { uint32 game_id = 1; uint32 online = 2; uint32 save_wait = 3; }
  repeated PerGame games = 3;
}
message ClaimHomeReq { uint32 owner_uid = 1; }
enum HomeClaimOutcome {
  HOME_CLAIM_OUTCOME_NONE = 0; HOME_CLAIM_OUTCOME_GRANTED = 1;
  HOME_CLAIM_OUTCOME_HOSTED_ELSEWHERE = 2;
}
message ClaimHomeRsp {
  int32 retcode = 1; HomeClaimOutcome outcome = 2; uint32 game_id = 3; fixed64 home_epoch = 4;
}
message ReleaseHomeNotify { uint32 owner_uid = 1; fixed64 home_epoch = 2; }
message DropHomeNotify { uint32 owner_uid = 1; fixed64 home_epoch = 2; }  // the losing game's epoch
message LocateHomeReq { uint32 owner_uid = 1; }
message LocateHomeRsp { int32 retcode = 1; bool hosted = 2; uint32 game_id = 3; }
```

Every `Rsp` carries `int32 retcode = 1` (010): `SUCC` whenever node answered, the typed outcome
field says what it decided. Prose in other plans names an outcome value without its prefix
(`TARGET_OFFLINE` for `LOGIN_OUTCOME_TARGET_OFFLINE`).

Trust: node believes the envelope sender. Broker access is the trust boundary; on NATS it is
guarded by the credentials in `broker.nats`, on the hub by its shared-secret handshake (012).
Ids are unique per kind only, so the sender's kind is checked too (agent): login begin from a
gate; login commit, player status, re-announce and home claim and release from a game. A wrong
kind gets `BAD_REQUEST` on an rpc and is dropped at `debug!` on a topic. A `server.list` naming
an unknown kind is `BAD_REQUEST` as well.

### Configuration

```toml
[node]
server_ttl_ms = 15000
pending_login_ttl_ms = 60000
recovery_window_ms = 10000
probe_timeout_ms = 2000
probe_attempts = 3
another_node_timeout_ms = 5000
partitions = 1                   # 64 in the compose files; every node of a region sets the same
```

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NodeConfig {
    pub server_ttl_ms: u64,
    pub pending_login_ttl_ms: u64,
    pub recovery_window_ms: u64,
    pub probe_timeout_ms: u64,
    pub probe_attempts: u32,
    pub another_node_timeout_ms: u64,
    pub partitions: u16,
}

impl Default for NodeConfig { /* the values in the TOML above */ }

pub fn load_config(doc: &ConfigDoc) -> Result<NodeConfig, ConfigError>;
```

`load_config` validates (`ConfigError::Invalid`): `server_ttl_ms` at least twice
`broker.heartbeat_interval_ms`, `recovery_window_ms` at least one heartbeat interval, and
`partitions` at least 1.
`RegisterServerRsp.server_ttl_ms` hands the TTL to every registering server, so each checks its
own heartbeat against it (Presence, above).

```rust
#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    #[error("another node already serves region {0}")]
    AnotherNode(String),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("system clock is before 1970, so login epochs cannot be seeded")]
    ClockBeforeEpoch,
}
```

### Metrics

Through the `metrics` facade, exported by the bootstrap's `/metrics` (022), named under 022's
rules (`open_shen_node_*`). No unbounded label: no uid, server id, session or command name.

| Name | Kind | Labels | Measures |
|---|---|---|---|
| `open_shen_node_players` | gauge | state | entries by `pending`, `online`, `save_wait` |
| `open_shen_node_homes` | gauge | none | hosted homes |
| `open_shen_node_servers` | gauge | kind, state | registered servers, global listing entries included |
| `open_shen_node_logins_total` | counter | outcome | `login_begin` results |
| `open_shen_node_commits_total` | counter | outcome | `login_commit` results |
| `open_shen_node_server_down_total` | counter | reason | `DownReason` |
| `open_shen_node_kicks_total` | counter | outcome | `KICKED`, `NOT_ONLINE` |
| `open_shen_node_commands` | gauge | none | distinct custom command names in the table |
| `open_shen_node_recovering` | gauge | none | 1 while in `Mode::Recovering` |
| `open_shen_node_message_seconds` | histogram | none | one message's handling; node handles one at a time, so this bounds its rate |

## Persistence

None. Everything node holds is rebuilt by registration and re-announce. This is the re-open
condition of the shared-state decision: several node instances sharing state would need a real
store behind `store.rs`.

## Events and intents

None. Node is a server binary, not a logic crate.

## Packets

None. Node never sees a client packet.

## Data

None.

## Tests

Unit tests, all on `NodeStore` and its parts with an explicit `now`:

- `config.rs`: `an_empty_node_section_loads_the_defaults`,
  `a_ttl_under_two_heartbeats_is_a_config_error`.
- `epoch.rs`: `epochs_increase_strictly`, `epochs_stay_above_every_observed_epoch`,
  `a_restarted_clock_starts_above_the_previous_wall_clock_seed`,
  `an_observed_maximum_epoch_never_overflows_the_clock`,
  `an_epoch_more_than_2_pow_32_above_the_clock_is_refused`,
  `the_lead_limit_stays_where_the_clock_started`.
- `chooser.rs`: `chooser_picks_the_least_loaded_game_server`,
  `optimistic_load_spreads_a_login_burst_across_servers`,
  `heartbeat_resets_the_optimistic_load`, `draining_server_is_never_chosen`,
  `server_at_its_max_load_is_never_chosen`, `ties_go_to_the_lowest_server_id`,
  `no_live_game_server_means_no_choice`.
- `registry.rs`: `new_server_registers_and_is_reported_up`,
  `servers_from_different_protocol_revisions_register_side_by_side`,
  `a_global_server_is_listed_but_never_chosen_or_probed`,
  `repeated_register_with_the_same_incarnation_changes_nothing`,
  `register_with_a_new_incarnation_purges_the_old_ones_players`,
  `heartbeat_from_an_unknown_server_asks_it_to_register`,
  `heartbeat_from_an_older_incarnation_is_superseded`,
  `heartbeat_from_a_newer_incarnation_asks_it_to_register`,
  `register_with_a_lower_incarnation_keeps_the_registered_one`,
  `server_silent_past_the_ttl_goes_down_and_its_players_are_purged`,
  `repeated_node_stalls_forgive_at_most_twice_the_ttl`,
  `unregister_takes_a_server_down_at_once`,
  `a_global_server_goes_down_only_on_a_missed_heartbeat_or_unregister`,
  `multi_endpoints_are_listed_verbatim`.
- `registry.rs`, command table: `a_games_commands_are_listed_with_its_server_id`,
  `a_command_on_two_games_lists_both_servers`, `command_servers_matches_aliases`,
  `a_reregister_replaces_the_command_list`, `a_downed_games_commands_leave_the_table`,
  `commands_from_a_non_game_server_are_ignored`,
  `conflicting_info_keeps_the_lowest_server_ids`.
- `online.rs`: `fresh_login_without_an_entry_goes_to_the_chosen_game`,
  `fresh_login_while_online_goes_back_to_the_same_game`,
  `fresh_login_while_in_save_wait_goes_back_to_the_same_game`,
  `two_racing_logins_go_to_one_game_and_only_the_newer_commits`,
  `commit_with_a_stale_epoch_is_superseded`, `commit_without_a_pending_login_is_refused`,
  `repeated_commit_of_the_same_epoch_succeeds`,
  `pending_login_past_its_deadline_restores_the_previous_entry`,
  `a_pending_relogin_is_located_on_the_entry_it_replaces`,
  `abort_restores_the_previous_entry`, `status_with_a_stale_epoch_is_ignored`,
  `offline_for_the_replaced_epoch_survives_an_aborted_relogin`,
  `save_wait_for_the_replaced_epoch_is_restored_when_the_relogin_expires`,
  `transfer_during_a_relogin_over_unsaved_data_elsewhere_is_refused`,
  `offline_status_removes_the_entry`, `entry_on_a_dead_game_is_dropped_at_login`,
  `transfer_to_an_offline_host_is_refused`,
  `transfer_while_still_online_on_another_game_is_refused`,
  `transfer_after_the_guest_went_offline_goes_to_the_hosts_game`,
  `home_transfer_goes_to_the_hosting_game_then_the_owners_then_the_chooser`,
  `a_held_uid_refuses_logins_until_the_hold_expires`, `holding_an_online_uid_is_refused`,
  `a_hold_is_capped_at_sixty_seconds`.
- `homes.rs`: `first_claim_is_granted`, `a_claim_by_the_hosting_game_is_granted_at_a_new_epoch`,
  `claim_while_hosted_elsewhere_names_the_host`, `claim_after_the_host_died_is_granted`,
  `release_with_a_stale_epoch_is_ignored`.
- `store.rs`: `logins_are_refused_while_recovering_and_served_after_the_window`,
  `reannounce_restores_the_online_map`,
  `reannounce_conflict_keeps_the_higher_epoch_and_reports_the_loser`,
  `reannounce_refuses_epochs_more_than_2_pow_32_above_the_clock`,
  `reannounce_refuses_the_same_entries_in_either_order`,
  `reannounce_refuses_the_same_entries_across_requests_in_either_order`,
  `reannounce_takes_an_epoch_2_pow_32_above_the_clock_and_refuses_one_more`,
  `reannounce_observes_offline_epochs_under_the_cap_and_nothing_else`,
  `a_refused_entry_another_live_game_holds_is_kept_and_reported`,
  `a_refused_entry_the_announcer_holds_waits_for_its_offline`,
  `a_refused_save_wait_player_stays_on_its_game_without_moving_the_clock`,
  `a_refused_home_the_announcer_holds_is_dropped`,
  `a_refused_player_does_not_stop_their_home_merging`,
  `online_count_splits_online_and_save_wait_per_game`.
- `service.rs` (in-process broker, paused time):
  `second_node_in_one_region_refuses_to_start`,
  `a_stall_of_node_itself_past_the_ttl_takes_no_server_down`,
  `kick_is_published_to_the_game_holding_the_player`,
  `kick_for_an_offline_player_reports_not_online`,
  `unreachable_report_with_no_ping_responder_takes_the_server_down`,
  `unreachable_report_for_a_live_server_changes_nothing`,
  `unreachable_report_for_a_global_server_starts_no_probe`,
  `unreachable_report_with_incarnation_zero_probes_the_registered_server`,
  `unreachable_report_with_incarnation_zero_for_an_unregistered_server_starts_no_probe`,
  `a_lower_incarnation_register_and_reannounce_get_succ_and_are_ignored`,
  `a_wall_clock_before_1970_is_a_startup_error`,
  `node_started_is_published_on_startup`,
  `node_stops_with_an_error_when_its_broker_closes`,
  `reannounce_conflict_kicks_the_player_on_the_losing_game`,
  `reannounce_conflict_drops_the_home_on_the_losing_game`,
  `locate_reports_a_pending_login_as_pending`,
  `a_registration_reply_carries_node_s_server_ttl`,
  `a_gate_cannot_commit_a_login_for_the_game_sharing_its_id`,
  `listing_an_unknown_kind_is_a_bad_request`.
- `presence.rs` (in-process broker, paused time):
  `presence_registers_then_heartbeats_every_interval`,
  `unknown_heartbeat_reregisters_and_reports_a_node_restart`,
  `unknown_heartbeat_from_the_same_node_still_reports_a_restart`,
  `a_started_notify_from_the_current_node_is_ignored`,
  `a_known_heartbeat_after_a_lost_register_reply_reports_the_restart`,
  `a_started_notify_is_heard_while_every_heartbeat_times_out`,
  `superseded_heartbeat_stops_presence_and_reports_it`,
  `node_started_topic_triggers_an_immediate_reregister`,
  `stop_publishes_unregister`, `a_global_server_runs_one_presence_per_region`,
  `an_unread_event_channel_never_stops_heartbeats_or_stop`,
  `dropping_presence_still_unregisters`, `stop_before_a_register_reply_still_unregisters`,
  `a_heartbeat_is_too_slow_once_node_s_ttl_holds_fewer_than_two`.

- Partitions (095 phase 12). `service.rs` (in-process broker, shared bucket, paused time):
  `two_nodes_split_the_partitions_and_store_each_login_under_its_partition`,
  `every_uid_request_reaches_the_node_owning_its_partition` (begin, commit, a transfer to a host
  and to a home in other partitions, locate, hold, count, kick),
  `a_dead_node_s_partitions_move_with_their_homes_and_epochs_and_no_others_pause` (three nodes),
  `every_node_drops_a_gone_game_and_the_registry_survives_its_owner`. `store/kv.rs`:
  `a_partition_reads_back_only_its_own_players_homes_and_holds`,
  `a_moved_partition_issues_epochs_above_every_one_its_former_owner_issued`. `online.rs`:
  `a_transfer_to_another_partition_goes_to_the_live_game_its_owner_named`. Transport's KV suite:
  `writes_under_several_tenures_land_in_one_batch_or_not_at_all`. `tests/jetstream.rs`:
  `a_dead_node_s_partitions_move_within_the_failover_budget_on_jetstream` (three nodes, 64
  partitions), and the login bench takes `OPEN_SHEN_TEST_NODES` and `OPEN_SHEN_TEST_PARTITIONS`.

In-game checks live in `docs/CATALOGUE.md` (14.9 Node: the region registry and login
arbitration) under the feature each proves: PLT-103 (a relogin from a second client), PLT-108
(a node restart mid-session), PLT-102 (two game servers sharing logins, and a killed game's
player landing on the other), PLT-107 (an admin kick and the online gauge), PLT-367 (logins and
transfers while a node partition moves).

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  - `nodeserver/src/service/player_mgr.cpp` (`findPlayerGameserverId`, `addPlayer`, `delPlayer`,
    purge on `onServiceSessionDisconnect` for service type GAME).
  - `nodeserver/src/service/home_mgr.cpp` (home owner to game server).
  - `nodeserver/src/service/nodeserver_service.cpp` (route by `user_id` or `home_user_id` to the
    holding game, "is not online, skip packet").
  - `nodeserver/src/network/service_session.cpp`, `service_session_mgr.cpp` (register first,
    sessions by type and app id).
  - `nodeserver/src/handler/main_handler.cpp` (locally handled queries: online counts, check
    online).
  - `hk4e_common/src/redis_op_online_status.cpp` (`compareAndModifyPlayerStatus` and
    `compareAndDeletePlayerStatus`: the `login_rand` compare-and-set replaced by epochs).
  - `gameserver/src/handler/login_handler.cpp` (`asyncModifyPlayerStatus`, the CAS caller;
    `disconnectClientAndLogin` relogin; `onNodeserverConnectedAndRegisteredNotify` re-sending
    every online status after node reconnects).
  - `gateserver/src/service/login_handler.cpp` (status lookup, reuse of the recorded game server,
    transfer target lookup).
  - `gateserver/src/service/gameserver_mgr.cpp` and
    `framework/gamecore/src/utils/server_load_balance_mgr.cpp` (`chooseServer` buckets and
    optimistic add).
  - `hk4e_common/src/nodeserver_connect_base.cpp` (client side of registration and keepalive).
  - `hk4e_proto/src/server_only/cmd_player.server.pb.cc` (`PlayerOnlineStatusNotify`),
    `cmd_home.server.pb.cc` (`HomeOnlineStatusNotify`), `cmd_misc.server.pb.cc`
    (`RegisterServiceNotify`, `NodeserverConnectedAndRegisteredNotify`,
    `PlayerTransferNotify`), `cmd_muip.server.pb.cc` (`KickoutPlayerNotify`,
    `CheckOnlinePlayerReq`).
- Grasscutter: `src/main/java/emu/grasscutter/server/game/GameServer.java` (single-process online
  player map, the case with nothing to arbitrate).

## Tasks

- [x] Create `src/open-shen-node` with `Cargo.toml`, `src/lib.rs` and `src/main.rs` in one change
  (an empty crate folder breaks the workspace), and an `INDEX.md` from the agent-index template.
- [x] `node.proto` per `010_INTERNAL_MESSAGES` (`Endpoint` and `ServerStatus` in it, package
  `open_shen.transport`), its entries in the transport crate's lock file, plus the `R.node.*`
  constants in the transport catalogue.
- [x] `epoch.rs`: tests first, then `EpochClock`.
- [x] `registry.rs` and `chooser.rs`: tests with `todo!()` bodies, watch them fail, implement;
  the command table and its two rpcs with them.
- [x] `online.rs`: the login arbitration tests, then the implementation.
- [x] `homes.rs`: tests, then implementation.
- [x] `store.rs`: recovery and re-announce tests, then the store tying the parts together.
- [x] `presence.rs` in `open-shen-transport`: tests on paused time, then the helper.
- [x] `service.rs`: wiring tests on the in-process broker, then the select loop, probes and
  replies.
- [x] `config.rs` and `load_config`, tests first; `main.rs` as the three-line form (022).
- [x] The metrics above: counters recorded from `service.rs` after each store call, gauges
  refreshed on the 1 s tick, since they walk every entry.
- [x] Record the in-game checks in `src/open-shen-node/INDEX.md`.
- [x] Run the full gate from `rust.md`.
- [x] `DropHomeNotify`, `R.game.{id}.home.drop` (`game::HOME_DROP`) and
  `PLAYER_PRESENCE_PENDING` in the transport crate, with their lock entries; time-ordered
  `Incarnation::random` (011).
- [x] `presence.rs`: `NodeRestarted` after every re-register that follows `Unknown`, tests first;
  shutdown first in the loop's `select!`.
- [x] `presence.rs`: `NodeRestarted` owed from `Unknown` until a register reply or a `Known`
  heartbeat; `select!` order shutdown, started, tick.
- [x] `registry.rs`: a register with a lower incarnation keeps the registered entry, tests first.
- [x] `registry.rs`: a heartbeat with a higher incarnation than the registered one answers
  `Unknown`, a lower one `Superseded`, an equal one `Known`, tests first.
- [x] Node tests that take two `Incarnation::random()` values as ordered fail half the time when
  both fall in one millisecond, since the random low bits decide; build ordered incarnations with
  `Incarnation::new`.
- [x] `service.rs`: an unreachable report with incarnation 0 probes the registered incarnation.
- [x] `store.rs` and `service.rs`: publish `DropHomeNotify` to the losing game of a re-announced
  home.
- [x] `player.locate` reports `Pending` entries as `PLAYER_PRESENCE_PENDING`.
- [x] `epoch.rs` and `store.rs`: refuse and log a re-announced epoch more than 2^32 above the
  clock, tests first.
- [x] `epoch.rs` and `store.rs`: cap re-announced epochs by the clock as node started; record a
  refused player `SaveWait` on its announcer and drop a refused home it holds, tests first.

## Open questions

1. A restarted node whose wall clock runs more than 2^32 microseconds (about 71.6 minutes) behind
   the node it replaces refuses every re-announced epoch, so games kick everyone. Recommended:
   keep the 2^32 cap and require synced clocks on node hosts in the deployment guide.
2. A game or gate (any regional server) restarted within `server_ttl` on a host whose clock is
   behind its dead process's start gets a lower incarnation than the registered record, so its
   register is ignored and its first heartbeat is `Superseded`. Recommended: the same clock
   requirement as question 1, since incarnation order assumes it.
   Answered, 1 and 2 (human, 11-28-2026): "Require it (recommended)". The 2^32 cap stays, and
   the deployment guide (`docs/wiki/USER_RUNNING.md`, Host requirements) requires synced clocks
   on every server host.
3. `player.locate` reports `PENDING` on the relogin's target game while the player is still
   online on the previous one. 033 and 036 read anything but `ONLINE` as not online, so during a
   relogin a co-op apply to that host is refused and a push takes the offline path, though the
   player is still in the world. Recommended: report the previous entry's presence and game while
   it exists, and `PENDING` only for a login with no previous entry.
4. `purge_game` on a pending login's target game drops the whole entry, including the previous
   record of a game the player is still online on. Recommended: restore the previous entry
   instead, as an expired or aborted login does.
   Answered, 3 and 4 (human, 11-28-2026): "Yes, both (recommended)". 3 is built (`located`,
   Locating above). 4 is not: checked on 11-28-2026, a pending login's previous entry is always
   on the login's own target game. A fresh relogin goes back to its entry's game, and a transfer
   over an entry still online or in save-wait on another game is refused
   (`transfer_during_a_relogin_over_unsaved_data_elsewhere_is_refused`), so the purged game is
   the previous entry's too, and restoring it would list the player on a game that is down. The
   case the question describes cannot arise; asked again, and open until that answer.
5. Should a re-announced player the announcer holds at a lower epoch than node's entry on that
   same game be reported as a conflict? Node skips it silently today, while a refused one is
   reported. Recommended: keep skipping; node's newer epoch on the same game is a relogin the
   game settles itself (the commit closes the old session, 031), and a conflict would make the
   game kick the uid, the new session included. Alternative: report it in `conflicting_players`.
   Answered (human, 11-28-2026): "Keep skipping (recommended)". Node keeps skipping it, as built.

## Progress

- [11-16-2026] (14:34:07) Review fixes: status for a relogin's replaced epoch, transfer check
  through a pending relogin, kicks for players a re-announce displaces, saturating epoch clock,
  sender kind checks, `run` ending on a closed broker, `server.list` bad requests, `info!` login
  grants, gauges on the tick, and `Presence` events, drop and early stop.
- [11-16-2026] (15:21:06) `Presence::start` takes a `region` after `broker`, since a global
  server's broker is scoped `global` and cannot name the region's node. Plans 027, 031 and 036
  show the five-argument form and need the region added by their owners.
- [11-17-2026] (19:35:45) Done: 027, 031 and 036 now pass the region to `Presence::start`
  (five-argument form).
- [11-17-2026] (20:15:37) Transport side of the human answers to the old questions 2 to 4 and
  the unreachable incarnation: `DropHomeNotify` on `R.game.{id}.home.drop`,
  `PLAYER_PRESENCE_PENDING`, time-ordered incarnations (start milliseconds in the high 44 bits,
  20 random bits below), and incarnation 0 on `ServerUnreachableNotify` documented. Node's side
  of each is the four open tasks above.
- [11-17-2026] (20:41:33) Human answer to the old question 1: `Presence` emits `NodeRestarted`
  after every re-register that follows a heartbeat answered `Unknown`, whatever node's
  incarnation, so a game node expired re-announces. The loop's `select!` now checks shutdown
  first, which fixes `an_unread_event_channel_never_stops_heartbeats_or_stop` hanging in `stop`
  when the select kept picking a due tick.
- [11-17-2026] (21:24:45) Review fixes: presence keeps `NodeRestarted` owed from `Unknown` until
  the register reply or the next `Known` heartbeat, and orders its `select!` shutdown, started,
  tick so a timed-out heartbeat cannot starve `R.node.started`. The heartbeat rule now names the
  higher incarnation (`Unknown`, agent), the clock-step risk is written down, and node's new
  tasks cover both plus the `Incarnation::random()` collisions in node tests.
- [11-17-2026] (21:33:46) From 025's fix round: the `kcp` endpoint's address contract is written
  under `Endpoint`. Dispatch keeps a region's last listed gates until they are `server_ttl_ms`'s
  default (15 s) old when a list request fails; a dispatch test pins that default.
- [11-17-2026] (22:03:46) Node's side of the answers: a register with a lower incarnation keeps
  the registered one and a heartbeat compares by order (lower `Superseded`, higher `Unknown`,
  equal `Known`); an unreachable report of incarnation 0 probes the registered incarnation; a
  home a re-announce takes from another live game gets `DropHomeNotify` on
  `R.game.{id}.home.drop` with the loser's epoch; `player.locate` names a pending login
  `PLAYER_PRESENCE_PENDING`. Human answer to the old question 1: a re-announced epoch more than
  2^32 above the clock is refused and logged; the refused uid or home owner comes back as a
  conflict (agent). Registry tests build a restarted identity one incarnation up instead of
  taking two `Incarnation::random()` values as different. Node needed nothing more for
  `NodeRestarted` after every `Unknown`: a re-registered game's re-announce merges as before.
- [11-17-2026] (22:22:45) Review fixes: node refuses to start on a wall clock before 1970
  (`NodeError::ClockBeforeEpoch`); a re-announce measures every epoch against the clock as it
  began (`EpochClock::lead_limit`); `Offline` players' epochs are observed again; the refusal
  `warn!` names the first 16 uids and home owners. New tests pin a refused entry the announcer
  already holds, a refused player whose home merges, an unregistered incarnation 0 report and a
  lower-incarnation register with its re-announce. Four new open questions above.
- [11-17-2026] (23:58:09) Node hands lost homes back as `conflicting_homes` or `DropHomeNotify`
  only; the game's unload is blocked on 033's open questions 1 and 2.
- [11-17-2026] (23:58:40) Review fixes: re-announced epochs are capped by the clock as node
  started, not per request; a refused `Online` or `SaveWait` player is recorded `SaveWait` on the
  announcer at its epoch unless a pending login or another live game holds it; a refused home the
  announcer holds is dropped. Open questions 2 and 3 name the gate and locate consequences;
  question 5 is new.
- [11-18-2026] (01:38:15) 031 review knock-on: `LoginEpoch` stays node-internal. The game no longer links this
  crate (001 section 3: a server never links another server's code) and carries the epoch as a
  plain non-zero `u64`, as the gate does.
- [11-18-2026] (23:52:07) From 034 and 035's M2 slice: `CommandServersReq` carries `bool
  names_only = 2`, and `command_servers(name, CommandMatch)` matches aliases only for
  `CommandMatch::NameOrAlias`. 035's router sets it for a `Custom` route, since a game runs a
  received custom command by its name alone; `run_command` keeps matching aliases.

- [11-22-2026] (03:26:23) The game side of the home claim is built on `feat/game-home-save` (033):
  `home.claim` before a home world loads, `home.release` once its stop save is acknowledged (not
  while a newer home world of the owner runs on that game), and every claim held in the
  re-announce as `AnnouncedHomeBody`. `home.enter` is served by the hosting game for a
  `HOSTED_ELSEWHERE` claim. Not run in-game.
- [11-22-2026] (04:00:14) Review fix on `feat/game-home-save`: `home_claim` issues a new epoch
  on every grant, the hosting game's own re-claim included. A game's `home.release` published
  just before its next `home.claim` could reach node second (the claim and release
  subscriptions are polled in one unbiased `select!`) and, at the same epoch, remove the entry
  the claim had just renewed. The re-announce is unaffected: a game announces the epoch it
  holds, which is its latest grant.
  `claim_by_the_hosting_game_is_granted_again` is now
  `a_claim_by_the_hosting_game_is_granted_at_a_new_epoch`.
- [11-26-2026] (21:34:34) L18-9 on `fix/node-cli-stock-commands-and-player-find` (PLT-206): `run` answered
  `unknown command give` for every stock command, since games reported only their custom specs.
  Each game now reports every spec in `RegisterServerReq.commands`, a stock one (any kind but
  `Custom`) carrying `CommandInfo.stock = 6` true. `commands.list` still merges custom rows only,
  and `command.servers` matches a stock row for `NameOrAlias` but never for `NameOnly` (a `Custom`
  route). Test: `a_stock_command_routes_a_run_line_but_is_never_listed_or_a_custom_route`. The
  Command table text above ("stock commands ... are not reported") is superseded by this entry.
- [11-28-2026] (09:57:37) Coverage sweep of the 5 open items against main
  (`docs/plan-sweep-small-plans`). No GAP, so no code changed.
  - STALE, the 5 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-102, PLT-103, PLT-107 and PLT-108, where their state lives (all unticked;
    none was run in this task). The list now names the catalogue features.
- [12-06-2026] (12:20:05) CAT-4: the all-in-one stalled for 21 s under a load average of about 45,
  and node's first expiry tick after it took every server down on `heartbeat_missed`, though
  their heartbeats had stalled with node. The expiry loop now forgives a tick over 3 s late
  (Design, step 5). Test seen failing first:
  `a_stall_of_node_itself_past_the_ttl_takes_no_server_down`.
- [12-12-2026] (15:17:32) WAN-safe probes on `fix/node-wan-timeouts`. One 1 s ping decided a
  game's DOWN, so a single slow answer over a WAN link purged its players. Design:
  - `[node] probe_attempts` (default 3, at least 1): pings in a row that must fail before
    `mark_down(.., ProbeFailed)`. Any answer ends the probe with no change.
  - Each attempt takes at least `probe_timeout_ms` (default now 2000), so an instant
    `NoResponders` (a NATS route or leaf link flapping) is retried after the window, not at once.
    A dead game goes DOWN after about 4 s, a hung one after about 6 s, both inside the 15 s TTL.
    `probe_attempts = 1` with `probe_timeout_ms = 1000` is the old behaviour.
  - `load_config` refuses `probe_attempts * probe_timeout_ms >= server_ttl_ms`: the heartbeat expiry
    would decide before the probe could.
  - `[node] another_node_timeout_ms` (default 5000, was the 1 s constant): startup's wait for
    another node's `server.list` answer. A region with no node gets `NoResponders` at once, so
    the longer wait only costs time when a node answers slowly.
  - Unit tests (paused time): a held first ping and an answered second keep the game up; a probe
    with no responder takes the game down no sooner than two windows; a node answering
    `server.list` after 2 s still refuses startup; the config defaults and `probe_attempts = 0`.
    No in-game check: the client sees none of this.
- [12-12-2026] (23:10:00) 095 phase 11 built on `feat/node-kv-store`: node's store in the
  region's JetStream bucket with a standby node ("State in the region's bucket"). Measured on
  nats:2.15 with the default 6 s lease ttl: a standby takes over 12.7 to 13.0 s after the active
  node is killed. Transport gains `Broker::is_in_process`, `StateKv::in_memory` and the node
  values in `kv.proto`. The compose files point node at JetStream domain `hub` (`REGION` on a
  leaf). In-game checks under PLT-364 not run.
- [12-12-2026] (23:55:00) Phase 11 reworked after two reviews: group commit with held replies,
  skipped no-op writes, delete markers with a 1 s ttl and a scan timed per step, wall-clock
  deadlines and server last-seen, flush retries, the lease given up after failed reads or a
  corrupt `meta`, no reply past the lease's local deadline, and `node.resync` with the game's
  resend. Logins per second (begin, commit, nickname; debug build, nats:2.15, node through a delay
  proxy): 20 to 1282 (256 in flight) and 4723 (1024) at 2 ms RTT; 10 to 651 (256) and 2861
  (1024) at 30 ms. In-game checks under PLT-108 and PLT-364 not run.
- [12-12-2026] (19:40:00) Final review fixes: servers read back get a full ttl and the first
  expiry waits a tick (last-seen no longer stored); flushes go out in change order, batch by
  batch, and each message is answered by whether its own changes landed; a game's abort drops a
  login it committed; a status never takes a save-wait back online. In-game checks not run.
- [12-12-2026] (20:45:00) 095 phase 12 built on `feat/node-partitions`: several nodes share a
  region's uid partitions over leases ("State in the region's bucket"), relaying uid requests to
  the owning node, keeping the registry on every node from the fanned-out registry messages, and
  writing each commit's partitions in one fenced batch. Failover and throughput numbers in 095's
  progress. In-game checks under PLT-367 not run.
- [12-13-2026] (03:45:00) Phase 12 reworked after two reviews ("State in the region's bucket"):
  per-partition recovery and re-announce, the layout check, one gather per node, partitions read
  off the loop, liveness decided by partition 0's owner alone, one resync per round naming its
  partitions, bounded write fallback, reads refused past a loss and `[node] buckets`. Numbers in
  095's progress. In-game checks under PLT-367 not run.
