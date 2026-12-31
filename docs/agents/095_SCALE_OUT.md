# Human - Scale every server out

The task as the orchestrator handed it over, with this machine's absolute paths cut:

> Design task (no code) in Open Shen. Human rule (2026-12-12): "fix anything which is
> non-scalable. The purpose of Open Shen is to be able to run at the smallest level or the largest
> level." The all-in-one single process (src/open-shen, SQLite) must stay simple and cheap; the
> split deployment must scale out with no single point of failure.
> Read docs/agents/README.md (plan file format, next free number), docs/agents/001_ARCHITECTURE.md
> (human-written rules are binding: e.g. "node is a registry only", "There is no Redis... Reopen
> this if several node instances ever need to share state"), docs/wiki/DEPLOYING.md, and the code.
> A code review already found (verify each, file:line):
> 1. node: single instance per region (second node refused, service.rs:117), all state in memory
>    (store/mod.rs:39-50: registry, uid->home game, online map, login arbitration with epochs), one
>    task handles every message (service.rs:270-281), after restart refuses logins for 10 s
>    (online.rs:99-100) while games re-announce.
> 2. multi: partitions exist (multi/config.rs:42 `partitions` + `serve`), but partition 0 holds
>    single-instance parts: activity, blueprint, match pools, co-op directory in memory
>    (multi/INDEX.md:24,31,124,190).
> 3. sdk/dispatch: per-instance login limiter (sdk limiter.rs:25-26); compose SERVER__ID "1" for
>    all (being fixed separately by another writer, as are node WAN timeouts, per-region gate
>    address, and regional NATS leaf nodes: don't redo those, just reference them).
> 4. Accounts Postgres central, 3-4 hits per login (accounts/mod.rs:356,361; game
>    login/account.rs:38,57-60); sdk 32 concurrent per pool, 16 DB connections.
> 5. Region Postgres one instance behind dbgate (dbgate scales: tests/service.rs:245).
> 6. gate: one UDP driver and one router task (udp.rs:70,86; router.rs:49); game per-player load
>    unknown (no load test).
> Also sweep for anything else that doesn't scale out: global locks, singleton tasks, in-memory
> caches that must agree across instances, per-process counters/ids, config assuming one instance,
> ordering by wall clock.
> Write docs/agents/<next>_SCALE_OUT.md: for each item: the limit, the target (what N instances of
> it look like), 2-3 design options with trade-offs (e.g. node: leader election via NATS
> KV/JetStream with a hot standby replaying state; or partitioning node by uid hash; or moving its
> state into JetStream KV so any node instance serves; limiter: NATS KV counters or sticky
> routing; multi p0: split each singleton into its own partitioned service or leader-elected
> singletons), a recommended option, how the all-in-one keeps working (in-process, no NATS),
> migration/compat, tests and in-game checks it would need, and size (S/M/L). Include a load-test
> harness section (scripted fake clients over KCP to measure players per game/gate). End with a
> numbered list of OPEN QUESTIONS for the human, each with options and the recommended one first,
> phrased to stand alone. Don't edit 001 (human file) or other agents' files; add your doc to
> docs/agents/INDEX.md if one exists (per .claude/skills/agent-index/SKILL.md). One signed commit
> `docs: plan scaling every server out` (`git commit -S -F <file>`; Co-authored-by only if a hook
> names one), on branch `docs/scale-out-plan` in worktree
> `git worktree add -b docs/scale-out-plan ../open-shen-wt/scale-out-plan main`. No `rm`, no cargo
> needed. Don't merge or push. Report the doc path, the recommended design per item (one line
> each), and the open questions verbatim. Under 500 words.

---

# Agent - Scale-out plan

## 1. Scope

Every place where the split deployment either cannot run a second instance, or runs one that
disagrees with the first. For each: the limit as the code stands (verified, file:line), the
target, options, a pick, how the all-in-one keeps working, migration, tests and size.

Out of scope, owned by other writers and only referenced here:

- per-instance `OPEN_SHEN__SERVER__ID` in the compose files;
- node WAN timeouts (`fix/node-wan-timeouts`);
- the per-region gate address in dispatch;
- regional NATS leaf nodes (`feat/nats-leaf-nodes`, plan 096).

The game world itself stays one task per world (001, human). A world is never split across
processes; scaling the game means more game servers, and knowing how many players one holds
(section 3.10).

## 2. Depends on

- 001 section 1: `node` is a registry only; the broker abstraction; the all-in-one on the
  in-process broker with SQLite. This plan reopens 001's agent decision "There is no Redis": by the
  human's answer of 2026-12-12, all node state moves into JetStream KV (3.1). 001 is not edited
  here. No human decision of 001 changes.
- 011 (node), 012 (transport), 014 (data), 023 (sdk accounts), 025 (dispatch), 036 (multi), 085
  (packet replay robot), 096 (regional NATS leaf nodes, under review on `feat/nats-leaf-nodes`).

## 3. Design

### 3.0 The shared pieces: a KV store and leased partitions

Node, multi, the match pools and sdk's limiter need two things the broker does not give today: a
small key-value store with compare-and-set and TTL, and a fixed set of partitions, each owned by
exactly one live instance at a time, that moves when its owner dies or a new instance joins.
Today multi has the fixed set (`PartitionMap`, `crates/open-shen-transport/src/multi.rs:46`
`of_uid`) but ownership is static config plus a refusal (`ensure_alone`,
`multi/src/lib.rs:98`, `service/mod.rs:278`), and node has no partitions at all.

Both go in `open-shen-transport`, next to the broker, with one backend per transport (human
2026-12-12: NATS JetStream KV):

```rust
pub struct Revision(NonZeroU64);             // per bucket, strictly increasing

pub enum Kv { Nats(NatsKv), Hub(HubKv), Memory(MemoryKv) }

impl Kv {
    pub async fn open(broker: &Broker, bucket: &str, ttl: Option<Duration>) -> Result<Self, KvError>;
    pub async fn get(&self, key: &str) -> Result<Option<(Bytes, Revision)>, KvError>;
    /// Fails with `KvError::Exists` when the key is live.
    pub async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError>;
    /// Fails with `KvError::Conflict` when `expected` is no longer the key's revision.
    pub async fn update(&self, key: &str, value: Bytes, expected: Revision) -> Result<Revision, KvError>;
    pub async fn delete(&self, key: &str, expected: Option<Revision>) -> Result<(), KvError>;
    pub async fn scan(&self, prefix: &str) -> Result<Vec<(String, Bytes, Revision)>, KvError>;
    /// Every put and delete under `prefix` from now on, after the current values.
    pub async fn watch(&self, prefix: &str) -> Result<KvWatch, KvError>;
}

pub struct LeaseTerm(NonZeroU64);            // the lease key's revision

pub enum LeaseEvent {
    Won { partition: Partition, term: LeaseTerm },
    Lost { partition: Partition },           // renew failed past 5/6 of the ttl: stop serving at once
}

pub struct Leases { /* kv, ttl, wanted share */ }

impl Leases {
    /// Claims free partitions up to ceil(count / live instances), renews held ones every ttl / 3.
    pub async fn run(self, events: mpsc::Sender<LeaseEvent>, stop: CancellationToken);
}
```

- **Backends.**
  - `Nats`: JetStream KV. A bucket is a stream; per-key TTL needs NATS 2.11 or newer (infra ships
    2.15).
  - `Memory`: a `BTreeMap` with revisions and expiry, for the in-process broker. The all-in-one
    and the tests use it.
  - `Hub`: the same `MemoryKv` held by the socket hub process and served over the hub protocol,
    for single-host split deployments without NATS.
  - An enum, not a trait, matching how `Broker` picks its transport.
- **Buckets.** `<region>_node`, `<region>_multi` (leases and match state), `global_limits`
  (sdk). Every value is a protobuf message from transport's internal schema.
- **Virtual partitions.** 64 per split region by default (human), 1 for the all-in-one. The
  count is fixed and never changes at runtime. Instances come and go; partitions move. Adding a
  node or multi instance is "start it", with no repartition and no restart of the others.
- **Balance.** Each instance wants `ceil(count / live)` partitions, where `live` is the instance
  count of its kind. An instance over its share releases its newest partitions after a grace
  period, so a joining instance picks them up.
- **Fencing.**
  - A lease is a key `lease.<service>.<partition>` with the bucket's TTL, created with `create`
    and renewed with `update(revision)`. Its revision is the term.
  - A new owner waits five sixths of a ttl after its claim before serving, as long as an owner that
    cannot renew goes on serving that partition (one full ttl and half a ttl until 12-30, see
    Progress).
  - The term travels in replies and in started notices, so a caller drops an answer from an
    older term.
  - State writes are compare-and-set too, so a fenced owner that still writes fails instead of
    overwriting.
- **The KV is soft state.** Everything in it can be rebuilt: node's from game re-announces (kept
  as the disaster path), multi's by re-queueing. Losing a bucket costs one recovery window, never
  data.

**NATS layouts** (human: one NATS server must stay allowed, and leaf nodes must stay allowed; no
shipped cluster requirement). KV works in both. Every server names the JetStream domain it uses
in `[broker.nats] jetstream_domain`, and the KV client always calls `$JS.<domain>.API`, so the
same code serves both layouts:

- **One NATS server.** Infra's `nats` gains `jetstream { domain: hub, store_dir: /data/jetstream }`
  and a volume. One domain holds every bucket of every region, kept apart by the region in the
  bucket name, with one replica. Every server sets `jetstream_domain = "hub"`. This is the
  default layout.
