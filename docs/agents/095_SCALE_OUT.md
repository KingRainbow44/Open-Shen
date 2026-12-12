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
- regional NATS leaf nodes (`feat/nats-leaf-nodes`).

The game world itself stays one task per world (001, human). A world is never split across
processes; scaling the game means more game servers, and knowing how many players one holds
(section 3.10).

## 2. Depends on

- 001 section 1: `node` is a registry only; the broker abstraction; the all-in-one on the
  in-process broker with SQLite. This plan reopens 001's agent decision "There is no Redis" (see
  open question 2). It does not touch any human decision.
- 011 (node), 012 (transport), 014 (data), 023 (sdk accounts), 025 (dispatch), 036 (multi), 085
  (packet replay robot).

## 3. Design

### 3.0 The shared piece: leased partitions

Node, multi and the match pools all need the same thing: a fixed set of partitions, each owned by
exactly one live instance at a time, that moves to another instance when its owner dies or a new
instance joins. Today multi has the fixed set (`PartitionMap`,
`crates/open-shen-transport/src/multi.rs:46` `of_uid`) but ownership is static config plus a refusal (`ensure_alone`, `multi/src/lib.rs:98`,
`service/mod.rs:278`), and node has no partitions at all.

Build it once, in `open-shen-transport`:

```rust
pub struct LeaseTerm(NonZeroU64);            // monotonic per partition, from the lease backend

pub enum LeaseEvent {
    Won { partition: Partition, term: LeaseTerm },
    Lost { partition: Partition },           // renew failed past ttl / 2: stop serving at once
}

pub struct Leases { /* backend, ttl, wanted share */ }

impl Leases {
    /// Claims free partitions up to ceil(count / live instances), renews held ones every ttl / 3.
    pub async fn run(self, events: mpsc::Sender<LeaseEvent>, stop: CancellationToken);
}
```

- **Virtual partitions.** The count is fixed per region (default 64 for split stacks, 1 for the
  all-in-one) and never changes at runtime. Instances come and go; partitions move. Adding a
  third multi or node is "start it", with no repartition and no restart of the others.
- **Balance.** Each instance wants `ceil(count / live)` partitions, where `live` is the instance
  count node lists for its kind. An instance over its share releases its newest partitions after
  a grace period, so a joining instance picks them up.
- **Fencing.** A new owner waits one full ttl after the old lease expired before serving, and an
  owner that cannot renew within ttl / 2 stops serving that partition. The `LeaseTerm` travels in
  replies and in `node.started`-style notices, so a caller drops an answer from an older term.
- **Backends.** `Local` (in-process and socket hub: always granted, term 1), and one networked
  backend chosen by open question 1. Recommended: NATS JetStream KV, bucket `leases`, key
  `<region>.<service>.<partition>`, created with `create` and renewed with `update(revision)`
  (compare and set), per-key TTL (NATS 2.11 or newer; infra ships 2.15). The KV revision is the
  term.

Options for the backend:

| Option | For | Against |
|---|---|---|
| JetStream KV (recommended) | No new service; CAS and TTL built in; NATS is already on every path | Turns on JetStream, so NATS needs storage and, for no SPOF, a 3-node cluster (3.11) |
| Region Postgres row via dbgate (`lease` table, `UPDATE ... WHERE term = $old`) | NATS stays stateless | Region Postgres becomes a hard dependency of node, so a DB blip stops logins; extra dbgate round trips every renew |
| Bully election over core NATS by lowest server id | Nothing new at all | Unsafe on a network split: two owners at once, and nothing to fence with |

Size **M**. Tests: unit tests of the lease state machine on a fake clock and a fake backend
(acquire, renew, lose at ttl / 2, grace before serving, balance on join and leave, term strictly
increases); one integration test per real backend behind its feature.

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

What helps: node's player and home state is a cache of what the games hold, and it is rebuilt
from re-announces (`store/mod.rs:181`). Only in-flight login arbitration and holds are lost in a
restart.

