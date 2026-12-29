# Human - Game Login and Save

"Pure logic, outbox + events"

"Drain to fixpoint after each handler"

"One task per world"

"Own schema, modelled on official"

"Official transfer"

"Compose-your-own server"

"World first"

"Account ban (sdk)"

---

# Agent - Game Login and Save

## Scope

Builds `src/open-shen-game/src/login/` and `src/open-shen-game/src/save/` (beside 015's
`save/envelope.rs`, `save/offline.rs`, `save/retired.rs`):

- the `PlayerLoginReq` path from tunnel session open to `PlayerLoginRsp`: node commit, load from
  the save-wait cache or dbgate, decode, `restore_player` into the right world task, first-login
  and born data flow, offline ops, the ranked login burst plugins contribute to,
  scene entry and the response;
- relogin and reconnect within the official hold;
- `PingReq` and the ping timeout;
- disconnect, logout and kick, through one `save::leave_world`;
- the save pipeline: dirty-driven saves on the official cadence, immediate saves, data versions,
  one save in flight per aggregate, retries, the save-wait cache until dbgate acknowledges,
  shutdown flush;
- the login and save metrics;

Left to other plans: the world task and session routing (`030_GAME_RUNTIME`); dbgate's operations
(`029_DBGATE`); the envelope and blob (`015_SAVE_FORMAT`); snapshots and restores
(`021_ECS_PERSIST_MOVE`); co-op, home visits and where a transfer goes (`033_GAME_COOP_TRANSFER`);
what enter-scene sends after `PlayerEnterSceneNotify` (`041_WORLD_SCENE_ENTER`); the content of
each burst message (the feature plans named in the burst table); commands and permission checks
(`034_GAME_COMMANDS`).

Human decisions this plan follows, in the ledger's words: logic crates push to an outbox and
queues the game drains to a fixpoint after each handler, then flushes one ordered batch, and plans
note client-visible orderings; one tokio task per world; the save is Open Shen's own envelope
whose component bytes each crate owns and versions; a co-op transfer saves the guest before the
gate re-points the session; the stock game binary registers every feature plugin; M1 is login and
walk; an account ban kicks online sessions.

## Depends on

- `030_GAME_RUNTIME`: `RuntimeEnv`, `WorldDirectory`, `WorldHandle::run`, `WorldCx`
  (`attach`, `detach`, `players`, `key`), `WorldKey`, `SessionTable`, `Route`, `SessionRef`,
  `InboundPacket`. This plan needs four changes there, to be reconciled in 030:
  - `RuntimeEnv` gains `login: Arc<LoginService>`, `saves: SaveQueue`, `broker: Broker`, and
    `WorldCx::env(&self) -> &RuntimeEnv`.
  - A deferred-effect queue: `runtime::defer(world: &mut World, f: impl FnOnce(&mut WorldCx) +
    Send + 'static)`, drained by the world task after each flush. Handlers that must leave the
    world (logout) or start async work (033) use it.
  - `WorldCx::players()` counts players present in `PlayerIndex`, not attached sessions, so a
    player held for reconnect keeps the world running and its timers firing.
  - `Stopping` runs `save::leave_stopping_world` for every present player, attached or not.
  - The reader's `Opened` and `Closed` calls use the signatures under "Entry points" below.
- `020_ECS_CORE` and `021_ECS_PERSIST_MOVE`: `Registry::{restore_player, snapshot_player,
  extract_player, run_player_hooks}`, `PlayerPhase`, `SaveEnvelope`, `WorldRole`, `needs_save`,
  `SaveNeed`, `PlayerIndex`, `Outbox`, `Recipient`, `Timers`, `WallClock`. Additions asked of 020:
  `LoginRank`, `Registrar::login_notify`,
  `Registry::run_login_burst`, `Outbox::truncate(len)`. Asked of 021: `persist::mark_dirty(world,
  root)`, which drops the cursor cache so the next `needs_save` is `Dirty`.
- `013_TRANSPORT_TUNNEL`: `SessionKey`, `ClientSeq`, `CloseReason`, `TunnelSessionOpen`,
  `TransferTarget`, `TunnelSessionTransfer`, `OutboundBatch::{session_close,
  session_transfer}`.
- `026_GATE_SESSION`: the gate forwards every `PingReq` to the game instead of answering it.
- `015_SAVE_FORMAT`: `run`, `RunStop` (`Done`, `Park`, `Relay`), `R.dbgate.offline_op.park`
  (`ParkOfflineOpReq`) and the dead-letter list for parked offline ops; `open_player(uid,
  &SealedBlob)`, `seal_player(&SaveEnvelope)` (the only path for player blobs; the envelope carries
  no uid or per-entity keys, the uid is only the row key, and `decode_player` takes it for error
  context), `EnvelopeError`, `OfflineOpCursor`, `OfflineOpKind`, `pending`, `SealedBlob::seal` for
  block and home blobs, `BlobKind`. 015 writes the in-memory envelope as `PlayerSnapshot`; 021 names
  it `SaveEnvelope`. This plan uses 021's name.
- `029_DBGATE`: `LoadPlayerReq`, `LoadBlocksReq`, `SavePlayerReq`, `SaveBlocksReq`,
  `SaveResult`, `ListOfflineOpsReq`, `TrimOfflineOpsReq`.
- `028_NODE`: the login epoch, `R.node.login.commit`, `R.node.login.abort`,
  `R.node.player.status` (`PlayerStatusNotify`), `R.node.player.reannounce` (`ReannounceRsp`
  with `conflicting_uids` and `conflicting_homes`), `R.game.{id}.player.kick`,
  `Presence::start(broker, region, endpoints, commands, load, heartbeat_interval)`,
  `PresenceEvent::NodeRestarted`.
- `023_SDK_ACCOUNTS`: `G.sdk.account.get` (`GetAccountReq`, `GetAccountRsp { account:
  AccountInfo }`, permissions as `PermissionSet::to_db_string`), and `G.sdk.account.changed`
  (`AccountChangedNotify { account, change }`, `change` one of `PERMISSIONS`, `BANNED`,
  `DELETED`). 023 leaves the per-player cache to 034; it lives in `OnlineEntry.permissions` here,
  read by 034.
- `036_MULTI_SERVICES`: `OfflineOpNotify { uid, seq }` on `R.game.{id}.push.offline_op`; it
  assumed `PlayerLocator::world_of` and `offline::apply_through`, both defined here, and the
  player's creation time on the loaded player (`PlayerCreatedAt`). `ServerCalls` with its
  `PartitionMap`, and `R.multi.{part}.mail.send` (`SendMailReq { to_uid, mail,
  from_offline_op_seq }`) for `SendMail` offline ops.
- `029_DBGATE`: `LoadPlayerRsp.created_at_ms`, the `player_uid.created_at` of the uid.
- `034_GAME_COMMANDS`: reads `ClientLanguage` for its name lookups.
- `041_WORLD_SCENE_ENTER`: `enter::begin_login_enter(world, player, LoginEnter { kind:
  LoginEnterKind })`, `enter::begin_arrival(world, player, Arrival)`.
- `033_GAME_COOP_TRANSFER`: `coop::admit`, `Admission::Join { world, role, arrival }`, the home
  worlds' `HomeClaim`s for the re-announce (033's struct, sent as 028's `AnnouncedHomeBody`) and
  the unload of the homes it loses (blocked on 033's open questions 1 and 2).
- `064_FEATURE_SHOP`: `PlayerRechargeDataNotify` at rank 2800, `BattlePassAllDataNotify` at rank
  3000.
- 056 `avatar::count(world, player) -> usize`; intent `player_core::intent::RequestSave { uid }`.
- `046_WORLD_GROUP`: `insert_loaded_blocks`, `collect_dirty_blocks -> Result<Vec<DirtyBlock>,
  GroupError>`, `mark_block_dirty`; 015's `encode_block` and `decode_block`.
- `054_PLAYER_BASIC`: `basic::notify_all`, `basic::set_born_data(world, player, AvatarId, &str)`,
  `basic::check_born_data(&World, Entity, AvatarId, &str) -> Result<(), Retcode>` (avatar and the
  local nickname checks), `basic::audit::born_audit(&World, Entity, &str) -> Option<BornAudit>`
  (`Some` only when `[game.audit] url` is set), `basic::audit::born_verdict(Option<u32>) ->
  Result<(), Retcode>`, `basic::summary -> ProfileSummary { nickname, level }`, `DailyRules` (054
  owns the daily reset). Player-core has no async fn; logic crates are pure (001).
- `032_GAME_SEAM`: the send of a `BornAudit`, an HTTPS `POST` off the world task whose result is
  the reply's `action` as `Option<u32>` (`None` on failure or timeout).
- `022_SERVER_FACADE`: the offline op handler table registered with
  `GameBuilder::offline_op(OfflineOpKind, OfflineOpHandler)`, reached as `RuntimeEnv::offline_ops`
  (030).
- `003_TYPES`: `Uid`, `AccountId`, `BlockId`, `AvatarId`, `UnixMillis`, `Retcode` (`FAIL`,
  `LOGIN_DB_FAIL`, `LOGIN_INIT_FAIL`), `PermissionSet`, `CloseReason`.

## Design

### Module layout

```
src/open-shen-game/src/login/
  mod.rs        LoginService, entry points, PlayerLocator, OnlineEntry
  driver.rs     the async login driver, LoginError, retcode mapping
  load.rs       LoadedPlayer: from save-wait or dbgate, block pages, offline op pages
  enter.rs      enter_world (runs on the world task), LoginKind, silent stage
  burst.rs      the rank table constants, LoginRsp builder
  born.rs       AwaitingBornData, SetPlayerBornDataReq handler
  ping.rs       PingReq handler, LastPing, the ping timeout check, the ping checks
  language.rs   ClientLanguage, PlayerCreatedAt, PlayerSetLanguageReq handler
  account.rs    the sdk ban and delete check at login, AccountChangedNotify kicks
src/open-shen-game/src/save/
  mod.rs        leave_world, LeaveReason, save_now, SaveTrigger
  versions.rs   SaveVersions
  queue.rs      SaveQueue, SaveJob, AggregateKey, the saver task
  state.rs      AggregateState: the pure per-aggregate state machine
  wait.rs       SaveWaitCache, SaveWaitEntry, AfterSave
  cadence.rs    the per-player save and ping timer
  shutdown.rs   flush on process shutdown
  envelope.rs offline.rs retired.rs   (015)
```

### Entry points

The names 030 assumes, with the parameters they turned out to need:

```rust
// login/mod.rs
/// Called by the tunnel reader on `Opened`; never awaits.
pub fn on_session_open(env: &RuntimeEnv, session: SessionRef, open: TunnelSessionOpen,
    trace: Option<TraceId>);
/// Called for frames of a session whose route is `Login`; never awaits.
pub fn on_frame(env: &RuntimeEnv, key: SessionKey, client_seq: ClientSeq, packet: Packet);
/// Called on `Closed` (and `Lost`) for a session whose route is `Login`.
pub fn on_session_closed(env: &RuntimeEnv, session: &SessionRef, reason: CloseReason);

// save/mod.rs
/// Takes the player out of this world for `reason`; see "Leaving".
pub fn leave_world(cx: &mut WorldCx, uid: Uid, reason: LeaveReason);
```

`SessionRef` instead of a bare `SessionKey` in `on_session_open` (the reader holds the
`TunnelTx`), and `on_session_closed` is new; both are reconciliation items for 030. The env, not
the `LoginService`, is passed (agent): the service lives in `RuntimeEnv` and the driver needs the
directory, sessions and broker beside it. `on_session_closed` takes the closed `SessionRef`, so a
stale attempt under a reused key is told apart.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    Disconnect(CloseReason),   // tunnel closed or ping timeout; saved, then held for the grace
    GraceExpired,
    Logout,                    // PlayerLogoutReq
    Kick(CloseReason),         // node, admin, sdk account change
    Relogin,                   // a newer login of this uid finished elsewhere
    Transfer(TransferTarget),  // 033: co-op join, leave, home
    ForeignWrite,              // dbgate holds another writer's save, at our version or newer
    Shutdown,
}
```

### Online directory

```rust
/// Every uid this game process holds, in a world or logging in. std lock, never across await.
pub struct PlayerLocator(RwLock<HashMap<Uid, OnlineEntry>>);

#[derive(Clone)]
pub struct OnlineEntry {
    pub world: WorldHandle,
    pub session: Option<SessionRef>,   // None while held for reconnect or transferring out
    pub epoch: LoginEpoch,
    pub account: AccountId,
    pub permissions: PermissionSet,    // from GetAccountRsp, replaced on AccountChangedNotify
}