- **Leaf nodes (096).** The leaf branch enables JetStream with domain `hub` on infra and domain
  `<region>` on each region's `leaf`, each with its own volume.
  - Region leases and all node and multi state live in the region's domain (`<region>_node`,
    `<region>_multi` on the leaf). Region servers set `jetstream_domain = "<region>"`. A region
    whose link to infra drops still renews its leases and keeps its state, and KV traffic stays
    in the region like the rest (096's goal).
  - Global state lives in `hub`: `global_limits` and any later global bucket. sdk and dispatch set
    `jetstream_domain = "hub"`.
  - 096 gives each region's leaf its own user with subject permissions that allow
    `$JS.<region>.API.>`. That is the reason the client calls the domain-prefixed API rather than
    the bare `$JS.API`. A region server never opens a bucket in another domain.
- A region moved from one layout to the other starts with empty buckets. Node falls back to
  re-announce and leases are claimed again; nothing durable is lost.
- A NATS cluster stays possible. The bucket replica count is `[broker.nats] kv_replicas`,
  default 1, and the operator raises it on a 3-node cluster.

Size **M**. Tests:

- Unit: `MemoryKv` semantics (create on a live key fails, update on a stale revision fails, TTL
  expiry, watch order, scan by prefix). The same suite runs against the hub backend and, behind
  the `nats` feature, a JetStream server in CI.
- Unit: the lease state machine on a fake clock (acquire, renew, lose at 5/6 of the ttl, grace before
  serving, balance on join and leave, term strictly increases).
- CI: a compose config check that infra's NATS and the leaf both enable JetStream with a store
  volume.

### 3.1 node

**Limit.**

- A second node is refused: `refuse_another_node` (`src/open-shen-node/src/service.rs:116-129`,
  called at `:83`).
- Every subject is a queue group (`service.rs:185`), so two nodes would split the stream and each
  hold half the truth.
- All state lives in memory in `NodeStore` (`store/mod.rs:39-50`): server registry, player online
  map with login arbitration, homes, holds and the epoch clock.
- One task serves all 21 subjects, one message at a time (`service.rs:272-380`).
- After a restart, logins are refused for `recovery_window_ms` (10 s, `config.rs:32`;
  `store/online.rs:99-100`) while games re-announce.
- Node is the region's single point of failure: while it is down, nobody logs in, transfers or
  co-ops in the region.

**Target.** N node instances per region, each owning a slice of uids. All node state lives in the
region's KV bucket, so losing an instance blocks logins for only its slice, for about one lease
ttl plus grace (about 15 s, accepted by the human), and the survivor that takes the slice reads
its state from KV instead of waiting for re-announces.

**Decision (human, 2026-12-12).** All node state in KV, served by uid partitions over leases.
This reopens 001's agent decision "There is no Redis. `node` holds live cross-server state in
memory ... Reopen this if several `node` instances ever need to share state": several node
instances now share state, and JetStream KV is where it lives. 001 is the human's file and is not
edited here; the orchestrator raises the rewording with the human.

**Design.**

- **Keys** in `<region>_node` (values are transport protobuf messages):

  | Key | Value | Written by | TTL |
  |---|---|---|---|
  | `server.<kind>.<id>` | `ServerRecordBin`: identity, incarnation, load, state, endpoints, command tree hash | the instance that took the register or heartbeat | server TTL (15 s) |
  | `commands.<kind>.<id>` | the registered command rows | register | with its server |
  | `online.<p>.<uid>` | `PlayerEntryBin`: state, game, gate, session, epoch, nickname, pending login | partition owner | none |
  | `home.<p>.<uid>` | `HomeEntryBin`: game, epoch | partition owner | none |
  | `hold.<p>.<uid>` | hold end | partition owner | the hold |
  | `epoch_base` | wall-clock micros at bucket creation | the first node, `create` only | none |

- **Partitions.**
  - The uid-keyed subjects move to `<region>.node.p<k>.<op>` via the existing `route_part`:
    `login.*`, `player.status`, `locate`, `kick`, `hold`, `nickname` and `home.*`.
  - The owner of partition k is the only writer of `online.<k>.*`, `home.<k>.*` and
    `hold.<k>.*`. It keeps them in memory as a write-through cache, one task per partition, so
    every decision for a uid stays serial as today.
  - On `Won`, it scans its prefixes, rebuilds its cache and publishes
    `node.started { partition, term }`. No recovery window: pending logins are in the entry with
    their deadline, so they expire or complete as before.
  - On `Lost`, it drops the cache and stops answering.
- **Registry.** `register`, `heartbeat` and `unregister` stay on the queue group. Whichever
  instance gets one writes `server.*`, compare-and-set on the stored incarnation. Every instance
  watches `server.>` and keeps the registry in memory for the chooser (`store/chooser.rs:6`).
- **Server down.** A server whose key expires is down. Each partition owner purges its own
  entries that point at it, which is today's `mark_down` per partition. The optimistic load stays
  per partition in memory. A burst can overshoot `Load.max` by up to one burst per partition
  between heartbeats, so the game must still refuse past its own max.
- **Region-wide reads.**
  - `server.list` and `commands.*` are answered by any instance from its registry copy.
  - `count` and `online` (by name prefix) go to all partition owners and are merged.
- **Epochs.** `epoch = epoch_base + revision` of the entry's write. Revisions only grow, so no
  wall clock orders logins any more. `epoch_base` keeps new epochs above the wall-clock ones that
  games still hold from the in-memory node. A node on a skewed clock can no longer refuse
  re-announces, and the 71-minute warning in DEPLOYING goes once this ships.
- **Disaster path.** An owner that finds `epoch_base` missing (bucket lost or a layout change)
  recreates it and publishes `node.started` with `recover: true`. Games re-announce as today, and
  that partition sits in the recovery window. `reannounce` and `Mode::Recovering` stay for this
  case only.
- **Cost.** A login is about three KV writes (begin, commit, then the online status) plus the
  existing broker hops. A heartbeat is one write every 5 s per server. Both are far inside one
  JetStream server's rate at 10 000 players.

Options considered and set aside (human chose the above): a leader with hot standbys replaying
the stream (one core per region), partitions with state only in memory (re-announce on every
failover), and a stateless node over KV with no owner (CAS storms on hot uids, no serial
decisions).

**All-in-one.** `MemoryKv`, 1 partition, `Local` lease: the same code path, all in memory, so its
behaviour is today's. The socket-hub layout uses `HubKv`.

**Migration.**

- A new node with `partitions = 1` also serves the old unpartitioned subjects, so old games and
  gates keep working.
- Partitioned subjects are used once every game and gate in the region advertises the
  `node-partitions` capability in its registration. The region flips by config
  (`[node] partitions`), never mid-flight.
- Rolling: update games and gates, then nodes, then raise `partitions` to 64. Raising it restarts
  every node once (one recovery window for the region); after that, instances scale freely.

**Tests.**

- Unit:
  - subject routing per uid (golden partitions for fixed uids, matching multi's `of_uid`);
  - `epoch_base + revision` strictly above a re-announced wall-clock epoch;
  - each store operation over `MemoryKv` (today's `NodeStore` tests, ported);
  - a write after `Lost` fails on its revision;
  - the merge of `count` and `online`.
- Integration on `InProcessBus` and `MemoryKv`, with two nodes and two games: kill the owner of
  the partition holding uid U; the survivor wins it and serves U from KV with no re-announce. A
  login for U succeeds within ttl plus grace, and a login for a uid in another partition never
  paused.
- Integration: delete the bucket; the disaster path re-announces and logins resume after one
  window.
- In-game:
  - two nodes up; kill the one holding your uid's partition; log in within 30 s; the client
    reaches the world within about 15 s;
  - two players in different node partitions, each on a different game; one joins the other's
    world in co-op; the transfer lands in the host's world;
  - stay in the world while the node owning your partition is killed; co-op invites and
    teleports keep working once the partition moves.

**Size L** (store over KV), plus **M** (partitions).

### 3.2 multi: the partition-0 services

**Limit.**

- `is_region_wide` (`src/open-shen-multi/src/service/mod.rs:66-71`) pins activity, blueprint, mp
  and match to partition 0 (`lib.rs:306`).
- Each (service, partition) has exactly one owner, refused otherwise (`ensure_alone`,
  `service/mod.rs:278`; `MultiError::AnotherInstance`, `lib.rs:55`). A dead multi takes its
  partitions down until an operator restarts it.
- The partition count is checked region-wide and cannot change without restarting every multi
  (`service/partition.rs:22`).

Per service:

- **activity** (calendar): the stored operator calendar, cached, write-through, with a
  `R.game.activity.changed` notice (`activity/service.rs`).
- **blueprint**: no cache, every call goes to dbgate (`blueprint/service.rs:38-80`). It is
  region-wide only because of the share-code draw.
- **mp** (co-op directory): listings in memory, fed by `mp.status.*` topics in order
  (`mp.rs:324,332`) and node's player status.
- **match**: pools in memory (`matching/mod.rs:83`); a pool must be in one place to match.

**Target.** Every multi instance runs every service. Losing one loses nothing durable, and its
partitions move.

**Options.**

1. **Per service, the cheapest shape that scales (chosen).**
   - activity: a plain queue group on every instance. Each instance caches the calendar and drops
     its cache on the changed notice. Writes are a versioned load-and-save, retried on a version
     conflict, then the notice. No owner needed.
   - blueprint: a plain queue group on every instance. The draw needs a create-only save (insert
     if absent). Check that dbgate refuses a second version-1 save of the same key (`store.rs:747`
     refuses lower versions; equal is unverified). Add `save_new` if not.
   - mp: replicated on every instance, active-active. Every instance subscribes to
     `mp.status.*` without a queue group; reads go to the queue group. A new instance asks the
     games for a snapshot (`mp.resync`, each game re-publishes its hosts' listings).
     `ListingVersion` already drops stale updates, so out-of-order copies converge.
   - match: partitioned by pool key (match type and play id) over leased partitions (3.0). The
     queue is lost on takeover; games get a `match.reset` and re-queue their units, the same path
     a cancelled match takes.
   - Every uid-keyed service (mail, social, offline) and gcg shards: ownership through leases
     instead of `serve` plus `ensure_alone`.
   - Trade-offs: four different shapes. Each one is the smallest that works for its data.
2. **Leased singletons.** Keep each region-wide service as one partition, owned through a lease
   and moved on failure.
   - Trade-offs: least code. Still one core per service, and an in-memory directory lost on every
     takeover. Fixes availability, not scale.
3. **Split each singleton into its own binary.**
   - Trade-offs: more images and compose services for the same problems. The all-in-one gains
     nothing. Not recommended.

**Pick:** option 1. `serve` stays as an optional pin ("only ever own these partitions") for
operators who want static placement.

**All-in-one.** Every service in-process with 1 partition and the `Local` lease. The activity
cache, the mp directory and the match pools behave as today.

**Migration.**

- Mixed old and new multis cannot share a region: the old ones refuse anything else on their
  partitions. Upgrade every multi of a region together, the same as today's partition count
  change.
- Subjects stay the same, so games need no change, except for `mp.resync` and `match.reset`.
  Old games ignore both. A new multi without them stays correct but starts with an empty
  directory until games publish again.

**Tests.**

- Unit: activity cache invalidation on the notice; blueprint create-only save under two racing
  draws of the same code; mp merge of two copies by `ListingVersion`.
- Integration: two multis on `InProcessBus`; kill one; its mail and social partitions answer from
  the other within ttl plus grace; a match pool on the dead one resets and re-queues.
- In-game:
  - two multis; kill the one owning your mail partition; send yourself mail from the CLI; it
    arrives once the partition moves;
  - publish a home blueprint, restart the multi that answered, then look the code up from a
    second account;
  - two multis; open co-op and request to join a host whose listing arrived through the other
    multi.

**Size M.**

### 3.3 sdk and dispatch: per-instance limiters

**Limit.**

- `LoginLimiter` counts failed logins per sdk process
  (`src/open-shen-sdk/src/accounts/limiter.rs:24-29`, which says so). N sdks behind Caddy allow N
  times the limit per account.
- `AddressLimiter` in `crates/open-shen-bootstrap/src/http/limiter.rs:12` is per process too; sdk
  and dispatch both use it as a flood guard per address.
- Per-instance server ids in compose are the other writer's.

**Target.** The per-account limit holds across any number of sdks. The per-address flood guard is
close enough.

**Decision (human, 2026-12-12).** Failed logins are counted in NATS KV.

**Design.**

- The bucket is `global_limits`, on the hub domain in the leaf layout. Its TTL is
  `LOGIN_WINDOW` (15 min).
- The key is `login.<kind>.<hash>`, with `kind` one of `account`, `unknown` or `address` and the
  hash keyed by the `LimitKey` normalisation the limiter already does.
- The value is `LoginFailuresBin`, the failure times inside the window, capped at the limit.
- `check` is a `get`. `Reserved::keep` is a compare-and-set update that appends `now` and drops
  times past the window, retried on conflict, at most 8 times, and then counted as kept.
- Successful logins never touch the KV.
- The KV living in NATS means an sdk restart no longer resets every window.
- An attacked key is one hot CAS loop. Its rate is bounded by the per-address limit and the
  HTTP flood guard, so the loop stays short.
- If the KV does not answer, the limiter fails open and logs, as the game does when sdk does not
  answer. Turnstile and the flood guard still stand.
- The flood guard stays per process. Caddy's `lb_policy client_ip_hash` sends one address to one
  sdk or dispatch, which makes the per-process window exact for that address.

**All-in-one.** `MemoryKv`: the same code, in memory, the same behaviour as today.

**Migration.** None. Old sdks keep their in-memory count until replaced, which is no worse than
today. The bucket is created on first use.

**Tests.**

- Unit over `MemoryKv`: the window across two limiter instances sharing one KV; a conflicting
  append retried; TTL expiry frees the key.
- Integration: two sdk instances on `InProcessBus`; `per_account` failures split across them
  refuse the next login on either.
- No in-game check: HTTP only.

**Size S.**

### 3.4 Accounts Postgres

**Limit.**

- One Postgres in infra, global across regions. A login reads and writes it in several places:
  - sdk password login (`account_by_username`, token insert);
  - combo login (`accounts/mod.rs:341`, then `issue`);
  - the gate's combo verify (`:356` `live_token`, `:361` `get`);
  - the game's `ACCOUNT_GET` (`src/open-shen-game/src/login/account.rs:38`, answered at `:57-60`).
- sdk allows 32 requests in flight (`sdk/src/config.rs:360`) over a 16-connection pool
  (`open-shen-data/src/config.rs:8`); both are configurable.
- Postgres is a single point of failure for every region's logins. The game already logs in
  unchecked when sdk does not answer (`account.rs:62-65`), so a running session survives it.

**Target.** Logins survive the loss of one database host, and capacity grows without code
changes.

**Options.**

1. **HA Postgres, documented, no code (chosen).** A primary with a synchronous
   standby behind one address (Patroni or CloudNativePG self-hosted, or a managed Postgres), and
   pgbouncer in transaction mode when the sdk count times 16 nears `max_connections`.
   - Trade-offs: an operations recipe, not code. Write capacity stays one primary, which is far
     past any login rate this server will see.
2. **Signed combo tokens.** The gate verifies an Ed25519 signature instead of `live_token`;
   revocation rides the existing account-change notice (`gate/src/routing/kick.rs:120`).
   - Trade-offs: removes two queries per login, but logout and ban now depend on a notice being
     delivered. M, and it changes a security boundary (principle 3), so it is not done without a
     reason.
3. **Read replicas for `get`.**
   - Trade-offs: the account row read right after a ban could be stale on the replica, and the
     game would let a banned player in. Not worth it.

**Pick:** option 1, plus a wiki section. Revisit option 2 only if the load test shows sdk-bound
logins.

**All-in-one.** Unchanged (SQLite).

**Size S** (docs and an optional compose override).

### 3.5 Region Postgres and dbgate

**Limit.**

- dbgate itself scales (`src/open-shen-dbgate/tests/service.rs:245`, two instances, no save
  regresses). Its in-memory `SupersedeTable` (`service/lanes.rs:180`) and `LoginPages`
  (`ops/paging.rs:29`) are per-instance shortcuts whose correctness falls back on the stored
  version, so they are fine.
- Behind it sits one Postgres per region: a single point of failure and a single write node.
- Uid allocation is `MAX(uid) + 1` with retry on unique violation
  (`crates/open-shen-data/src/backend/sql.rs:213-215`, `:996-1024`). N dbgates in a
  registration burst retry against each other until `INSERT_ATTEMPTS` runs out, and it rules out
  ever splitting the table.

**Target.** Saves survive the loss of a database host. Write capacity can grow past one primary
by sharding on uid, which the one-blob-per-player schema (014) already allows.

**Options.**

1. **HA now, uid sharding designed and built only when needed (chosen).**
   - HA as in 3.4.
   - Uid allocation moves to a `player_uid_seq` sequence (Postgres, MySQL `AUTO_INCREMENT`
     table, SQLite `AUTOINCREMENT`), seeded at the current `MAX(uid) + 1`, keeping the `first`
     floor and the `u32::MAX` cap.
   - When needed, `[dbgate] shards = [url, url, ...]`:
     - player, block and home rows go to the shard `uid % shards`;
     - rows with no uid (blueprint, global mail, calendar, settings, the uid sequence, plugin KV)
       stay on shard 0;
     - the shard count is fixed at creation, like partitions.
   - Trade-offs: sharding stays a paper design until a primary is measurably the limit.
2. **Build dbgate sharding now.**
   - Trade-offs: L, plus a resharding tool, for a limit nobody has hit.
3. **Citus.** Distributed Postgres, transparent to dbgate.
   - Trade-offs: an operator choice that needs no code. It will not help SQLite or MySQL. List it
     in the wiki as an alternative.

**Pick:** option 1. The sequence is the one code change, **S**. Sharding when built is **L**.

**All-in-one.** SQLite `AUTOINCREMENT`; one shard.

**Migration.** A migration creates the sequence from the current max. Old dbgates still running
`MAX + 1` during a rolling update can collide with it, so the migration also bumps the sequence
past any row inserted later (`setval` on conflict), or dbgates update together.

**Tests.** Integration: two dbgates allocating 1000 uids concurrently on Postgres and SQLite; no
duplicates and no `UidAllocationFailed`. No in-game check.

### 3.6 gate

**Limit.**

- One UDP socket and one driver task per gate run receive, KCP update, the session commands and
  the drain (`src/open-shen-gate/src/udp.rs:70-91`).
- One router task hands every game's tunnel frames, fan-outs included, to sessions
  (`routing/router.rs:49-62`).
- So a gate is bound by about one core for KCP and one for routing.
- Horizontal scaling already works: dispatch spreads players over gates by load
  (`dispatch/src/gates/mod.rs:72`), and each gate is its own port.

**Target.** A gate uses every core of its host, and a region adds gates without limit.

**Options.**

1. **Shard the driver with `SO_REUSEPORT` (chosen).** K sockets on one
   port, one driver per socket, `K = cores` by default. The kernel hashes the 4-tuple, so one
   client stays on one socket.
   - A conv belongs to shard `conv % K`. A datagram whose conv belongs to another shard (NAT
     rebinding moved the client's port) is forwarded to that shard's driver over a channel.
   - The router shards by session id the same way: the tunnel reader picks
     `router[session % K]`.
   - Trade-offs: M. Linux only (the BSDs give all unicast to one socket of the group), so
     every other system keeps K = 1.
2. **One driver, KCP work in session tasks.** The driver only does `recv_from` and `send_to`.
   - Trade-offs: the KCP state machine then needs a lock or a channel hop per datagram, which is
     where today's cost is.
3. **Only more gates.** Document "one gate per core, each on its own port".
   - Trade-offs: zero code, but one public UDP port per core, and dispatch hands players out one
     gate at a time.

**Pick:** option 1, built now (human, 2026-12-12), not gated on the load test.

**All-in-one.** K = 1 by default (`[gate] udp_shards = 1`).

**Size M.**

**Tests.** Unit: a placed conv belongs to its shard alone; a foreign-shard datagram reaches its
owner.
In-game: log in through a gate with `udp_shards = 4`; play two minutes; switch networks
(Wi-Fi to wired) mid-session; the session survives.

### 3.7 dispatch gate choice

**Limit.** Each dispatch counts its own pending picks on top of node's list
(`src/open-shen-dispatch/src/gates/mod.rs:25,84`). N dispatches between two list refreshes
each think the same gate is least loaded, so a login burst piles onto one gate.

**Options.**

1. **Draw by free slots (chosen).** Draw one open gate with odds by its free slots,
   `max - online - pending` and at least 1 (`gates/mod.rs:69,100`). A stale list sends each gate
   its share of the free slots and no more, at any gate count, while an emptier gate still takes
   proportionally more. Free slots also weigh gates with different caps fairly. S.
2. Power of two choices: take the less loaded of two random open gates. With two gates both are
   always drawn, so it is plain least loaded and still herds.
3. Gates report their own pending handshakes in their heartbeat. Needs a field and a faster
   heartbeat for little gain.

**Pick:** option 1. Unit tests: 16 dispatches sharing a stale list (gate 1 empty, the rest half
full of 100) put gate 1's share of the free slots within 5 % of 800 picks, with 2 and with 4
gates. No in-game check. **S.**

### 3.8 admin

**Limit.** Stateless (every call goes to node or a game), but its TLS certificate is generated
into its own volume (`src/open-shen-admin/src/tls.rs`). A second admin instance has a different
certificate, so a pinned CLI fails over to it with a trust error.

**Option (only one worth doing).** Point both instances at one `[admin.tls] dir` on a shared
volume, documented in DEPLOYING. Two instances starting together on an empty dir would each
generate a pair, so generation becomes create-only: write to temp files, link them in, and a loser
loads the winner's pair. A load balancer in front is the operator's choice. **S**.

### 3.9 sdk account stamps (no change)

DEPLOYING warns that sdk instances order account changes by each instance's clock. The stamp is
already monotonic per row: every update sets `updated_at = CASE WHEN updated_at >= $n THEN
updated_at + 1 ELSE $n END` (`open-shen-data/src/backend/sql.rs:36-54`). A skewed sdk can only
make a stamp run ahead, never reorder one row's changes. The DEPLOYING note is stale on this
point; it belongs to whoever owns that page to reword.

### 3.10 game per-player load and the load-test harness

**Limit.**

- No number exists for players per game or per gate. dispatch and node spread by count against
  `Load.max`, which is 0, meaning unlimited, unless configured.
- A game is a natural single point of failure for the worlds it holds. That is by design
  (001: one task per world); losing one costs those players their progress since the last save,
  and they log in again on another game.
- Rolling updates already drain games (`ServerState::Draining`).

**Harness.** Extend `src/open-shen-robot` (085), which already logs in through sdk, dispatch and
gate as the 7.2 client, does the KCP handshake and the pad switch, and rewrites server-assigned
ids (`replay/client.rs`, `replay/rewrite.rs`). Add a `swarm` subcommand:

```text
open-shen-robot swarm --sdk <url> --dispatch <url> --accounts <file> \
    --scenario <dir> --clients 500 --ramp 10/s --duration 15m --out <dir>
```

- **Accounts.** A file of `username:password`, created ahead through `open-shen-cli` (or sdk
  auto-create on a test region). Each robot finishes the first quest chain once, so later runs
  start in the open world.
- **Scenarios.** Recorded once from a real client with the existing `record`, then replayed in a
  loop with the client clock shifted:
  - `idle`: in the world, pings only;
  - `walk`: `EntityMoveInfo` and combat invocations at the client's rate, walking a recorded path;
  - `fight`: a recorded domain run;
  - `coop4`: four robots in one host's world, for fan-out.
- **Concurrency.** Every robot is a tokio task with its own UDP socket and `open-shen-kcp`
  `Control`, so one machine runs thousands. The swarm runs on a separate host from the servers.
- **Measured, from the robots.** Login time (sdk, dispatch and gate to scene entry, p50 and
  p99); ping round trip; packets per second per robot; failed and kicked sessions.
- **Measured, from the servers' `/metrics`.** Per game: world tick overrun count and duration,
  outbox flush time, CPU, RSS. Per gate: driver loop busy ratio, router queue depth. Per node and
  multi: queue depth and per-message time. Add a metric wherever one is missing; that is the only
  server change.
- **Gate-only mode.** A `--echo-game` stub game that answers the login and echoes movement
  isolates the gate's own cost.
- **Output.** CSV per run, plus a summary: the client count at which p99 tick time first exceeds
  its 100 ms budget (game) or the driver busy ratio first passes 90 % (gate).

**Target (human, 2026-12-12).** Prove 1 000 concurrent players per region first, then 10 000.

**Result.** A measured `Load.max` default for game and gate, written into the config docs, and
the instance counts each target took.

**Tests.** Unit: the swarm's ramp scheduler and account pool. The harness is itself the check;
no in-game item (robots are not a client check). **Size M.**

### 3.11 NATS

**Limit.** Infra runs one `nats` container (`resources/compose/infra-deploy.yml:71-75`) with no
JetStream. It is the single point of failure of the whole deployment.

**Decision (human, 2026-12-12).** A single NATS server stays allowed, and scaling with leaf nodes
(096, `feat/nats-leaf-nodes`, under review) stays allowed. No 3-node cluster is shipped or
required.

**Design.**

- Infra's `nats` and 096's regional `leaf` enable JetStream with a store volume, laid out as 3.0
  says.
- A cluster stays the operator's choice: three `nats` services with `cluster { routes }`, the
  servers listing all three URLs (async-nats fails over by itself), `kv_replicas = 3`.
  DEPLOYING gets a short section for it, with no shipped file.
- With the leaf layout, a region keeps its own node and multi state through a cut link, since
  its buckets and leases live in its own domain on its own leaf (3.0). Infra's NATS stays a
  single point of failure for logins (096's "Link down" list), until an operator clusters it.

**Size S** (compose and docs), after 096 merges.

### 3.12 Account changes lost while a region is cut off

**Limit.** `global.sdk.account.changed` is a plain notice. A ban, delete or permission change
made while a region's link to infra is down never reaches that region's gates and games. After
reconnect nothing rechecks the accounts already online, so a banned player stays in the world
until they log out. 096's "Link down" list names the lost fanouts. The single-NATS layout has the
same gap for notices sent while a server's own connection is reconnecting.

**Options.**

1. **Recheck online accounts when sdk comes back (chosen).**
   - The trigger is node seeing an sdk instance register while none was live, which is what
     happens after a cut link (096: "sdk and dispatch register with node again"). Node then
     publishes `<region>.node.sdk.back`.
   - A broker reconnect on the game's own connection triggers the same recheck.
   - Each game sends `account.get` in batches of 100 online accounts and applies today's refusal
     check (`game/src/login/account.rs`): banned or deleted sessions are kicked, permission sets
     replaced. The game also records the newest `updated_at_ms` it saw, as it does at login.
   - Trade-offs: one account read per online player after each cut, which is fine at 10 000. A
     change made and undone during the cut is never seen, which is harmless.
2. **Account changes on a JetStream stream.** A `global_account_changes` stream in the `hub`
   domain, sourced into each region's domain so the leaf catches up on reconnect, with node or
   each game as a durable consumer.
   - Trade-offs: exact replay with no bulk read, but a stream, a cross-domain source and its
     permissions for one notice. It also needs leaf permissions beyond `$JS.<region>.API.>`.

**All-in-one.** No link exists to cut and the in-process broker never reconnects, so the recheck
never fires. The code path is the same.

**Tests.**

- Unit: the batch recheck applies each refusal like a login does.
- Integration on `InProcessBus`: drop sdk's registration, ban an online account, register sdk
  again; the game kicks the session.
- In-game (leaf layout): cut the region's link, ban the logged-in account from infra's CLI,
  restore the link; the client is kicked within a few seconds of the region relinking.

**Size S.**

### 3.13 Sweep: what else was checked

Fine as it is (per-instance state that is correct because a stored version or the owner decides):

- dbgate `SupersedeTable` and `LoginPages`;
- sdk settings (no cache: `sdk/src/settings.rs` reads the store every time);
- multi mail and social services (one per process, shared by the partitions it serves);
- the game's per-process online set (`game/src/login/mod.rs:104`);
- the game's per-process quest exec failure counts (`commands/quest_report.rs:33`), which say they
  are per process;
- per-player guid sequences (in the save).

Needs a change (covered above):

| Finding | Where | Section |
|---|---|---|
| node refuses a second instance | `node/src/service.rs:83,116` | 3.1 |
| node epochs seeded from wall clock | `node/src/store/epoch.rs:46` | 3.1 |
| multi single owner per partition, count fixed | `multi/src/service/mod.rs:278`, `partition.rs:22` | 3.0, 3.2 |
| multi region-wide services on partition 0 | `multi/src/service/mod.rs:66` | 3.2 |
| blueprint share-code draw race across instances | `multi/src/blueprint/service.rs:47-66` | 3.2 |
| login limiter per process | `sdk/src/accounts/limiter.rs:24` | 3.3 |
| address limiter per process | `bootstrap/src/http/limiter.rs:12` | 3.3 |
| uid allocation `MAX + 1` | `data/src/backend/sql.rs:213` | 3.5 |
| gate one driver and one router | `gate/src/udp.rs:70`, `routing/router.rs:49` | 3.6 |
| dispatch pending picks per instance | `dispatch/src/gates/mod.rs:84` | 3.7 |
| admin certificate per instance | `admin/src/tls.rs` | 3.8 |
| single NATS server | `resources/compose/infra-deploy.yml:71` | 3.11 |

## 4. Persistence

- `player_uid_seq` in the region database (3.5).
- JetStream KV buckets (3.0), all soft state that can be rebuilt:
  - `<region>_node`: the registry, online map, homes, holds and `epoch_base` (3.1);
  - `<region>_multi`: the leases and the match pools' partition state (3.2);
  - `global_limits`: sdk's failed-login windows (3.3).
- Player, mail, social and calendar data stay in dbgate, as today.

## 5. Events and intents

None in the logic crates. New broker messages: `node.started` gains `partition`, `term` and
`recover`; `mp.resync`; `match.reset`; dbgate's `multi.create`; node uid-keyed subjects gain a
partition segment; `node.sdk.back`.

## 6. Packets

None. No client packet changes; the in-game checks only prove the client sees no difference.

## 7. Data

None.

## 8. Tests

Listed per section. All new in-game checks, to add to `docs/CATALOGUE.md` under the features that
build them, unticked:

- node failover login (3.1, phases 11 and 12);
- a session that stays up while its node partition moves (3.1, phase 11);
- cross-partition co-op (3.1);
- a match re-queued after its multi dies, and the calendar on both multis (3.2, phase 10);
- mail after multi failover (3.2);
- blueprint across multis (3.2);
- co-op directory across multis (3.2);
- gate shards with a network switch, and co-op across shards of one gate (3.6).
- a ban made during a cut link kicks the player after relink (3.12, phase 16).

## 9. References

- No reference server was consulted for this plan; the shapes are Open Shen's own.
- NATS documentation: JetStream KV `create`, `update` with expected revision, per-key TTL
  (2.11), clustering, leaf nodes.

## 10. Implementation plan

One branch per phase. Each phase passes the gate of the languages it touches and leaves the
all-in-one (`src/open-shen`, in-process broker, SQLite, no NATS) working with no config change.
The **All-in-one** line of each phase says how.

Order and parallelism:

- Phases 1 to 6 and 13 depend on nothing in this plan and can run in parallel.
- Phase 7 comes before 8 to 12. Phase 9 comes before 10, and 11 before 12.
- Phase 14 runs after 12 and 13; phase 15 after 14.
- Phase 16 depends on nothing in this plan; its in-game check needs 096 merged.

### Phase 1: uid sequence (`fix/data-uid-sequence`, S)

- `player_uid_seq` (Postgres sequence, MySQL counter table, SQLite `AUTOINCREMENT`, Mongo
  counter document), seeded at `MAX(uid) + 1`, keeping the `first` floor and the `u32::MAX` cap.
  `allocate_uid` uses it instead of `MAX(uid) + 1` (`data/src/backend/sql.rs:213-215`).
- Tests: two dbgates allocating 1000 uids concurrently, per backend: no duplicate, no
  `UidAllocationFailed`. The migration on a database with existing rows starts above the max.
- In-game: none (a fresh account still logs in; covered by every login check).
- All-in-one: SQLite `AUTOINCREMENT`.

### Phase 2: free-slot gate draw in dispatch (`feat/dispatch-two-choices`, S)

- `GateTable::choose` draws one open gate with odds by its free slots
  (`dispatch/src/gates/mod.rs:69`).
- Tests: unit, 16 dispatches sharing a stale list split their picks by free slots within 5 %,
  with 2 and with 4 gates; pending picks shrink a gate's odds but never shut it out.
- In-game: none.
- All-in-one: one gate, so the same answer.

### Phase 3: admin shared certificate (`fix/admin-shared-certificate`, S)

- Two admins on one certificate volume must not both generate a pair. Write the pair to temp
  files and link them in with create-only semantics; the loser reads the winner's pair
  (`admin/src/tls.rs`). DEPLOYING: adding `admin-2` on the same volume.
- Tests: unit, two `server_tls` calls racing on one empty dir end with one pair, both loaded.
- In-game: none. CLI check: `open-shen-cli` reaches both instances with one pinned fingerprint.
- All-in-one: one admin, unchanged.

### Phase 4: database HA guide (`docs/database-ha`, S)

- Wiki section on HA Postgres for the accounts and region databases (Patroni or CloudNativePG,
  or managed), pgbouncer in transaction mode when the sdk or dbgate count times 16 nears
  `max_connections`, Citus as an alternative, and the uid sharding design of 3.5 marked as not
  built.
- Tests: none (docs).
- All-in-one: not affected.

### Phase 5: unique blueprint share codes (`fix/multi-blueprint-unique-code`, S)

- dbgate gains a create-only blob save (`multi.create`, refused when the key exists).
  `BlueprintService::publish_drawing` uses it and redraws on a refusal
  (`multi/src/blueprint/service.rs:47-66`).
- Tests: two publishes racing on a forced equal draw: one code each, no overwrite; dbgate refuses
  a create on an existing key on each backend.
- In-game: publish a home blueprint and look its code up from a second account (HOM area).
- All-in-one: the same dbgate op in-process.

### Phase 6: gate UDP shards (`feat/gate-udp-shards`, M)

- `[gate] udp_shards` (default: the cores up to 8 on Linux, 1 elsewhere): one `SO_REUSEPORT`
  socket and one driver per shard, Linux only past 1.
- A conv belongs to shard `conv % shards`. A datagram reaching the wrong shard (NAT rebinding)
  is forwarded to the owning driver over a channel.
- The router splits by session: the tunnel reader hands frames to `router[session % shards]`,
  and fan-outs are split per router.
- Tests: unit, a placed conv belongs to its shard alone; a foreign-shard datagram reaches its owner; fan-out
  over sessions on several routers delivers each once.
- In-game: log in through a gate with `udp_shards = 4`; play two minutes; switch networks
  (Wi-Fi to wired) mid-session; the session survives. Co-op with two players on different
  shards of one gate sees each other move.
- All-in-one: `udp_shards = 1` is today's single driver and router.

### Phase 7: KV store and leases (`feat/transport-kv`, M)

- `Kv` (Nats, Hub, Memory) and `Leases` in `open-shen-transport` (3.0).
- `[broker.nats] jetstream_domain` (required with the `nats` broker kind, `hub` in the shipped
  single-server files, `<region>` for region servers on a leaf) and `kv_replicas`. The KV client
  calls `$JS.<domain>.API`, which 096's per-region leaf users allow.
- JetStream in the compose files: the leaf branch (096) is enabling it with domain `hub` on
  infra and `<region>` on each leaf. This phase only sets each server's `jetstream_domain` to
  match, and adds what 096 leaves out of the default single-server file (domain `hub` and the
  store volume).
- DEPLOYING: the JetStream volume and both layouts.
- Tests: the KV suite on every backend, JetStream in CI behind the `nats` feature; the lease
  state machine on a fake clock; the compose config check. Integration on the leaf layout: cut
  the leaf's link to infra; a region lease still renews and a region bucket still takes writes.
- In-game: none (no caller yet).
- All-in-one: `MemoryKv` and the `Local` lease, nothing to configure.

### Phase 8: sdk login limiter in KV (`feat/sdk-kv-login-limiter`, S)

- `LoginLimiter` over `global_limits` (3.3). Caddy `client_ip_hash` in the infra Caddyfile.
- Tests: as 3.3.
- In-game: none (HTTP only).
- All-in-one: `MemoryKv`.

### Phase 9: multi ownership by lease (`feat/multi-leases`, M)

- Leases replace `serve` plus `ensure_alone` for mail, social, offline and the gcg shards.
  `serve` stays as an optional pin. Partitions 64 by default in the split stacks.
- Tests: two multis; kill one; its partitions answer from the other within ttl plus grace;
  starting a third rebalances.
- In-game: two multis; kill the one owning your mail partition; send yourself mail from the CLI;
  it arrives once the partition moves.
- All-in-one: 1 partition, `Local` lease, served in-process as today.

### Phase 10: multi region-wide services (`feat/multi-region-wide-services`, M)

- The activity calendar and blueprints on every instance: the cache is dropped on
  `activity.changed`, calendar writes are versioned and retried, blueprints use phase 5's
  create-only save.
- The co-op directory is copied on every instance, with `mp.resync` from the games.
- Match pools are partitioned by pool key over leases, with `match.reset` and a re-queue on
  takeover.
- Tests: as 3.2.
- In-game: co-op join to a host whose listing arrived through the other multi; a match
  re-queues after its multi is killed; the calendar set through the CLI shows on both multis'
  games.
- All-in-one: one instance holds every copy, as today.

### Phase 11: node store over KV (`feat/node-kv-store`, L)

- `NodeStore` over `<region>_node` with one partition, leased. A second node instance waits as a
  standby and takes over from KV, so node stops being a single point of failure here. Epochs are
  `epoch_base + revision`; the re-announce path is kept for a lost bucket.
- Tests: the ported store tests over `MemoryKv`; failover with no re-announce; a lost bucket
  recovers.
- In-game: two nodes; kill the active one while logged in and again while logging in; the
  session stays and the login completes within about 15 s.
- All-in-one: `MemoryKv`, `Local` lease: today's behaviour in memory.

### Phase 12: node partitions (`feat/node-partitions`, M)

- 64 uid partitions, partitioned subjects, the `node-partitions` capability flag, the region-wide
  scatter-gather, the registry watched from KV.
- Tests: as 3.1.
- In-game: the cross-partition co-op check and the kill-the-owner login check of 3.1.
- All-in-one: `partitions = 1`, the old subjects.

### Phase 13: load-test swarm (`feat/robot-swarm`, M)

- `open-shen-robot swarm` and the scenarios (3.10). Add the missing server metrics: world tick
  overrun, gate driver busy ratio, router queue depth, node and multi per-message time.
- Tests: unit, the ramp scheduler and the account pool.
- In-game: none (robots are not a client check).
- All-in-one: the swarm runs against it too, as the smallest layout's number.

### Phase 14: prove 1 000 players (`docs/load-test-1000`, S)

- Run the swarm at 1 000 concurrent players in one region of the split stack, and once against
  the all-in-one for its own ceiling. Record the results in the wiki and set the measured
  `Load.max` defaults for game and gate.
- Any limit it finds that this plan did not foresee becomes a new phase before 15.

### Phase 15: prove 10 000 players (`docs/load-test-10000`, S)

- The same at 10 000, with as many game, gate, node and multi instances as it takes, and the
  numbers written down.

### Phase 16: recheck accounts after a cut link (`fix/game-account-recheck`, S)

- Node publishes `node.sdk.back` when an sdk registers while none was live. Games recheck their
  online accounts in batches on it, on their own broker reconnect (3.12), and on a gap in an
  sdk's numbered account changes, which catches a cut shorter than node's server TTL.
- Tests: as 3.12.
- In-game: the cut-link ban check of 3.12.
- All-in-one: the trigger never fires; nothing changes.

## 11. Decisions (human, 2026-12-12)

Every open question of this plan was answered on 2026-12-12; none remain. The designs above
follow these answers.

1. Leases: NATS JetStream KV (3.0).
2. Node state: all of it in KV (registry, online map, homes, login arbitration), not only lease
   terms. This reopens 001's agent decision "There is no Redis" (3.1); 001 itself is not edited.
3. Node shape: uid partitions over leases. The partition owner works from KV state, so a
   failover reads KV instead of waiting for re-announces (3.1).
4. 64 virtual partitions by default (3.0).
5. multi: the cheapest shape per service. The calendar and blueprints run on every instance with
   a create-only save, the co-op directory is copied, match pools are partitioned by key, and
   leases replace `ensure_alone` (3.2).
6. sdk failed-login limiter: NATS KV, not the accounts database (3.3).
7. Region database: HA docs and the uid sequence now; sharding designed only (3.5).
8. NATS: a single NATS server stays allowed, and scaling with leaf nodes stays allowed; no shipped
   3-node cluster. JetStream KV works in both layouts (3.0, 3.11).
9. Load test: prove 1 000 concurrent players per region first, then 10 000 (3.10).
10. A failover pause of about 15 s is acceptable (3.1).
11. Gate UDP driver sharding: now, not after the load test (3.6).

## Progress

- [12-12-2026] (15:16:10) Plan written from a code review of node, multi, sdk, dispatch, dbgate,
  gate, admin, data and the compose files; no code changed.
- [12-12-2026] (15:52:00) The human answered all 11 open questions. They are recorded in section
  11 as decisions; 3.0, 3.1, 3.3, 3.6, 3.8, 3.10 and 3.11 were reworked to match, and section 10
  is now the phased implementation plan.
- [12-12-2026] (16:05:00) From the leaf review: region leases and state live in the region's
  JetStream domain, global state in `hub`, `jetstream_domain` joins phase 7 (3.0). The lost
  account changes of a cut link get 3.12 and phase 16.
- [12-12-2026] (15:54:00) Phase 6 built on `feat/gate-udp-shards` (PLT-363). The shard is
  `conv % shards`, not the top bits, so any count up to 64 works; the server picks the conv in the
  establish and the 7.2 client takes any nonzero one. A datagram reaching another shard's socket
  is handed to the owner over a channel; a reuseport eBPF steering program was not needed, since
  the 4-tuple only changes on a NAT rebinding. One dispatcher task splits the tunnel events over
  the routers. Default shards are the cores up to 8 on Linux only: the BSDs give all unicast to
  one socket of a reuseport group. In-game checks not run.
- [12-12-2026] (16:27:00) Phase 3 built on `fix/admin-shared-certificate`. Generation was already
  create-only (hard links, the loser loads the winner's pair); the racing test now proves eight
  admins on one empty dir all load one matching pair. One window was left: a loader finishing the
  half-placed pair failed when the writer placed the key first, and now accepts it. DEPLOYING
  gains "A second admin server" (`admin-2` on the same `admin-tls` volume). The CLI check under
  PLT-200 is not run.
- [12-12-2026] (22:10:00) Phase 3 reworked on `fix/admin-shared-certificate` after review. The
  default certificate names gain `admin-2`, so the CLI reaches a second copy by service name with
  the same `--ca`; further names go in `OPEN_SHEN__ADMIN__TLS__NAMES` before the first generation
  (DEPLOYING says how to regenerate). A loaded pair that misses a configured name logs a warning,
  staged files older than a minute are swept at load, and the staged key and cert are fsynced
  with the directory before they are linked. Both PLT-200 in-game checks are unticked; not run.
- [12-12-2026] (16:45:00) Phase 5 built on `fix/multi-blueprint-unique-code`. dbgate's create-only
  save is `R.dbgate.multi.create`, next to `multi.save` rather than `blob.create`, with the save's
  messages: an insert that answers `STALE` with the stored version when the key is taken. An
  equal-version `multi.save` does overwrite (029), so the old load-then-save let two multis hand
  out one code; the racing test failed on it before the change. Run on all four backends (a reviewer ran
  each in a container and they pass): Postgres and SQLite `ON CONFLICT DO NOTHING`, MySQL and MongoDB a plain insert caught on its
  duplicate key. `publish_drawing` now creates and redraws on `STALE` without loading first. The
  publish checks of HOM-72 and HOM-73 are unticked for a rerun; not run.
- [12-12-2026] (22:20:00) Phase 5 reworked on `fix/multi-blueprint-unique-code` after review. A
  failed publish deletes its key only when the stored record is its own; the fake store treats any
  row as a taken key on a create, as the real stores do; a create that finds its key taken is not
  counted as a stale save in multi or dbgate (dbgate counts it as `taken`). DEPLOYING and the
  changelog say to update dbgate before multi. Multi and dbgate tests pass.
- [12-12-2026] (16:05:30) Phase 1 built on `fix/data-uid-sequence`: migration 0017 adds
  `player_uid_seq` (a Postgres sequence, a one-row `last_uid` table on SQLite and MySQL, the
  `player_uid` counter document on MongoDB, stamp 17) from the highest stored uid. `allocate_uid`
  takes its next value; a value below `first`, or a uid an older dbgate took first, raises it and
  retries. `the_uid_sequence_migration_starts_above_the_stored_uids` (SQL backends),
  `a_uid_taken_behind_the_sequence_is_skipped` and
  `two_stores_allocating_a_thousand_uids_at_once_never_hand_out_one_twice` pass on SQLite and on
  MongoDB 7 (replica-set container); the MongoDB upgrade-path, reserved-uid and counter-ahead tests
  pass there too. Postgres and MySQL were not run in the fixer session (no container).
- [12-12-2026] (16:30:00) Phase 4 written on `docs/database-ha` as `docs/wiki/DATABASE_HA.md`,
  linked from DEPLOYING and the wiki README. sqlx 0.9 takes one host and has no
  `target_session_attrs`, so the guide gives the servers one address that follows the primary.
  pgbouncer in transaction mode is untested with Open Shen; the migration advisory lock needs a
  direct first start. Sharding is marked not built.
- [12-12-2026] (16:30:00) Phase 2 built on `feat/dispatch-two-choices`. `GateTable::choose` takes
  the less loaded of two distinct random open gates, the first on a tie, and one open gate without
  drawing. Unit tests: 4 seeded dispatches spread 1000 picks over 4 equal gates within 15 %, and 4
  dispatches sharing a stale list (one gate at 0, three at 50) no longer send all 200 picks to the
  empty one. No in-game check; the all-in-one has one gate.
- [12-12-2026] (16:40:00) Phase 16 built on `fix/game-account-recheck` (ACC-391). Node publishes
  `node.sdk.back` when an sdk registers with none live (a lone sdk's restart and a node restart
  fire it too, which costs one read per 100 online accounts). The read is a new
  `account.get_many` (at most 100 ids, unknown ones left out and kicked) rather than 100 single
  `account.get` calls. Each game waits a random 0 to 5 s, rechecks, and applies only rows newer
  than the oldest stamp its uids hold, so an unchanged account is left alone.
  `Broker::reconnects` counts NATS and hub reconnects; in-process has none, so the all-in-one
  only fires on sdk's first registration, with nobody online. In-game check not run.
- [12-12-2026] (21:32:00) Phase 2 reworked on `feat/dispatch-two-choices` after review. Two choices
  degrade to least loaded with two gates, so `GateTable::choose` now draws one open gate with odds
  by its free slots (at least 1), which also weighs different caps fairly. `pick` takes a `u64`.
  The spread test is gone; the herd tests (2 and 4 gates, seeded `Pcg64Mcg`) failed on two
  choices with 800 of 800 and 397 of 800 picks on the empty gate.
- [12-12-2026] (22:16:00) Phase 16 reworked after review. sdk reads an `account.get_many`
  batch in one query (`Store::accounts_by_ids`: `IN (...)` on SQL, `$in` on MongoDB) under its
  own bound of 4, so a recheck storm leaves the login checks their 32. Each sdk numbers its
  `AccountChangedNotify` per incarnation and repeats the last number every 5 s; a game that sees
  a gap rechecks. A trigger during a recheck queues one more run instead of a restart, a failed
  batch backs off (0.5 s doubling to 30 s, jittered) until answered or a newer trigger arrives,
  and the locator indexes players by account, so a batch touches only its own accounts. Leaf
  regions import `account.get_many`; `node.sdk.back` stays inside the region. Data tests pass on
  SQLite, Postgres 17, MySQL 8.4 and MongoDB 7. In-game check not run.
- [12-12-2026] (21:00:00) Phase 7 built on `feat/transport-kv`: `Kv` with an in-process and a
  JetStream backend (`kv` module of transport), leases with terms and a `Fence`, the `Leases`
  runner, and `PartitionMap::SPLIT_DEFAULT` (64) and `ALL_IN_ONE` (1). The KV suite runs on both
  backends, JetStream with `OPEN_SHEN_TEST_JETSTREAM_URL`. Where it differs from 3.0 and the phase:
  - no `Hub` backend yet: `Kv::open` on the hub broker fails with `KvError::HubBackend`;
  - no `watch` yet, left to phase 12 with the registry;
  - `jetstream_domain` is optional at load and required by `Kv::open`, so configs without it
    still start. The compose files set it with the first phase whose server opens a bucket; 096
    owns the compose JetStream blocks;
  - the TTL is the bucket's `max_age`, renewed by every write, so no per-key TTL is needed;
  - an instance over its share releases the excess at once, not after a grace;
  - `scan` on JetStream is one get per key;
  - not done: the DEPLOYING section, the compose config check and the cut-link test on the leaf
    layout, which need 096 merged.
- [12-12-2026] (16:45:00) Phase 7 reworked after two adversarial reviews found split-brain paths.
  Further deviations from 3.0:
  - leases and state live in separate buckets: the lease bucket expires keys through its
    `max_age`, state buckets have none. `Kv::open` creates a bucket or takes the existing one
    only when its ttl matches (`KvConfigError::TtlMismatch`); it never updates a bucket, and a
    different replica count only logs a warning;
  - state writes are fenced, not plain compare-and-set: `Kv::take_over` bumps
    `fence.lease.<service>.<partition>` in the state bucket, and `Kv::put_fenced` sends
    `Nats-Expected-Last-Subject-Sequence-Subject` on that key, so a stale owner's write fails with
    `KvError::Fenced` once a new owner took over (checked on NATS 2.15; atomic batches were not
    needed). `LeaseEvent::Won` carries the `Tenure` that holds this;
  - the term is the state bucket's creation time, then the fence revision, so it keeps growing
    across a recreated bucket. A bucket recreated under a running owner drops its fence key, so
    that owner's writes fail with `Fenced` until its lease moves;
  - every JetStream call is bounded (ttl / 8 on a lease bucket, the broker's request timeout
    otherwise), and each served partition has its own deadline, half a ttl after its last renew,
    enforced by a timer beside the JetStream calls. Renewals run at once within ttl / 6, and
    events go through an unbounded channel;
  - an instance claims or releases only once the live member count has held still for one ttl,
    so a cold start serves after about two ttls;
  - `scan` reads the last value per key from one ordered consumer, not one get per key;
  - `delete` returns its marker's revision, and `update` on that revision revives the key on both
    backends;
  - the JetStream tests are `#[ignore]`d, not skipped, and CI runs them against a `nats:2.15`
    container started in a step, since a service container takes no config.
- [12-12-2026] (17:02:00) Phase 7, second review round on fencing and failover. Further
  deviations from 3.0:
  - partition state has its own type, `StateKv`, opened only on buckets made for it (JetStream
    atomic batches on, no ttl); `Kv` and `StateKv` refuse each other's buckets. Its `put`,
    `update` (compare-and-set) and `delete` all take a `Tenure`, and keys under `fence.` are
    refused, so no caller writes state or a fence unfenced. The local tenure only writes to the
    in-process store;
  - a fenced write is a two-message atomic batch (NATS 2.12 and newer): a check message carrying
    `Nats-Expected-Last-Subject-Sequence-Subject` on the fence key, then the write with its own
    expected revision. A batch's end-of-batch commit skips header checks, so the check message is
    stored, under `<fence key>.check`;
  - the fence key is `fence.<incarnation>.lease.<service>.<partition>`, so a tenure from before a
    bucket recreation names a key the new bucket lacks and is refused whatever revision the new
    fence reaches. The runner checks the incarnation every tick and drops and reclaims every
    partition when it changed;
  - the incarnation is still the bucket's creation time on the NATS server's clock. It only
    orders replies (`Fence`); fencing no longer depends on it. CONFIGURATION states the operator
    requirement: synchronised clocks, and a restart after restoring a bucket;
  - a shrinking member count is acted on at once, a growing one after one ttl; the grace and the
    settling are counted in ticks (three per ttl). `[broker.nats] lease_ttl_ms` defaults to 6000.
    Measured on nats:2.15 with a 6 s ttl: cold start 12.0 s (2 ttl), failover after an owner
    dies 14.0 s (2.33 ttl, JetStream's expiry lag included), under the 15 s the human allowed;
  - claims run 16 at a time within the tick's budget; a claim the budget cuts short leaves its
    lease to expire (until 12-30: on a store slower than some 130 ms a call no claim ever came
    through).
- [12-12-2026] (17:20:00) Phase 7, final fixes: `StateKv::take_over` renews the lease right
  before bumping the fence and refuses when the renew conflicts or the takeover ran past half a
  ttl, so an owner whose lease expired can't fence out the one that took it. Each tick the
  runner lists the fence keys of the current incarnation and drops and reclaims every held
  partition whose tenure is from an older incarnation or whose fence revision isn't ours.
  Opening a partition state bucket on a NATS server older than 2.12 fails with
  `KvConfigError::ServerTooOld`, read from the server's version on connect.
- [12-12-2026] (22:45:00) Phase 8 built on `feat/sdk-kv-login-limiter`, reworked after two
  reviews. Sign-in attempts are counted in `global_limits` (ttl `LOGIN_WINDOW`), keys
  `login.account.<id>`, `login.unknown.<hash>` and `login.address.<hex>`. Where it differs from
  3.3:
  - each attempt is written to the KV up front, by compare-and-set, as an entry with its own id
    (`LimitAttemptsBin`), so parallel guesses on every sdk share one limit and two failures in one
    millisecond both count. The write runs while the password is checked, and the KV's verdict is
    read only then, so a refused guess learns nothing and a success waits only when the KV is
    slower than argon2. A failure costs no further write; a success removes its address entry
    and deletes the account key in the background;
  - API-key and game ticket checks reserve the address locally and write only a failure, in the
    background, so a valid key or ticket never touches the KV;
  - every KV call is bounded at 500 ms. A failed or timed-out call opens a breaker: for 5 s every
    key is counted by this sdk alone, from the attempts it remembers, those it wrote to the KV
    included. Measured with the JetStream container paused: the first sign-in took 503 ms, the
    next two 25 us together. So at most 500 ms is added to sign-ins in flight when JetStream
    stops answering, and none for the following 5 s;
  - a refusal from the KV is trusted for 2 s; a success or reset on another sdk frees the key
    within that, and at once on an sdk that holds no fresh refusal;
  - the web budgets (register, sign-in, redeem, rename per address, rename per account, the
    registration page) moved to a second bucket, `global_budgets`, ttl 24 h for the longest
    window, through the same code. The 120 per minute flood guard stays per copy, since counting
    it in the KV would turn a flood into JetStream writes;
  - both buckets are created with `[sdk] limits_max_bytes` (64 MiB) and `DiscardPolicy::New`;
    a full bucket fails writes, which opens the breaker like an outage;
  - `MemoryKv` drops every expired key on each 1024th write, so the all-in-one's store stays
    bounded without a sweep;
  - a failed `Kv::open` (hub broker, no `jetstream_domain`, no JetStream) logs a warning and the
    sdk counts alone instead of refusing to start;
  - Caddy `client_ip_hash` is not added: with the one `sdk:8080` upstream Caddy has nothing to
    balance (Docker's DNS spreads the copies), and dynamic upstreams would change failover.
  The infra sdk sets `jetstream_domain = hub`. Transport gains `LimitAttemptsBin`,
  `Kv::open_capped` and a `fixtures` feature with `Kv::set_delay`. Unit tests (two sdks, parallel
  guesses, same-millisecond failures, window and bucket expiry, release, a success freeing the
  other sdk, the breaker's timing, an outage with a non-empty bucket), the two-sdk `Accounts`
  tests (sequential, 40 parallel guesses, a shared budget) and the four JetStream tests (combined
  limit, parallel guesses, a full bucket, a paused container) pass. No in-game check.
- [12-12-2026] (18:05:00) Phase 9 built on `feat/multi-leases` (PLT-365). One lease runner per
  multi holds every service's leases, counting each service only among the instances that run it,
  so instances may run different service sets; the region-wide services lease one partition each
  (phase 10 reshapes them) and start fresh on every win. Where it differs from 3.0, 3.2 and the
  phase:
  - multi's records stay in dbgate, not in KV, and leases only decide who serves. dbgate stores a
    blob save only one version past the stored one (an identical resend counts as written) and
    deletes only at the stored version, so a stalled former owner's write is `Stale` whenever it
    lands; no write is fenced through the state bucket;
  - the in-process and hub brokers stay static: no lease runner, every partition won at once, the
    `alive` guard kept, no state bucket (the hub has no KV yet). `Broker::is_in_process` picks it;
  - `serve` pins only the static brokers; on NATS a multi that sets it refuses to start;
  - a lost partition's subjects are aborted and its caches (mail and social slots, the mail retry
    set, gcg seats and offline sinks) dropped, again before a win;
  - on shutdown the subjects stop first, then the runner's own token releases the leases;
  - `partitions = 64` and `jetstream_domain` (`hub`, or the region on a leaf) are set in the region
    compose files. Measured on nats:2.15 with the 6 s ttl: failover after a killed multi 14.0 s.
- [12-12-2026] (18:35:00) Phase 9 review fixes. Saves are expected-version writes on every backend
  (above), so the per-save fenced `StateKv::put` (an atomic batch through one stream leader per
  save) is gone. A gcg snapshot write whose reply was lost goes out again unchanged before the
  next one. The runner went from one per service to one per instance: lease renewals stay at one
  write per lease per ttl / 3, the member key, member scan, fence scan and incarnation read are
  one each per instance. For the region stack (260 leases, 6 s ttl) with two multis: 138 to 131
  writes/s, 16 to 2 scans/s, 8 to 1 reads/s. Renewals stay O(leases): an O(1) renewal per
  instance needs claims that hold while a liveness key does, which this phase doesn't build.
  Failover on nats:2.15 after the change: 13.9 s.
- [12-12-2026] (22:47:00) Phase 13 built on `feat/robot-swarm`; usage in `docs/wiki/LOAD_TESTING.md`.
  `open-shen-robot swarm` drives scripted robots, not replayed recordings: login, born, the scene
  entry steps, pings every 5 s, a 2 m/s walk every 100 ms, a hit a second on the first monster seen,
  and co-op groups of 4 (the guests open state 49 through the console chat, apply, are agreed and
  join). Accounts are `<prefix>-<n>` through sdk `auto_create` with one `SWARM_PASSWORD`, no
  accounts file. One multi-thread runtime, one task and UDP socket per robot, KCP updated every
  50 ms; `--shard i/n` splits the robots (each scenario round the shards, a group in one shard).
  The report is `summary.txt`/`summary.json`, `timeline.csv` and `clients.csv`, with a `Load.max`
  suggestion from the last healthy sample (no failures, tick p99 under 100 ms, no new overruns,
  20 % headroom). New server metrics: `open_shen_process_cpu_seconds` and
  `open_shen_process_resident_bytes` on every server, `open_shen_game_tick_seconds` and
  `open_shen_game_tick_overruns_total`. Not added: the gate driver busy ratio, router queue depth
  and node and multi per-message time; no `--echo-game` stub. Validated against a throwaway
  all-in-one on spare ports: 20 robots (5 idle, 5 walk, 2 fight, 8 co-op), ramp 2/s, 3 min, all
  20 logged in and finished; login p50 114 ms, p99 321 ms; ping p50 0.2 ms, p99 3.0 ms; 74
  packets/s sent, 72 received; 348 hits; 8 of 8 co-op robots joined; the server at 0.09 cores,
  622 MiB RSS, tick p99 9.6 ms; `Load.max` lower bound 16. Two shards of 4 split 8 robots with
  both scenarios in each.
- [12-12-2026] (23:56:32) Phase 13 reworked after two adversarial reviews.
  - Shards merge: `summary.json` holds log-linear latency histograms (under 1 % off), raw counts
    and a timeline stamped with wall-clock milliseconds; `open-shen-robot swarm-merge DIR...`
    adds the shards up, lines the timelines up by clock and judges `Load.max` again.
  - Pings run on a fixed schedule and are matched to `PingRsp` by seq. A round trip counts from
    the planned send, a reply after 5 s is late but timed, a ping unanswered after 30 s (5 s at
    the end) is lost. Walk and hit keep their schedule and skip missed slots.
  - A 10 ms lag probe reports the swarm runtime's lateness; a window with over 1 % of its wakes
    50 ms late stops the judgement as swarm-limited. The swarm's CPU per robot-second is reported.
  - `Load.max` is judged per sample window: over 1 % of the window's active robots failing
    server-side, tick p99 or tick start lateness p99 past the game's exported tick period, or a
    gate's udp driver over 90 % busy. The count online is the games' online players (gate
    sessions without a game), so it is region-wide. Only a degraded region prints numbers;
    otherwise "not reached". Swarm-side failures (socket, encode) and aborted robots are
    counted apart; gate connects are resent up to 3 times.
  - Robots ack on arrival and decode only the kinds they answer, and send the 7.2 login's
    request burst (33 requests in four bursts around scene entry). `--prefix` must start with
    `swarm`; `--threads 0` is refused.
  - New server metrics: `open_shen_process_cpu_milliseconds_total` (replaces the CPU gauge; the
    exporter's counters hold whole numbers), `open_shen_game_tick_lateness_seconds`,
    `open_shen_game_tick_period_seconds`, `open_shen_gate_kcp_retransmits_total`,
    `open_shen_gate_udp_busy_ratio`, `open_shen_gate_router_queue_depth`,
    `open_shen_node_message_seconds`, `open_shen_multi_request_seconds`. World-task lateness is
    the tick lateness.
  - Gate-only mode is `[game] echo = true`, not a `--echo-game` flag: the bootstrap refuses
    arguments it doesn't know. It logs players in at node and echoes every other packet.
  - Validated on the throwaway all-in-one, 20 robots (5 idle, 5 walk, 2 fight, 8 co-op), ramp
    2/s, 2 min: all logged in and finished; login p50 129 ms, p99 1139 ms; rtt p50 1.4 ms, p99
    22 ms; 470 pings, none late or lost; 8 of 8 joined; swarm 0.67 ms CPU per robot-second; server
    0.09 cores, 812 MiB, tick p99 18 ms, lateness p99 28 ms, udp busy 0.7 %, 0 to 8 gate
    retransmits per run (8 with a 110 ms swarm stall from other builds on the host);
    `Load.max` not reached. Two shards of 10 merged into 20 robots, 350 pings, 0 lost, each shard
    seeing the region's 20 players. The echo mode ran 5 robots clean.
- [12-12-2026] (23:10:00) Phase 11 built on `feat/node-kv-store` (PLT-364, 028 "State in the
  region's bucket"). With `jetstream_domain` set, node keeps its state in `<region>_node` and runs
  `Leases::shared` over one partition in `<region>_node_leases`; a second node stands by instead
  of being refused. Without it (hub broker, NATS without the key) node keeps a bucket of its own
  process and the one-node check; the all-in-one keeps its bucket on the in-process bus. Measured
  on nats:2.15 with the 6 s lease ttl: takeover 12.7 to 13.0 s after the active node is killed.
  Where it differs from 3.1:
  - no ttl on `server.*`: liveness is not stored, every server read back counts as just heard;
    heartbeats write only a status change, and `commands.*` stays inside `server.*`;
  - `epoch_base` is one field of a `meta` key, with the node incarnation and an `epoch_floor`. The
    incarnation is kept while the bucket lives, so a takeover publishes `node.started` under it
    and nothing re-announces; an empty or lost bucket gets a new one and the recovery window;
  - every load rewrites `meta` first, and the clock starts at `epoch_base` plus that revision; a
    re-announced epoch past the revisions stores an `epoch_floor` 2^20 above it;
  - each message is written through before it is answered, the changed keys 32 at a time, so the
    node still decides one message at a time; a failed write answers `Unavailable` and reads the
    store back. In-game checks not run.
- [12-12-2026] (23:55:00) Phase 11 reworked on `feat/node-kv-store` after two reviews (028 "State
  in the region's bucket" has the design):
  - group commit: node takes every ready message into one batch (up to 1024), writes its changed
    keys in fenced atomic batches of 500, then sends what the messages held, reads included; a
    write that changes no bytes is skipped. Logins per second (begin, commit, nickname; debug
    build, nats:2.15, node behind a delay proxy), before then after: 20 then 1282 at 2 ms RTT
    with 256 logins in flight, 4723 with 1024; 10 then 651 at 30 ms with 256, 2861 with 1024;
  - delete markers carry a 1 s per-message ttl (`DELETE_MARKER_TTL`), turned on for a state
    bucket made before; 5000 deleted keys leave nothing stored. Each scan step has its own
    timeout. Three failed reads or a corrupt `meta` give the lease up for a standby;
  - after a takeover or a failed write node publishes `node.resync`, and games resend their
    notifies of the last 60 s, which frees a player whose logout was lost in the gap;
  - pending deadlines, holds and each server's last-seen time are stored as wall-clock ms, so a
    new owner keeps only what was left of each;
  - a failed write is tried twice more before the store is read back, and a reload under the
    same incarnation sends no `node.started`; nothing is answered past the lease's local deadline;
  - the in-memory fallback logs a warning. Takeover on nats:2.15 with the 6 s ttl: 13.0 s against
    a derived budget of 15 s. In-game checks under PLT-108 and PLT-364 not run.
- [12-12-2026] (19:40:00) Phase 11 final review on `feat/node-kv-store`:
  - a takeover kept each server only what was left of its ttl and ran an expiry at once, so nearly
    every game went down; servers read back now get a full ttl, the first expiry waits a tick and
    `last_seen_ms` is gone;
  - a flush over 500 keys went out as parallel batches; it now goes in change order, one batch
    after another, and only messages whose changes all landed are answered as saved. A game's
    abort drops a login it committed, for a commit that landed but was answered `Unavailable`;
  - a resent online status no longer takes a save-wait back. JetStream must accept atomic batches
    of 501 messages. In-game checks not run.
- [12-12-2026] (20:45:00) Phase 12 built on `feat/node-partitions` (PLT-367); design in 028 "State
  in the region's bucket". Where it differs from 3.1 and the phase:
  - callers are unchanged and no `node-partitions` capability exists: uid requests stay on the
    node queue group, and the node that gets one relays it to the owner on `R.node.p<k>.relay`
    (`NodeRelayReq` carries the original sender) unless it owns the partition, one extra round
    trip between nodes for (N-1)/N of them. The uid notifies fan out to every node instead, each
    keeping its own uids, so a game's status batch is never split;
  - the registry is not watched from the bucket: the registry messages fan out to every node,
    each keeping a live copy with loads for its chooser and purging its own partitions, and only
    partition 0's owner answers them, writes `server.*` and publishes changes. A watch would need
    a write per heartbeat for the loads; phase 11 writes none;
  - keys are `p<k>.online.<uid>`, `p<k>.home.<uid>`, `p<k>.hold.<uid>` and `p<k>.meta`, so a
    takeover scans one prefix per partition; each partition keeps its own `epoch_base` and floor,
    and `meta` keeps the incarnation and the partition count. Phase 11's keys are ignored and its
    `meta` (no count) gets a new incarnation, so games re-announce once;
  - one node runs one loop for all its partitions and writes a commit's keys in one atomic batch
    with a fence check per partition (`StateKv::write_grouped`). One batch per partition gave
    373 logins/s on one node with 64 partitions;
  - a transfer to a host or home in another partition asks that partition's owner first;
  - `[node] partitions` defaults to 1, and the region compose file sets 64, as multi does.
  Measured on nats:2.15 with the 6 s lease ttl (debug build, 256 logins in flight): three nodes
  on 64 partitions, one killed, its 20 partitions served again by the other two after 12.7 to
  13.6 s (three runs), while a login in a kept partition answered in 5 ms; the one-partition
  standby takes over in 12.1 to 13.0 s. Logins per second: 3307 on one node and one partition, 1593 on one node and 64
  partitions (the fence checks), 1666 on three nodes and 64 partitions, so JetStream's one stream
  bounds it, not node. In-game checks under PLT-367 not run.
- [12-13-2026] (00:40:00) Phase 10 built on `feat/multi-region-wide-services` (PLT-366). The
  calendar, blueprint index and co-op directory run on every multi with no lease
  (`MultiService::is_replicated`, won locally at start), and match is leased over all 64
  partitions like mail, its pools placed by match id. Where it differs from 3.2 and the phase:
  - no `mp.resync`: the games already republish every listing each 60 s, so a directory copy
    started while node lists another multi running mp hears the fanout for 65 s before it answers
    list and get, and answers at once when node lists no other copy (a dead peer drops off after
    node's 15 s server ttl);
  - no `match.reset`: a moved pool starts empty, and the game's existing 10 s unit sync gets
    `MATCH_NOT_IN_MATCH` and stops the match with `SYSTEM_ERROR`, so the player queues again by
    hand. Persisting the pools in KV was not built: a pool holds confirm deadlines, timeouts and
    rematch state that a new owner would have to replay;
  - the pool key is the match id alone (`target_id % partitions`); two kinds sharing an id share a
    partition, never a pool. The game routes add by the start's target and remove, confirm, sync
    and member reports by the player's match state, falling back to the target of its last start
    for a cancel sent once the state is idle. Each match call now asks node for the partition
    count, as mail and social calls already did;
  - the calendar copy also reloads after 60 s, in case an `activity.changed` was lost, and a stale
    save reloads and edits again up to three saves;
  - a player queued in two pools on two multis is no longer refused by multi; the game's match
    state still refuses a second start.
  Tests: two multis on the in-process bus answer all three services alike before and after one
  stops and split the match pools 2/2, a moved pool's sync answering `MATCH_NOT_IN_MATCH`; on
  nats:2.15 the directory answers from the survivor at once and the match partitions moved in
  13.8 s. Upgrade every multi of a region and its games together (DEPLOYING). In-game checks not
  run.
- [12-13-2026] (01:05:00) Phase 10 reworked on `feat/multi-region-wide-services` after two
  reviews:
  - a game refetches the calendar after `activity.changed`, with the same 1 to 60 s pauses, until a
    multi answers at least the notice's revision; a copy that missed the notice no longer sticks;
  - a calendar copy whose 60 s reload fails keeps serving what it holds and tries again 5 s later;
    only a first load that fails fails the call;
  - multi refuses a match unit whose `target_id % partitions` is not its partition, with
    `SVR_ERROR` and a warning, so a game older than this phase cannot split a pool;
  - the game refuses a start while another member of the world is matching, and keeps a host's
    last start only until the host is idle with nothing left to send or a cancel reads it;
  - a warming directory copy waits only while another copy answers a probe on `mp.status.get`,
    so copies restarted together, or one restarted beside a warming one, never all stay silent.
  In-game checks not run.
- [12-13-2026] (03:45:00) Phase 12 reworked on `feat/node-partitions` after two reviews; design in
  028 "State in the region's bucket":
  - a partition opened empty asks games for its uids (`node.reannounce.ask`) and refuses only its
    own logins, transfers into it, its home claims and lookups and locates of its uids, for the
    window from the ask; count, online and re-announce name the partitions nobody served
    (`missing_partitions`), and a game re-announces those after 1 s, doubling up to 30 s, until
    every partition answered; a locate into one fails `Unavailable`;
  - a node refuses to serve beside another partition or bucket count in `meta`, or beside a
    phase 11 node: phase 12's leases are now `lease.uid.<k>`, so a live `lease.node.0` with a
    numeric owner is one. Partition 0's owner holds that lease itself, so an old node started
    later stands by. Stop every old node before upgrading (DEPLOYING);
  - gathers ask each other node once on `R.node.<id>.gather` for the partitions its leases hold;
    a partition left unanswered is asked again 150 ms later on its own relay subject, all within
    half the request timeout;
  - a fenced batch falls back to each partition alone, 8 at once, all within 2 s; any other
    failure is tried twice more, then fails the bucket's partitions at once, which are read
    back. `write_grouped` refuses more than 500 writes;
  - won partitions are read off the loop, 8 at once, and served once read;
  - only partition 0's owner expires and probes servers, the others applying its downs; its next
    owner publishes the ups and downs its copy holds beyond the stored records;
  - takeovers within 200 ms share one `node.resync`, naming its partitions, and games resend only
    those uids;
  - a transfer whose target's partition moved here during the lookup decides locally; the
    lookup stays an unfenced read (028);
  - a read handled before a partition was lost in its batch fails instead of answering stale;
  - `[node] buckets` spreads the partitions over that many state buckets (`k % buckets`), each
    written by its own atomic batch, all at once, its fences in its own bucket (`Leases::split`).
    The default is 1.
  Measured on one nats:2.15 server on a shared host (debug, 64 partitions, 1024 logins in flight,
  8 test threads; the bench had shared one thread between every node): before, 6379 and 7051
  logins/s on one node, 7446 and 6850 on three; after with 1 bucket, 6032 and 6632 on one, 4986
  and 6634 on three; after with 8 buckets, 8228 and 5439 on one, 4551 and 5423 on three. Three
  nodes add nothing on one host before or after, and 8 buckets add batches, not throughput, so the
  shared NATS server and the bench are the limit; more buckets need a JetStream cluster that
  spreads their leaders. Failover of 22 partitions: 12.9 to 18.1 s after (most 13 to 15), 14.5 to
  15.2 s before on the same host; a moved partition serves within 60 ms of being won, the rest is
  the lease runners' tick phase. In-game checks under PLT-367 not run.
- [12-30-2026] (07:35:00) An owner outlives one bad renewal. `two_multis_on_jetstream_share_the_directory_and_split_the_match_pools`
  failed now and then: after the other multi died, the survivor's own pools were empty too. The test was
  right. Renewals go out every ttl / 3 (2 s) and a served partition's deadline was ttl / 2 (3 s) after the
  last one, so one JetStream answer over 0.75 s late gave up every partition of that instance, with its match
  pools, duel rooms and node replies, and it won them back empty two ttls later. Now:
  - the deadline is five sixths of a ttl, so the next renewal still comes in time. Two owners can't overlap:
    the lease runs out a full ttl after the last renewal that landed, and a new owner waits one more. A lease
    may also go early (a recreated bucket, a clock stepped forward), so a new owner waits at least as long from
    its claim as a cut off old one may still serve, however late in its tick the claim landed;
  - a renewal whose answer got lost may still have landed and moved the revision, so the next one conflicted
    with our own write. `Kv::renew` reads the key then and goes on when the value is still ours. So an owner's
    name has to mean one process: a multi's carries its incarnation now, as node's does, or one that stalled
    past its ttl would take the lease of its restarted self;
  - open: on a replicated bucket that read may come from a follower a renewal behind. The instance then
    gives the partition up, as it did before; it never serves one twice.
  Tests, each seen failing first: `one_renewal_that_never_arrived_loses_no_partition`,
  `one_renewal_whose_answer_got_lost_loses_no_partition`,
  `a_partition_claimed_late_in_a_tick_still_waits_as_long_as_its_old_owner_may_serve` and multi's
  `a_multi_that_stalled_never_takes_the_lease_of_its_restarted_self`. On nats 2.15 a hang of 1.3 s two seconds after
  the other multi died emptied the survivor's pools before and does nothing now.
- [12-31-2026] (01:15:00) A takeover no longer stalls. `a_dead_node_s_partitions_move_within_the_failover_budget_on_jetstream`
  took up to 18 s in CI, of 15 s agreed. Four causes, all in `kv/leases.rs`:
  - claims ran inside a tick's budget, so on a store that answers in some 130 ms a call none ever came through. They
    run beside the ticks now and are kept across them;
  - the grace was only looked at every ttl / 3. It ends on a timer of its own, five sixths of a ttl after the claim;
  - free leases were only looked for at the renewals. A second look falls halfway between two, and stops where the
    next renewal is due, so a slow one can't cost a served partition;
  - a scan of the members can miss one that renews just then. Its return counted as a join, which holds every claim
    back for one ttl. Only a member not seen for one ttl has joined now. That ttl is counted in scans that came
    through, six of them: an outage then makes nobody new, and a member a look saw first settles as late as any other.
  Tests, each seen failing first: `a_slow_store_does_not_hold_a_failover_up_for_another_tick`,
  `claims_longer_than_a_tick_all_come_through`, `a_grace_that_ends_inside_a_tick_is_not_missed`,
  `a_lease_that_runs_out_just_after_a_renewal_is_claimed_before_the_next`,
  `a_look_between_two_renewals_never_holds_the_next_one_up`, `an_outage_makes_no_member_count_as_new`,
  `an_instance_restarted_between_two_renewals_costs_the_survivor_nothing`. The scan is covered by
  `a_member_one_scan_missed_has_not_joined_anew`. Before the last three, on nats 2.15 with two busy
  cores: 60 runs, median 12.0 s, longest 14.1 s; before the whole change, 2 of 30 took more than 15 s.