**Target.** N node instances per region, each owning a slice of uids; losing one blocks logins
for only its slice, for about one lease ttl plus the recovery window, and the slice moves to a
survivor on its own.

**Options.**

1. **Partition by uid over leased partitions (recommended).**
   - Uid-keyed subjects move to `<region>.node.p<k>.<op>` via the existing `route_part`:
     `login.*`, `player.status`, `locate`, `kick`, `hold`, `nickname`, `home.*`.
   - The registry stays whole on every instance. `register`, `heartbeat` and `unregister` are
     answered by the queue group, and every instance also gets a plain (non-queue) copy to apply.
     The chooser reads load from heartbeats (`store/chooser.rs:6`), so every partition chooses
     from the same view.
   - Region-wide reads (`count`, `online` by name prefix, `server.list`, `commands.*`) are
     scatter-gather over the partitions, or answered from the replicated registry.
   - On `Won`, the instance publishes `node.started { partition, term }`. Games re-announce only
     that partition's players, and only that partition sits in recovery.
   - Trade-offs: the most moving parts. A login burst's optimistic load is counted per partition,
     so `Load.max` can overshoot by up to one burst per partition between heartbeats. The game
     must still refuse past its own max.
2. **One leader with a hot standby.** Standbys subscribe to every notify and heartbeat without a
   queue group and replay them into their own `NodeStore`; only the lease holder answers requests.
   - Failover needs no recovery window: the standby has the online map, and only pending logins
     are lost.
   - Trade-offs: never scales past one core, one task per region. Requests replayed into a
     standby (login begin and commit) need the leader to publish its decisions, which doubles
     node traffic.
3. **State in JetStream KV, stateless node.** Every instance serves any message, and login
   arbitration is CAS on `online.<uid>`.
   - Trade-offs: every login becomes 3-5 KV round trips through RAFT, and the registry plus the
     chooser's optimistic load become KV hot keys. This rewrites the store rather than moving it.
     Slowest per message.

**Pick:** option 1. Option 2's no-recovery-window is a later add on top of option 1 (a standby
per partition) if the blip in open question 10 is not acceptable.

**Epochs and clocks.**