impl PlayerLocator {
    pub fn get(&self, uid: Uid) -> Option<OnlineEntry>;
    /// The name 036 and 037 call.
    pub fn world_of(&self, uid: Uid) -> Option<WorldHandle>;
    pub fn uids(&self) -> Vec<Uid>;
}
```

Kicks, admin commands (034) and co-op (033) find a player through it. Node re-announce reads it
together with the save-wait cache.

### Login state machine (one per session)

```
Opened   --PlayerLoginReq--> Checking   (asks sdk for the account's standing)
Opened   --other frame--> Opened        (dropped at debug!)
Opened   --10 s, no PlayerLoginReq--> close LoginUnfinished, node abort
Checking --sdk: banned--> PlayerLoginRsp{BLACK_UID}, close ServerKick, node abort, kick the
         account's players here
Checking --sdk: deleted--> as banned, with PlayerLoginRsp{ACCOUNT_VEIRFY_ERROR}
Checking --else--> Locked               (waits for the per-uid login lock)
Locked   --uid online here--> Rebinding --entered--> InWorld
Locked   --else--> Committing
Committing --commit Ok--> Loading
Committing --Superseded | NotPending--> close ServerRelogin
Committing --5 s, no answer--> Committing again while login_timeout allows, else node abort
Loading  --loaded and decoded--> Entering
Loading  --error--> PlayerLoginRsp{retcode}, close ServerKick, status Offline
Entering --world.run Ok--> InWorld      (route becomes InWorld { uid, world })
Entering --world.run Err--> PlayerLoginRsp{LOGIN_INIT_FAIL}, close, status Offline
any      --session closed--> before Committing: cancel the driver, node abort; from Committing
         on the attempt runs to its end and the player leaves as a disconnect
any      --login_timeout (30 s)--> as session closed, plus close LoginUnfinished
```

The game carries the login epoch as its own `LoginEpoch(NonZeroU64)` newtype: 028's `LoginEpoch`
lives in the node server crate, which 001 section 3 forbids the game to link.

Until the driver reads `PlayerLoginReq`, a session's frames wait in a queue of 64, the gate's
parking limit (027). The gate sends the request first and its parked frames after it, so the
queue holds that burst; every frame of that stage other than the request is then dropped.

The session closing or the login timeout ends the attempt only until the commit is asked. The
commit is not raced against them: node's answer says which epoch is current. `COMMITTED` adopts
the new epoch (a rebind moves the online entry to it); `SUPERSEDED` or `NOT_PENDING` keeps the
old one, publishing nothing. Only a timeout leaves it in doubt: the commit is asked again while
the login timeout allows (028 answers a retried commit `COMMITTED`), and a commit never answered
is aborted, keeping the old epoch, since node may still hold the login pending. A kick that
arrives after the commit is honoured when the player enters: the player is attached, then leaves
with `Kick(reason)`, so node sees `SaveWait` and `Offline` as for any kick.

The driver is one tokio task per attempt, held in `LoginService` with its `AbortHandle`. A
per-uid `tokio::sync::Mutex<()>` serialises attempts for one uid on this server: two racing
logins that node sent here (028 "both go to one game") run one after the other, and the second
finds the first online and rebinds. Nothing in the driver holds a std lock across an await.

The transfer target is `TunnelSessionOpen.transfer`, never the request's own `is_transfer`,
`target_uid` or `target_home_owner_uid` fields: 027 replays the session's cached `PlayerLoginReq`
with `ClientSeq::NONE` and does not promise to rewrite them. So a transfer and a fresh login run
the same driver, and the response's transfer fields are filled from the tunnel's target.

### Commit, then load

Node's epoch replaces the official `login_rand` compare-and-set, which ran before the load. The
driver commits first (agent): a superseded attempt stops before an expensive load, and node only
grants this server a login when the player is offline or held here, so the stored data is
current.

0. Before the uid lock, so a hung sdk never holds it, `G.sdk.account.get` (5 s). An account
   whose `banned_until_ms` is above now, one with `deleted_at_ms` set, and an `ACCOUNT_NOT_EXIST`
   or `ACCOUNT_FREEZE` reply from sdk itself are refused, closed `ServerKick`, aborted at node,
   and every player of the account here is kicked as a ban notify would. A ban (sdk's
   `ACCOUNT_FREEZE`) is answered `BLACK_UID` (21), a delete (`ACCOUNT_NOT_EXIST`)
   `ACCOUNT_VEIRFY_ERROR` (12), the codes the gate answers for them (027), mapped by
   `account::client_retcode` (human answer 031#ban-retcode: codes the client has text for).
   sdk's own retcode is logged. A broker failure, no answer or any other reply fails open (human
   answer 031#sdk-unreachable): one `warn!` for that login and it goes on unchecked, with an
   empty permission set; the gate already checked the token with sdk, and a ban sdk commits later
   still kicks through `G.sdk.account.changed`.
   On by default, no switch (agent): the official gameserver checks no standing here, since its
   bans stop at token exchange, but a banned account never playing is official behaviour, and
   this only closes the gap between the gate's check and the commit with this server's own sdk.
   A session closed while the lock was awaited is not committed.
1. `R.node.login.commit { uid, login_epoch }` (5 s, asked again on a timeout while the login
   timeout allows). `SUPERSEDED` or `NOT_PENDING` stops the attempt.
2. The player load (the permissions come from step 0):
   - `SaveWaitCache::get(uid)` hit: the entry's encoded envelope, blocks, versions and creation
     time, with no player or block load from dbgate (official `loadPlayerDataFromSaveWait` copies
     the entry's `block_info_map`); the offline op list of step 4 still asks dbgate. A leave from
     the owner's big world puts every block it holds in the entry
     (`BlockCoverage::Every`); an entry made with no world store at hand (a world that died outside
     its guard) holds only the saves still queued (`Unacked`), laid over dbgate's block pages. An
     entry with no player envelope (only block saves were left waiting) reads the player row from
     `R.dbgate.player.load`. The entry stays in the cache until the login succeeds.
   - Else `R.dbgate.player.load`, then `R.dbgate.block.load` while `next_block_id != 0`.
     `exists = false` is a new player with an empty envelope and version 0; block rows dbgate
     still holds for it (a player save lost after its block saves landed) keep their versions and
     drop their groups, and start dirty, so the first block save overwrites them one version
     above. `created_at_ms` is the player's creation time (014's `player_uid.created_at`),
     present for a new player too.
3. Decode: `open_player(uid, &blob)` (015; never `SealedBlob::open` directly). Any failure,
   including `PersistError` from a part newer than this build later on, refuses the login with
   `Retcode::LOGIN_INIT_FAIL` and writes nothing (015 rule 2).
4. Offline ops: the cursor is read from the envelope's `game/offline-op-cursor` part; pages of
   `R.dbgate.offline_op.list(uid, cursor, 100)` until `more` is false.
5. Pick the world: no transfer target is `WorldKey { Big, uid }` through
   `WorldDirectory::get_or_start`. A load from dbgate first stops the owner's big world if it is
   still running, so state it kept past the save-wait never lies over rows a foreign write or
   another game stored since. A player or home target is resolved by 033's
   `coop::admit(env, uid, target) -> Admission`, which names the world, the role and the
   `Arrival`, or falls back to the player's own world with a retcode.
6. `world.run(move |cx| enter_world(cx, input))`.

```rust
pub(crate) struct LoginInput {
    pub uid: Uid,
    pub session: SessionRef,
    pub epoch: LoginEpoch,
    pub account: AccountId,
    pub permissions: PermissionSet,
    pub created_at: UnixMillis,          // player_uid.created_at, for 065's global mail filter
    pub req_seq: ClientSeq,
    pub req: PlayerLoginReq,
    pub kind: LoginKind,
    pub is_new: bool,
    pub envelope: SaveEnvelope,
    pub blocks: Vec<(BlockId, DataVersion, Vec<u8>)>,
    pub versions: SaveVersions,
    pub offline_ops: Vec<OfflineOpRow>,
    pub role: WorldRole,
    pub arrival: Option<Arrival>,        // set for Transfer, from Admission::Join (033)
    pub join_fail: Option<(TransferTarget, Retcode)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginKind { Fresh, Relogin, Transfer }

/// The enter call 041 gets: Fresh and Relogin map to `LoginEnterKind`, Transfer to its arrival.
pub(crate) enum EnterCall { Login(LoginEnter), Arrival(Arrival) }
pub(crate) fn enter_call(kind: LoginKind, is_new: bool, arrival: Option<Arrival>) -> EnterCall;
```

### Entering the world (`enter.rs`, on the world task)

```rust
pub(crate) fn enter_world(cx: &mut WorldCx, input: LoginInput) -> Result<(), LoginError>;
```

1. Mark `outbox.len()`. Owner role only: the rows `open_block` decoded at the load go to
   `insert_loaded_blocks(world, blocks)` (046), before any group can load; the rows a new player
   emptied (`LoginInput::emptied`) then get `mark_block_dirty`.
2. `registry.restore_player(world, uid, &envelope, role)`; its `Spawned` hooks run (021).
3. Insert `SaveVersions`, `LoginInfo { kind, is_new }`,
   `PlayerCreatedAt(created_at)` and `ClientLanguage` from `req.language_type`, all runtime only,
   on the player entity. `PlayerCreatedAt` is what the mail glue sends with every mailbox call
   (036, 065's global mail filter); `ClientLanguage` is the text language 034's name lookups use.
4. `is_new`: `PlayerPhase::FirstLogin` hooks (born scene and position, starting open states).
5. Apply offline ops with 015's `run`, each as a transaction, through the handler registered for its
   kind in `env.offline_ops` (022's `GameBuilder::offline_op`), until it stops (015 flow step 4).
   The cursor becomes the last applied op's seq. `Park` (an op its handler rejects, or whose kind
   has no handler in this build) and `Relay` (a `SendMail` op) hand the stop to the offline op
   driver below, which runs after this login's flush; the ops after the stop wait for it and then
   apply after the burst, outside the silent stage, so their change notifies reach the client. A
   failed park or relay never fails a login.
6. `PlayerPhase::Login` hooks: 054's audit auto-pass runs here, after the ops of step 5, so a
   verdict queued offline is applied before an auto pass. Daily reset runs inside 054's `Spawned`
   hook in step 1, so a login after a missed boundary is already refreshed here.
7. Silent stage ends: `Outbox::truncate(mark)`. Everything steps 1 to 6 pushed for this player is
   dropped, since the burst sends the full state; an item granted offline must not reach the
   client as a change notify before the store notify that lists it (agent).
8. `cx.attach(uid, session)`, directory entry, route `InWorld`; schedule the reconnect and cadence
   timers.
9. Born check: `avatar::count == 0` sends `DoSetPlayerBornDataNotify` and inserts
    `AwaitingBornData`; step 10 is skipped. With `[game.debug] auto_born` the born happens here
    instead and step 10 runs (auto born, below).
10. `registry.run_login_burst(world, player)`; then `join_fail` for a player target as
    `JoinPlayerFailNotify` (a home target's failure is answered by 075 with
    `JoinHomeWorldFailNotify`, so 031 sends nothing for it); then by `enter_call`:
    `enter::begin_login_enter(world, player, LoginEnter { kind: LoginEnterKind::Fresh` or
    `Relogin })`, or for a transfer `enter::begin_arrival(world, player, arrival)` (041). Either
    pushes `PlayerEnterSceneNotify`. A refused entry answers step 11 with 041's retcode and kicks
    the player with `ServerKick` after the flush, as official `Player::login` fails the login.
11. Push `PlayerLoginRsp` as an `Outbound` for this player with `client_seq = req_seq`.

The run settles and flushes as one batch (030), so the client sees, in this order:

```
existing player:  burst (rank order), [JoinPlayerFailNotify], PlayerEnterSceneNotify,
                  PlayerLoginRsp
new player:       DoSetPlayerBornDataNotify, PlayerLoginRsp
```

Starlight (kitkat-multiverse) sends the full burst before the born notify on 7.0; that is the
fallback if the 7.2 client stalls on a burst-less born screen.

This is the official order: `Player::login` calls `initAndBeginEnterScene`, which calls
`notifyAllData` and then joins the scene, and `PlayerLoginRsp` is sent after `login` returns.
`PlayerLoginRsp` fields set: `retcode`, `is_new_player`, `is_transfer`, `target_uid`,
`target_home_owner_uid`, `player_data_version`, and on success the version and resource fields
below; `is_relogin` is never set, as official passes false.

### Version and resource fields (`login/hotfix.rs`)

Human: "Build it: shared config home." 025's `HotfixConfig`, `ResVersionConfigToml` and
`hotfix_for` live in `open-shen-transport`, so the game reads them without linking dispatch.

- Source: 025's `[[dispatch.hotfix]]` entries from the shared file (022), read by the game's
  `load_config` (absent: none) and held by `LoginService.hotfix`. A game deployed apart from
  dispatch never runs dispatch's checks, so `load_config` refuses an empty or duplicate
  `version` through transport's `check_hotfix`, the rule dispatch applies beside its parse.
- Which entry: official `fillLoginRsp` picks by `PlayerLoginReq.platform_type`; 025 keys by the
  exact client version text, which only the gate ticket carries. The gate keeps the verified
  ticket's text and sends it as `TunnelSessionOpen.client_version` (013, 027);
  `on_session_open` takes `hotfix_for(&open.client_version, &login.hotfix)` into the attempt and
  its `LoginInput`, with a `debug!` naming the version and whether an entry matched. No ticket
  (cmd id detection) or no entry: every field stays empty, as dispatch sends it, which the 7.2
  client accepts (in-game 11-18-2026, on dispatch). Unconfirmed: the pick works only if the 7.2
  client sends dispatch's `connect_gate_ticket` back in `GetPlayerTokenReq.ticket`; no check
  so far records whether detection ran by ticket or by cmd id. The in-game check settles it.
- Only on success: official `fillLoginRsp` sets retcode 0 and runs only on the success path, so
  `with_versions` leaves a non-zero retcode's response, from the driver or the world, untouched.
- Fields, as official `fillLoginRsp`: `client_data_version`, `client_md5` (025's
  `client_data_md5`), `client_silence_data_version`, `client_silence_md5`
  (`client_silence_data_md5`), `client_version_suffix`, `client_silence_version_suffix`,
  `res_version_config` and `next_res_version_config` when set, `game_biz`, and the entry's
  `next_resource_url` as is, set only when `next_res_version_config` has a non-empty `branch`.
- Why as is: official dispatch and official `fillLoginRsp` both send the region's base URL, a
  `/` and the next branch. 025's entry stores dispatch's client-facing URLs, where
  `resource_url` already carries the current branch, so the entry's `next_resource_url` is that
  same value and the game repeats it.
- Left default: the ability hash fields, `sc_info` and `is_sc_open` (no security channel),
  `is_audit`, `register_cps`, `is_enable_client_hash_debug`.
- `total_tick_time` is set by `enter.rs`'s `respond` on every login and rebind, from the
  player's `TickPivot.total_tick_secs`, as official `fillLoginRsp` sends `getClientTotalTickTime`.
  The value is tracked on every ping whatever `[game.login_save] ping_checks` says, as official
  `onPingReq` does (human, open question 4).
- Tests (`login/hotfix.rs`): `a_hotfix_entry_fills_every_version_field_of_a_successful_login`,
  `the_response_fields_win_over_the_hotfix_fields`,
  `a_refused_login_or_a_version_without_an_entry_gets_no_version_fields`,
  `next_resource_url_is_sent_only_beside_a_next_res_version_with_a_branch`; game config test
  `the_game_refuses_an_empty_or_duplicate_hotfix_version`. The pick at session open is wiring
  and goes to the in-game check.
- In-game (`login/INDEX.md`): with a `[[dispatch.hotfix]]` entry, the gate log shows `V72`
  detected by `Ticket`, the game's `debug!` shows the client version with an entry, and login
  still enters the world.

After the run returns, the driver removes the save-wait entry, if any, and finishes. On `Err`,
the world already rolled back (`restore_player` is atomic, 021); the driver sends the failure
response, closes the session, publishes `Offline` and keeps the save-wait entry.

### The login burst (`burst.rs`)

A registered ordered list (agent): each plugin contributes its full-state notifies with a rank,
and `run_login_burst` calls hooks by ascending rank, ties in registration order.

```rust
// open-shen-ecs plugin.rs (020 addition)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoginRank(pub u16);
impl Registrar {
    pub fn login_notify(&mut self, rank: LoginRank, hook: fn(&mut World, Entity));
}
```

Ranks are 100 times the official player component's construction index, so a new feature takes
its official slot and the burst keeps the official order. `PlayerDataNotify` comes first, as
`notifyAllData` calls `notifyPlayerData` before the component loop. One exception: 054 orders
057 after 056, so 057 takes 600 instead of its official 300.

| Rank | Official comp | Messages | Plan |
|---|---|---|---|
| 100 | Basic | `basic::notify_all`: `PlayerDataNotify`, `PlayerNicknameAuditDataNotify`, `PlayerLevelRewardUpdateNotify`, `OpenStateUpdateNotify`, `PlayerSignatureAuditDataNotify` | 054 |
| 400 | Item | `StoreWeightLimitNotify`, `PlayerStoreNotify` | 055 |
| 500 | Avatar | `AvatarDataNotify`, `AvatarWeaponSkinDataNotify`, `AvatarExpeditionDataNotify`, `AvatarSatiationDataNotify` | 056 |
| 600 | Scene | `GadgetChainLevelUpdateNotify` (`AllMarkPointNotify` goes at scene init instead, on every entry as official `playerEnterScene` does; no team notify: 7.2's custom teams are the backup teams, which ride in `AvatarDataNotify`) | 057 |
| 700 | Quest | `FinishedParentQuestNotify`, `QuestListNotify`, `QuestGlobalVarNotify` | 058 |
| 1200 | Mp | `PlayerPropNotify` of `IS_MP_MODE_AVAILABLE` | 033 |
| 1300 | Cook | `CookDataNotify`, `CompoundDataNotify`, `AvatarEscoffierSkillCookDataNotify` | 068 |
| 1700 | DailyTask | `DailyTaskDataNotify` | 060 |
| 2100 | Forge | `ForgeDataNotify` | 068 |
| 2200 | Investigation | `PlayerInvestigationAllInfoNotify` | 069 |
| 2300 | Activity | `ActivityScheduleInfoNotify` | 062 |
| 2400 | Watcher | `PushTipsAllDataNotify` | 061 |
| 2600 | Tower | `TowerBriefDataNotify` | 070 |
| 2800 | Recharge | `PlayerRechargeDataNotify` | 064 |
| 2900 | Blossom | `BlossomBriefInfoNotify` | 069 |
| 3000 | BattlePass | `BattlePassAllDataNotify` | 064 |
| 3400 | Achievement | `AchievementAllDataNotify` | 067 |
| 3500 | Codex | `CodexDataFullNotify` | 067 |
| 3700 | Hunting | `HuntingOngoingNotify` for an unfinished chase (official `HuntingRecord::onLogin`) | 069 |
| 3900 | Reputation | `CityReputationDataNotify` | 069 |
| 4000 | Widget | `AllWidgetDataNotify`, `WidgetGadgetAllDataNotify` | 072 |
| 4100 | Coop | `CoopDataNotify` | 060 |
| 4300 | Combine | `CombineDataNotify` | 068 |
| 4400 | Offering | `PlayerOfferingDataNotify` | 069 |
| 4600 | Routine | `WorldAllRoutineTypeNotify` | 069 |
| 5200 | RegionSearch | `RegionSearchNotify` | 069 |
| 5300 | Home | `PlayerHomeCompInfoNotify` | 075 |
| 5800 | GroupLink | `GroupLinkAllNotify` | 069 |
| 5900 | Fishing | `PlayerFishingDataNotify` | 069 |
| 6000 | Fireworks | `FireworksReformDataNotify`, `FireworksLaunchDataNotify` | 072 |
| 6300 | Ugc | `UgcNotify`, then `UgcDungeonStarredDungeonAndRoomNotify` | 073 |
| 6700 | AranaraCollection | `AranaraCollectionDataNotify` | 069 |
| 6800 | GCG | `GCGBasicDataNotify` and the rest of 074's list (a duel's brief follows the scene entry) | 074 |
| 6900 | none (post-3.4) | the tribe data notify, once recovered | 069 |

Constants for these ranks live in `burst.rs` as `pub const RANK_*: LoginRank`. Milestone 1 needs
only ranks 100, 400, 500 and 600. Messages the 7.2 client expects that the base schema lacks
(056's `AvatarWeaponSkinDataNotify` among them) enter base with their owning plan's milestone
(009) and are slotted here by that plan; 057 adds none, since 7.2 uses the backup team messages
for its custom teams. `AvatarSatiationDataNotify` is in the avatar burst after the expeditions,
as official `PlayerAvatarComp::notifyAllData`; world-combat fills each entry (056).

### Born data (`born.rs`)

```rust
/// Runtime only: a player with no avatar, between `DoSetPlayerBornDataNotify` and its born data.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AwaitingBornData;
```

`SetPlayerBornDataReq { avatar_id, nick_name }` is registered with `on_notify`, because the
nickname audit may answer after the handler returns, and places its response with
`Outbox::respond` (020). The login plugin registers it whatever the plugin order; in a registry
without player-core no born screen is ever sent, so step 1 answers `FAIL`. The born screen itself
(step 9 above) is sent only when the registry holds player-core:

1. No `AwaitingBornData` and no avatar: respond `Retcode::FAIL`. A player who already has an
   avatar goes on to step 2, whose first check answers `REPEAT_SET_PLAYER_BORN_DATA` (116), as the
   official `onSetPlayerBornDataReq` does.
2. `basic::check_born_data` (054), in the official order: no avatar yet
   (`REPEAT_SET_PLAYER_BORN_DATA`), the nickname passes the local length and control-character
   checks, and `avatar_id` is one of the pack's hero entities, the two travelers
   (`AVATAR_ID_ERROR`). A failure is the response's retcode.
3. `basic::audit::born_audit(world, player, nickname)` (054). `Some` (only when `[game.audit]
   url` is set): `defer` (030) the game's send of that `BornAudit` (032); the reply's `action`
   comes back through `WorldHandle::run`, which maps it with `basic::audit::born_verdict(action)`.
   `Ok` continues at step 4; `Err` responds with its retcode (`NICKNAME_WORD_ILLEGAL`) and grants
   nothing. `None`: step 4 runs at once. This is the official `onSetPlayerBornDataReq`, which sends
   the nickname to its remote word filter and re-pushes the request when the filter answers.
4. `basic::set_born_data` (054) grants the avatar and sets the nickname (`PlayerNicknameNotify`);
   remove `AwaitingBornData`; a deferred `save_now`; `registry.run_login_burst(world, player)`;
   `enter::begin_login_enter(world, player, LoginEnter { kind: LoginEnterKind::Fresh })`; then
   `Outbox::respond(ctx, SetPlayerBornDataRsp { retcode: SUCC })`. A refused entry answers with
   041's retcode instead and kicks the player with `ServerKick` after the flush.

The client sees the born-data notifies, the burst, `PlayerEnterSceneNotify`, then
`SetPlayerBornDataRsp`. The scene is entered inside the handler, as the 3.4 server does (human):
`Player::setPlayerBornData` calls `setBornAvatar`, `setNickName` and then
`initAndBeginEnterScene` (`notifyAllData`, then the scene join), and the handler wrapper sends the
Rsp after it returns.

AstaPS reports that 7.1 clients play a second intro and want the scene entry only after two
false-then-true `PlayerSetPauseReq` cycles (`BornIntroGate`), while Starlight (kitkat-multiverse)
enters at once on 7.0. The new-account in-game check below decides it for 7.2: the pause-cycle
hold is built only if that check shows the client cutting its intro short or reconnecting (task
below).

A player who disconnects while `AwaitingBornData` logs in again through the same check: no avatar
means the born notify again.

#### Auto born (`[game.debug] auto_born`)

A developer switch for fast iteration over fresh test accounts (human, 11-20-2026), off by
default. With it on, step 9 above does the born itself instead of sending the born screen:

```rust
/// Aether, the boy traveler; obtain gives him his skill depot as the born screen's pick does.
pub const AUTO_BORN_AVATAR: AvatarId = AvatarId(10000005);
/// Passes the born nickname checks; the player can rename in game.
pub const AUTO_BORN_NICKNAME: &str = "Traveler";

/// `[game.debug] auto_born`: the avatar a login with none is born as, skipping the born screen.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoBorn(pub Option<AvatarId>);

/// Everything a born does before its burst, for the handler and `auto_born` alike.
fn born_as(world, player, uid, AvatarId, nickname) -> Result<(), Retcode>;

/// False leaves the born screen to the caller: `AutoBorn` unset, or the born refused.
pub(super) fn auto_born(world: &mut World, player: Entity, uid: Uid) -> bool;
```

`born_as` is the handler's step 4 up to the burst: `set_born_data`, remove `AwaitingBornData`, a
deferred `save_now`. The world preset sets `AutoBorn(Some(AUTO_BORN_AVATAR))` when the switch is
on, `None` otherwise.

- Step 9 calls `auto_born` for a player with no avatar. True: no `DoSetPlayerBornDataNotify`
  and no `AwaitingBornData`; step 10 runs as for an existing player, so the client sees
  `set_born_data`'s notifies, the burst, `PlayerEnterSceneNotify`, then `PlayerLoginRsp`. This is
  the official `setPlayerBornData` (`setBornAvatar`, `setNickName`, `initAndBeginEnterScene`) run
  inside the login. False (a pack without Aether, say): the born screen as usual.
- The born nickname audit is skipped: the name is the server's constant, not the player's text,
  and the login cannot wait on an audit round trip before `PlayerLoginRsp` (agent).
- Offline ops need no resume: `AwaitingBornData` is never set, so nothing waited on it.
- A relogin (`rebind`) of a player still without an avatar goes through the same step 9.

Tests: `preset.rs` `a_preset_world_carries_the_auto_born_avatar` (on is Aether, unset is
`None`); `login/born.rs` `auto_born_enters_a_new_player_without_the_born_screen` (with the
fixture pack's hero, as the fixture pack has no Aether) and
`an_auto_born_the_pack_refuses_falls_back_to_the_born_screen`. The client flow is an in-game
check on `born.rs`.

### Relogin and reconnect

The uid is in the directory when the driver takes its lock (an `Online` relogin from a second
client, or a reconnect while held): `world.run(|cx| rebind(cx, input))`:

1. The old session, if attached, is closed with `CloseReason::ServerRelogin` and detached; the
   reconnect timer, if set, is cancelled.
2. Attach the new session; directory entry and route as above.
3. `LoginInfo.kind = Relogin`; `LastPing` restamped to now and `PingClock` dropped (Ping below);
   `Login` hooks; burst; `begin_login_enter(LoginEnter { kind: LoginEnterKind::Relogin })`;
   `PlayerLoginRsp { is_relogin: true }`.
3. `LoginInfo.kind = Relogin`; `Login` hooks; burst; `begin_login_enter(LoginEnter { kind:
   LoginEnterKind::Relogin })`; `PlayerLoginRsp` with `is_relogin` unset.

`is_relogin` is never set: the official `sendLoginRspToPlayer` calls `fillLoginRsp(0, ...)`, and
`disconnectClientAndLogin` keeps its `PlayerLoginReq.client_token` match (`is_client_relogin`)
server-side; the rebind happens either way. Test: `login/enter.rs`
`a_rebind_with_the_same_client_token_leaves_is_relogin_unset`.

Reconnect hold, the official rule (human): a tunnel close does not log the player out at once.
`leave_world(Disconnect)` detaches the session, sets the directory session to `None`, saves the
player at once with `save_now` (the official `Player::onPlayerDisconnect` enqueues a save), and
schedules a `reconnect_grace` wall timer of 120 s through `LoginService`, the default of the
official `time_wait_reconnect`. The player stays in the world, so co-op partners keep seeing them
and the host's world keeps running. When the timer fires it calls
`world.run(|cx| leave_world(cx, uid, GraceExpired))`, the counterpart of the `PlayerLogoutReq`
with reason `DISCONNECT` that the official `Player::onTimer` pushes once `disconnect_time +
time_wait_reconnect` has passed. A login inside the hold rebinds. A close after
`LoginService::stop` began is saved at once but arms no timer; the world's stop leaves it.

### Ping (`ping.rs`)

The gate forwards every `PingReq` once `PlayerLoginRsp` has gone out (026, 027), and the game
answers each one, as the official `PlayerMiscHandler::onPingReq` and `Player::onPingReq` do:

- `PingReq { seq, client_time, ue_time, total_tick_time, sc_data, .. }`, registered with
  `on_request`: `PingRsp { retcode: 0, seq, client_time }`, sent with the request's `ClientSeq`
  (030 places it). `LastPing(UnixMillis)` (runtime only, a seam component 039's authority
  re-pick reads) is official `last_recv_ping_time_`: 030's dispatch sets it to now on every client
  packet in a world, this one included, so the handler does not set it again. Login sets it too,
  as official `Player::login` calls `updateLastPingTime` for a fresh login and a relogin alike:
  `enter_world` stamps it at the login time and `rebind` restamps it to now.
- The official anti-cheat checks report only with `[game.login_save] ping_checks = true` (default
  false, 001 principle 3); the total tick time is tracked on every ping either way (below). Each
  only logs at `warn!` and counts
  `open_shen_game_ping_check_failures_total{check}`, as the official checks only write an
  anti-cheat log; none closes the session:
  - `ue_time`, the official `Player::anticheatCheckOnPingReq`: with the previous ping's send time
    and `ue_time` kept in the runtime-only `PingClock` (zero before the first ping, as official;
    dropped on a rebind), `delta = (sent_ms - last_sent_ms) / 1000` in `f32` over
    a signed difference and `timescale = (ue_time - last_ue_time) / delta` (0 when `delta` is 0);
    a failure is `delta < 0`, `timescale < 0`, `timescale >= ping_timescale_limit` (default 2.0,
    the official `unity_engine_timescale_limit`) or a NaN `ue_time`. `sent_ms` is the packet
    head's `sent_ms`, forwarded by the gate in the tunnel `Data` frame (013) into
    `HandlerCtx.sent_ms` (020); a ping without one (a head `sent_ms` of 0) is checked as sent at
    0, as official is (human). The new values are kept either way.
  - Security channel, the official `security_config.is_sec_channel_open` branch: a non-empty
    `sc_data` is checked by the official `SecurityUtils::verifySecurityChannelReportOnPingReq`
    rule, ported in `ping.rs`, and each report it yields is logged. Not portable yet: the decrypt
    tables are server-only ([079](079_SERVER_DATA.md#security-channel-decrypt-tables)).
  - Total tick time, the official `PlayerBasicComp::checkAndUpdateClientTotalTickTime`: a
    non-zero `total_tick_time` is compared with the wall clock as that function does. The pivot
    and the highest total move on every ping, as official `onPingReq` calls it unconditionally;
    only the failure count and log wait on `ping_checks` (human), and the pivot is written back
    only when it moved. The pivot
    is player-core's `TickPivot`, saved in the basic part as `PlayerBasicCompBin` saves it (054).
    It also keeps the highest `total_tick_time` seen, saved beside the pivot and sent back in
    `PlayerLoginRsp.total_tick_time` so the client counts on from it instead of from 0.
- The cadence timer (below) closes the session of an attached player whose `LastPing` is set and
  older than `ping_timeout` (120 s since the last client packet, the literal in the official
  `Player::onTimer`) with
  `CloseReason::PingTimeout` (10, the reason the official `disconnectSession` call passes). The
  close takes the disconnect path above. Since login stamps `LastPing`, a client silent from login
  on is timed out 120 s after it; a player with no `LastPing` is never timed out, as the official
  check skips a zero stamp.
- A `PingReq` that arrives while the session is still logging in is dropped with the other
  frames of that stage.

### Segment CRC check (`segment_crc.rs`)

Official 3.4 `Player::startCheckSegmentCrc` and `PlayerMiscHandler::onCheckSegmentCRCReq`
(hk4e-sources `player.cpp`, `player_misc_handler.cpp`, trees in `security_utils.cpp`'s
`SegmentCRCMgr`). PLT-312.

- `[game.segment_crc] dir` (unset by default, which is off) names a folder of trees, one
  `<module>.json` per client module, `<module>` the number the notify sends as `module`. A file
  is official `SegmentCRCMgr::generateSegmentCRCTree`'s format: a JSON array of
  `[offset, size, crc]` string triples, offset and size in hex, breadth first over a full binary
  tree (`2^d - 1` nodes) whose left child is the parent's first half (`size >> 1`) and right child
  the rest. A file that breaks this, a node that repeats an earlier segment (a parent of size 0 or
  1 would be overwritten by its child), a `.json` whose stem is no number, or a folder with no
  `.json` at all refuses the start.
- At login (`enter_world` and `rebind`, after the born notify or the burst, before
  `PlayerLoginRsp`, where official `Player::login` calls `startCheckSegmentCrc`), with trees
  loaded: the runtime-only `SegmentCrcCount` resets to 0 and `CheckSegmentCRCNotify` lists every
  tree's root as `{ module, offset, size }`.
- `CheckSegmentCRCReq`, `on_notify`, ignored without trees: past 21 requests since login
  (official `segment_crc_max_interact_count` default 20, checked `count <= 20` before the add)
  the whole request is dropped. Each entry with a non-zero `retcode` is logged and skipped, one
  whose module has no tree is skipped. A `crc` equal to the node's matches. Anything else (no such node,
  another crc) is logged at `warn!`, throttled, and a node with children asks for both halves
  in one `CheckSegmentCRCNotify` sent after the walk; once that list passes 99 segments the walk
  stops, as official does. Nothing else happens: a mismatch is only logged.
- Ours: official keys trees by platform and `checksum_client_version` (a folder each, files named
  by its configured module file names) and checks only accounts on its suspicious list (feature
  block type 3); this server serves one client, so one flat folder of `<module>.json` trees is
  checked for every login while `dir` is set, and official tree folders need their files renamed.
- Client recovery: the 7.2 client's module numbers, its crc string format, and so trees for it,
  are not recovered statically (IDA); the v72 `SegmentInfo` and `SegmentCRCInfo` module and size
  numbers are read from the dump's obfuscated names (likely). Unit tests: the tree parse and its
  shape refusals, the walk (match, mismatch with and without children, retcode, unknown module,
  the 99 cut), the request cap, the repeated segment and empty folder refusals. In-game:
  PLT-312's check.

### Client language and creation time (`language.rs`)

```rust
/// Runtime only: the client's text language, for 034's name lookups.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientLanguage(pub LanguageType);

/// Runtime only: `player_uid.created_at` (014), sent by the mail glue with every mailbox call.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerCreatedAt(pub UnixMillis);
```

Both are inserted at login (step 3 above). `PlayerSetLanguageReq { language_type }`, registered
with `on_request`, follows the official `PlayerHandler::onPlayerSetLanguageReq`: a value that is
not a `LanguageType`, or 0, answers `PlayerSetLanguageRsp { retcode: FAIL }`; otherwise
`ClientLanguage` takes it and the response is `SUCC`.

### Leaving (`save/mod.rs`)

`leave_world(cx, uid, reason)`:

1. Not present: return. `Disconnect` with `reconnect_grace > 0`: save and hold as above, and
   return.
2. The player owns this Big world and has guests: 033's `coop::dissolve(cx, reason)` sends every
   guest home first.
3. `ForeignWrite`: `extract_player` and drop the envelope; close the session with
   `ServerKick`; publish `Offline`; done. Nothing may overwrite the newer save.
4. Otherwise `registry.extract_player(world, uid)` (`Leaving` hooks, snapshot, despawn); the
   envelope is sealed by the saver with `seal_player`. Then `WorldCx::settle` delivers what the
   `Leaving` hooks queued (060's daily group unregister clears its groups' saves, as official
   `onLogout` unregisters before the save), and for the owner `collect_dirty_blocks` and
   `encode_block` each. Versions from `SaveVersions` plus one each.
5. `WorldCx::flush` sends what the `Leaving` hooks queued for the leaver (the scene leave's
   disappear and team notifies, a challenge's `DungeonChallengeFinishNotify`, as official sends
   them while the player is still connected), then detach the session. `Kick(r)` and `Shutdown` close it with `r` or `ServerShutdown`, `Logout`
   with `ClientClose`, `Relogin` leaves it to the rebind, `Transfer` keeps it open with route
   `Transferring`.
6. `SaveWaitCache::insert` with `AfterSave::Offline`, or `AfterSave::Transfer { session, target }`
   for a transfer; submit the jobs; publish `SaveWait` to node; remove the directory entry.
7. When every job of the entry is acknowledged: publish `Offline`, then for a transfer send
   `session_transfer(session, TunnelSessionTransfer { target })` on its tunnel, then remove the
   entry. A transfer that is not acknowledged within `transfer_timeout` (30 s) closes the session
   with `TransferFailed`; the entry stays until its save lands.

A snapshot that fails after the `Leaving` hooks ran is `PersistError::LeaveAborted` (021), and the
leave aborts (human): the session stays open, nothing is saved or put in save-wait, the
directory entry stays, and the player re-enters its scene through 041's
`begin_login_enter(world, player, LoginEnter { kind: Relogin })`, without the `Spawned` hooks or
the burst. world-scene's `Leaving` hook released the player's peer and only its `Spawned` hook
assigns one, so `assign_peer` runs first (agent). A failed re-entry is logged at `error!` and not
retried. A player with no client to re-enter (`GraceExpired`, or `Disconnect` with a zero grace)
is detached and held again for another reconnect grace, so the leave is retried then; with a zero
grace it stays present until a relogin rebinds it or the world stops (agent, open question 3).
The held retry is bounded (human, open question 3): a player held again carries
`HeldAgain`, and when its next grace expiry aborts too it goes unsaved like a stopping world's
second abort, logged at `error!` and reported lost (`SaveQueue::report_lost`), the leave going on
as for an unsaved one. A fresh reconnect hold clears `HeldAgain`. Once `LoginService::stop`
has begun, `LoginService::hold` arms nothing (agent): a hold armed after `stop` drained the
holds (a re-armed one, or a fresh `Disconnect`) would hold `stop` for a grace (120 s by default),
past every shutdown budget, so the player stays present instead and its world's stop saves it
through `leave_stopping_world`. `ForeignWrite` ignores the abort and despawns, since it saves
nothing (agent). A kick ignores it too and leaves unsaved, its session closed with the kick's
reason, since node or an admin may already have handed the uid to another game or barred it
(human, open question 2).
A stopping world leaves through `leave_stopping_world` instead (human): an aborted extract is
retried once. A leave of a stopping world that goes unsaved anyway (a second abort, or a
`Leaving` hook that despawned the player) is logged at `error!` and reported lost
(`SaveQueue::report_lost`, listed by `drained` and so by the shutdown flush until a later save of
the player is acknowledged), and the leave goes on as for an unsaved one (session closed,
directory entry removed, `SaveWait` behind a save still queued, else `Offline`), so the world
stops.

`PlayerLogoutReq` (`on_notify`): `runtime::defer(world, |cx| leave_world(cx, uid, Logout))`. No
response; the official handler sends none.

`PlayerForceExitReq` (`on_request`), the 7.2 client's Exit to Login Interface: answered with an
empty `PlayerForceExitRsp`, then, deferred, the disconnect hooks (world-dungeon's candidate team
leave as `DISCONNECT`) and the same `Logout` leave, as official `onPlayerForceExitReq` answers,
runs `doOnDisconnect` and pushes itself a `CLIENT_REQ` `PlayerLogoutReq`.

Kicks: `R.game.{own id}.player.kick` (`KickPlayerNotify { uid, reason }`) is subscribed by
`LoginService`: an attempt in progress is cancelled and its session closed with the reason; a
present player gets `world.run(leave_world(Kick(reason)))`. `AccountChangedNotify` with
`PERMISSIONS` replaces `OnlineEntry.permissions` for every online uid of that account and the set
a login still entering attaches, so a grant applies without a relog (023's in-game check). Built:
`on_account_changed` in `login/account.rs` through `LoginService::set_permissions`; 034's chat
commands read `OnlineEntry.permissions`, so no `AccountPermissions` component exists. With `BANNED`
or `DELETED` every login attempt of that account is cancelled and its session closed, and every
present uid of the account gets `world.run(leave_world(Kick(CloseReason::ServerKick)))` (agent:
003 has no ban close reason, and the client's prompt comes from the next connection's refusal:
the gate's `BLACK_UID` with the ban's end and reason, since a banned account still logs in at sdk
and keeps its combo token (human answer 023#ban-vs-login), or its `ACCOUNT_VEIRFY_ERROR` for the
combo token a delete revoked).
Sessions not yet in a game are the gate's to close (027).

### Data versions

```rust
/// Runtime only; filled from the load, moved into the save-wait entry on leave.
#[derive(Component, Clone, Debug, Default)]
pub struct SaveVersions {
    pub player: DataVersion,
    pub blocks: BTreeMap<BlockId, DataVersion>,
}
```

Each snapshot of an aggregate sends `loaded + 1`, `loaded + 2` and so on (015). A relogin from the
save-wait cache continues from the entry's versions.

### Save pipeline (`queue.rs`, `state.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AggregateKey { Player(Uid), Block(Uid, BlockId), Home(Uid) }

pub struct SaveJob {
    pub key: AggregateKey,
    pub body: SaveBody,
    pub after_ack: AfterAck,
}
pub enum SaveBody {
    Player { version: DataVersion, envelope: Arc<SaveEnvelope>, summary: ProfileSummary },
    Block { version: DataVersion, groups: Arc<BlockGroups> },   // one row per aggregate
    Home { version: DataVersion, envelope: Arc<[u8]> },
}
pub enum AfterAck {
    Nothing,
    /// Trims up to `upto`; the driver parked every op below it before the cursor passed it.
    TrimOfflineOps { upto: OfflineOpSeq },
}

/// The queue is the per-aggregate state map itself: at most one job in flight and one queued.
#[derive(Clone)]
pub struct SaveQueue {
    states: Arc<Mutex<HashMap<AggregateKey, AggregateState>>>,  // std lock, never across await
    wake: Arc<Notify>,
}
impl SaveQueue {
    pub fn start(broker: Broker, events: mpsc::Sender<SaveEvent>, config: SaveConfig)
        -> (Self, JoinHandle<()>);
    /// Writes the job into its aggregate's state (replacing an older queued one) and wakes the
    /// saver; never blocks.
    pub fn submit(&self, job: SaveJob);
    /// Resolves when nothing is queued or in flight, or lists what is left at the deadline.
    pub async fn drained(&self, deadline: Instant) -> Result<(), Vec<AggregateKey>>;
}

/// What dbgate did with an acked save; only `Written` is a write it reported for this send.
pub enum AckOutcome { Written, Superseded, Stale }

pub enum SaveEvent {
    Acked { key: AggregateKey, versions: Vec<DataVersion>, outcome: AckOutcome, after_ack: AfterAck },
    Foreign { key: AggregateKey, stored: DataVersion },
    Failed { key: AggregateKey, reason: SaveFailure },  // rejected or too large; not retried
}
```

The saver task seals on `spawn_blocking` (`seal_player` for the player, `SealedBlob::seal` for
block and home blobs) and sends. `events` is bounded (1024); the saver awaits space, which only
slows saving while `LoginService` catches up. Per aggregate, the pure
state machine in `state.rs`:

```
Idle       --submit(j)--> InFlight(j)
InFlight   --submit(k)--> InFlight, queued = k        (k replaces any older queued job;
                                                        block maps merge, newer version per block)
InFlight   --WRITTEN | SUPERSEDED--> Acked(Written | Superseded); queued ? InFlight(queued) : Idle
InFlight   --STALE stored < highest_sent--> Acked(Stale), then as WRITTEN (unreachable while
                                              one send is in flight; a non-trimming ack)
InFlight   --submit(k)--> InFlight, queued = k        (k replaces any older queued job)
InFlight   --WRITTEN | SUPERSEDED--> Acked; queued ? InFlight(queued) : Idle
InFlight   --STALE stored < highest_sent--> as WRITTEN (an earlier send of ours landed late)
InFlight   --STALE stored >= highest_sent--> Foreign; queued dropped; Idle
InFlight   --REJECTED | TooLargeSealed--> Failed; queued ? InFlight(queued) : Idle
InFlight   --Timeout | NoResponders | Remote(Internal | Unavailable)--> Backoff(until)
Backoff    --until--> InFlight(queued or the same job, same version)
backoff: 1 s doubling per consecutive failure, capped at 60 s, reset on any ack
```

One save in flight per aggregate is what makes `STALE` meaningful across several dbgates (029). A
retry resends the same version, which dbgate accepts again (equal version, equal bytes). Saves are
never dropped while the process lives (human), and memory stays bounded without dropping them: the
map holds one entry per aggregate with at most one job in flight and one queued, so its size is at
most the present plus save-wait players' aggregates. The count of aggregates waiting is logged at
`warn!` every minute while it is above 1000.

`LoginService` consumes `SaveEvent`s: `Acked` marks save-wait entries and, only when its outcome
is `Written` and it carries `TrimOfflineOps { upto }`, sends `R.dbgate.offline_op.trim` (015); `Foreign` runs
`leave_world(ForeignWrite)` for a present player or drops a save-wait entry, with an `error!`
naming both versions; `Failed` logs `error!` with the uid and, for an online player, calls
`persist::mark_dirty` (player) or 046's `mark_block_dirty` (block) so the state is retried at
the next cadence instead of being forgotten. A save-wait entry whose save was refused stays
(human): node keeps the player `SaveWait` on this game, a relogin here resumes from the entry,
and `drained` lists the aggregate until a later save of it is acknowledged, so the shutdown flush
reports it lost.

### Save cadence (`cadence.rs`)

One repeating wall timer per present player, every `check_interval` (1 s, the official
`Player::onTimer` period, `MiTimer::startS(1)`): once `save_interval` has passed since the last
save, a dirty player is saved with its dirty blocks, and for a clean player only the owner's
dirty blocks go out through `save_blocks`; then the ping timeout check above. `save_interval`
is 60 s, the official `timer_save_time_interval` (human):
the official `Player::onTimer` enqueues a save whenever that much time has passed since the last
one, and at once when the player is flagged `is_need_save_`. The dirty check only skips writes that
would store the bytes already saved. `save_now(cx, uid, SaveTrigger)` saves immediately without the
interval and is used by:

- `player_core::intent::RequestSave { uid }`, which any crate pushes after something that must not
  be lost to a crash (a wish, a purchase), the official "save when gacha" and "save when
  recharge" switches made per call site;
- leaving the world, through `leave_world`.

A save of a present player: `needs_save`; `snapshot_player`; versions plus one;
for the owner also `collect_dirty_blocks` with block versions plus one; `basic::summary` for the
promoted columns; submit with `AfterAck::TrimOfflineOps { upto: cursor }` while the cursor is
past the last trim dbgate confirmed, so a save replaced in the queue, retried or refused loses
nothing.

A Home world (033) runs the same timer for its root instead, with `home_save_interval` (300 s,
the official `home_timer_save_time_interval`): 021's `needs_save` and `snapshot` on 052's
`HomeRoot`, `encode_home` (015), submitted as `AggregateKey::Home(owner)` with the claim's version
plus one; the stop path is 033's.

### Save-wait cache (`wait.rs`)

```rust
pub struct SaveWaitCache(Mutex<HashMap<Uid, SaveWaitEntry>>);   // std lock

pub struct SaveWaitEntry {
    pub epoch: LoginEpoch,
    pub player: Pending,
    pub blocks: BTreeMap<BlockId, Pending>,
    pub versions: SaveVersions,
    pub account: AccountId,
    pub permissions: PermissionSet,
    pub created_at: UnixMillis,
    pub then: AfterSave,
    pub since: Instant,
}
pub struct Pending { pub version: DataVersion, pub bytes: Arc<[u8]>, pub acked: bool }
pub enum AfterSave { Offline, Transfer { session: SessionRef, target: TransferTarget } }

impl SaveWaitCache {
    pub fn insert(&self, uid: Uid, entry: SaveWaitEntry);    // replaces; newer versions win
    pub fn get(&self, uid: Uid) -> Option<SaveWaitSnapshot>;  // clones Arcs, keeps the entry
    pub fn mark_acked(&self, key: AggregateKey, versions: &[DataVersion]) -> Option<Completed>;
    pub fn remove(&self, uid: Uid);
    pub fn uids(&self) -> Vec<Uid>;
}
```

The entry holds the encoded envelope, not the sealed blob, so a relogin skips decompression. An
ack for a version older than the entry's does not complete it. This is the official
`PlayerSaveWaitData` plus `loadPlayerDataFromSaveWait`: a player who logs out and back in before
the database answers gets the state they left, never the older row.

### Node bookkeeping

The game registers with node through `Presence::start(broker, region, endpoints, commands, load,
heartbeat_interval)` (028), `region` being the game's own (`[server] region`, the broker's
region). `commands` is the `CommandInfo` of every `Custom` spec in the `CommandRegistry` (034),
so node's region table lists the custom commands this build has; stock commands are on every game
and are not sent.

| When | Message |
|---|---|
| attempt starts loading | `R.node.login.commit` |
| attempt fails before commit, the session closes before the commit is asked, or the commit is never answered | `R.node.login.abort` |
| player leaves into save-wait | `PlayerStatusNotify` `SaveWait` |
| entry fully acknowledged, load failure after commit, foreign write | `PlayerStatusNotify` `Offline` (`SaveWait` when the cache holds the player) |
| a world dies outside its guard | `PlayerStatusNotify` per player: `SaveWait` behind a save still queued, else `Offline` |
| `PresenceEvent::NodeRestarted` | `ReannounceReq` with directory (`Online`, epoch, gate session), cache (`SaveWait`) and every home world's `HomeClaim` (033's struct, not 028's enum) as an `AnnouncedHomeBody { owner_uid: owner, home_epoch: epoch }` |

Status updates publish immediately, one `PlayerStatus` each; batching per second is left until
login bursts show it matters (agent).

The `ReannounceRsp` is acted on as 028 says: each uid in `conflicting_uids` is kicked here with
`CloseReason::ServerRelogin`, and `conflicting_homes` goes to 033, which matches each to its home
world as it does a `DropHomeNotify` on `R.game.{id}.home.drop`. 033's unload of those worlds is
blocked on its open questions 1 and 2 (the save and the occupants), so until then the hand-off
only picks the home. An entry is listed either because another game won it or because node
refused its epoch, more than 2^32 above node's clock (028, human); this plan treats both alike.

### Shutdown flush (`shutdown.rs`)

On the process token (022):

1. `TunnelListener::drain` (new tunnels refused, `GoAway` sent); presence reports `Draining`.
2. New logins: attempts not yet committed are aborted with node abort and `ServerShutdown`.
3. Every world gets `WorldInput::Shutdown`; `Stopping` calls `leave_stopping_world(Shutdown)` for
   each present player, so every player lands in the save-wait cache or is reported lost.
4. `SaveQueue::drained` until one `save_drain_timeout` (60 s, human) past the start of step 3's
   wait for the worlds (030), so a wedged world shortens the drain instead of adding to it,
   cutting save backoffs every second so a dbgate back mid-drain still gets every save.
   Leftovers, refused saves and players reported lost by a stopping world are logged at `error!`
   by uid: that is progress lost, and the operator must know.
5. Publish the remaining `Offline` statuses, close the broker.

This is `logoutAllOnlinePlayerAndMoveToSaveWait` followed by the official shutdown save check.

### Offline ops after login

A live `OfflineOpNotify { uid, seq }` on `R.game.{id}.push.offline_op` (036) runs:

```rust
// save/offline.rs, beside 015's handlers
/// Applies `pushed` when it is the op after the cursor; else reports the gap to list.
pub fn apply_through(world: &mut World, uid: Uid, upto: OfflineOpSeq,
    pushed: Option<(OfflineOpSeq, OfflineOp)>) -> Result<(), OfflineApplyError>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OfflineApplyError {
    #[error("uid {0} is not in this world")]
    NotHere(Uid),
    #[error("ops after {cursor:?} up to the pushed seq are missing")]
    Gap { cursor: OfflineOpSeq },
}

/// The subscription's handler: world_of, apply_through, and on Gap a list from dbgate first.
pub async fn deliver_offline_ops(env: &RuntimeEnv, uid: Uid, seq: OfflineOpSeq);
```

The ops run in `world.run`, outside the silent stage, so their change notifies reach the client.
They stop at a `Park` or `Relay` exactly as at login and go to the driver below.
Ops at or below the cursor are skipped, so a push racing the login list applies nothing twice
(015). A uid that is not online here is ignored; its next login lists the queue. A push between
the login's list and its attach finds no player too, so `enter_world` lists once more right
after the attach (`offline::catch_up`). While the player has `AwaitingBornData` the ops wait;
the born handler resumes them after its burst.

The offline op driver (`save/offline.rs`) finishes a stop off the world task, one per player at
a time, through `defer` (030), as 015's flow step 4 sets out. The answer goes back to the world
that parked and is dropped unless that same player entity is still there, so a park left over
from an earlier session of the uid never touches the new one:

- `Park { op, reason }`: `R.dbgate.offline_op.park` (`ParkOfflineOpReq`, 015) with the row's uid,
  seq, kind and payload as stored, the reason, a random nonzero `replay_request` and the row's
  `created_at`; a `SUCC` reply confirms it, and parking a seq already parked is a no-op that
  succeeds.
- `Relay(op)`, a `SendMail` op: the op goes to multi as `SendMailReq { to_uid, mail,
  from_offline_op_seq: seq }` on `R.multi.{part}.mail.send` through 036's `ServerCalls`, the
  partition from its `PartitionMap`. `SUCC`, a duplicate included, counts as applied;
  `MAIL_FULL` or `PLAYER_NOT_EXIST` parks the op with the retcode's name as the reason, as above.
- Confirmed: `world.run` sets `OfflineOpCursor` to the op's seq and runs `run` again over the
  remaining rows; a later stop starts the driver again.
- Failed (a timeout, no responders, any other retcode): the cursor stays before the op, the run
  ends with `warn!`, and an `OfflineOpRetry` wall timer of 60 s on the player retries it while
  the player stays online. The next push or login retries it too. The cursor never passes an op
  that is neither applied nor parked.

### Daily reset

Owned by 054 (`DailyReset`, `DailyRules`, `DailyRefresh`). `[game.daily] timezone`
reaches 054's `DailyRules` through 030's world preset, so every world of a region resets at the
same hour; this plan adds nothing to it.

### Config

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default)]
pub struct LoginSaveConfig {           // [game.login_save]
    pub login_timeout_ms: u64,         // 30000
    pub login_req_timeout_ms: u64,     // 10000
    pub reconnect_grace_ms: u64,       // 120000, official time_wait_reconnect
    pub ping_timeout_ms: u64,          // 120000, official ping check
    pub transfer_timeout_ms: u64,      // 30000
    pub check_interval_ms: u64,        // 1000, official Player::onTimer period
    pub save_interval_ms: u64,         // 60000, official timer_save_time_interval
    pub home_save_interval_ms: u64,    // 300000, official home_timer_save_time_interval
    pub retry_base_ms: u64,            // 1000
    pub retry_cap_ms: u64,             // 60000
    pub save_drain_timeout_ms: u64,    // 60000
    pub ping_checks: bool,             // false; the official ping anti-cheat checks
    pub ping_timescale_limit: f32,     // 2.0, official unity_engine_timescale_limit
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SegmentCrcSection {         // [game.segment_crc]
    pub dir: Option<PathBuf>,          // None; official is_segment_crc_open with its crc_dir
}
```

### Errors and retcodes

```rust
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("login superseded by epoch {0:?}")]
    Superseded(Option<NonZeroU64>),
    #[error("dbgate: {0}")]
    Load(#[from] BrokerError),
    #[error("save: {0}")]
    Decode(#[from] EnvelopeError),
    #[error("restore: {0}")]
    Restore(#[from] PersistError),
    #[error("world: {0}")]
    World(#[from] WorldError),
    #[error("bad login request: {0}")]
    BadRequest(&'static str),
    #[error("login timed out")]
    Timeout,
}

impl LoginError {
    /// Load is LOGIN_DB_FAIL (22), Decode/Restore/World LOGIN_INIT_FAIL (23), BadRequest FAIL;
    /// Superseded and Timeout send no response, only a close.
    pub fn retcode(&self) -> Option<Retcode>;
}
```

### Metrics

Recorded through the `metrics` macros into 022's process recorder, next to 030's runtime metrics:

| Metric | Kind | Source |
|---|---|---|
| `open_shen_game_players` | gauge, label `state` (`online`, `held`, `save_wait`) | locator and save-wait cache |
| `open_shen_game_logins_total` | counter, label `result` (`ok`, `rebind`, `superseded`, `db_fail`, `init_fail`, `timeout`, `closed`, `account_closed`) | the driver |
| `open_shen_game_saves_total` | counter, labels `aggregate` (`player`, `blocks`, `home`) and `result` (`written`, `superseded`, `stale`, `foreign`, `failed`, `retry`) | `SaveEvent`s and backoffs |
| `open_shen_game_saves_pending` | gauge | aggregates queued or in flight |
| `open_shen_game_ping_check_failures_total` | counter, label `check` (`ue_time`, `sec_channel`, `tick_time`) | `ping.rs`, only with `ping_checks` on |

Parks and failed relays are counted by 015's `offline_ops_parked_total` and
`offline_op_holds_total`, recorded by the driver.

## Persistence

Parts saved by this plan, scope `Player`, owned by the game binary: 015's
`game/offline-op-cursor` only. `SaveVersions`,
`AwaitingBornData`, `LastPing`, `LoginInfo`, `PlayerCreatedAt`,
`ClientLanguage`, the `OfflineOpRetry` timer and the locator are runtime only. Every other
byte saved is the owning crate's, through 021.

## Events and intents

- Consumes `player_core::intent::RequestSave { uid }` (mechanism 2, executor `save_now`).
- Consumes `G.sdk.account.changed` (broker, not a seam event): permissions refresh, ban and
  delete kicks.
- Runs `PlayerPhase::{Spawned, FirstLogin, Login, Leaving}` hooks and
  the ranked login burst; publishes no events of its own.

## Packets

Handled: `PlayerLoginReq` (by the login driver, not the registry), `PlayerLogoutReq` (`on_notify`),
`PlayerForceExitReq` (`on_request`), `SetPlayerBornDataReq` (`on_notify`, answered with
`Outbox::respond`), `PingReq` (`on_request`), `PlayerSetLanguageReq` (`on_request`). Sent:
`PlayerLoginRsp`, `DoSetPlayerBornDataNotify`, `SetPlayerBornDataRsp`, `PingRsp`,
`PlayerSetLanguageRsp`, `PlayerForceExitRsp`, `JoinPlayerFailNotify` (built for 033;
`JoinHomeWorldFailNotify` is 075's). Every burst message is sent by its owning crate's hook.

Orderings the client depends on, per receiver: the burst, then `PlayerEnterSceneNotify`, then
`PlayerLoginRsp`, in one batch; for a new player `DoSetPlayerBornDataNotify` then
`PlayerLoginRsp`; after born data, the burst, then `PlayerEnterSceneNotify`, then
`SetPlayerBornDataRsp`. Nothing reaches the client before the burst on login: the silent stage
drops it.

## Data

None directly. Born avatars are checked against the pack's hero entities by 054. The daily reset
offset is config (`[game.daily]`, 054), not data.

## Tests

Unit tests:

- `login/burst.rs`: `burst_hooks_run_in_rank_order_whatever_the_registration_order`,
  `equal_ranks_keep_registration_order`, `player_data_rank_is_the_lowest`.
- `login/enter.rs` (test registry, test plugins):
  `the_login_response_is_the_last_packet_of_the_batch`, `player_enter_scene_follows_the_burst`,
  `a_born_player_loaded_from_its_save_enters_where_it_logged_out`,
  `a_saved_player_that_cannot_enter_its_scene_is_answered_then_kicked`,
  `fresh_and_relogin_map_to_login_enter_and_a_transfer_to_its_arrival` (with 033's transfer),
  `a_failed_home_target_sends_no_join_home_fail_notify_from_here`,
  `a_new_player_without_avatars_gets_only_the_born_notify_and_the_response`,
  `packets_pushed_before_the_burst_are_dropped`,
  `offline_ops_apply_before_the_burst_shows_the_state`,
  `a_parked_op_holds_later_ops_without_failing_the_login`,
  `the_login_hook_runs_after_the_offline_ops`,
  `the_player_carries_its_creation_time_and_client_language`,
  `a_failed_restore_leaves_no_player_and_no_session`,
  `the_login_response_carries_the_highest_total_tick_time_seen`,
  `a_fresh_login_stamps_the_last_ping_at_the_login_time`.
- `login/born.rs`: `born_data_with_a_non_traveler_avatar_is_refused`,
  `born_data_twice_is_refused_the_second_time`,
  `born_data_sends_the_burst_and_the_scene_entry_before_its_response`,
  `an_audited_nickname_is_answered_after_the_audit_returns`,
  `a_refused_audit_answers_its_retcode_and_grants_no_avatar`,
  `born_data_that_cannot_enter_the_scene_is_answered_then_kicked`,
  `offline_ops_resumed_on_the_born_screen_wait_for_the_burst`,
  `auto_born_enters_a_new_player_without_the_born_screen`,
  `an_auto_born_the_pack_refuses_falls_back_to_the_born_screen`.
- `preset.rs`: `a_preset_world_carries_the_auto_born_avatar`.
- `login/ping.rs`: `ping_rsp_echoes_seq_and_client_time`,
  `ping_checks_off_still_track_the_highest_tick_time`, `a_zero_tick_time_leaves_no_pivot_to_save`,
  `the_first_tick_time_sets_the_pivot_thirty_seconds_back`,
  `a_client_clock_running_with_ours_passes_and_moves_the_pivot`,
  `a_tick_time_ahead_of_the_wall_clock_past_the_delay_is_a_tick_time_failure`,
  `a_tick_time_behind_the_pivot_is_a_tick_time_failure`, `a_zero_tick_time_is_not_checked`,
  `the_highest_tick_time_seen_is_kept`,
  `a_client_counting_on_from_the_saved_total_passes_against_the_saved_pivot`,
  `a_ping_check_failure_still_answers_the_ping`,
  `a_player_silent_past_the_ping_timeout_is_timed_out`,
  `a_player_that_never_pinged_is_not_timed_out`, `ping_checks_off_never_runs_the_timescale_check`,
  `a_ping_without_a_sent_ms_is_timescale_checked_as_sent_at_zero`,
  `the_first_ping_passes_against_the_zero_start`,
  `a_client_at_normal_speed_passes_and_keeps_the_new_values`,
  `a_timescale_at_the_limit_is_a_ue_time_failure`, `a_sent_ms_going_back_is_a_ue_time_failure`,
  `a_ue_time_going_back_is_a_ue_time_failure`, `a_repeated_sent_ms_counts_as_timescale_zero`,
  `a_nan_ue_time_is_a_ue_time_failure`, `a_timescale_failure_still_answers_the_ping`.
- `login/segment_crc.rs`: `a_tree_file_parses_breadth_first_into_halves`,
  `a_tree_that_is_not_full_is_refused`, `a_child_that_is_not_its_parents_half_is_refused`,
  `an_odd_parent_gives_its_right_child_the_larger_half`,
  `an_offset_or_size_that_is_not_hex_is_refused`,
  `a_node_that_repeats_an_earlier_segment_is_refused`, `a_dir_without_trees_is_refused`,
  `a_tree_file_is_named_by_its_module_number`,
  `a_matching_crc_asks_for_nothing`, `a_mismatch_asks_for_both_halves_of_its_node`,
  `a_mismatched_leaf_or_unknown_segment_asks_for_nothing`,
  `entries_with_a_retcode_or_an_unknown_module_are_skipped`,
  `the_walk_stops_once_the_list_passes_99_segments`, `login_sends_every_trees_root`,
  `without_trees_login_sends_nothing_and_requests_are_ignored`,
  `requests_past_the_twenty_first_since_login_are_dropped`.
- `login/language.rs`: `set_language_zero_or_unknown_is_refused`,
  `set_language_updates_client_language`.
- `login/driver.rs` (in-process broker, paused time, fake node and dbgate services):
  `a_superseded_commit_stops_before_loading`,
  `a_relogin_rebinds_and_closes_the_old_session_with_relogin`,
  `two_attempts_for_one_uid_run_one_after_the_other`,
  `a_session_closed_before_commit_aborts_the_login_at_node`,
  `a_save_wait_hit_loads_without_asking_dbgate`, `block_pages_are_fetched_until_the_cursor_is_zero`,
  `a_future_part_version_refuses_the_login_and_writes_nothing`,
  `a_banned_account_is_refused_before_the_commit`,
  `a_deleted_account_is_refused_before_the_commit`,
  `an_account_sdk_refuses_is_refused_before_the_commit`,
  `a_ban_refusal_kicks_the_player_already_online`,
  `a_second_login_of_a_uid_asks_sdk_while_the_first_holds_the_uid_lock`,
  `an_account_in_good_standing_logs_in`, `a_login_goes_on_unchecked_when_sdk_does_not_answer`,
  `a_login_goes_on_unchecked_when_sdk_fails_otherwise`,
  `no_login_request_within_ten_seconds_closes_the_session`,
  `a_rebind_restamps_the_last_ping_and_forgets_the_old_ping_clock`.
- `login/account.rs` (in-process broker, fake node, dbgate and sdk services):
  `an_active_ban_is_refused_with_account_freeze`, `a_ban_that_ended_is_not_refused`,
  `a_deleted_account_is_refused_with_account_not_exist`,
  `a_ban_answers_black_uid_and_a_delete_account_verify_error`,
  `only_bans_and_deletes_close_an_account`,
  `an_account_ban_notify_kicks_every_online_uid_of_the_account` (several uids of one account),
  `an_account_ban_notify_cancels_a_login_waiting_for_its_request`,
  `an_account_ban_notify_cancels_a_login_waiting_for_sdk`,
  `an_account_ban_notify_cancels_a_login_waiting_for_the_uid_lock`,
  `an_account_ban_notify_makes_a_committed_login_leave_as_it_enters`,
  `a_permissions_change_kicks_no_one`,
  `a_ban_sdk_publishes_reaches_the_presence_feed_and_kicks`.
- `login/mod.rs` re-announce (in-process broker, fake node, agent):
  `a_node_restart_reannounces_online_and_save_wait_players_with_home_claims`,
  `a_conflicting_uid_in_the_reannounce_reply_is_kicked_with_server_relogin`,
  `conflicting_homes_in_the_reannounce_reply_go_to_coop`.
- `login/mod.rs`: `the_born_handler_is_registered_whatever_the_plugin_order`,
  `a_hold_armed_once_stop_began_does_not_delay_it`.
- `save/state.rs`: `a_second_submit_waits_for_the_first_ack`,
  `a_newer_queued_job_replaces_an_older_one`,
  `stale_below_the_highest_sent_version_counts_as_acked`, `stale_at_the_sent_version_is_foreign`,
  `stale_above_the_highest_sent_version_is_foreign`,
  `transient_errors_back_off_doubling_up_to_the_cap`, `a_retry_resends_the_same_version`,
  `submits_while_in_flight_keep_one_queued_job_per_aggregate`.
- `save/wait.rs`: `an_entry_completes_only_when_its_player_and_blocks_are_acked`,
  `blocks_acked_before_the_leave_hold_nothing_back`,
  `an_ack_for_an_older_version_does_not_complete_the_entry`, `a_reinsert_keeps_the_newer_versions`.
- `save/mod.rs`: `disconnect_saves_at_once_and_logs_out_after_the_hold`,
  `a_login_within_the_grace_rebinds_instead_of_loading`, `logout_closes_with_client_close`,
  `a_transfer_keeps_the_session_open_until_the_save_is_acked`,
  `a_foreign_write_extracts_without_saving`, `the_host_leaves_after_its_guests`,
  `an_aborted_leave_keeps_the_session_and_reenters_the_scene`,
  `an_aborted_leave_saves_nothing_and_keeps_the_player_online`,
  `a_stopping_world_retries_an_aborted_leave_once`,
  `a_stopping_world_reports_a_twice_aborted_leave_lost_and_stops`,
  `a_stopping_world_reports_any_player_it_leaves_unsaved_lost`,
  `a_held_player_whose_leave_aborts_is_held_for_another_grace`,
  `a_held_player_whose_leave_aborts_twice_goes_unsaved_and_is_reported_lost`,
  `a_relogin_and_fresh_hold_give_a_held_again_player_another_hold`,
  `a_disconnect_after_login_stops_arms_no_hold_and_the_world_stop_saves_it`,
  `a_kick_whose_leave_aborts_still_closes_with_its_reason`,
  `a_refused_leave_save_keeps_the_save_wait_entry_for_a_relogin_here`; blocks:
  `a_login_from_dbgate_takes_its_rows_over_a_world_still_running`,
  `a_save_wait_relogin_after_the_world_stopped_asks_dbgate_for_no_block`,
  `a_save_wait_entry_without_a_player_save_loads_the_player_from_dbgate`,
  `a_new_player_saves_above_block_rows_left_without_a_player_row`,
  `a_new_players_untouched_block_row_stays_empty_at_the_next_login`,
  `a_leave_from_the_owners_home_holds_no_block_snapshot`,
  `each_save_now_sends_a_dirty_block_one_version_above_the_last`,
  `the_cadence_saves_a_dirty_block_of_a_clean_player`.
- `save/queue.rs`: `a_lost_aggregate_stays_listed_until_a_later_save_is_acknowledged`.
- `save/offline.rs`: `a_pushed_op_right_after_the_cursor_applies_without_listing`,
  `a_pushed_op_past_a_gap_reports_the_gap`, `a_pushed_op_at_or_below_the_cursor_is_skipped`,
  `a_rejected_op_is_parked_before_the_cursor_passes_it`,
  `an_op_without_a_handler_is_parked_with_its_kind_in_the_reason`,
  `a_failed_park_keeps_the_cursor_and_retries_after_sixty_seconds`,
  `a_send_mail_op_moves_the_cursor_only_after_multi_answers_succ`,
  `a_mail_full_reply_parks_the_send_mail_op`,
  `the_retry_timer_stops_when_the_player_leaves`,
  `a_park_answered_before_the_player_is_in_the_locator_still_moves_the_cursor`,
  `a_park_answer_for_a_session_that_left_is_dropped`,
  `an_op_queued_after_the_login_listed_applies_without_a_push`,
  `every_save_asks_for_the_trim_until_dbgate_confirms_it`,
  `a_save_retried_behind_a_newer_one_still_trims`.
- `save/cadence.rs`: `a_clean_player_is_not_saved`, `a_dirty_player_waits_for_the_save_interval`,
  `request_save_ignores_the_interval`, `a_home_root_waits_for_the_home_save_interval`.
- `save/shutdown.rs`: `shutdown_moves_every_present_player_to_save_wait`,
  `shutdown_reports_aggregates_still_unsaved_at_the_deadline`,
  `a_wedged_world_and_the_save_flush_share_one_drain_timeout`.

In-game checks live in `docs/CATALOGUE.md` (1, the ACC features) under the feature each proves:

- Login, rebind and load: ACC-1, ACC-12.
- Born: ACC-22; `auto_born` is ACC-27.
- Ping and its checks: ACC-14, ACC-16.
- Relogin, kicks and bans: ACC-11, ACC-19, ACC-8.
- Saving and offline ops: ACC-34, ACC-40.

## References

- hk4e-sources (paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  - `gameserver/src/handler/login_handler.cpp`: `playerLogin`, `asyncModifyPlayerStatus`,
    `onPlayerLoginRsp`, `playerLoginResult`, `asyncPlayerLoginInit`,
    `asyncPlayerLoginInitCallback`, `addPlayerToOnlineMap`, `loadPlayerDataFromSaveWait`,
    `disconnectClientAndLogin`, `onPlayerLogoutReq`, `onPlayerDisconnectNotify`,
    `onKickoutPlayerNotify`, `onSavePlayerDataRsp`, `onNodeserverConnectedAndRegisteredNotify`.
  - `gameserver/src/player/player.cpp`: `Player::login` (born notify when there is no avatar,
    `onLoginDailyRefresh`, `afterLogin`), `notifyAllData`, `initAndBeginEnterScene`,
    `setPlayerBornData` (`setBornAvatar`, `setNickName`, then `initAndBeginEnterScene`),
    `onPlayerDisconnect` (save enqueued, `disconnect_time_` set), `onTimer` (save once
    `timer_save_time_interval` has passed or when `is_need_save_`, ping timeout after 120 s with
    `disconnectSession(10)`, `PlayerLogoutReq` with reason `DISCONNECT` after
    `time_wait_reconnect`), `onPingReq` (`PingRsp` with `seq` and `client_time`,
    `updateLastPingTime`), `logout`, `firstLogin`, `onDailyRefresh`,
    `checkAndSetLastRefreshTime`.
  - `gameserver/src/player/player_mgr.cpp`: `enqueueSavePlayer`, `checkSaveCoolDown`,
    `checkSaveWaitPlayer`, `mvOnlinePlayerToSaveWait`, `logoutAllOnlinePlayerAndMoveToSaveWait`,
    `onDailyRefreshTimer`.
  - `gameserver/src/handler/player_handler.cpp` (`onSetPlayerBornDataReq`: local nickname check,
    remote word filter request, the request re-pushed when it answers).
  - `gameserver/src/handler/player_misc_handler.cpp` (`onPingReq`: `Player::onPingReq`, then
    `anticheatCheckOnPingReq` with the packet's `sent_ms` and `ue_time`, then the Rsp);
    `gameserver/src/player/player.cpp` (`Player::onPingReq`: the `is_sec_channel_open` branch,
    `checkAndUpdateClientTotalTickTime`; `anticheatCheckOnPingReq`: the timescale rule);
    `hk4e_common/src/security_utils.h` (`unity_engine_timescale_limit` 2.0,
    `is_sec_channel_open` false); `gameserver/src/handler/player_handler.cpp`
    (`onPlayerSetLanguageReq`).
  - `gameserver/src/config/config.cpp` (`loadSystemConfig` defaults: `time_wait_reconnect` 120,
    `timer_save_time_interval` 60, `home_timer_save_time_interval` 300,
    `player_save_timeout_max_cooldown_expo`, `shutdown_save_check_interval`,
    `player_save_when_gacha`).
- AstaPS: `src/main/java/emu/grasscutter/game/player/Player.java` (`onLogin` burst order),
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerPlayerLoginReq.java`,
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerSetPlayerBornDataReq.java`,
  `src/main/java/emu/grasscutter/server/born/BornIntroGate.java` (7.1 pause-cycle handoff).
- Starlight (kitkat-multiverse), 7.0 evidence: `Game/Starlight.Game.Player/BornModule.cs` and the
  PlayerBorn lifecycle in `Game/Starlight.Game.World/SceneModule.cs` (scene entry right after
  `SetPlayerBornDataRsp`, no pause handling), `Source/Starlight.Game/Player/PlayerModule.cs`
  (full burst before `DoSetPlayerBornDataNotify` for a new player).
- Grasscutter: `src/main/java/emu/grasscutter/game/player/Player.java` (`onLogin`,
  `doDailyReset`), `src/main/java/emu/grasscutter/server/packet/recv/HandlerPlayerLoginReq.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_player.proto` (`PlayerLoginReq`,
  `PlayerLoginRsp`, `PlayerLogoutReq`, `SetPlayerBornDataReq`, `DoSetPlayerBornDataNotify`).

## Tasks

- [x] 020 additions: `LoginRank`, `Registrar::login_notify`, `Registry::run_login_burst`,
  `Outbox::truncate`, each with its test; 021's
  `persist::mark_dirty` with its test. Note them in those plans' progress sections.
- [x] 030 changes: `RuntimeEnv` fields, `WorldCx::env`, `runtime::defer`, present-player counting
  and `Stopping` coverage, the reader's entry-point signatures; tests first.
- [x] `save/state.rs`: state machine tests red, then `AggregateState`.
- [x] `save/wait.rs`: tests, then `SaveWaitCache`.
- [x] `save/queue.rs`: saver task over the in-process broker with a fake dbgate service.
- [x] `login/burst.rs` rank constants and the burst order tests.
- [x] `login/enter.rs`: the ordering tests with test plugins, then `enter_world` and `rebind`.
  Built: `src/open-shen-game/src/login/enter.rs`.
- [x] `login/load.rs` and `login/driver.rs`: driver tests with fake node and dbgate, then the
  driver, `on_session_open`, `on_frame`, `on_session_closed`. Built:
  `src/open-shen-game/src/login/{load,driver,mod}.rs`.
- [x] `save/mod.rs`: `leave_world` tests, then `leave_world`, the grace timer, `PlayerLogoutReq`.
- [x] `save/cadence.rs` and `RequestSave`. Built: `src/open-shen-game/src/save/cadence.rs`.
- [x] `login/account.rs` and kicks: the ban and delete check at login and the ban and delete kicks.
- [x] The `PERMISSIONS` refresh of `OnlineEntry.permissions` (034). Built:
  `src/open-shen-game/src/login/account.rs`.
- [x] Node re-announce: the three re-announce tests, then the `ReannounceReq` with 033's
  `HomeClaim`s as `AnnouncedHomeBody`s and the `ReannounceRsp` handling (kicks,
  `conflicting_homes` to 033). Built: `src/open-shen-game/src/login/node.rs`.
- [x] `login/born.rs`: born and audit tests, then the handler.
- [ ] `login/ping.rs`: ping tests, then the handler, the timeout check on the cadence timer and
  the three ping checks behind `ping_checks`; port the security channel check from the official
  `SecurityUtils::verifySecurityChannelReportOnPingReq` (hk4e-sources
  `hk4e_common/src/security_utils.cpp`). Built: everything but the security channel check
  (ACC-14, ACC-16). Blocked: server data (079 "Security channel decrypt tables"), ACC-17.
- [x] `login/language.rs`: tests, then `ClientLanguage`, `PlayerCreatedAt` and the
  `PlayerSetLanguageReq` handler.
- [x] `save/offline.rs`: the offline op driver tests (park, relay, 60 s retry), then the driver.
  Built: `src/open-shen-game/src/save/offline.rs`.
- [x] Run the new-account in-game check. If the 7.2 client cuts its intro short or reconnects,
  add the pause-cycle hold (hold the burst and scene entry until the client has sent two
  false-then-true `PlayerSetPauseReq` cycles, as AstaPS's `BornIntroGate`), agree with 054 how
  `login/born.rs` observes those cycles, and update this plan's born section. Run: the new-account
  check in `src/open-shen-game/src/login/INDEX.md` (`born.rs`) is ticked, the intro played through,
  so no hold is needed.
- [x] Metrics in the table above. Built: `src/open-shen-game/src/login/mod.rs`, `driver.rs`,
  `ping.rs` and `save/queue.rs`.
- [x] `save/shutdown.rs`: tests, then wire it into `GameServer::run`.
- [x] Create both `INDEX.md` files with the in-game items; run the full gate.
- [x] Auto born (`[game.debug] auto_born`): the preset and born tests, then `AutoBorn`,
  `auto_born` and `born_as`.

## Open questions

1. The keys of the unbuilt slices (`transfer_timeout_ms`, `home_save_interval_ms`) are refused
   by `[game.login_save]` until their slice is built, since the section denies unknown keys.
   Should they be accepted and ignored before then? Recommended: keep refusing them, so a config
   never sets a value nothing reads. Alternative: accept them as reserved fields with the plan's
   defaults.
2. Should a kick honour an aborted leave? The answer on `LeaveAborted` covers the normal leave,
   not kicks (node's `ServerRelogin`, a ban, a speed or full-world kick, a refused scene entry).
   Recommended: the kick goes ahead unsaved with an `error!`, so a uid node handed to another
   game or a banned account never stays online here (built, agent). Alternative: retry the extract
   once and then go unsaved, as a stopping world does.
   Answered (human, 11-28-2026): "Keep (recommended)". The kick goes ahead unsaved, as built.
3. Where does a player go whose leave aborts with no client and a zero reconnect grace? There is
   no grace to hold it for. Recommended: detached and present until a relogin rebinds it or the
   world stops, which retries the leave (built, agent). Alternative: go unsaved at once and be
   reported lost, losing its progress while the server runs. With a grace, should the held retry
   be bounded? Assumed, recommended (built): hold again once, then go unsaved with an `error!`
   and `report_lost`, as a stopping world's retry does. Alternative: unbounded, one leave per
   grace while the snapshot keeps failing, each rerunning the `Leaving` hooks and pinning the
   world. Answered (human, 11-28-2026): "Keep (recommended)". The held retry stays bounded to one,
   as built.
4. Answered (human): track the highest `total_tick_time` on every ping, as official `onPingReq`
   does, not gated by `ping_checks`; save it with the pivot and send it in
   `PlayerLoginRsp.total_tick_time`.

## Progress

- [11-17-2026] (22:01:52) 028 knock-on (the 028 answer on home drop): the re-announce carries
  033's home claims, and its reply's `conflicting_uids` are kicked with `ServerRelogin` and its
  `conflicting_homes` go to 033, which also takes node's `DropHomeNotify`. This plan makes no
  `player.locate` call, so `PLAYER_PRESENCE_PENDING` (the 028 answer on pending presence) changes
  nothing here.
- [11-17-2026] (22:07:49) Post-merge cleanup: `[game.login_save] shutdown_timeout_ms` is renamed
  `save_drain_timeout_ms` (human), so it no longer reads like 022's `[server] shutdown_timeout_ms`.
- [11-17-2026] (22:14:11) Review fixes: the re-announce has its tests and a task. Node now also
  lists an entry whose epoch it refused (more than 2^32 above its clock) as a conflict, which this
  plan handles like a lost one.
- [11-17-2026] (23:53:49) Follow-up: `conflicting_homes` goes to 033, whose unload of those homes
  is blocked on its open questions 1 and 2, so the hand-off only picks the home for now. 033's
  `HomeClaim` (a game struct, not 028's enum) is sent as 028's `AnnouncedHomeBody`.
- [11-18-2026] (01:03:05) M1 slice built in `src/open-shen-game` on the merged 030 runtime:
  `[game.login_save]` with `save_drain_timeout_ms` (human), and the presence heartbeat read from
  `[broker] heartbeat_interval_ms`; `save/state.rs`, `save/wait.rs`, `save/queue.rs` for the player
  aggregate; `login/` (driver, load, enter and rebind, node bookkeeping, ping, language, burst
  ranks) and `save/` (`leave_world`, `save_now`, the hold, cadence, shutdown flush); the game's own
  `plugin` registered by `main.rs`; `GameServer::run` starts the saver and presence and shuts down
  logins, worlds, the save drain, then the readers. 015's `save/envelope.rs` player functions were
  built here too, since the login cannot open a blob without them (agent pick).
  Deviations (agent): the driver commits before a rebind as well, since node only marks the new
  epoch online on a commit; cancellation and the login timeout apply only until the commit, after
  which the attempt runs to its end and a session that closed meanwhile is held like any
  disconnect; the save-wait entry holds the `SaveEnvelope`, not its bytes; a refused login after
  the commit publishes `SaveWait` (moving the entry to the new epoch) or `Offline`; a transfer
  session is refused with `TransferFailed` until 033. The 020 additions and 021's `mark_dirty` were
  already in `open-shen-ecs`; noting them in 020 and 021 is left to those plans.
  Not built, waiting on code not on this branch: blocks (046), homes, `HomeClaim`s,
  `conflicting_homes`, transfers and `coop::dissolve` (033); scene entry after the burst (041);
  born data and the avatar count (054, 056, 032); `RequestSave` (054's intent); the promoted
  columns (054's `basic::summary`, sent empty); offline ops at login, their driver and
  `TrimOfflineOps` (015's cursor and kinds, 022's handler table, 036); `account.rs` (023 has no
  `G.sdk.account` routes yet); the ping checks (the gate does not forward the packet head's
  `sent_ms`, and the security channel and tick time rules are not ported); the keys of those
  slices (`transfer_timeout_ms`, `home_save_interval_ms`, `ping_checks`, `ping_timescale_limit`).
  The tests named for those parts are not written; `a_blob_sealed_for_another_uid_refuses_the_login`
  cannot be, since the envelope carries no uid (015). In-game checks recorded unticked in
  `login/INDEX.md` and `save/INDEX.md`; none run.
- [11-18-2026] (01:39:01) Review fixes (agent picks within the findings): the game carries the epoch
  as a plain `NonZeroU64` and no longer links the node crate (001 section 3; 028 notes it); the
  save-wait entry goes after a login only at the loaded version; a session is routed into a world
  only while it owns its key; a rebind that meets a stopping world waits for `WorldHandle::finished`
  before it loads, and a leave removes only its own world's locator entry; the shutdown drain
  resends backing-off saves at once; a kick after the commit makes the player leave as it enters; a
  rebind drops the old `LastPing`; `check_interval_ms` is 1000, the official `Player::onTimer`
  period; a commit cut off in flight publishes a status instead of an abort; the failed login's
  save-wait epoch moves in one step; a refused last save is reported as lost at shutdown; a failed
  extract keeps the player in save-wait while an earlier save is queued; a queued grace expiry ends
  only its own hold; the re-announce lists each uid once and includes committed logins still
  loading; a world dying outside its guard drops its locator entries;
  `PlayerLoginRsp.player_data_version` is set; a save task that panics is retried; 64 login frames
  are held, the gate's parking limit (027). Tests added:
  `a_future_part_version_refuses_the_login_and_writes_nothing`,
  `a_failed_restore_leaves_no_player_and_no_session`, `packets_pushed_before_the_burst_are_dropped`,
  `the_login_response_is_the_last_packet_of_the_batch` and
  `the_player_carries_its_creation_time_and_client_language`. The driver task is unticked: its block
  page, account ban and foreign uid tests wait on 046, 023 and 015's open question 1. A non-`SUCC`
  save retcode stays a retry, since 029 answers every handled save `SUCC` and puts refusals in
  `SaveResult::REJECTED` or `FailStatus::BadRequest`, both already permanent. The 020 additions and
  021's `mark_dirty` are now noted in those plans.
- [11-18-2026] (02:03:46) Second review fixes: the commit is no longer raced against the session
  closing: its answer decides the epoch, a timeout asks again while the login timeout allows, and a
  commit never answered is aborted keeping the old epoch (the old in-doubt status is gone); a
  committed rebind whose session closed moves the online entry to the new epoch. The epoch is a
  game-local `LoginEpoch` newtype. Attempts are kept per session, so a gate reusing a key leaves a
  committed attempt kickable and re-announced. The save-wait entry a login loaded goes on the world
  task before attach, and a leave enters save-wait under the save queue's lock, so neither a leave
  nor an ack can strand the player `SaveWait` at node. A world dying outside its guard reports its
  players as `SaveWait` or `Offline`. The drain cuts backoffs every second. The 64 login frames are
  pinned by a test; the gate sends the request first. Kept as designed (agent): a `Stale` reply
  with `stored` between the sent and the highest sent version counts as acked, and `highest_sent`
  is forgotten once idle, since a player's versions only grow, so an idle aggregate's next job is
  above anything sent before and a stored version above it is foreign. Tests added:
  `a_session_closed_before_commit_aborts_the_login_at_node` (as listed above),
  `a_commit_refused_after_the_session_closed_keeps_the_save_wait_epoch`,
  `a_commit_that_timed_out_is_asked_again`,
  `a_commit_never_answered_aborts_and_keeps_the_save_wait_epoch`,
  `a_relogin_closed_during_its_commit_moves_the_player_to_the_new_epoch`,
  `a_committed_attempt_stays_kickable_when_a_restarted_gate_reuses_its_key`,
  `an_unsaved_leave_while_entering_from_save_wait_still_goes_offline`,
  `a_world_dying_outside_its_guard_reports_its_players_to_node`,
  `the_drain_keeps_resending_until_dbgate_recovers`,
  `a_reannounce_lists_a_committed_rebind_at_its_new_epoch` and
  `login_frames_hold_the_gate_s_whole_parked_burst`. Open: a commit node never answers within the
  login timeout is aborted, but node may have committed it; that entry then stays `Online` here
  until the next login or a node restart's re-announce settles it.
- [11-18-2026] (03:55:10) Design for the account ban slice (023 and 027's sdk wiring merged):
  `login/account.rs` holds `fetch(broker, AccountId) -> Option<AccountInfo>` (`G.sdk.account.get`, 5
  s; a broker error or a non-`SUCC` reply logs `warn!` and the login goes on, as the login steps
  say), `refusal(&AccountInfo, now) -> Option<Retcode>` (`ACCOUNT_FREEZE` while `banned_until_ms` is
  above now, `ACCOUNT_NOT_EXIST` once `deleted_at_ms` is set, sdk's own retcodes for the two),
  `closed_account(&AccountChangedNotify) -> Option<AccountId>` (`BANNED` or `DELETED` only) and
  `on_account_changed(env, notify)`, which kicks every attempt and present uid of the account
  through the existing `node::kick` with `ServerKick`. The fetch runs under the uid lock just before
  the commit instead of beside the load (agent): a rebind is checked too, and a refusal is aborted
  at node, which then never commits a banned account's login. A refusal is
  `LoginError::AccountClosed(retcode)`, answered with that retcode and closed with `ServerKick`.
  Attempts carry their account. The presence task subscribes `G.sdk.account.changed` fan-out next to
  the kick topic. `PERMISSIONS` changes are ignored: no permissions are cached here yet
  (`OnlineEntry` has none and nothing reads `AccountPermissions`), so 034 adds that cache. The
  official 3.4 gameserver checks no account standing at `PlayerLoginReq` (bans are refused at token
  exchange), and its blacklist kick uses reason 5, `ServerKick`. Unit tests: `refusal` and
  `closed_account` cases; driver tests through a stub sdk service for a banned, a deleted and an
  unanswered account; the two notify tests named above plus `a_permissions_change_kicks_no_one`.
  In-game: the ban check below.
- [11-18-2026] (04:00:13) Account ban slice built as designed above, closing 027's two follow-ups
  (the game refuses a banned or deleted account at login, and consumes `G.sdk.account.changed`).
  A ban notify reaches an attempt before its commit as a cancel (node abort) and one after its
  commit as a kick honoured when the player enters. Not built: the permission cache
  (`OnlineEntry.permissions`, `AccountPermissions` and their refresh on `PERMISSIONS`), left to
  whoever first reads them (034); a rebind refused for a ban leaves the old session, which only a
  lost ban notify could have left online. Tests as listed under `login/driver.rs` and
  `login/account.rs`; in-game checks recorded unticked in `login/INDEX.md`, none run.
- [11-18-2026] (04:00:54) From 041 (world-scene enter): call
  `open_shen_world_scene::enter::begin_login_enter(world, player, LoginEnter { kind, first_enter })`
  with `LoginEnterKind::{Fresh, Relogin}` and `FirstEnter::{Yes, No}` mapped from `LoginKind`;
  `LoginKind::Transfer` becomes `begin_arrival(world, player, Arrival { dest, reason })`. The
  login needs `SceneLayouts` for scene 3 (a fresh account resumes at its born point) and an
  `ActiveTeam` on the player before `EnterSceneReadyReq`.
- [11-18-2026] (04:30:05) 054 review: step 1 no longer answers `FAIL` for a player who already has an
  avatar, which left `REPEAT_SET_PLAYER_BORN_DATA` unreachable; such a player reaches step 2, whose
  first check answers 116 as official `onSetPlayerBornDataReq` does, and step 2 lists the checks
  in that official order.
- [11-18-2026] (11:59:00) Account ban review fixes: the sdk check runs before the uid lock, and a
  session closed while the lock was awaited is not committed; sdk's own `ACCOUNT_NOT_EXIST` and
  `ACCOUNT_FREEZE` replies refuse too, only a broker failure, no answer or another sdk retcode
  goes on unchecked; every refusal answers `ACCOUNT_VEIRFY_ERROR` like the gate (open question 3)
  and kicks the account's players here, so a rebind refused for a ban no longer leaves the old
  session; the end of sdk's account change feed logs `warn!`. Recorded: the retcode and the
  fail-open as open questions 3 and 4, and why the check is on by default. Tests added as listed
  under `login/driver.rs` and `login/account.rs`, against a served sdk, with several uids of one
  account and one through the real `G.sdk.account.changed` subscription. In-game checks
  unchanged and unticked, none run.
- [11-18-2026] (12:05:43) Account ban second review: the line above names another sdk retcode
  among the fail-open cases, and
  `a_second_login_of_a_uid_asks_sdk_while_the_first_holds_the_uid_lock` now answers the first
  login's sdk request and holds its commit, so the first owns the uid lock.
- [11-18-2026] (12:13:57) From 041 (world-scene enter): `LoginEnter` is now `{ kind }` only;
  `FirstEnter` is gone, since `is_first_login_enter_scene` follows official `!old_token` (the
  first entry since the player was loaded). A `LoginEnterKind::Relogin` replaces an unfinished
  entry instead of answering `IN_TRANSFER`, so a rebind mid-loading starts a new handshake.
- [11-18-2026] (13:11:45) Born data and the login scene entry built on `feat/game-seam-login`. Design as built:
  `login/born.rs` holds `AwaitingBornData` and `on_set_born_data` (`on_notify`): no
  `AwaitingBornData` and no avatar answers `FAIL`; 054's `check_born_data`; 054's `born_audit`, whose
  `BornAudit` is `defer`red to 032's `born_action` on `RuntimeEnv::audits` and comes back through
  `WorldHandle::run`, mapped with `born_verdict`; then `finish`: `set_born_data` (056's obtain and
  057's `init_first_team` inside), remove `AwaitingBornData`, a deferred `save_now` in place of
  `request_save`, `burst_and_enter(Fresh)`, `SetPlayerBornDataRsp`. `enter.rs` gains
  `enter_or_await_born`, shared by `enter_world` (`LoginEnterKind::Fresh`) and `rebind`
  (`Relogin`): a player whose roster is empty gets `DoSetPlayerBornDataNotify` and
  `AwaitingBornData` instead of the burst, else `burst_and_enter` runs the ranked burst and 041's
  `begin_login_enter(world, player, LoginEnter { kind })`. Deviations (agent): a refused scene
  entry answers `PlayerLoginRsp` (or `SetPlayerBornDataRsp`) with 041's retcode and kicks the player
  with `ServerKick` after the flush (official `Player::login` fails the login then); the born
  handler is registered and the born check and scene entry run only when the registry holds
  player-core and world-scene (`Registrar::has`, `Registry::plugins`), so test registries without
  them log in as before; `LoginKind` still has no `Transfer`, so `enter_call` and `begin_arrival`
  wait for 033's `Admission` and `Arrival`; the `MAIN_CHARACTER_*` constants are not added, since
  054 checks the hero rows. Burst: 054 (100) and 056 (500) register themselves; 055's store notify
  takes `RANK_ITEM` (400) through its own `login_notify` once player-core has it, with no game code.
  Tests: `born_data_with_a_non_traveler_avatar_is_refused`,
  `born_data_twice_is_refused_the_second_time`,
  `born_data_sends_the_burst_and_the_scene_entry_before_its_response` (also the no-audit case
  `born_data_without_an_audit_url_enters_at_once` names),
  `an_audited_nickname_is_answered_after_the_audit_returns`,
  `a_refused_audit_answers_its_retcode_and_grants_no_avatar`,
  `a_new_player_without_avatars_gets_only_the_born_notify_and_the_response` and
  `player_enter_scene_follows_the_burst`, against the stock registry over the resources crate's
  `pack-minimal` fixture. In-game checks recorded unticked in `login/INDEX.md`; none run, so the
  pause-cycle hold task stays open.
- [11-18-2026] (13:29:18) Review fixes on `feat/game-seam-login`, written into the design above.
  `SetPlayerBornDataReq` is registered whatever the plugin order (it answers `FAIL` without
  player-core), replacing the `Registrar::has` gate of the entry above, which left a registry that
  added the login plugin first with a born screen and no handler (test
  `the_born_handler_is_registered_whatever_the_plugin_order`). The design text drops
  `first_enter`, the `MAIN_CHARACTER_*` constants and `request_save`, and names the refused-entry
  kick. Tests added: `a_born_player_loaded_from_its_save_enters_where_it_logged_out` (born data,
  the client's ready and init finish, a move, logout, then a login from the saved blob: burst,
  `PlayerEnterSceneNotify` at the moved position, `PlayerLoginRsp`, no born notify),
  `a_saved_player_that_cannot_enter_its_scene_is_answered_then_kicked` and
  `born_data_that_cannot_enter_the_scene_is_answered_then_kicked`. Not built, co-op milestone:
  step 10's `join_fail` and `JoinPlayerFailNotify`, and
  `fresh_and_relogin_map_to_login_enter_and_a_transfer_to_its_arrival`, which needs 033's
  transfer; `born_data_without_an_audit_url_enters_at_once` is dropped, since
  `born_data_sends_the_burst_and_the_scene_entry_before_its_response` runs without an audit url.
- [11-18-2026] (16:56:43) Design from the human answers 031#ban-retcode and 031#sdk-unreachable;
  open questions 3 and 4 move into the design (Commit, then load, step 0). `refusal` keeps sdk's
  own codes for the log; `account::client_retcode` maps `ACCOUNT_FREEZE` to `BLACK_UID` and every
  other refusal to `ACCOUNT_VEIRFY_ERROR`, and `LoginError::AccountClosed` answers through it, so
  a ban reads the same prompt here as at the gate (027). The fail-open path is unchanged: one
  `warn!` per unchecked login. Tests: `a_ban_answers_black_uid_and_a_delete_account_verify_error`;
  the driver's ban refusals assert `BLACK_UID` and its delete refusals `ACCOUNT_VEIRFY_ERROR`.
- [11-18-2026] (17:03:43) Built as designed above on `feat/gate-ban-retcodes`:
  `account::client_retcode` and `LoginError::AccountClosed` answering through it; the fail-open
  path needed no change. In-game: the prompts for 21 and 12 are checked at the gate (027), since
  the game only refuses a ban committed between the token exchange and its login; none run.
- [11-18-2026] (17:06:24) Human answers built (save and shutdown). An aborted leave
  (`PersistError::LeaveAborted`) keeps the session, skips save-wait and re-enters the scene with
  041's `begin_login_enter` (`Relogin`); a stopping world leaves through `leave_stopping_world`,
  which retries the extract once and then reports the player lost (`SaveQueue::report_lost`) and
  lets the world stop. A refused leave save keeps its save-wait entry (confirmed, already built;
  test added). The envelope carries no uid (015's answer), so
  `a_blob_sealed_for_another_uid_refuses_the_login` is dropped; no code existed only for it. Agent
  picks: `ForeignWrite` ignores the abort and despawns, since it saves nothing; the reconnect hold
  is cancelled only once the leave goes ahead, so a held player whose leave aborted keeps its hold;
  a failed re-entry is logged and not retried. `a_failed_extract_waits_for_the_save_still_in_flight`
  now fails its extract in a stopping world, and
  `an_unsaved_leave_while_entering_from_save_wait_still_goes_offline` uses a `Leaving` hook that
  despawns the player, since a running world's aborted leave no longer goes unsaved. Tests added as
  listed under `save/mod.rs`. In-game check recorded unticked in `save/INDEX.md`; none run.
- [11-18-2026] (17:21:19) Review fix: after a kick for a ban, the next login's prompt is sdk's at
  account login or the gate's `ACCOUNT_VEIRFY_ERROR`, since sdk's ban revokes the combo token; the
  gate's `BLACK_UID` comes only from a region ban, or an account ban whose token revoke has not
  run yet or failed (027).
- [11-18-2026] (17:24:49) Review fixes on the abort branch: a re-entering player gets its peer
  back (`assign_peer`) before `begin_login_enter`; a player with no client is held again instead
  of re-entered; a kick leaves unsaved whatever the abort (open question 5), so
  `an_unsaved_leave_while_entering_from_save_wait_still_goes_offline` is back to its `Login` hook;
  a stopping world reports every unsaved leave lost, not only a twice-aborted one; a lost
  aggregate is cleared once a save above the version it was reported at is acknowledged. Open
  questions 5 and 6 are new. Tests added as listed under `save/mod.rs` and `save/queue.rs`.
- [11-18-2026] (17:33:47) Third review: the abort text no longer claims a held player's leave
  cannot loop; it is retried once per grace while it aborts, and open question 6 now asks whether
  to bound that. A hold re-armed while `LoginService::stop` waits delays the stop by a grace; its
  guard is in `login/`, outside this branch, and not built.
- [11-18-2026] (17:43:05) Open questions renumbered from 1: the old 2, 5 and 6 are now 1, 2 and
  3; the dated lines above keep the numbers they were written with.
- [11-18-2026] (17:43:05) Open question 3's held retry bound taken as recommended (assumed, the
  human deferred it) and built in `save/mod.rs`: a player held again after an aborted grace
  expiry carries `HeldAgain`, and its next aborted grace expiry goes unsaved, logged at `error!`
  and reported lost; a fresh reconnect hold clears it. This bounds a `LoginService::stop` delayed
  by a re-armed hold to one grace, so the `login/` guard is not needed. Test added:
  `a_held_player_whose_leave_aborts_twice_goes_unsaved_and_is_reported_lost`. In-game: none
  added, a failing snapshot cannot be forced from the client.
- [11-18-2026] (17:57:26) Review fixes on the held retry bound: the bound alone still let a hold
  armed after `LoginService::stop` drained the holds (re-armed, or a fresh `Disconnect`) hold the
  stop for up to two graces, past every shutdown budget, so the 17:43:05 line's "the `login/`
  guard is not needed" was wrong. `LoginService::hold` now arms nothing once stopping and the
  world's stop saves the player. The twice-aborted test pins the time to two graces from above
  too. Tests added: `a_hold_armed_once_stop_began_does_not_delay_it`,
  `a_disconnect_after_login_stops_arms_no_hold_and_the_world_stop_saves_it`,
  `a_relogin_and_fresh_hold_give_a_held_again_player_another_hold`.
- [11-18-2026] (18:03:34) Review fix on the stopping hold guard: `LoginService::hold` checked
  `stopping` before taking the holds lock, so a hold racing `stop` could pass the check and insert
  after the drain. It now checks and inserts under the one lock `stop` drains with. No test added,
  the interleaving cannot be forced deterministically.
- [11-18-2026] (18:20:37) Version and resource fields built (human: "Build it: shared config
  home."): 025's hotfix shapes moved to `open-shen-transport`, the gate passes the ticket's client
  version in `TunnelSessionOpen.client_version`, the game reads `[[dispatch.hotfix]]`, picks the
  session's entry at `on_session_open` and fills `PlayerLoginRsp` on success through
  `with_versions`. Agent pick: `next_resource_url` is 025's value as is, sent only beside a next
  res version with a branch. Tests added as listed in the section; game config test
  `the_game_reads_the_dispatch_hotfix_entries_of_the_shared_file`. In-game check recorded
  unticked in `login/INDEX.md`; not run.
- [11-18-2026] (18:33:27) Review fixes: `next_resource_url` stays the entry's own value (see
  the 18:42:08 line); the game refuses an empty or duplicate hotfix `version` at load through
  transport's `check_hotfix`, which dispatch now shares; `on_session_open` logs the pick at
  `debug!`, and the in-game check now asks for ticket detection and that log line, since the
  pick depends on the 7.2 client sending the ticket, which is unconfirmed. Tests:
  `the_game_refuses_an_empty_or_duplicate_hotfix_version`. `CHANGELOG.md` gets its line.
- [11-18-2026] (18:42:08) Review fix: the 18:33:27 `next_resource_url` rebuild is reverted. Official
  dispatch sends `RegionInfo.resource_url` as the base, a `/` and the current branch, so the
  rebuild appended the next branch to a URL that already held one. The game sends the entry's
  own `next_resource_url` beside a next res version with a branch again, matching official
  output and dispatch. Test restored:
  `next_resource_url_is_sent_only_beside_a_next_res_version_with_a_branch`.
- [11-18-2026] (19:02:51) From human answer 023#ban-vs-login (023, 027): after a ban kick the next
  connection stops at the gate's `BLACK_UID` with the ban's end and reason, since sdk no longer
  refuses the login or revokes the combo; the kick text above and the in-world ban check in
  `login/INDEX.md` say so. No game code changed. The hotfix review item (`next_resource_url` sent as
  is beside a next res version with a branch, its test restored) was already on main from the
  18:42:08 line.
- [11-18-2026] (19:42:19) `RequestSave` and one ping check. `save::cadence::request_save`
  defers `save_now`, registered by the seam's intents; test `request_save_ignores_the_interval`.
  `[game.login_save] ping_checks` (default false) reaches `on_ping` as the `PingChecks` world
  resource; with it on, the total tick time check runs as the official
  `checkAndUpdateClientTotalTickTime` with its default `max_delay_time` of 30 s, pivot kept in the
  runtime-only `TickPivot`, failures counted as `open_shen_game_ping_check_failures_total{check=
  "tick_time"}` and logged at `warn!` behind the power-of-two throttle. The tick time check needs no
  packet head: it compares `total_tick_time` with the server clock. Tests:
  `ping_checks_off_never_runs_the_tick_time_check`,
  `the_first_tick_time_sets_the_pivot_thirty_seconds_back`,
  `a_client_clock_running_with_ours_passes_and_moves_the_pivot`,
  `a_tick_time_ahead_of_the_wall_clock_past_the_delay_is_a_tick_time_failure`,
  `a_tick_time_behind_the_pivot_is_a_tick_time_failure`, `a_zero_tick_time_is_not_checked`,
  `a_ping_check_failure_still_answers_the_ping`. In-game check recorded unticked in
  `login/INDEX.md`; not run.
- Not built: the `ue_time` check and `ping_timescale_limit`, since `delta` needs the packet head's
  `sent_ms` and forwarding it changes the tunnel `Data` frame and `HandlerCtx`, more than a few
  lines; the security channel check, since its white-box cipher (`SCSimpleWBDecrypt`) reads a
  data table hk4e-sources does not hold, and the server would also have to open the channel at
  login (`InitChannelInfo` into `PlayerLoginRsp.sc_info`), which it does not do;
  `a_home_root_waits_for_the_home_save_interval` (033, 052).
  Officially the tick pivot is saved in `PlayerBasicCompBin`; here it starts over each login.
- [11-18-2026] (19:50:05) Review fixes: the not-built note names the real security channel gap
  (the `SCSimpleWBDecrypt` data table and the unopened `sc_info`), the `login/ping.rs` test list
  carries the built tick time tests, open question 1 no longer lists `ping_checks`, and 015's
  metrics table names `open_shen_game_save_sealed_bytes`.
- [11-18-2026] (19:52:43) Review fix: the `login/ping.rs` test list ends with its unbuilt
  `ue_time` tests, names the built timeout test, and the language tests have their own bullet.
- [11-18-2026] (19:55:30) Offline ops at login and after it built. Login reads the cursor from the
  loaded envelope (`offline::cursor_in`), lists `R.dbgate.offline_op.list` in pages of 100 into
  `LoginInput::offline_ops`, and `enter_world` applies them after the `FirstLogin` hooks and before
  the `Login` hooks, in the silent stage. A failed list refuses the login like any dbgate load
  (`LOGIN_DB_FAIL`), agent pick. The driver in `save/offline.rs` parks a stop through
  `R.dbgate.offline_op.park`, moves the cursor and resumes once it is confirmed, holds on a failure
  with a 60 s wall timer owned by the player, and pushes arrive on `R.game.{id}.push.offline_op` in
  node.rs's presence loop. `apply_through` takes `&mut WorldCx` instead of `&mut World`, since
  applying may start a park. Saves carry `AfterAck::TrimOfflineOps` when the cursor moved since the
  last trim, through `SaveJob` and `SaveEvent::Acked`; the save event consumer sends the trim with
  an empty `dead` list. Tests, seen failing on `todo!()` first:
  `a_pushed_op_right_after_the_cursor_applies_without_listing`,
  `a_pushed_op_past_a_gap_reports_the_gap`, `a_pushed_op_at_or_below_the_cursor_is_skipped`,
  `a_rejected_op_is_parked_before_the_cursor_passes_it`,
  `an_op_without_a_handler_is_parked_with_its_kind_in_the_reason`,
  `a_failed_park_keeps_the_cursor_and_retries_after_sixty_seconds`,
  `the_retry_timer_stops_when_the_player_leaves`, `listed_ops_apply_at_login_and_move_the_cursor`,
  `a_pushed_op_without_a_seq_after_the_cursor_is_listed_from_dbgate` and
  `a_save_after_the_cursor_moved_trims_up_to_it_once`. The test dbgate answers lists from a queue so
  every other login lists an empty one. Skipped: the `SendMail` relay and its two tests
  (`a_send_mail_op_moves_the_cursor_only_after_multi_answers_succ`,
  `a_mail_full_reply_parks_the_send_mail_op`), which wait for 065; the enter.rs tests
  `offline_ops_apply_before_the_burst_shows_the_state`,
  `a_parked_op_holds_later_ops_without_failing_the_login` and
  `the_login_hook_runs_after_the_offline_ops` are not written. In-game check recorded unticked in
  `save/INDEX.md`; not run.
- [11-18-2026] (20:20:59) Review fixes in `save/offline.rs`: a park starts through `defer`, after
  the login's flush, and its answer returns to the world that parked by handle (not the locator)
  and only to the same player entity, so an answer before the attach is no longer lost and a
  stale one no longer clears a newer session's park. `enter_world` runs `offline::catch_up` after
  the attach, one more list from the cursor, so a push dropped before the attach is applied
  (agent pick: an extra list per login over tracking pushes per committed attempt). Ops wait
  while `AwaitingBornData` is on the player and `login/born.rs` resumes them after its burst. The
  trim is asked by every save until dbgate confirms it (`trim` records the confirmed cursor).
  Tests, each seen failing against the old driver first:
  `a_park_answered_before_the_player_is_in_the_locator_still_moves_the_cursor`,
  `a_park_answer_for_a_session_that_left_is_dropped`,
  `an_op_queued_after_the_login_listed_applies_without_a_push`,
  `every_save_asks_for_the_trim_until_dbgate_confirms_it`,
  `a_save_retried_behind_a_newer_one_still_trims` and
  `offline_ops_resumed_on_the_born_screen_wait_for_the_burst`.
  `the_retry_timer_stops_when_the_player_leaves` now logs the uid back in on the same world before
  the old retry is due, and was seen failing with the timer owned by another entity. The enter.rs
  tests `offline_ops_apply_before_the_burst_shows_the_state`,
  `a_parked_op_holds_later_ops_without_failing_the_login` and
  `the_login_hook_runs_after_the_offline_ops` are written; they cover behaviour that was already
  built, so they passed from the start. The stock test harness now carries the stock offline op
  table.
- [11-18-2026] (20:41:12) Review fix: the born screen's held offline ops change which packets the
  client sees after `SetPlayerBornDataRsp`, so `login/INDEX.md` now records an unticked in-game
  check under `born.rs`: a Mora grant pushed while on the born screen shows after the intro with no
  client error or reconnect. Not run.
- [11-18-2026] (21:16:17) From 041's saved position fix: `rebind`'s `begin_login_enter(Relogin)`
  resolved `Resume` from the location saved at the previous scene leave, so a reconnect inside the
  hold spawned one connection behind. Fixed in 041's `resolve`. Tests in `login/enter.rs`: two held
  rebinds in a row and two logout-and-load cycles each enter at the last spot stood on. The ticked
  logout-and-load check in `login/INDEX.md` is unticked, since `Resume` now reads the last valid
  position instead of the raw one.
- [11-18-2026] (22:37:17) Trim timing (human, 015#trim-timing): the offline op trim follows only a
  written save. `Settled::Acked` and `SaveEvent::Acked` carry an `AckOutcome` (`Written`,
  `Superseded`, `Stale` for a stale reply at or below the highest version sent), and
  `on_save_event` trims only on `Written`; a superseded or stale ack still completes save-wait.
  The next save asks again, since the confirmed cursor did not move. Tests:
  `a_written_save_trims_up_to_the_cursor`,
  `a_superseded_save_does_not_trim_and_the_next_written_one_does` and
  `a_stale_save_of_our_own_version_does_not_trim`, the last two seen failing first; the state
  tests now assert each outcome.
- [11-18-2026] (22:47:33) Ack outcome review: the `AckOutcome` docs here and in `queue.rs` said a
  stale ack meant a newer send of ours landed first. One send is in flight per aggregate, so the
  settled send is always the highest sent, and dbgate's upsert answers an equal version `WRITTEN`;
  a stale reply at or below it never arrives, and a resent leave save whose reply was lost is
  answered `WRITTEN` and trims. The state line now says so, `Superseded` names a newer save of the
  row queued at dbgate, and `a_stale_save_of_our_own_version_does_not_trim` is noted as feeding a
  reply dbgate does not send.
- [11-18-2026] (23:13:05) Built both ping check answers (human: build both). The `ue_time` check:
  the gate forwards the client head's `sent_ms` in the tunnel `Data` frame (013's `SENT_MS`),
  the game hands it to `HandlerCtx.sent_ms` (020), and `on_ping` runs the official
  `anticheatCheckOnPingReq` port after the tick time check, with the last ping kept in the
  runtime-only `PingClock` rather than `LastPing` (agent: `LastPing` stays the server receive time
  the timeout reads). `[game.login_save] ping_timescale_limit` (default 2.0) is read into
  `PingChecks.timescale_limit`, and a limit that is not a positive finite number is refused at
  load (`a_timescale_limit_that_is_not_a_positive_number_is_refused`). A rebind drops `PingClock`
  with `LastPing`, since a restarted client restarts its `ue_time`
  (`a_rebind_forgets_the_old_session_s_last_ping` extended). Failures count
  `open_shen_game_ping_check_failures_total{check="ue_time"}` and log at `warn!` behind the
  throttle; the session stays open. The tick pivot: `TickPivot` moved to player-core's
  `basic::time` and is saved in the basic part (054), restored at login. Tests seen failing on
  `todo!()` stubs: every `ue_time` test in the `login/ping.rs` list above except the two that
  check the check is skipped; `a_frame_hands_the_gates_sent_ms_to_the_handler` in
  `runtime/sessions.rs`. In-game checks recorded unticked in `login/INDEX.md`; not run.
- Not built: official `PlayerBasicCompBin.client_total_tick_time` and
  `PlayerLoginRsp.total_tick_time`, which official saves and sends beside the pivot so the client
  resumes its total tick time; the answer named the pivot only. If the 7.2 client restarts its
  total tick time at each login, the first tick time check after a relogin now fails once against
  the saved pivot; the relogin in-game check settles it.
- [11-18-2026] (23:29:26) Review fix: the saved pivot alone failed the first tick time check
  after every relogin, so the rest of the official port is built. `tick_time_ok` keeps
  `max(total_tick_secs, total_tick_time)` as `checkAndUpdateClientTotalTickTime` does, player-core
  saves it (054), and `respond` sends it as `PlayerLoginRsp.total_tick_time` on a login and a
  rebind. Tests seen failing first: `the_first_tick_time_sets_the_pivot_thirty_seconds_back`,
  `the_highest_tick_time_seen_is_kept` and
  `the_login_response_carries_the_highest_total_tick_time_seen`;
  `a_client_counting_on_from_the_saved_total_passes_against_the_saved_pivot` passed from the
  start, as it checks the formula. That the 7.2 client counts on from the sent value is
  unconfirmed; the relogin and rebind checks in `login/INDEX.md` settle it, not run.
- [11-18-2026] (23:07:11) Block saves, from an in-game report of picked gather points and opened
  search points back after server restarts: the block store was never saved or loaded, so every
  `GroupRecords` lived only as long as its world task. Design and agent pick: each block row is
  its own aggregate `AggregateKey::Block(uid, block)` with its own version and one row per
  `block.save`, so `AggregateState` stays as it is and one stale row holds back no other, in place
  of the merged `Blocks(uid)` map above. `save_now` and every leave (shutdown included) run
  `collect_dirty_blocks` for the world's owner and submit each row at its version plus one
  (`SaveVersions::blocks`); a save-wait entry also holds the block saves still unacknowledged
  and completes only when the player and every block are acked; the login loads every block page
  (a save-wait hit too, with its waiting blocks over dbgate's rows) and `enter_world` hands them
  to `insert_loaded_blocks` before the restore; a refused block save calls `mark_block_dirty`, a
  foreign one drops the player as for its row. Tests in `save/envelope.rs`, `save/queue.rs`,
  `save/wait.rs`, `login/driver.rs` (`block_pages_are_fetched_until_the_cursor_is_zero`) and
  `save/mod.rs` (logout, restart and login, shutdown, save-wait relogin). In-game check unticked
  in `save/INDEX.md`.
- [11-18-2026] (23:48:31) Block save review fixes. A save-wait entry now holds every block of the
  owner's world with its version and an `acked` flag (`BlockCoverage::Every`, official
  `block_info_map`), so a save-wait relogin asks dbgate for no block page (the offline op list still
  asks dbgate, so an outage still refuses it); an entry made where no world store was at hand (a
  world that died outside its guard) holds only the queued saves (`Unacked`) over dbgate's pages.
  Block saves alone now hold a player in save-wait (`envelope: None`, the player row read from
  dbgate on a relogin), and the entry a login used goes by its own version (`LoginInput::from_wait:
  Option<DataVersion>`). A login from dbgate stops the owner's big world first if it still runs, so
  blocks it kept never lie over rows a foreign write or another game stored since (agent pick over
  replacing clean held blocks, since live group roots would keep the old state). A new player keeps
  the versions of block rows left without a player row and drops their groups (agent pick over
  `block.delete`). The cadence saves a clean player's dirty blocks through `save_blocks`. Tests
  listed under `save/mod.rs` blocks, `save/wait.rs` and `runtime/task.rs`
  (`a_world_dying_with_only_a_block_save_queued_still_holds_its_player`).
- [11-19-2026] (00:07:46) Second block save review fixes. A new player's emptied block rows start
  dirty (`LoadedBlock::dirty`, `LoginInput::emptied`), so the first save overwrites the old row
  even when the session never touches that block; before, the next login brought the lost
  session's groups back. `owner_blocks` snapshots blocks into save-wait only from the owner's big
  world, so a leave from the owner's home makes an `Unacked` entry instead of an empty `Every`
  one. The save-wait relogin line above is corrected: it asks dbgate for no block page, the
  offline op list still needs dbgate. Tests:
  `a_new_players_untouched_block_row_stays_empty_at_the_next_login`,
  `a_leave_from_the_owners_home_holds_no_block_snapshot`. In-game check added unticked under
  `driver.rs` in `login/INDEX.md`: pick an apple, log out from the menu and back in within 30
  seconds; the apple stays gone and the nearby gadgets appear once. Not run.
- [11-18-2026] (23:56:46) Built three human answers. Open question 4: `on_ping` runs the tick time
  update on every ping (`track_tick_time`), writing `TickPivot` back only when it moved, and
  only the failure count and `warn!` wait on `ping_checks`; login already sends the saved highest
  total in `PlayerLoginRsp.total_tick_time`, mapped in v72. The timescale check: with
  `ping_checks` on, a ping whose head had no `sent_ms` is checked as sent at 0, as official
  `anticheatCheckOnPingReq` reads `getSentMs`. The saves counter: `AckOutcome::label` gives
  `written`, `superseded` and `stale`, so `open_shen_game_saves_total{result}` tells them apart.
  Tests seen failing first: `ping_checks_off_still_track_the_highest_tick_time`,
  `a_ping_without_a_sent_ms_is_timescale_checked_as_sent_at_zero` and
  `save/queue.rs`'s `each_ack_outcome_has_its_own_saves_total_label` (on a `todo!()` label).
  `a_zero_tick_time_leaves_no_pivot_to_save` passed from the start; it pins the moved-only write.
  In-game check recorded unticked in `login/INDEX.md`: the pivot tracked with checks off passes
  once they are turned on. Not run.
- [11-19-2026] (16:34:05) 065 built the `SendMail` relay in the offline op driver; its two tests
  live in the game's `multi/mail.rs` as `a_send_mail_op_waits_for_multi_before_the_cursor_moves`
  and `a_full_mailbox_parks_the_op_with_its_retcode`. The partition comes from node's
  `server.list` on each relay, since `ServerCalls` (036) is not built.
- [11-19-2026] (17:20:00) From 033 (`feat/game-coop-transfer`): this plan's transfer half is
  built there. `LeaveReason::Transfer(coop::Target)` keeps the session open with route
  `Transferring`; once the save-wait entry completes, `went_offline` publishes `Offline` then sends
  `session_transfer`; past `transfer_timeout_ms` (30 s) the session closes with `TransferFailed`.
  The pending transfer is a `PendingTransfer` in `LoginService`, keyed by uid with an id per
  transfer, not `AfterSave::Transfer` in the save-wait entry. A transfer login is no longer refused
  with `TransferFailed`: it is admitted through `coop::admit`, entered with its role and
  `begin_arrival`, gets `JoinPlayerFailNotify` on a fallback, and its response carries
  `is_transfer` and the target. `transfer_timeout_ms` is accepted now that its slice is built, as
  open question 1 recommends. The named transfer tests run as 033's: `a_transfer_keeps_the_session_open_until_the_save_is_acked`
  as `a_transfer_waits_for_the_save_acknowledgement` (with `an_unacknowledged_transfer_closes_with_transfer_failed`),
  `the_host_leaves_after_its_guests` as `dissolve_sends_every_guest_home_before_the_host_leaves`,
  and the transfer half of `fresh_and_relogin_map_to_login_enter_and_a_transfer_to_its_arrival`
  as `a_guest_moves_within_one_server_through_the_same_steps` and
  `a_missing_host_sends_the_guest_home_with_join_player_fail`;
  `a_failed_home_target_sends_no_join_home_fail_notify_from_here` is not written, since homes are
  not hosted yet.
- [11-20-2026] (01:10:03) Auto born built (human request): with `[game.debug] auto_born`, off by
  default, a login with no avatar is born as Aether named `Traveler` inside the login (see "Auto
  born" under the born section). The handler and the auto born share `born_as`, so a hook added
  there reaches both; the nickname audit is skipped for the server's own name. The in-game check
  is on `login/INDEX.md`, unticked.
- [11-20-2026] (01:29:08) Auto born review fixes: its born and preset tests and its in-game
  check joined the Tests lists, the key joined the `open-shen` changelog, and the index edits
  were rewrapped to leave the lines after them as they were.
- [11-21-2026] (07:47:48) Rank 6300 (`RANK_UGC`, official `PlayerUgcComp`) added for 073's
  `UgcNotify` and `UgcDungeonStarredDungeonAndRoomNotify`.
- [11-21-2026] (10:35:24) Rank 2800 (`RANK_RECHARGE`, official `PlayerRechargeComp`) added for
  064's `PlayerRechargeDataNotify`.
- [11-21-2026] (12:17:46) Rank 3700 (`RANK_HUNTING`, official `PlayerHuntingComp`) added for
  069's `HuntingOngoingNotify`; feature-exploration's burst rank test now pins it.
- [11-21-2026] (13:50:00) From 048's per-sender client mark: `on_session_open` takes
  `TunnelSessionOpen.protocol_version` into the attempt, and `enter_world` and `rebind` insert it
  on the player as 020's `ProtocolVersion`, so a relogin from another client replaces it. Test
  `the_player_carries_its_sessions_protocol_version` (fresh login, then a rebind).
- [11-22-2026] (03:26:23) From 033's `feat/game-home-save`: `home_save_interval_ms` (300 s) is
  read and refused at 0, `AggregateKey::Home`, `SaveBody::Home` and `AfterAck::ReleaseHome` go
  through the saver as `home.save`, a home save event never touches the save-wait cache or kicks
  the owner, and the re-announce lists every home claim held here.
- [11-22-2026] (04:00:14) From 033's `feat/game-home-save` review:
  `a_home_root_waits_for_the_home_save_interval` is built in `coop/home_save.rs`, beside the
  home's save timer, not in `save/cadence.rs`. `AfterAck::ReleaseHome` carries no epoch; the
  release takes the one the game holds.
- [11-22-2026] (11:03:25) Task boxes synced with main: `login/enter.rs`, `login/load.rs` and
  `driver.rs`, `save/cadence.rs`, the `PERMISSIONS` refresh, node re-announce, `save/offline.rs` and
  the metrics ticked, each built under `src/open-shen-game/src/`. The new-account check is ticked in
  `login/INDEX.md` with the intro played through, so the pause-cycle hold is not built. Left open:
  `login/ping.rs`, since the security channel check is still not ported (see 11-18). Docs only.
- [11-23-2026] (05:42:19) M6 exit run, clause 7: the 7.2 client's Exit to Login Interface sends
  `PlayerForceExitReq` (22134, mapped in the protocol's v72 overrides), waits about two seconds
  for an answer, then closes KCP. Official 3.4 `onPlayerForceExitReq` answers
  `PlayerForceExitRsp` and pushes itself a `CLIENT_REQ` `PlayerLogoutReq`; `save::on_force_exit`
  answers, then runs the `Logout` leave, so a host's guests go home at once instead of after the
  reconnect hold. Test against a `todo!()` stub:
  `a_force_exit_is_answered_then_logs_out_with_client_close`. In-game check added on
  `save/INDEX.md`, not run.
- [11-23-2026] (08:09:04) Integration M review fix: official `onPlayerForceExitReq` runs
  `doOnDisconnect` before its `PlayerLogoutReq`, so `save::on_force_exit` now defers `force_exit`,
  which runs the disconnect hooks `leave` runs for a `Disconnect` (world-dungeon's
  `candidate::on_disconnect`, plugin-gated) before the `Logout` leave; candidate team peers get
  `TPLR_DISCONNECT` or `TPDR_DISCONNECT`, not `NORMAL`. Test:
  `a_force_exit_leaves_the_candidate_team_as_a_disconnect`, seen failing against a `todo!()`
  stub first. Not built: the other official
  `onDisconnect` hooks, which this server does not have. In-game check added on
  `save/INDEX.md`, not run.
- [11-26-2026] (02:33:08) on `fix/game-world-worker-spin-after-clock-move` (ACC-42): the save and ping stamps were rechecked against
  a +8 h shift and a reset; they follow both (030's progress), no change here.
- [11-26-2026] (06:26:30] on `fix/world-scene-m6-leftovers` (ACC-17): the security channel check stays
  unbuilt. `DecryptClientReport` runs `SCSimpleWBDecrypt`, whose white-box table hk4e-sources only
  references, and `InitChannelInfo` would have to seal `PlayerLoginRsp.sc_info` with the same
  tables; recorded as 079's "Security channel decrypt tables". No code change.
- [11-26-2026] (21:34:34) L18-10 on `fix/node-cli-stock-commands-and-player-find` (PLT-209): both player save
  paths (`leave` and `save_now`) sent `ProfileSummary::default()`, so every row had an empty
  nickname and level 0 and admin `player find --nickname` found nothing. They now send 054's
  `basic::summary`, read before the leaver is despawned; the game's own `ProfileSummary` is a
  re-export of 054's. Test: `every_player_save_carries_the_nickname_and_level_for_the_row`. A row
  saved before this keeps its empty columns until the player's next save.
  Same branch, L18-9: `RegisterServerReq.commands` now carries every spec, stock ones flagged
  (028 and 034 entries of the same time).
- [11-27-2026] (13:31:33) `fix/game-ping-stamp-on-every-packet`: `LastPing` is stamped by 030's
  dispatch on every client packet in a world, not by the `PingReq` handler, as official refreshes
  `last_recv_ping_time_`, so the 120 s ping timeout now counts from the last client packet.
  Official `Player::start` also stamps it at login; ours still leaves it unset until the first
  packet in the world (a rebind drops it), which is not changed here. ACC-14's ticked check is
  unticked, since the code behind it changed; not run.
- [11-27-2026] (14:33:30) `fix/game-login-ping-stamp`: login stamps `LastPing`. The official stamp
  is in `Player::login`, not `Player::start` as the entry above says (hk4e-sources `player.cpp`,
  `updateLastPingTime` after `login_state_ = Login`), which runs for a fresh login and a relogin
  alike. `enter_world` now inserts
  `LastPing` with `LastSave` at the login time, and `rebind` restamps it to now instead of
  dropping it (it still drops `PingClock`), so a just-logged-in or rebound player is fresh at
  once and a client silent from login on is closed after the 120 s timeout. Tests seen failing
  first: `a_fresh_login_stamps_the_last_ping_at_the_login_time`,
  `a_rebind_restamps_the_last_ping_and_forgets_the_old_ping_clock` (was
  `a_rebind_forgets_the_old_session_s_last_ping`). The cadence save tests now stamp a ping
  between their two 61 s waits, `a_player_silent_past_the_ping_timeout_is_closed_with_ping_timeout`
  relies on the login stamp alone, and the never-pinged cadence test is
  `a_player_without_a_last_ping_is_not_closed`, removing the stamp first. 020's and 039's
  `LastPing` notes name the login stamp. ACC-14's in-game check stays unticked; not run.
- [11-27-2026] (22:08:00) ACC-89 in-game report on `fix/dungeon-handbook-entry-and-born-flow`:
  a fresh login skipped the born screen and sent no `DoSetPlayerBornDataNotify`. Not a
  regression: the run's config had `[game.debug] auto_born = true`, and the login shows the
  auto born (nickname Traveler, avatar 10000005 in the burst), as ACC-27 describes. Official 3.4
  sends the notify to a player with no avatar, as step 9 does with `auto_born` off. ACC-89's
  unticked check now names `auto_born` off; not run.
- [11-28-2026] (09:12:59) Coverage sweep of the 13 open items against main
  (`docs/plan-sweep-031-025-038-067-060-071-037`). No GAP, so no code changed.
  - BLOCKED, kept open, server data: `login/ping.rs`'s security channel check (079 "Security
    channel decrypt tables", ACC-17); the handler, the timeout and the `ue_time` and tick time
    checks are built and tested in `login/ping.rs`.
  - STALE, the 12 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-1 to ACC-40, where their state lives (ACC-12's two and ACC-40's are open
    there; none was run in this task). The list now names the catalogue features.
- [11-30-2026] `feat/player-core-limits-and-vehicles` (build-first sprint): ACC-17 was in the
  batch and stays unbuilt. Official `verifySecurityChannelReportOnPingReq` first opens the report
  with the white-box table of `SCSimpleWBDecrypt`, which official 3.4 data does not hold (079
  "Security channel decrypt tables"), so there is no report to check and nothing to build on.
- [12-02-2026] (02:59:53) `feat/game-check-segment-crc-notify` (build-first sprint): PLT-312
  built as official 3.4 `Player::startCheckSegmentCrc` and `PlayerMiscHandler::onCheckSegmentCRCReq`
  do (section "Segment CRC check" above): `[game.segment_crc] dir` loads the official tree files,
  login sends every root in `CheckSegmentCRCNotify` (5951), and `CheckSegmentCRCReq` (8753) is
  compared, each mismatch logged and asked again by halves. The protocol repository maps the v72
  `SegmentInfo` and `SegmentCRCInfo` module and size from the dump's obfuscated names. Tests seen
  failing first (`todo!()` stubs; the proto golden against the old numbering). Client recovery
  kept: the 7.2 client's module numbers and crc format, needed for real trees. PLT-312's in-game
  check recorded unticked; not run.
- [12-03-2026] (00:08:08) Stale lines on `docs/stale-plan-lines-a21`, docs only: the `PERMISSIONS`
  refresh in "Kicks" is built (`on_account_changed` through `LoginService::set_permissions`), and
  the `AccountPermissions` component is gone from the design, since 034's commands read
  `OnlineEntry.permissions`. Still open: `login/ping.rs`'s security channel check (ACC-17).