- `EpochClock` is seeded from wall-clock microseconds (`store/epoch.rs:46`). A node on a clock
  more than 2^32 us (about 71 min) behind refuses re-announced epochs (DEPLOYING "Keeping clocks
  in sync").
- With leases, seed each partition's clock from `max(wall_micros, (term << 40))`. Terms only grow,
  so a new owner always issues above anything its partition issued before, whatever its clock.
- The same fix removes the "superseded on a clock behind" case for node.

**All-in-one.** Partition count 1, `Local` lease, so behaviour is today's, with one extra
`node.started` field.

**Migration.**

- A new node build with `partitions = 1` serves the old unpartitioned subjects too, so old games
  and gates keep working.
- Partitioned subjects are used once every game and gate in the region advertises the
  `node-partitions` capability in its registration. The region flips by config
  (`[node] partitions`), never mid-flight.
- Rolling: update games and gates, then nodes, then raise `partitions`. Raising it needs every
  node to restart once (a full-region login pause of one recovery window); after that,
  instances scale freely.

**Tests.**

- Unit: subject routing per uid (golden partition for fixed uids, matching multi's `of_uid`); the
  epoch seed from a term; scatter-gather merge of `count` and `online`.
- Integration on `InProcessBus` with the networked lease faked: two nodes and two games; kill the
  owner of the partition holding uid U; the survivor wins it, the games re-announce, a login for U
  succeeds after the window and a login for a uid in another partition never paused.
- In-game:
  - two nodes up; kill the one holding your uid's partition; log in within 30 s; the client
    reaches the world once the window ends;
  - two players in different node partitions, each on a different game; one joins the other's
    world in co-op; the transfer lands in the host's world.

**Size L.**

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

1. **Per service, the cheapest shape that scales (recommended).**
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
  (`src/open-shen-sdk/src/accounts/limiter.rs:24-29`, which says so). N sdks behind Caddy allow N times the limit per account.
- `AddressLimiter` in `crates/open-shen-bootstrap/src/http/limiter.rs:12` is per process too; sdk
  and dispatch both use it as a flood guard per address.
- Per-instance server ids in compose are the other writer's.

**Target.** The per-account limit holds across any number of sdks. The per-address flood guard is
close enough.

**Options.**

1. **Login failures in the accounts database; flood guard sticky by address (recommended).**
   - A `login_failure(key, at)` table, with a count over the window on check and an insert on a
     kept failure. Failed logins are rare, so this adds no load on success.
   - For the flood guard, Caddy's `lb_policy client_ip_hash` sends one address to one sdk or
     dispatch, so the per-process window is exact for that address.
   - Trade-offs: one more query on a failed login only. The flood guard's limit moves when an
     instance dies, which is harmless.
2. **NATS KV counters.** One key per limit key, CAS increment with TTL.
   - Trade-offs: JetStream for a counter. A CAS loop on a hot attacked key. Needs `Local` for the
     all-in-one anyway.
3. **Divide the configured limit by the instance count.**
   - Trade-offs: S, but wrong whenever the count changes, and a scripted attacker learns which
     instance is which.

**Pick:** option 1. The table also survives an sdk restart, which today resets every window.

**All-in-one.** The same table in its SQLite file; the HTTP flood guard needs no change.

**Migration.** A migration adds the table. Until every sdk runs the new build, old ones keep their
in-memory count, which is no worse than today.

**Tests.** Unit: the window count over the table on SQLite (both backends in CI). Integration: two
sdk instances on one database; `per_account` failures split across them refuse the next login on
either. No in-game check: HTTP only.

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

1. **HA Postgres, documented, no code (recommended for now).** A primary with a synchronous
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

1. **HA now, uid sharding designed and built only when needed (recommended).**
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

1. **Measure first, then shard the driver with `SO_REUSEPORT` (recommended).** K sockets on one
   port, one driver per socket, `K = cores` by default. The kernel hashes the 4-tuple, so one
   client stays on one socket.
   - The conv id carries the shard number in its top bits. A datagram whose conv belongs to
     another shard (NAT rebinding moved the client's port) is forwarded to that shard's driver
     over a channel.
   - The router shards by session id the same way: the tunnel reader picks
     `router[session % K]`.
   - Trade-offs: M. Linux and BSD only, so Windows keeps K = 1.
2. **One driver, KCP work in session tasks.** The driver only does `recv_from` and `send_to`.
   - Trade-offs: the KCP state machine then needs a lock or a channel hop per datagram, which is
     where today's cost is.
3. **Only more gates.** Document "one gate per core, each on its own port".
   - Trade-offs: zero code, but one public UDP port per core, and dispatch hands players out one
     gate at a time.

**Pick:** option 1, gated on the load test (3.10) showing a gate core saturated before the game.
Until then option 3 is the answer, and it works today.

**All-in-one.** K = 1 by default (`[gate] udp_shards = 1`).

**Size M.**

**Tests.** Unit: conv shard bits round trip; a foreign-shard datagram reaches its owner.
In-game: log in through a gate with `udp_shards = 4`; play two minutes; switch networks
(Wi-Fi to wired) mid-session; the session survives.

### 3.7 dispatch gate choice

**Limit.** Each dispatch counts its own pending picks on top of node's list
(`src/open-shen-dispatch/src/gates/mod.rs:25,90,98`). N dispatches between two list refreshes each think the same gate is least loaded, so a login
burst piles onto one gate.

**Options.**

1. **Power of two choices (recommended).** Pick two open gates at random and take the less
   loaded. Herding stops whatever the instance count. S.
2. Gates report their own pending handshakes in their heartbeat. Needs a field and a faster
   heartbeat for little gain.

**Pick:** option 1. Unit test: 4 dispatch instances, 1000 picks over 4 equal gates, max spread
under 15 %. No in-game check. **S.**

### 3.8 admin

**Limit.** Stateless (every call goes to node or a game), but its TLS certificate is generated
into its own volume (`src/open-shen-admin/src/tls.rs`). A second admin instance has a different
certificate, so a pinned CLI fails over to it with a trust error.

**Option (only one worth doing).** Point both instances at one certificate (`[admin.tls]`
files from a shared secret), documented in DEPLOYING. A load balancer in front is the operator's
choice. **S**, docs only.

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

**Result.** A measured `Load.max` default for game and gate, written into the config docs, and
the answer to whether 3.6 is needed.

**Tests.** Unit: the swarm's ramp scheduler and account pool. The harness is itself the check;
no in-game item (robots are not a client check). **Size M.**

### 3.11 NATS

**Limit.** Infra runs one `nats` container (`resources/compose/infra-deploy.yml:71-75`) with no
cluster and no JetStream. It is the single point of failure of the whole deployment: every server
of every region talks through it. Regional leaf nodes (the other writer) cut WAN latency and keep
a region talking to itself while it is cut off from infra, but they do not remove the central
server.

**Options.**

1. **A 3-node NATS cluster in infra, with JetStream for the lease bucket (recommended).**
   - `nats-1..3` with `cluster { routes }` and `jetstream { store_dir }`, each with its own
     volume.
   - Servers list all three in `OPEN_SHEN__BROKER__NATS__URLS`; async-nats fails over by itself.
   - The leaf nodes connect to the cluster by its route list.
   - Trade-offs: three containers, more memory, and a quorum of 2.
2. **Document a cluster, ship one node.**
   - Trade-offs: simplest compose, but the default stays a SPOF.

**Pick:** option 1, as a separate compose change once the leaf-node branch lands, so the two do
not collide. **S.**

### 3.12 Sweep: what else was checked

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
| dispatch pending picks per instance | `dispatch/src/gates/mod.rs:90` | 3.7 |
| admin certificate per instance | `admin/src/tls.rs` | 3.8 |
| single NATS server | `resources/compose/infra-deploy.yml:71` | 3.11 |

## 4. Persistence

- `login_failure (key TEXT, at BIGINT)` in the accounts database, indexed on `(key, at)`, rows
  older than the window purged on check (3.3).
- `player_uid_seq` in the region database (3.5).
- JetStream KV bucket `leases` (3.0); nothing else goes into NATS. Node and multi state stay in
  memory and in dbgate.

## 5. Events and intents

None in the logic crates. New broker messages: `node.started` gains `partition` and `term`;
`mp.resync`; `match.reset`; node uid-keyed subjects gain a partition segment.

## 6. Packets

None. No client packet changes; the in-game checks only prove the client sees no difference.

## 7. Data

None.

## 8. Tests

Listed per section. All new in-game checks, to add to `docs/CATALOGUE.md` under the features that
build them, unticked:

- node failover login (3.1);
- cross-partition co-op (3.1);
- mail after multi failover (3.2);
- blueprint across multis (3.2);
- co-op directory across multis (3.2);
- gate shards with a network switch (3.6).

## 9. References

- No reference server was consulted for this plan; the shapes are Open Shen's own.
- NATS documentation: JetStream KV `create`, `update` with expected revision, per-key TTL
  (2.11), clustering, leaf nodes.

## 10. Tasks

- [ ] Lease primitive in `open-shen-transport`, `Local` and the chosen networked backend (3.0).
- [ ] NATS cluster with JetStream in infra compose, after the leaf-node branch merges (3.11).
- [ ] Uid sequence migration and allocation (3.5).
- [ ] sdk login failures in the accounts database; Caddy `client_ip_hash` (3.3).
- [ ] dispatch power-of-two gate choice (3.7).
- [ ] Load-test `swarm` in `open-shen-robot`, the missing metrics, a first run, and the measured
  `Load.max` defaults (3.10).
- [ ] multi: leased ownership, then activity and blueprint as queue groups, the replicated mp
  directory, match pools by pool key (3.2).
- [ ] node: uid partitions over leases, the replicated registry, scatter-gather reads, the
  term-seeded epochs, the capability flag (3.1).
- [ ] gate `SO_REUSEPORT` shards, only if the load test asks for it (3.6).
- [ ] Wiki: HA Postgres for both databases, the shared admin certificate, scaling node and multi
  by adding instances (3.4, 3.5, 3.8). DEPLOYING's sdk clock note reworded by its owner (3.9).

## 11. Open questions

1. Which backend should hold the leases that give node, multi and match partitions one owner at a
   time?
   - (a) NATS JetStream KV with compare-and-set and per-key TTL (recommended): no new service, but
     NATS needs JetStream storage.
   - (b) A lease row in the region Postgres through dbgate: NATS stays stateless, but the region
     database becomes a hard dependency of logins.
   - (c) Election by lowest server id over plain NATS: nothing new, but two owners at once on a
     network split.
2. 001 says "There is no Redis" and asks to reopen it if several node instances share state. May
   node instances share state through NATS?
   - (a) Yes, only lease terms (recommended): player and home state stay in node memory, rebuilt
     from game re-announces as today.
   - (b) Yes, all node state moves into JetStream KV, so node becomes stateless.
   - (c) No shared state: node stays one instance per region and remains a single point of failure.
3. How should node scale out?
   - (a) Partition by uid over leased virtual partitions, every instance holding the whole server
     registry (recommended).
   - (b) One leader with hot standbys replaying its message stream: no failover pause, but one
     core per region.
   - (c) State in JetStream KV, any instance serves any message: slowest per login.
4. How many virtual partitions should a split region have by default (the all-in-one always has
   one)?
   - (a) 64 (recommended): room for 64 instances, cheap to track.
   - (b) 256.
   - (c) Operator must set it, no default.
5. How should multi's partition-0 services (activity calendar, blueprint index, co-op directory,
   match pools) scale?
   - (a) Each in the cheapest shape that scales (recommended): calendar and blueprint stateless on
     every instance, the co-op directory replicated on every instance, match pools partitioned by
     pool key.
   - (b) Each as one leased partition that moves on failure: highly available but one core each.
   - (c) Each as its own binary.
6. Where should sdk count failed logins so the limit holds across sdk instances?
   - (a) In the accounts database, one row per failure, with the HTTP flood guard made sticky by
     client address at Caddy (recommended).
   - (b) NATS KV counters.
   - (c) Divide the configured limit by the instance count.
7. How far should the region database scale now?
   - (a) HA Postgres documented now, uid allocation moved to a sequence, sharding by uid designed
     but built only once one primary is measured as the limit (recommended).
   - (b) Build sharding by uid in dbgate now.
   - (c) Recommend Citus to operators and build nothing.
8. Should the shipped infra compose run NATS as a 3-node cluster?
   - (a) Yes, 3 nodes with JetStream, after the leaf-node work merges (recommended).
   - (b) Document a cluster, keep shipping one node.
   - (c) Keep one node.
9. What concurrent player count per region should the load test prove first?
   - (a) 10 000 (recommended).
   - (b) 1 000.
   - (c) 100 000.
10. When a node or multi instance dies, is a pause of about 15 seconds (lease expiry plus
    re-announce) acceptable for the players whose partition it owned?
    - (a) Yes; other partitions are unaffected (recommended).
    - (b) No; add a hot standby per partition so failover has no pause.
11. Should the gate's UDP driver be sharded across cores now?
    - (a) Only after the load test shows a gate core saturating before a game does (recommended).
    - (b) Build it now.
    - (c) Never; scale by running one gate per core on separate ports.

## Progress

- [12-12-2026] (15:16:10) Plan written from a code review of node, multi, sdk, dispatch, dbgate,
  gate, admin, data and the compose files; no code changed.
