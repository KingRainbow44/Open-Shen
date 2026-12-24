# Human - Dbgate

"Blob per player. Support SQLite, Postgres, MySQL, MongoDB. The other databases can be later. At
the very least SQLite and Postgres. Make sure that it supports all kinds of databases in the
future (unless NoSQL comes with too many problems)."

"Own schema, modelled on official"

"Official transfer"

"Multi-region by design"

"Region ban (uid)"

"Account/player delete"

---

# Agent - Dbgate

## Scope

Builds `src/open-shen-dbgate` (library plus thin `main.rs`): the region's only door to player,
block and home rows. It serves these broker operations, all as queue-group rpcs:

- uid lookup and creation for an account;
- player load (row, sealed blob, first page of blocks) and block page load;
- player save, block save, home load and home save, each with `data_version` stale rejection;
- a staged admin import (begin, block pages, commit) for a uid held offline, which replaces
  the whole player;
- offline operation append (for multi, and for the game's durable system mails), list and trim
  (for the game; a trim parks any dead-letter seqs it carries before deleting the rest), and the
  dead-letter list of offline ops the game could not apply: park (game), list and delete (admin;
  replay and discard are admin commands built from these, 015);
- region bans of a uid (timed or permanent) and player soft delete with a grace period,
  reactivation and the purge, refused at uid lookup;
- wish history append and list (`063_FEATURE_GACHA`), kept forever;
- the multi blob store's load, save and delete (`036_MULTI_SERVICES` defines the messages);
- admin reads of offline players (find by uid, account or nickname) and raw save import.

It also owns the per-uid lanes that keep one instance's work for one uid in order, the skip of
superseded queued saves, block paging under the broker cap, idempotency rules, and how several
dbgate instances share a region.

Left to other plans: the store, schema and row types (`014_DATA_STORAGE`); the sealed blob frame
and envelopes (`015_SAVE_FORMAT`); when the game saves, its one-in-flight rule and save-wait cache
(`031_GAME_LOGIN_SAVE`); what offline ops mean and who may queue them (`036_MULTI_SERVICES`);
translating admin requests (`035_ADMIN`); the login hold in node (`028_NODE`); config loading and
the shutdown token (`022_SERVER_FACADE`).

Human decisions this plan follows, in the ledger's words: `open-shen-data` is the persistence
layer used by dbgate and sdk; one blob per player in Open Shen's own envelope, whose component
bytes are owned and versioned by the crate defining the component; the co-op transfer saves the
guest before the move; dbgate belongs to one region; a region (uid) ban is refused at token
exchange with the black-uid retcode; a deleted player is a soft delete with a grace period and
reactivation, then a purge.

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Rpc`, `Route`, `Delivery`, `QueueGroup`, `Service`,
  `Request`, `Responder`, `FailStatus`, `Context`, `BrokerError`, catalogue module `dbgate`.
- `012_TRANSPORT_BACKENDS`: `BrokerConfig`, the payload cap, 10 MiB since 011 raised it for
  `block_page = 30`.
- `014_DATA_STORAGE`: `Store` and every method named below, `DatabaseConfig`, `DataVersion`,
  `SaveOutcome`, `PlayerWrite`, `PlayerSummary`, `BlockWrite`, `HomeWrite`, `OfflineOpSeq`,
  `OfflineOpRow`, `DataError`; its ban and delete additions: the `player_uid` columns
  `banned_until` (NULL none, `BAN_PERMANENT` permanent), `ban_reason`, `deleted_at`,
  `purge_after`, returned by `uid_for_account(account) -> Option<UidRow>`, and `set_uid_ban`,
  `mark_player_deleted`, `reactivate_player`, `purge_due_players(now)`, every time a
  `UnixMillis`; its `gacha_record` table with `append_gacha_records(uid, &[GachaRecordWrite])`
  and a newest-first read `gacha_records(uid, gacha_type, since, offset, limit)`; the migration
  ledger. In the all-in-one binary dbgate opens its own SQLite file, separate from sdk's (014).
- `015_SAVE_FORMAT`: `SealedBlob::{from_stored, verify, as_bytes}`, `BlobKind`, `BlobError`,
  the 64 KiB offline op payload limit.
- `010_INTERNAL_MESSAGES`: `dbgate.proto` lives in `crates/open-shen-transport/proto/`, package
  `open_shen.transport`; every `Rsp` has `int32 retcode = 1`; enum value 0 is `<ENUM>_NONE`; its
  messages are entered in 010's checked-in lock file of message, field number and type.
- `028_NODE`: `Presence` (registration and heartbeat) and the login hold
  (`R.node.player.hold`, `HoldLoginsReq { uid, hold_ms }` to `HoldLoginsRsp { retcode }`,
  `ANOTHER_LOGIN` while the uid is online) that the admin takes before an import and that every
  import step takes again to prove the uid is held offline.
- `003_TYPES`: `Uid`, `AccountId`, `BlockId`, `Retcode` (`SUCC`, `BLACK_UID`,
  `ACCOUNT_NOT_EXIST`), `UnixMillis`.
- `022_SERVER_FACADE`: `ConfigDoc`, `ConfigError`, `load_config` and `run(config, broker,
  shutdown)`, `open_shen_bootstrap::main`, the `/metrics` endpoint.
- `015_SAVE_FORMAT`: the dead-letter messages in `dbgate.proto` (`ParkOfflineOpReq`,
  `ListDeadOfflineOpsReq`, `DeadOfflineOp`, `DeleteDeadOfflineOpReq` and their `Rsp`s, fields
  owned there) and the flow: the game parks an op it could not apply and waits for the reply
  before its cursor passes it; replay re-queues through multi with the row's `replay_request`.
  `035_ADMIN` builds the operator commands over them.
- `063_FEATURE_GACHA`: the `AppendGachaRecords` intent the game turns into `R.dbgate.gacha.append`,
  and the history page's `R.dbgate.gacha.list { uid, gacha_types, page, size, since_ms }`; records
  are kept forever and deleted only by the player purge.
- `024_SDK_ENDPOINTS`: the history page sends that list and computes `since_ms` as now minus
  `[sdk] gacha_history_days` (180 by default, 0 for everything).
- `031_GAME_LOGIN_SAVE`: the offline op driver parks every op it cannot apply through
  `R.dbgate.offline_op.park` before its cursor passes it, then sends `TrimOfflineOpsReq { uid,
  upto_seq: cursor }` with an empty `dead` list once the cursor's save is written (015's flow,
  step 6).
- `065_FEATURE_MAIL`: the game appends durable system mails to a recipient's queue itself, through
  `R.dbgate.offline_op.append` with a random `request_id`, so they do not depend on multi.
- Changes this plan makes to plans already written, to be reconciled there:
  - 011 catalogue gains `R.dbgate.block.load`,
    `R.dbgate.offline_op.append`, `R.dbgate.offline_op.list`, `R.dbgate.offline_op.trim`,
    `R.dbgate.offline_op.park`, `R.dbgate.offline_op.dead.list`,
    `R.dbgate.offline_op.dead.delete` (the last three as 015 lists them),
    `R.dbgate.player.import.{begin,blocks,commit}`,
    `R.dbgate.player.ban`, `R.dbgate.player.unban`, `R.dbgate.player.delete`,
    `R.dbgate.player.reactivate`, `R.dbgate.gacha.append`, `R.dbgate.gacha.list`, and the
    owner of `R.dbgate.player.find` becomes 029. `R.multi.offline_op.fetch` is dropped, as 036
    also says: the game reads its queue from dbgate directly. `R.dbgate.offline_op.append` is
    called by multi and game, and `R.node.player.hold` by admin and dbgate.
  - 014 `Store` gains `load_blocks_after`, `player_uid_exists`, `uid_created_at`, an idempotent
    `append_offline_op`, `delete_blocks`, `block_versions`, the dead-letter methods and a
    `trim_offline_ops` that
    moves the dead seqs (below), with migration
    `0004_offline_op_request` per backend and 015's `0006_offline_op_dead` (014's ledger);
    `trim_gacha_records` is not called by anything and `gacha_records` gains `since`.
- `036_MULTI_SERVICES`: the `R.dbgate.multi.{load,save,delete}` messages (`LoadMultiBlobsReq`,
  `SaveMultiBlobReq`, `DeleteMultiBlobReq`), its `multi_blob` table and the store methods
  `load_multi_blobs`, `save_multi_blob`, `delete_multi_blob`. This plan serves them. 036 assumed
  `AppendOfflineOpReq { uid, kind, payload }` and `ListOfflineOpsReq { uid, after_seq, limit }`;
  both are kept, with an optional `request_id` added to the append.

## Design

### Crate layout

```
src/open-shen-dbgate/
  Cargo.toml
  src/main.rs       open_shen_bootstrap::main(ServiceKind::Dbgate, load_config, run) (022)
  src/lib.rs        load_config, pub async fn run, DbgateConfig, DbgateError
  src/config.rs     DbgateConfig and validation
  src/lanes.rs      Lanes, LaneKey, Job, SupersedeTable
  src/ops.rs        one async fn per operation over &Store; no broker types
  src/convert.rs    proto <-> row conversion and request validation
  src/paging.rs     block page cursor rules
  src/service.rs    serve loop: one Service per subject, dispatch into lanes
  src/purge.rs      hourly purge of deleted players past their grace
crates/open-shen-transport/proto/dbgate.proto
```

`ops.rs` takes typed inputs and returns typed outputs, so every operation is tested against an
in-memory SQLite `Store` without a broker. `service.rs` only decodes, enqueues and replies.

### Operations

| Subject | Request | Caller | Lane key | Store calls |
|---|---|---|---|---|
| `R.dbgate.player.uid` | `GetPlayerUidReq` | gate | account | `uid_for_account`, `allocate_uid` |
| `R.dbgate.player.load` | `LoadPlayerReq` | game, admin | player | `load_player`, `load_blocks_after` |
| `R.dbgate.player.save` | `SavePlayerReq` | game | player | `save_player` |
| `R.dbgate.block.load` | `LoadBlocksReq` | game, admin | player | `load_blocks_after` |
| `R.dbgate.block.save` | `SaveBlocksReq` | game | player | `save_blocks` |
| `R.dbgate.home.load` | `LoadHomeReq` | game | home | `load_home` |
| `R.dbgate.home.save` | `SaveHomeReq` | game | home | `save_home` |
| `R.dbgate.offline_op.append` | `AppendOfflineOpReq` | multi, game | player | `append_offline_op` |
| `R.dbgate.offline_op.list` | `ListOfflineOpsReq` | game | player | `offline_ops_after` |
| `R.dbgate.offline_op.trim` | `TrimOfflineOpsReq` | game | player | `trim_offline_ops` (dead seqs to `offline_op_dead`) |
| `R.dbgate.offline_op.park` | `ParkOfflineOpReq` | game | player | `park_offline_op` |
| `R.dbgate.offline_op.dead.list` | `ListDeadOfflineOpsReq` | admin | player, or none for every uid | `dead_offline_ops` |
| `R.dbgate.offline_op.dead.delete` | `DeleteDeadOfflineOpReq` | admin | player | `delete_dead_offline_op` |
| `R.dbgate.multi.load` | `LoadMultiBlobsReq` | multi | multi | `load_multi_blobs` |
| `R.dbgate.multi.save` | `SaveMultiBlobReq` | multi | multi | `save_multi_blob` (only one past the stored version, 095 phase 9) |
| `R.dbgate.multi.create` | `SaveMultiBlobReq` | multi | multi | `create_multi_blob` (insert only, a taken key is `STALE`) |
| `R.dbgate.multi.delete` | `DeleteMultiBlobReq` | multi | multi | `delete_multi_blob` (only at the stored version; version 0 is `BadRequest`) |
| `R.dbgate.player.find` | `FindPlayerReq` | admin | none | `load_player`, `uid_for_account`, `find_players_by_nickname` |
| `R.dbgate.player.exists` | `UidReq` | multi (036's first mail to a never-stored mailbox) | none | `player_uid_exists` |
| `R.dbgate.player.import.begin` | `ImportPlayerReq` | admin | player | node `player.hold`, then `load_player` |
| `R.dbgate.player.import.blocks` | `ImportBlocksReq` | admin | player | node `player.hold`, then `load_player`, `block_versions`, `save_blocks` |
| `R.dbgate.player.import.commit` | `ImportPlayerReq` | admin | player | node `player.hold`, then `load_player`, `block_versions`, `delete_blocks`, `save_player` |
| `R.dbgate.player.ban` | `BanUidReq` | admin | player | `set_uid_ban` |
| `R.dbgate.player.unban` | `UidReq` | admin | player | `set_uid_ban` |
| `R.dbgate.player.delete` | `UidReq` | admin | player | `mark_player_deleted` |
| `R.dbgate.player.reactivate` | `UidReq` | admin | player | `reactivate_player` |
| `R.dbgate.gacha.append` | `AppendGachaRecordsReq` | game | player | `append_gacha_records` |
| `R.dbgate.gacha.list` | `ListGachaRecordsReq` | sdk | player | `gacha_records(uid, &gacha_types, since, page * size, size)` |

Every subject is served with `Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate))`.
Export of an offline save is `player.load` plus `block.load` pages; it needs no operation of its
own (agent).

### Messages (`dbgate.proto`)

```proto
enum SaveResult {
  SAVE_RESULT_NONE = 0;
  SAVE_RESULT_WRITTEN = 1;     // row now holds this version
  SAVE_RESULT_STALE = 2;       // stored version is newer; stored_data_version says which
  SAVE_RESULT_SUPERSEDED = 3;  // a newer save for this aggregate was queued here; not written
  SAVE_RESULT_REJECTED = 4;    // blob failed verification; nothing written
}

message GetPlayerUidReq { uint32 account_id = 1; }
message GetPlayerUidRsp {
  int32 retcode = 1; uint32 uid = 2; bool created = 3;
  uint64 banned_until_ms = 4;      // set with BLACK_UID, u64::MAX: permanent
  string ban_reason = 5;           // set with BLACK_UID
  repeated uint32 finish_collection_id_list = 6;  // the player row's, for GetPlayerTokenRsp
}

message BlockData { uint32 block_id = 1; uint32 data_version = 2; bytes blob = 3; }

message LoadPlayerReq { uint32 uid = 1; }
message LoadPlayerRsp {
  int32 retcode = 1;
  bool exists = 2;                 // false: new player, fields 3 to 9 are empty
  uint32 data_version = 3;
  string nickname = 4;
  uint32 level = 5;
  bytes blob = 6;                  // sealed, kind player, opened by the game
  repeated BlockData blocks = 7;   // first page, ascending block_id
  uint32 next_block_id = 8;        // 0 = no more pages; else the after_block_id of the next page
  fixed64 updated_at_ms = 9;
  fixed64 created_at_ms = 10;      // player_uid.created_at, filled even when exists = false
}
message LoadBlocksReq { uint32 uid = 1; uint32 after_block_id = 2; }
message LoadBlocksRsp {
  int32 retcode = 1; repeated BlockData blocks = 2; uint32 next_block_id = 3;
}

message SavePlayerReq {
  uint32 uid = 1; uint32 data_version = 2; string nickname = 3; uint32 level = 4; bytes blob = 5;
  repeated uint32 finish_collection_id_list = 6;  // the player row's, read back at GetPlayerUidReq
}
message SavePlayerRsp { int32 retcode = 1; SaveResult result = 2; uint32 stored_data_version = 3; }

message SaveBlocksReq { uint32 uid = 1; repeated BlockData blocks = 2; }
message BlockSaveResult {
  uint32 block_id = 1; SaveResult result = 2; uint32 stored_data_version = 3;
}
message SaveBlocksRsp { int32 retcode = 1; repeated BlockSaveResult results = 2; }

message LoadHomeReq { uint32 owner_uid = 1; }
message LoadHomeRsp { int32 retcode = 1; bool exists = 2; uint32 data_version = 3; bytes blob = 4; }
message SaveHomeReq { uint32 owner_uid = 1; uint32 data_version = 2; bytes blob = 3; }
message SaveHomeRsp { int32 retcode = 1; SaveResult result = 2; uint32 stored_data_version = 3; }

enum AppendResult {
  APPEND_RESULT_NONE = 0;
  APPEND_RESULT_APPENDED = 1;
  APPEND_RESULT_DUPLICATE = 2;     // request_id already queued; seq is the original one
  APPEND_RESULT_QUEUE_FULL = 3;
  APPEND_RESULT_NO_SUCH_PLAYER = 4; // uid has no player_uid row; 036's NoSuchPlayer
}
message AppendOfflineOpReq {
  uint32 uid = 1; uint32 kind = 2; bytes payload = 3;
  fixed64 request_id = 4;          // 0: no deduplication; else reused on every retry
}
message AppendOfflineOpRsp { int32 retcode = 1; uint64 seq = 2; AppendResult result = 3; }
message OfflineOpData {
  uint64 seq = 1; uint32 kind = 2; bytes payload = 3; fixed64 created_at_ms = 4;
}
message ListOfflineOpsReq { uint32 uid = 1; uint64 after_seq = 2; uint32 limit = 3; }
message ListOfflineOpsRsp { int32 retcode = 1; repeated OfflineOpData ops = 2; bool more = 3; }
message DeadLetter { uint64 seq = 1; string reason = 2; }   // reason at most 1024 bytes
message TrimOfflineOpsReq {
  uint32 uid = 1; uint64 upto_seq = 2;
  repeated DeadLetter dead = 3;    // seqs <= upto_seq to park; the game sends none (015)
}
message TrimOfflineOpsRsp { int32 retcode = 1; uint32 removed = 2; uint32 parked = 3; }

// ParkOfflineOpReq/Rsp, ListDeadOfflineOpsReq/Rsp, DeadOfflineOp, DeleteDeadOfflineOpReq/Rsp:
// fields as 015 defines them.

message FindPlayerReq {
  oneof by { uint32 uid = 1; uint32 account_id = 2; string nickname = 3; }
  uint32 limit = 4;                // nickname only; 0 means 20, capped at 100
}
message PlayerRowSummary {
  uint32 uid = 1; string nickname = 2; uint32 level = 3; uint32 data_version = 4;
  fixed64 updated_at_ms = 5; uint32 sealed_bytes = 6;
}
message FindPlayerRsp { int32 retcode = 1; repeated PlayerRowSummary players = 2; }
// A `player_uid` row, there from the first login before any save; official muip `isUidExist`.
message PlayerExistsRsp { int32 retcode = 1; bool exists = 2; }

// Staged import: begin, block pages, commit; each re-holds the uid and rechecks the version.
message ImportPlayerReq {
  uint32 uid = 1; uint32 expected_data_version = 2; string nickname = 3; uint32 level = 4;
  bytes blob = 5;
  repeated uint32 block_ids = 6;   // every block kept; the commit deletes stored blocks not named
}
message ImportBlocksReq {
  uint32 uid = 1; uint32 expected_data_version = 2;
  repeated BlockData blocks = 3;   // at most 30; data_version unused, dbgate writes stored + 1
  bool check_only = 4;             // verify every blob and write nothing
}
message ImportPlayerRsp {
  int32 retcode = 1;               // SUCC, or ANOTHER_LOGIN when the uid is not held offline
  SaveResult result = 2;           // WRITTEN once the step went through
  uint32 stored_data_version = 3;  // the row's version once WRITTEN: expected, + 1 after the commit
}

message BanUidReq {
  uint32 uid = 1;
  uint64 until_ms = 2;             // 0: permanent
  string reason = 3;
}
message UidReq { uint32 uid = 1; } // unban, delete, reactivate, exists
message UidStandingRsp {
  int32 retcode = 1;               // SUCC, ACCOUNT_NOT_EXIST: no row, or reactivate refused
  uint64 banned_until_ms = 2;      // 0: not banned, u64::MAX: permanent
  uint64 deleted_at_ms = 3;        // 0: not deleted
  uint64 purge_after_ms = 4;
}

message GachaRecordData {
  uint32 gacha_type = 1; uint64 seq = 2; uint32 schedule_id = 3; uint32 item_id = 4;
  uint64 at_ms = 5;
}
message AppendGachaRecordsReq {
  uint32 uid = 1; uint32 gacha_type = 2; uint32 schedule_id = 3; uint64 at_ms = 4;
  repeated uint32 item_ids = 5;    // pull order; seq is assigned by the store
}
message AppendGachaRecordsRsp { int32 retcode = 1; }
message ListGachaRecordsReq {
  uint32 uid = 1;
  // Was the single gacha_type, before a tab listed two types.
  reserved 2;
  uint32 page = 3; uint32 size = 4;
  uint64 since_ms = 5;             // 0: every record; the page sends now minus six months
  repeated uint32 gacha_types = 6; // listed together, newest first; 1 to 8 of them
}
message ListGachaRecordsRsp {
  int32 retcode = 1; repeated GachaRecordData records = 2; bool more = 3;
}
```

`retcode` is `Retcode::SUCC` on every handled request except the uid lookup, which answers
`BLACK_UID` for a region-banned uid and `ACCOUNT_NOT_EXIST` for a deleted player, a refused
reactivate (`ACCOUNT_NOT_EXIST`) and a trim past the last issued seq (`FAIL`); elsewhere the
typed result carries the outcome. A
failure that is not an outcome uses the broker: a body that fails validation is answered with
`FailStatus::BadRequest`, a `DataError` with `FailStatus::Internal`, a full lane with
`FailStatus::Unavailable` (agent). Callers therefore match `BrokerError::Remote` for retries and
the enums for decisions.

Timestamps are milliseconds on the wire (010 rule `<name>_ms`) and seconds in the store (014);
`convert.rs` multiplies and divides by 1000.

### Validation (`convert.rs`)

```rust
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InvalidRequest {
    #[error("uid 0")]
    ZeroUid,
    #[error("account id 0")]
    ZeroAccount,
    #[error("data_version 0 on a save")]
    ZeroVersion,
    #[error("offline op payload of {0} bytes is over 65536")]
    PayloadTooLarge(usize),
    #[error("{count} blocks in one save, over {max}")]
    TooManyBlocks { count: usize, max: usize },
    #[error("block {0} listed twice")]
    DuplicateBlock(u32),
    #[error("nickname of {0} bytes is over 64")]
    NicknameTooLong(usize),
    #[error("{count} block ids in one delete, over {max}")]
    TooManyDeletes { count: usize, max: usize },
    #[error("park reason of {0} bytes is over 1024")]
    ReasonTooLong(usize),
    #[error("park without a replay request id")]
    ZeroReplayRequest,
    #[error("{0} gacha types in one list, not 1 to 8")]
    GachaTypes(usize),
}

pub(crate) fn player_write(req: SavePlayerReq) -> Result<PlayerWrite, InvalidRequest>;
pub(crate) fn block_writes(req: SaveBlocksReq, max: usize)
    -> Result<(Uid, Vec<BlockWrite>), InvalidRequest>;
pub(crate) fn import(req: ImportPlayerReq) -> Result<ImportRequest, InvalidRequest>;
pub(crate) fn import_blocks(req: ImportBlocksReq) -> Result<ImportBlocks, InvalidRequest>;
```

The block limit is `[dbgate] max_blocks_per_save`, 1000 (human: kept, but in the config so it is
easy to change if problems arise); `Shared` passes it in. An import page holds at most
`MAX_BLOCK_PAGE` (30) blocks, the most that fit under the broker cap; the commit's `block_ids` has
no cap, since a player may hold more blocks than one save carries. `max_blocks_per_delete` is
gone with `block.delete`, whose only caller was the import; a config that still sets it loads,
with a warning that the key is ignored.

Validation errors are answered with `BadRequest` and logged at `warn!`; they mean a caller bug,
since only trusted servers reach the broker (028 trust note).

### Lanes and per-uid ordering (`lanes.rs`)

One dbgate instance runs `lanes` worker tasks (default 16, agent). A request is hashed by its lane
key to one lane and lanes run their jobs strictly one after another, so everything one instance
does for one uid happens in arrival order, and the database sees at most `lanes` concurrent
statements from this instance. This is the official `getPacketQueueIndex`, which shards by the
packet's thread offset (the uid) onto worker queues.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LaneKey {
    Player(Uid),
    Home(Uid),
    Account(AccountId),
    Multi { kind: u32, owner: u32 },
    Unkeyed(u64),                     // admin finds, dead-letter lists of every uid
}

impl LaneKey {
    pub(crate) fn lane(self, lanes: usize) -> usize;   // stable hash, lanes > 0
}

pub(crate) enum Job {
    Uid(Request<GetPlayerUidReq, GetPlayerUidRsp>),
    LoadPlayer(Request<LoadPlayerReq, LoadPlayerRsp>),
    SavePlayer(Request<SavePlayerReq, SavePlayerRsp>),
    LoadBlocks(Request<LoadBlocksReq, LoadBlocksRsp>),
    SaveBlocks(Request<SaveBlocksReq, SaveBlocksRsp>),
    LoadHome(Request<LoadHomeReq, LoadHomeRsp>),
    SaveHome(Request<SaveHomeReq, SaveHomeRsp>),
    Append(Request<AppendOfflineOpReq, AppendOfflineOpRsp>),
    List(Request<ListOfflineOpsReq, ListOfflineOpsRsp>),
    Trim(Request<TrimOfflineOpsReq, TrimOfflineOpsRsp>),
    Park(Request<ParkOfflineOpReq, ParkOfflineOpRsp>),
    DeadList(Request<ListDeadOfflineOpsReq, ListDeadOfflineOpsRsp>),
    DeadDelete(Request<DeleteDeadOfflineOpReq, DeleteDeadOfflineOpRsp>),
    Find(Request<FindPlayerReq, FindPlayerRsp>),
    ImportBegin(Request<ImportPlayerReq, ImportPlayerRsp>),
    ImportBlocks(Request<ImportBlocksReq, ImportPlayerRsp>),
    ImportCommit(Request<ImportPlayerReq, ImportPlayerRsp>),
    MultiLoad(Request<LoadMultiBlobsReq, LoadMultiBlobsRsp>),
    MultiSave(Request<SaveMultiBlobReq, SaveMultiBlobRsp>),
    MultiDelete(Request<DeleteMultiBlobReq, DeleteMultiBlobRsp>),
}

pub(crate) struct Lanes {
    senders: Vec<mpsc::Sender<Job>>,  // capacity lane_queue each (default 256)
    supersede: Arc<SupersedeTable>,
    tasks: JoinSet<()>,
}

impl Lanes {
    pub(crate) fn start(store: Arc<Store>, config: &DbgateConfig) -> Self;
    /// Never awaits; a full lane fails the request with Unavailable.
    pub(crate) fn submit(&self, key: LaneKey, job: Job) -> Result<(), LaneFull>;
    /// Closes the queues and waits for queued jobs to finish, at most `timeout`.
    pub(crate) async fn drain(self, timeout: Duration) -> usize; // jobs abandoned
}
```

`submit` uses `try_send`, the replacement for the official push-fail handlers ("PlayerLoginReq
reject, max queue size"): a hung database turns into fast `Unavailable` replies instead of a
growing queue.

### Skipping superseded saves

The official `DataVersionMgr` records the newest queued `data_version` per uid when a save is
enqueued and skips an older one when it reaches the worker. Kept for player and home rows:

```rust
#[derive(Default)]
pub(crate) struct SupersedeTable(Mutex<HashMap<LaneKey, u32>>); // std lock, never across await

impl SupersedeTable {
    /// Called by `service.rs` before `submit`; keeps the maximum.
    pub(crate) fn queued(&self, key: LaneKey, version: u32);
    /// In the lane: true when a newer version is queued behind this one.
    pub(crate) fn is_superseded(&self, key: LaneKey, version: u32) -> bool;
    /// After a write or skip of `version`: removes the entry when it still equals `version`.
    pub(crate) fn finished(&self, key: LaneKey, version: u32);
}
```

A superseded save is answered `SUPERSEDED` without touching the database. The game treats it like
`WRITTEN` for that version, because the newer save it already sent carries the same or later
state (031). Blocks are not skipped: each block has its own version and saves are rare per block.

### Operation behaviour (`ops.rs`)

```rust
pub(crate) async fn player_uid(store: &Store, account: AccountId, first: Uid, now: UnixMillis)
    -> Result<(Uid, bool), DataError>;
pub(crate) async fn load_player(store: &Store, uid: Uid, page: u32)
    -> Result<LoadedPlayer, DataError>;
pub(crate) async fn load_blocks(store: &Store, uid: Uid, after: BlockId, page: u32)
    -> Result<BlockPage, DataError>;
pub(crate) async fn save_player(store: &Store, write: PlayerWrite, now: UnixMillis)
    -> Result<SaveResult, DataError>;
pub(crate) async fn save_blocks(store: &Store, uid: Uid, writes: Vec<BlockWrite>, now: UnixMillis)
    -> Result<Vec<(BlockId, SaveResult)>, DataError>;
pub(crate) async fn save_home(store: &Store, write: HomeWrite, now: UnixMillis)
    -> Result<SaveResult, DataError>;
pub(crate) async fn append(store: &Store, op: NewOfflineOp, now: UnixMillis)
    -> Result<AppendOutcome, DataError>;
pub(crate) async fn begin_import(store: &Store, req: &ImportRequest)
    -> Result<SaveResult, DataError>;
pub(crate) async fn import_blocks(store: &Store, page: ImportBlocks, now: UnixMillis)
    -> Result<SaveResult, ImportError>; // ImportError::{Data, BlockMoved(BlockId)}
pub(crate) async fn commit_import(store: &Store, req: ImportRequest, now: UnixMillis)
    -> Result<SaveResult, DataError>;
```

- **Uid.** `uid_for_account` (an `Option<UidRow>` carrying the ban and delete columns); when
  `None`, `allocate_uid(account, config.first_uid, now)` and
  `created = true`. Idempotent: the store returns the existing uid on a race (014). The row's
  standing decides the retcode: an active ban (`banned_until > now`) is `BLACK_UID` with the uid
  left 0 and the ban's `banned_until_ms` (`BAN_PERMANENT` as `u64::MAX`) and `ban_reason`, which
  the gate sends with its 21 (human answer 027#ban-details, `convert::uid_rsp`), a set
  `deleted_at` is `ACCOUNT_NOT_EXIST` (agent: no 7.2 retcode for a deleted player is known); the
  gate copies either into `GetPlayerTokenRsp` (027). A ready uid also answers the player row's
  `finished_res_collections` (empty before the first save) as `finish_collection_id_list`, which
  the gate copies into `GetPlayerTokenRsp` as official dbgate does with the summary the game saved
  beside the player (QST-295). A corrupt column is logged and answered as an empty list, as
  official dbgate does on a parse failure, so it never blocks a login. Register rate limits from the official handler are not in scope.
- **Bans and deletion.** `ban` writes `set_uid_ban(uid, Some(until), reason)`, `unban` clears it.
  `delete` writes `mark_player_deleted(uid, now, now + delete_grace)` (`delete_grace_secs`
  converted to milliseconds here, the only place); `reactivate` within the
  grace clears it. All four answer `UidStandingRsp`. A reactivate of a deleted player past its
  grace, purged or not, is refused with `ACCOUNT_NOT_EXIST` and no standing, as 035 expects
  (human); one of a player that is not deleted answers `SUCC` with its standing, so a retried
  reactivate is not refused (agent). An online player is kicked by the caller
  through node (035) after the write, so the next login meets the refusal. `purge.rs` runs
  `purge_due_players(now)` every hour on every instance (deletes are idempotent): in one
  transaction per uid, rolled back when a reactivate got there first (014, human), it removes the
  player's `player`, `block`, `home`, `offline_op`, `offline_op_dead` and `gacha_record` rows and
  clears only `purge_after`, keeping the `player_uid` row with `deleted_at` set as a permanent
  tombstone (014, human): the account's next login is still `ACCOUNT_NOT_EXIST`, neither
  `reactivate` nor `delete` changes it, and no account ever gets the uid again. An account purge at sdk (023) does not
  reach regions; the admin deletes the players with it (035).
- **Wish history.** `append` writes one row per item in pull order; nothing is ever trimmed, so a
  player's history is kept forever (063). `list` clamps `size` to 1..=20 and reads newest first,
  rows with `at_ms >= since_ms` only, page `page` from 0; `more` is set when exactly `size` came
  back. The six-month window is the page's default, not a storage rule.
- **Load player.** `load_player`; none is `exists = false`, version 0. `uid_created_at` fills
  `created_at_ms` either way, since the gate allocated the `player_uid` row before the first
  load (0 for a uid with no row, an admin load of an unknown uid); 031 keeps it on the loaded
  player as `PlayerCreatedAt` for 036 and 065's global mail filter. The blob is returned as
  stored and is not verified here: the game opens it and refuses the login on a bad frame (015).
  The first block page is attached so a typical login is one round trip.
- **Block pages.** `load_blocks_after(uid, after, block_page)` returns at most `block_page`
  blocks (16) with `block_id > after`, ascending. A player with hundreds of touched blocks needs
  several round trips at login, so the number of pages each login took is logged at `debug!` and
  counted (`open_shen_dbgate_login_block_pages`) to tune `block_page` from real saves. A login
  runs from its `player.load` to the `block.load` page answering `next_block_id = 0` on the same
  instance (agent). Only logins seen whole are recorded: a page whose `after_block_id` is not the
  cursor the last page answered (a page served elsewhere, or a retry), or one arriving 60 s or
  more after the `player.load`, forgets the login.
  `next_block_id` is the last id returned
  when exactly `block_page` came back, else 0. A sealed block is at most 256 KiB (015) and a
  player blob at most 896 KiB, so a full reply at the default 16 stays under 5 MiB. At the largest
  page, 30, the blobs come to 8576 KiB; with every other field at its widest and the envelope (at
  most 4098 bytes) the payload is about 8.38 MiB, over the old 8 MiB cap.
  The human kept 30 and raised the cap: 011's default is now 10 MiB, which leaves about 1.6 MiB,
  six more maximum blocks, of margin. This replaces the official `is_login_rsp_split` and
  `PlayerLoginBlockInfoNotify`, which pushed blocks in a second message.
- **Saves.** Superseded check first, then `SealedBlob::verify` on `spawn_blocking` (a 1 MB
  decompress must not stall the lane's runtime thread), then the store's conditional write.
  Store outcomes map one to one: `Written` to `WRITTEN`, `Stale { stored }` to `STALE` with
  `stored_data_version`. A blob that fails verification is `REJECTED`, logged at `error!` with uid
  and the `BlobError`, and nothing is written; this is the official `isUncompressValid` gate, and
  the game keeps the player dirty and saves again rather than storing a blob that would fail the
  next login (031). A
  block save verifies each block and reports per block; good blocks are written even when one is
  rejected, as `block_succ_save_map` does.
- **Offline ops.** `append` first checks `player_uid_exists(uid)` (`NO_SUCH_PLAYER` when not),
  then appends; with a nonzero `request_id` a duplicate returns the original `seq` with
  `DUPLICATE`, also after its op was applied and trimmed: the trim keeps each trimmed row's
  `(uid, request_id, seq)` in 014's `offline_op_trimmed_request` (0010) until the player purge,
  except a parked row's, whose request id is its replay request (agent pick, from 036's mail
  claim review: a claim resent after its grant was trimmed would otherwise grant twice). `DataError::OfflineQueueFull` becomes `QUEUE_FULL`. `list`
  clamps `limit` to 1..=100 and sets `more` when it returned exactly `limit`. Multi and the game
  both append (065's durable system mails go straight here, with a random `request_id`, so they
  do not wait on multi). `trim` validates that every `dead` seq is at most `upto_seq` and every
  reason at most 1024 bytes, then runs `trim_offline_ops(uid, upto, &dead, now)` in three
  steps in this order, each safe to rerun, so 014's rule 1 holds: one insert per dead seq
  copying its live row into `offline_op_dead` with its reason, `parked_at = now` and
  `replay_request` = the row's `request_id`, or a fresh random one when it had none, guarded by
  `(uid, seq)` like a park; then one upsert raising the uid's `offline_op_trimmed` mark to `upto`
  itself, never lowering it; then one `DELETE` of the live rows up to `upto`. A crash between them
  leaves the parked copies, the mark and the live rows, and the retried trim skips the seqs
  already parked. Before any step the store refuses an `upto_seq` above the uid's last issued seq
  with `DataError::TrimPastIssued` (014, human), answered `TrimOfflineOpsRsp { retcode: FAIL }`
  with nothing removed or parked and logged at `warn!`; no retcode in the set names an unissued
  seq, so it is the generic `FAIL` (human, open question 1).
  A dead seq with no live row is skipped. It answers the rows removed and parked. The game parks
  through `park` first and sends `dead` empty (015), so its trims park nothing.
- **Dead-letter offline ops** (015's flow). `park` validates the reason length (at most 1024
  bytes) and nonzero `replay_request`, then `park_offline_op` inserts the op as the game sent it,
  with `parked_at = now`, guarded by its `(uid, seq)` key: parking an op already parked is a
  no-op answered `SUCC`, so the game's retries are safe. The live row is removed later by the
  game's normal trim. A trim's `dead` list reaches the same table in the same shape.
  `dead.list` pages by `(uid, seq)`, one uid or all (`uid = 0`, on an unkeyed
  lane), `limit` clamped to 1..=100. `dead.delete` removes one parked row and reports whether it
  existed. Replay is not a dbgate operation: the admin re-queues the row through multi with its
  `replay_request`, which this plan's `(uid, request_id)` index makes idempotent, then deletes it.
  Parked rows do not count toward the live queue's cap.
- **Find.** By uid: `load_player`, reported without the blob (`sealed_bytes` is its length). By
  account: `uid_for_account` then the same. By nickname: `find_players_by_nickname`. Admin reads
  never decode a blob; reading inside an offline save is a game-side operation (035).
- **Multi blobs.** Straight calls to 036's store methods, one lane per `(kind, owner)` so one
  mailbox's saves stay ordered; `save` answers `stale` with the stored version as 036 defines.
  Dbgate never decodes them.
- **Import.** Three admin steps, so no message nears the broker cap (one `ImportPlayerReq` with
  every block failed `PayloadTooLarge` for a well-explored player). Every step first sends
  `R.node.player.hold { uid, hold_ms: 30000 }` (028), which succeeds only for a uid with no
  online, save-wait or pending entry and renews the hold; `ANOTHER_LOGIN` answers
  `ImportPlayerRsp { retcode: ANOTHER_LOGIN }` and the step runs nothing; node unreachable, or
  silent for `[broker] request_timeout_ms` capped at `[dbgate] max_node_hold_ms` (1000, human; the
  hold waits on the player's lane), is `FailStatus::Unavailable`. Every step then reads the row;
  `stored data_version != expected_data_version` is `STALE` and the step writes nothing. No step
  keeps state in dbgate, so any instance serves any step; the uid and expected version tie them
  together.
  - `player.import.blocks` with `check_only` verifies every blob of the page (one failing is
    `REJECTED`) and writes nothing. The admin sends every page this way before the begin, so a
    bad blob anywhere in the export is refused before any block is written.
  - `player.import.begin` carries every exported id in `block_ids` (no id 0, no id twice, else
    `BadRequest`), verifies the record blob (`REJECTED` on failure) and writes nothing.
  - `player.import.blocks` verifies every blob of the page first (one failing is `REJECTED` and
    none of the page is written), reads the stored `(block_id, data_version)` pairs without blobs
    and writes each block at its stored version + 1 (1 when new). A block the store then refuses
    as stale was written by someone else under the import; the step fails with
    `FailStatus::Internal` and `block <id> moved during import, rerun`, never `STALE`, since the
    row version still matches.
  - `player.import.commit` verifies the record blob, deletes the stored blocks `block_ids` does not
    name, and writes the row last at `expected + 1`, keeping the row's `finished_res_collections`
    (a corrupt one is dropped, as at the uid lookup). Its `WRITTEN` reply carries
    `stored_data_version = expected + 1`; a written begin or page carries `expected`.
  There is no store transaction (the MongoDB backend runs standalone): the row is written last, so
  a run cut short after the first written page (a timeout, a moved block, dbgate or node going
  away) leaves the row at `expected` over some imported blocks, and rerunning the same import
  finishes it, since every check that depends on the export alone ran before the first write.
  Page ids follow `block.save`'s rules (no id 0, no id twice).
  Two imports of one uid at the same time are not supported: the steps carry no import identity,
  so their pages can interleave and the first commit wins over a mix of both exports. The import
  is operator-only; run one import per player at a time (`docs/release/KNOWN_ISSUES.md`).

```rust
pub(crate) struct LoadedPlayer {
    pub record: Option<PlayerRecord>, pub blocks: BlockPage, pub created_at: Option<UnixMillis>,
}
pub(crate) struct BlockPage { pub blocks: Vec<BlockRecord>, pub next: Option<BlockId> }
pub(crate) struct NewOfflineOp { pub uid: Uid, pub request_id: Option<OfflineOpRequestId>,
    pub kind: u32, pub payload: Vec<u8> }
pub(crate) enum AppendOutcome {
    Appended(OfflineOpSeq), Duplicate(OfflineOpSeq), QueueFull, NoSuchPlayer,
}
```

### Store additions (in `crates/open-shen-data`, following 014's rules)

```rust
/// Random per logical op, chosen by the sender and reused on its retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OfflineOpRequestId(NonZeroU64);

impl Store {
    pub async fn load_blocks_after(&self, uid: Uid, after: BlockId, limit: u32)
        -> Result<Vec<BlockRecord>, DataError>;
    pub async fn player_uid_exists(&self, uid: Uid) -> Result<bool, DataError>;
    /// `player_uid.created_at`; `None` when the uid has no row.
    pub async fn uid_created_at(&self, uid: Uid) -> Result<Option<UnixMillis>, DataError>;
    /// The player row's `finished_res_collections`; empty when the uid has no row.
    pub async fn player_finished_res_collections(&self, uid: Uid)
        -> Result<Vec<u32>, DataError>;
    /// Replaces 014's signature; a duplicate request id returns its old seq and `false`.
    pub async fn append_offline_op(&self, uid: Uid, request_id: Option<OfflineOpRequestId>,
        kind: u32, payload: &[u8], now: UnixMillis) -> Result<(OfflineOpSeq, bool), DataError>;
}
```

```rust
impl Store {
    pub async fn delete_blocks(&self, uid: Uid, ids: &[BlockId]) -> Result<u64, DataError>;
    /// Every block's id and version without its blob, ascending; the import's version map.
    pub async fn block_versions(&self, uid: Uid)
        -> Result<Vec<(BlockId, DataVersion)>, DataError>;
    /// Parks each `dead` seq's live row with its reason, then deletes up to `upto`; returns
    /// (removed, parked), or `TrimPastIssued` for an `upto` above the last issued seq.
    pub async fn trim_offline_ops(&self, uid: Uid, upto: OfflineOpSeq,
        dead: &[(OfflineOpSeq, &str)], now: UnixMillis) -> Result<(u64, u64), DataError>;
    /// A second park of the same `(uid, seq)` changes nothing.
    pub async fn park_offline_op(&self, op: &DeadOfflineOpRow) -> Result<(), DataError>;
    pub async fn dead_offline_ops(&self, uid: Option<Uid>, after: (Uid, OfflineOpSeq),
        limit: u32) -> Result<Vec<DeadOfflineOpRow>, DataError>;
    /// `false` when no such parked op exists.
    pub async fn delete_dead_offline_op(&self, uid: Uid, seq: OfflineOpSeq)
        -> Result<bool, DataError>;
}
```

The `offline_op_dead` table is 014's, created by 015's migration `0006_offline_op_dead`.

Migration `0011_player_finished_res_collections.sql` per backend: `ALTER TABLE player ADD COLUMN
finished_res_collections` as a nullable `BLOB` (`BYTEA` on Postgres), each id 4 little-endian
bytes; NULL (a row no save has written it to yet) reads as no ids, a length off a multiple of 4 is
`Corrupt`. `PlayerWrite` carries it as `finished_res_collections: Vec<u32>`,
`SavePlayerReq.finish_collection_id_list` fills it and every save overwrites it; an import
(`ImportPlayerReq` has no such field) writes back the stored list. Only
`player_finished_res_collections` reads it: `load_player` and `PlayerRecord` leave it out, so a
corrupt column never fails a load. MongoDB keeps it as an array
of integers on the player document, a missing field reading as none, and `SCHEMA_VERSION` is 11.

Migration `0004_offline_op_request.sql` per backend (the number 014's ledger assigns this plan):
`ALTER TABLE offline_op ADD COLUMN request_id INTEGER NOT NULL DEFAULT 0` and
`CREATE UNIQUE INDEX offline_op_request ON offline_op (uid, request_id) WHERE request_id <> 0`, a
partial index both SQLite and Postgres support. Insert, and on a unique violation of that index
select the existing `seq` (014 rule 1: an insert guarded by a unique key). Rows without a request
id store 0 and are never deduplicated.

### Idempotency

| Operation | Retried with the same body | Why it is safe |
|---|---|---|
| uid | same uid | `allocate_uid` returns the existing row |
| loads, find, multi load | same data | reads |
| player, home, block save | `WRITTEN` again | an equal `data_version` with equal bytes is the same write; other bytes are `STALE` (014) |
| append with a request id | `DUPLICATE`, original seq, also once trimmed | unique `(uid, request_id)`, kept past a trim |
| append without one | a second row | nothing; 036 decides whether to send an id |
| trim | removes and parks 0 the second time | delete by range; dead rows guarded by `(uid, seq)` |
| reactivate | `SUCC` with the standing again | a player no longer deleted is not refused |
| import begin, block page | `WRITTEN` again, each page block one version higher | version map read per page; the hold is only extended |
| import check-only page | `WRITTEN` again, nothing written | verification only |
| park | `SUCC` again, nothing changes | insert guarded by `(uid, seq)` |
| multi save | `WRITTEN` again | an equal `data_version` with equal bytes is the same write; other bytes are `STALE` |
| multi delete | `SUCC` again, nothing deleted | delete by key and stored version |
| dead delete | `deleted = false` the second time | delete by key |
| import commit | `STALE` the second time | `expected_data_version` no longer matches |

A caller that timed out does not know whether its request ran; it resends the same body. That is
why the game reuses the `data_version` of a save it retries and multi reuses the `request_id`.

### Several dbgate instances

Any number of instances serve one region's queue group. They share nothing but the database.

- Ordering across instances is not provided. Two saves of one aggregate on two instances can land
  in either order; the version condition makes the older one `STALE`, never a regression, and of
  two different saves at one version the first to land stays (014). The game keeps one save in
  flight per aggregate (031), so `STALE` at or above the version it sent means another writer.
- Supersede tables are per instance; a missed skip only costs one extra write.
- Uid allocation and offline op sequences survive concurrent instances through the store's
  unique-key retries (014).
- SQLite with several dbgates on one file works through WAL and `busy_timeout`, but the intended
  multi-instance setup is Postgres (agent).

### Lifecycle (`lib.rs`, `service.rs`)

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DbgateConfig {
    pub database: DatabaseConfig,     // [dbgate.database], 014
    pub first_uid: u32,               // 100000000 (accepted recommendation)
    pub lanes: usize,                 // 16
    pub lane_queue: usize,            // 256
    pub block_page: u32,              // 16
    pub drain_timeout_ms: u64,        // 10000
    pub delete_grace_secs: u64,       // 604800, 7 days, as sdk's (023)
    pub max_blocks_per_save: usize,   // 1000 (human)
    pub max_node_hold_ms: u64,        // 1000 (human), the import's node hold cap
    #[serde(skip)]
    pub heartbeat_interval: Duration, // [broker] heartbeat_interval_ms, 0 refused, as sdk's
    #[serde(skip)]
    pub node_hold_timeout: Duration,  // [broker] request_timeout_ms, at most max_node_hold_ms
}

pub fn load_config(doc: &ConfigDoc) -> Result<DbgateConfig, ConfigError>;

pub async fn run(config: DbgateConfig, broker: Broker, shutdown: CancellationToken)
    -> Result<(), DbgateError>;

#[derive(Debug, thiserror::Error)]
pub enum DbgateError {
    #[error("database: {0}")]
    Data(#[from] DataError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("another dbgate registered with this id")]
    Superseded,
}
```

`run`:

1. `load_config` has already validated (`max_connections`, when set, above 0, `lanes > 0` and at
   most a set `max_connections`,
   `block_page` in 1..=30 (human: 30 stays; 011 raised the broker's one payload cap, every
   route's, to 10 MiB), `first_uid > 0`,
   `delete_grace_secs > 0`, `max_blocks_per_save` and `max_node_hold_ms` above 0; `ConfigError::Invalid`).
2. `Store::connect` (migrates; an unknown newer migration stops the process, 014).
3. Start `Lanes` and the purge task, then `serve` every subject above with the dbgate queue group,
   then start `Presence` (028). Serving before registering means nothing is routed here before it
   can answer. `PresenceEvent::Superseded` shuts dbgate down like sdk: `run` drains and returns
   `DbgateError::Superseded`.
4. Loop on `tokio::select!` over every `Service::next`, each turned into `(LaneKey, Job)` and
   submitted; save requests call `SupersedeTable::queued` first.
5. On shutdown: stop presence, drop every `Service` (unsubscribe, so new requests go to other
   instances or fail with `NoResponders`), `Lanes::drain(drain_timeout)`, `Store::close`. A job
   abandoned at the deadline is logged at `error!` with its subject and uid; its caller times out
   and retries elsewhere.

Metrics, through the `metrics` facade and the bootstrap's `/metrics` (022), named under 022's
rules and with no unbounded label (no uid, account or block id):
`open_shen_dbgate_jobs_total{operation, outcome}`, `open_shen_dbgate_saves_total{aggregate,
result}` (`SaveResult` per player, home, block and multi blob), `open_shen_dbgate_lane_full_total`,
`open_shen_dbgate_job_seconds{operation}` (histogram), `open_shen_dbgate_login_block_pages`
(histogram), `open_shen_dbgate_offline_ops_parked_total{via}` (`park` or `trim`).

Spans: each job runs in the request's `rpc{trace, uid}` span (011). `info!` on start (backend,
lanes), `debug!` per save outcome, `warn!` on `STALE` (both versions) and on a full lane, `error!`
on `REJECTED`.

## Persistence

Owns no schema of its own; it is the only writer of 014's `player_uid`, `player`, `block`,
`home`, `offline_op`, `offline_op_dead`, `multi_blob` and `gacha_record` tables in a region. Adds
migration `0004_offline_op_request` to `open-shen-data` (`offline_op_dead` comes with 015's
`0006_offline_op_dead`). Ban and
delete state lives in 014's `player_uid` columns. Wish history rows are never deleted except by
the player purge.

## Events and intents

None. Dbgate is a server binary, not a logic crate.

## Packets

None. Dbgate never sees a client packet.

## Data

None. No resource pack table is read.

## Tests

Unit tests:

- `convert.rs`: `a_save_with_data_version_zero_is_invalid`,
  `an_offline_op_payload_over_64_kib_is_invalid`,
  `a_block_listed_twice_in_one_save_is_invalid`, `wire_milliseconds_become_store_seconds`,
  `a_delete_over_the_id_limit_is_invalid`, `a_save_over_the_block_limit_is_invalid`,
  `a_dead_seq_above_upto_is_invalid`,
  `a_dead_reason_over_1024_bytes_is_invalid`,
  `a_uid_ban_answers_black_uid_with_its_end_and_reason`,
  `a_multi_blob_kind_over_u16_is_invalid`, `a_multi_save_without_a_blob_is_invalid`,
  `a_multi_save_with_data_version_zero_is_invalid`,
  `a_multi_blob_round_trips_between_the_wire_and_the_row`.
- `service.rs`, in-process broker on an in-memory SQLite `Store`:
  `multi_blob_saves_for_one_owner_run_in_order` (the owner's lane held until all are queued),
  `a_saved_multi_blob_loads_back_by_owner_and_by_key`,
  `a_multi_blob_save_below_the_stored_version_is_stale_and_names_it`,
  `deleting_a_multi_blob_twice_reports_false_the_second_time`.
- `lanes.rs`: `the_same_uid_always_maps_to_the_same_lane`,
  `jobs_for_one_uid_run_in_submit_order` (paused time, a slow first job),
  `a_full_lane_refuses_without_awaiting`, `drain_finishes_queued_jobs_before_returning`.
- `lanes.rs` supersede: `an_older_queued_save_is_superseded_by_a_newer_one`,
  `the_newest_save_is_never_superseded`, `finishing_an_old_version_keeps_the_newer_entry`.
- `paging.rs`: `a_full_page_points_at_its_last_block`, `a_short_page_ends_the_paging`,
  `a_page_of_the_largest_block_page_fits_under_the_broker_cap` (`MAX_BLOCK_PAGE`, 30).
- `paging.rs` login pages: `a_login_whose_first_page_is_short_takes_one_page`,
  `a_login_counts_each_block_page_until_the_short_one`,
  `a_new_login_restarts_the_count_of_an_unfinished_one`,
  `a_login_with_a_page_served_elsewhere_is_forgotten`, `a_repeated_page_forgets_the_login`,
  `a_login_left_unfinished_is_forgotten_once_another_starts_later`,
  `a_page_after_the_forget_age_is_not_counted`.

Integration tests in `tests/ops.rs`, on an in-memory SQLite `Store`:

- `the_first_uid_request_creates_and_the_second_returns_the_same_uid`
- `loading_an_unknown_uid_reports_a_new_player`
- `a_new_player_load_carries_the_uid_creation_time`
- `a_saved_player_loads_back_with_its_version_and_first_block_page`
- `block_pages_walk_every_block_once_in_ascending_order`
- `a_save_below_the_stored_version_is_stale_and_names_the_stored_version`
- `a_retried_save_with_the_same_version_is_written_again`
- `a_corrupt_blob_is_rejected_and_the_row_is_unchanged`
- `one_rejected_block_does_not_stop_the_other_blocks`
- `a_retried_append_returns_the_original_seq_as_duplicate`
- `list_returns_ops_after_the_cursor_and_reports_more`
- `an_append_for_a_uid_without_a_player_row_is_no_such_player`
- `two_appends_without_a_request_id_both_queue`
- `find_by_nickname_never_returns_blobs`
- `import_with_a_wrong_expected_version_writes_nothing`
- `an_import_keeps_the_stored_finished_res_collections`
- `a_refused_import_step_writes_nothing`
- `an_import_begin_writes_nothing_and_lets_a_current_version_go_on`
- `a_staged_import_writes_pages_one_version_up_then_drops_old_blocks_and_writes_the_row`
- `a_check_only_page_verifies_every_blob_and_writes_nothing`
- `a_rerun_after_a_partial_import_finishes_it`
- `an_import_page_holds_its_blocks_to_the_save_rules_and_the_page_cap` and
  `an_import_commit_keeps_more_blocks_than_one_save_may_carry` (`convert.rs`)
- `a_corrupt_finished_res_collections_column_answers_none_and_still_imports` (SQLite on a
  temporary file)
- `a_banned_uid_is_answered_black_uid`
- `an_expired_ban_no_longer_refuses`
- `a_deleted_player_is_answered_account_not_exist_until_reactivated`
- `a_reactivate_once_the_grace_has_ended_is_refused_and_leaves_the_player_deleted`
- `a_reactivate_that_loses_to_the_purge_is_refused` (a trigger stands in for a purge committing
  between the grace check and the update; SQLite on a temporary file)
- `reactivating_a_player_that_is_not_deleted_answers_its_standing`
- `a_deleted_player_is_purged_after_the_grace_and_keeps_its_uid`
- `gacha_records_list_newest_first_in_pages`
- `gacha_records_are_kept_and_listed_from_since`
- `deleting_blocks_removes_only_the_listed_ones`
- `a_parked_op_lists_as_dead_with_its_reason`
- `parking_the_same_op_twice_changes_nothing`
- `dead_ops_of_every_uid_page_in_uid_and_seq_order`
- `deleting_a_dead_op_twice_reports_false_the_second_time`
- `the_purge_removes_dead_offline_ops`
- `a_trim_moves_its_dead_seqs_to_the_dead_letter_list_and_deletes_the_rest`
- `a_retried_trim_with_dead_seqs_parks_nothing_twice`
- `a_moved_row_without_a_request_id_gets_a_replay_request`
- `the_game_can_append_with_a_request_id`
- `gacha_list_reads_the_page_at_offset_page_times_size`
- `gacha_types_must_number_one_to_eight` (`convert.rs`)

Service tests in `tests/service.rs`, in-process broker, paused time:

- `an_undecodable_request_is_answered_with_bad_request`
- `two_dbgate_instances_split_requests_and_never_regress_a_save`
- `shutdown_unsubscribes_before_draining`
- `an_import_page_writes_its_blocks_only_once_node_grants_the_hold` (stub node)
- `a_written_import_commit_reports_the_new_data_version` (stub node)
- `an_import_commit_without_a_node_is_unavailable_and_deletes_nothing`
- `an_import_step_gives_up_on_a_slow_node_before_the_caller_times_out` (stub node)
- `dbgate_lists_itself_with_node_after_serving_and_leaves_on_shutdown` (stub node)
- `a_superseded_dbgate_shuts_down` (stub node)
- `a_trim_past_the_last_issued_seq_is_answered_fail`

In-game checks live in `docs/CATALOGUE.md` (14.9 node and 14.10 dbgate) under the feature
each proves:

- `ops.rs`: PLT-111 (uid allocation), PLT-112 (block saves), PLT-116 (dead letters), PLT-117
  (uid bans), PLT-118 (delete and reactivate), PLT-119 (import).
- `service.rs`: PLT-114 (two instances, one killed), and PLT-100 for node's dbgate metric.

## References

- hk4e-sources (paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  - `dbgate/src/service/login_handler.cpp`: `onGetPlayerTokenReq` (uid by account, insert on
    first token), `onPlayerLoginReq` (row plus `selectAllBlockData`, `is_login_rsp_split`),
    `onPushSavePlayerDataReq` and `onSavePlayerDataReq` (newest-queued skip, "skip save req ...
    because cur_data_version in queue is", `isUncompressValid`, retcode 0 on a skip),
    `onSaveBlockDataReq`, `onGetHomeDataReq`, `onSaveHomeDataReq`, the `onPushFail*` rejects.
  - `dbgate/src/service/data_version_mgr.cpp` (`updateDataVersion`, `findDataVersion`,
    `delDataVersion`).
  - `dbgate/src/service/dbgate_service.cpp` (`getPacketQueueIndex`: token requests on their own
    threads, everything else by thread offset).
  - `hk4e_common/src/mysql_op_player_data.cpp` (`insertOrUpdatePlayerData`,
    `selectAllBlockData`), `hk4e_common/src/mysql_op_home_data.cpp`.
  - `hk4e_proto/src/server_only/cmd_player.server.pb.cc` (`SavePlayerDataReq`, `PlayerLoginRsp`
    with `block_info_map`, `PlayerLoginBlockInfoNotify`), `cmd_home.server.pb.cc`.
- Starlight: `Source/Starlight.DbGate/Services/PlayerService.cs` (a fetch served on a broker
  subject), `Source/Starlight.DbGate/DbGateConfig.cs` (provider enum).
- Grasscutter: `src/main/java/emu/grasscutter/database/DatabaseHelper.java` (direct database
  access from the game process, the shape replaced here).

## Tasks

- [x] Create `src/open-shen-dbgate` lib layout (`lib.rs`, `config.rs`) next to the existing
  `main.rs`, and `src/open-shen-dbgate/INDEX.md` from the agent-index template.
- [x] `dbgate.proto` per `010_INTERNAL_MESSAGES` and its entries in 010's lock file; add the
  `dbgate` catalogue constants and the new rows to 011's catalogue table in the same change.
- [x] `open-shen-data`: tests for `load_blocks_after`, `uid_created_at`, the idempotent append,
  `delete_blocks`, the dead-letter methods, the moving `trim_offline_ops` and `gacha_records` with
  `since`, then migration `0004_offline_op_request` for both backends and the store methods (with
  015's `0006_offline_op_dead`).
- [x] `convert.rs`: validation tests with `todo!()` bodies, watch them fail, implement. Built:
  `src/open-shen-dbgate/src/convert.rs`.
- [x] `lanes.rs`: ordering, full-lane and supersede tests on paused time, then `Lanes` and
  `SupersedeTable`.
- [x] `paging.rs`: tests, then the cursor rules.
- [x] `ops.rs`: the integration suite red, then each operation until green. Built:
  `src/open-shen-dbgate/src/ops.rs`, `tests/ops.rs`.
- [x] `purge.rs`: purge tests on paused time, then the task. Built:
  `src/open-shen-dbgate/src/purge.rs` (on real time, see 11-16).
- [x] `service.rs` and `run`: service tests on the in-process broker, then the serve loop,
  presence, drain and the metrics.
- [x] `R.dbgate.multi.{load,save,delete}` over 036's store methods: convert and service tests
  first, then the handlers on one `LaneKey::Multi` lane per `(kind, owner)`.
- [x] `load_config` and the three-line `main.rs` (022).
- [x] Record the in-game checks in `src/open-shen-dbgate/INDEX.md`; run the full gate.
- [x] `paging.rs`: the cap test builds a full page of `MAX_BLOCK_PAGE` (30) blocks instead of
  16, so it pins the 10 MiB default from this side too. Dbgate passes nothing new: the default
  `max_payload_bytes` carries the raise.
- [x] Human answers: a refused reactivate answers `ACCOUNT_NOT_EXIST`; a trim past the last
  issued seq is refused (its `FAIL` retcode kept by the human, open question 1); `block_page`
  keeps 30 and 011 raises the broker's payload cap to 10 MiB.

## Open questions

1. No retcode in the set means "a seq that was never issued", so a trim refused with
   `TrimPastIssued` answers the generic `FAIL`. Keep `FAIL`, answer it with
   `FailStatus::BadRequest` like other refused bodies, or add a retcode? Built as `FAIL`.
   Answered (human, 11-28-2026): "Keep FAIL (recommended)".
2. `tests/ops.rs` drives `ops` from outside the crate, so `lib.rs` declares `pub mod ops` while
   this plan declares every operation `pub(crate)`. Keep `ops` public for the suite, or move the
   suite into the crate as unit tests and make `ops` `pub(crate)`? Built public.
   Answered (human, 11-28-2026): "Keep public (recommended)". `ops` and its operations stay
   `pub` for `tests/ops.rs`, as built.
3. `load_config` refuses `lanes = 0` but sets no ceiling, and each lane is a worker task that may
   hold a database connection. Cap `lanes` (at what), tie it to `max_connections`, or leave it
   unbounded? Built unbounded.
   Answered (human, 11-26-2026): tie `lanes` to `max_connections`. Built: `load_config` refuses
   `lanes` above a set `[dbgate.database] max_connections`, and a `max_connections` of 0 under
   its own key (PLT-114).

## Progress

- [11-16-2026] (14:18:31) M1 slice built without the parts that wait on other plans: the multi
  blob operations (036's messages and store methods), block delete (028's `R.node.player.hold`),
  presence registration (028) and `open_shen_dbgate_login_block_pages`; no value was given for
  `MAX_BLOCKS_PER_SAVE`, so that check is not built. Service and purge tests run on real time,
  since paused time fires sqlx's acquire timeout while SQLite works on its own thread.
- [11-16-2026] (14:39:52) Review fixes: `verify` now refuses a blob over its sealed limit, block
  id 0 and an import expecting `u32::MAX` are `BadRequest`, reactivation past `purge_after` leaves
  the player deleted, a panicking job no longer closes its lane, save outcomes and failed replies
  are logged, and the two-instance test proves both instances serve. Open for a human:
  `block_page = 30` puts a full `LoadPlayerRsp` over the 8 MiB cap (28 is the largest that fits);
  029 answers a refused reactivation `SUCC` with the delete columns while 035 expects
  `ACCOUNT_NOT_EXIST`; `tests/ops.rs` needs `ops` public although this plan declares it
  `pub(crate)`; no ceiling is given for `lanes`.
- [11-16-2026] (15:24:33) Cross-branch critique fixes: every subject now refuses, with
  `BadRequest`, a sender kind its row in the operations table does not name, as node and dispatch
  already do; `main` is merged in, so the branch carries the purge order by `purge_after` and the
  trim mark raised to `upto`, and its own store tests use the request id append.
- [11-17-2026] (20:15:37) Human answer on `block_page`: keep 30 and raise the message cap. The
  transport default `max_payload_bytes` is now 10 MiB, pinned by
  `the_default_payload_cap_fits_a_full_player_load_at_the_largest_block_page` in the transport
  crate; the matching change to this crate's cap test is the open `paging.rs` task.
- [11-17-2026] (20:15:49) Human answers applied. A refused reactivate (past the grace, or purged)
  answers `ACCOUNT_NOT_EXIST` as 035 expects, where it answered `SUCC` with the delete columns. A
  trim whose `upto_seq` passes the uid's last issued seq is refused by the store
  (`TrimPastIssued`, 014) and answered `FAIL`, the generic code, since no retcode names it (open
  question 1). The purge runs each uid in one transaction (014). `block_page` keeps 30; another
  job raises the transport payload limit for the load route. The changed tests were seen failing
  first. No new in-game checks.
- [11-17-2026] (21:02:58) Review fixes. A reactivate whose update misses re-reads the row and is
  refused when the player is still deleted, so one that loses to a purge no longer answers `SUCC`
  with the delete columns; the test was seen failing first. The trim service test gives up after
  10 s instead of retrying forever. The checklist marks the trim's `FAIL` as the agent's choice,
  and the 14:39:52 questions on `ops` visibility and the `lanes` ceiling are open questions 2
  and 3. No new in-game checks.
- [11-17-2026] (22:02:06) Post-merge cleanup: the transport fit test named at
  20:15:37 is gone (011 dropped its `open-shen-data` dev-dependency); `paging.rs`'s
  `a_page_of_the_largest_block_page_fits_under_the_broker_cap` now pins a full page of
  `MAX_BLOCK_PAGE` (30) blocks under the 10 MiB default, and fails against the old 8 MiB. The
  "load route" wording now says the raise is the broker's one cap for every route. No new
  in-game checks.
- [11-18-2026] (18:17:57) From human answer 027#ban-details: `GetPlayerUidRsp` gains
  `banned_until_ms` (`u64::MAX` permanent) and `ban_reason` with `BLACK_UID`;
  `UidOutcome::Banned` carries the row's end and reason, and `convert::uid_rsp` builds the reply.
  Built on `feat/gate-ban-details`. Test: `a_uid_ban_answers_black_uid_with_its_end_and_reason`,
  and `a_banned_uid_is_answered_black_uid` checks the outcome's end and reason. The region ban
  in-game check now expects the end date and reason on the prompt, unticked.
- [11-18-2026] (19:37:54) M1 audit gaps built. `run` starts `Presence` (028) once every subject
  is subscribed (`service::subscribe` returns a `Serving`, `Serving::drain` ends it), stops it
  before unsubscribing, and ends with `DbgateError::Superseded` when a newer dbgate takes the id;
  the heartbeat period is `[broker] heartbeat_interval_ms`. `R.dbgate.block.delete` (admin) asks
  node's `player.hold` for 30 s first, answers node's refusal retcode with nothing deleted and
  `FailStatus::Unavailable` when node is unreachable. `InvalidRequest::TooManyDeletes` and
  `TooManyBlocks` guard deletes and block saves; `MAX_BLOCKS_PER_SAVE = 1000`, the same as
  `MAX_BLOCKS_PER_DELETE`, is an agent pick banked for the human.
  `open_shen_dbgate_login_block_pages` is recorded and logged at `debug!` per instance; admin
  exports page the same way and count too. `R.dbgate.multi.*` is still not served (036).
  Tests seen failing first: the convert, login page and service tests listed above. New in-game
  check, unticked: node's server list shows the dbgate.
- [11-18-2026] (19:58:52) Review fixes: the block delete's node hold gives up after 1 s
  (`FailStatus::Unavailable`) so a slow node cannot stall the player's lane for the broker's
  5 s; the login page count forgets a login whose next page skips or repeats the cursor or comes
  60 s after its `player.load`; the dbgate presence in-game check reads node's
  `open_shen_node_servers` gauge, since the admin CLI is M6. Tests seen failing first:
  `block_delete_gives_up_on_a_slow_node_before_the_caller_times_out` and the login page tests.
- [11-18-2026] (20:05:39) Second review fixes: the block delete's node hold waits
  `[broker] request_timeout_ms` capped at 1 s (`node_hold_timeout`), never longer than the
  region's own timeout; the unfinished login test now checks the prune itself. Tests seen failing
  first: `the_node_hold_timeout_is_the_broker_request_timeout_up_to_a_second` and
  `a_login_left_unfinished_is_forgotten_once_another_starts_later` (without the prune).
- [11-18-2026] (22:38:19) Human answers on the dbgate limits: `MAX_BLOCKS_PER_SAVE` and
  `MAX_BLOCKS_PER_DELETE` stay 1000 and the block delete's node hold cap stays 1 s, but all
  three move into `[dbgate]` as `max_blocks_per_save`, `max_blocks_per_delete` and
  `max_node_hold_ms` (each refused at 0; the hold is still never longer than
  `[broker] request_timeout_ms`), listed in the example config. `TooManyBlocks` and
  `TooManyDeletes` carry the limit they broke. Tests seen failing first:
  `an_empty_section_loads_the_defaults`, `zero_block_limits_or_node_hold_fail_to_load`,
  `a_configured_node_hold_caps_the_broker_request_timeout` and the two convert limit tests, which
  now read the config default and a lowered limit. No new in-game checks.
- [11-18-2026] (22:45:35) Review fixes: the block delete text names `max_node_hold_ms` as its
  hold cap, and plan 035's import sends deletes of at most `max_blocks_per_delete` ids. Docs
  only, no new tests or in-game checks.
- [11-19-2026] (15:00:42) `R.dbgate.multi.{load,save,delete}` served (caller multi), each a
  straight call to 036's `load_multi_blobs`, `save_multi_blob` and `delete_multi_blob` on one
  `LaneKey::Multi { kind, owner }` lane. Agent picks: a `kind` over `u16` is
  `InvalidRequest::BlobKindTooLarge`, a save without its `MultiBlob` is `NoMultiBlob`, and a save
  at `data_version` 0 is `ZeroVersion` like the other saves, all `BadRequest`; no supersede skip,
  as for blocks; multi saves count under `open_shen_dbgate_saves_total{aggregate="multi"}`.
  `multi_blob_saves_for_one_owner_run_in_order` moved from `tests/ops.rs` to `service.rs`'s unit
  tests, since the order comes from the lanes, which `ops` never sees. Every new test was seen
  failing on `todo!()` first, and the ordering test also against an unkeyed lane.
  `an_undecodable_request_is_answered_with_bad_request` now waits for `player.find` itself
  rather than `player.uid`, which it raced. No new in-game checks: no client-visible behaviour
  uses these blobs until multi's mail slice.
- [11-20-2026] (01:03:16) Answer batch (human, 2026-11-19, from 065 and 036): `R.dbgate.player.exists`
  (`UidReq` to `PlayerExistsRsp { retcode, exists }`, multi only, unkeyed) reads
  `player_uid_exists`, the row official muip's `isUidExist` (`selectPlayerUidByUid`) reads, so
  multi's plain mail send to a player allocated a uid but never saved succeeds as official.
  `player.find` drops multi from its callers, since multi no longer calls it. The service test
  was seen failing on `todo!()` first. No in-game check here (036 holds the mail one).
- [11-22-2026] (11:03:25) Task boxes synced with main: `convert.rs`, `ops.rs` and `purge.rs` ticked,
  each built under `src/open-shen-dbgate/`. Docs only.
- [11-22-2026] (22:44:30) `ListGachaRecordsReq` lists several gacha types together
  (`gacha_types`, field 6; field 2 reserved), checked as 1 to 8 by `convert::gacha_types`, so
  063's history lists both character event banners while each record keeps its own type. Written
  without a compile; the gate has not run.
- [11-26-2026] (21:58:30) On `fix/dbgate-black-uid-reply-uid`: a uid ban's `GetPlayerUidRsp` now
  carries the banned row's uid with `BLACK_UID` (`UidOutcome::Banned.uid`), as official
  `checkBlackUidList` stamps 21 over a reply whose uid is already set; the 7.2 prompt showed
  `UID: 0`. This replaces "with the uid left 0" in the Uid design above. Tests
  `a_uid_ban_answers_black_uid_with_its_uid_end_and_reason` (renamed from
  `a_uid_ban_answers_black_uid_with_its_end_and_reason`) and `a_banned_uid_is_answered_black_uid`
  expect the uid; both failed on a `todo!()` first. In-game under PLT-117, not run.
- [11-28-2026] (09:18:02) Coverage sweep of the 9 open items against main
  (`docs/plan-sweep-015-045-040-029-005-051-036`). No GAP, so no code changed.
  - STALE, the 9 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-100, PLT-111, PLT-112, PLT-114 and PLT-116 to PLT-119, where their state lives
    (PLT-111's new uid and PLT-112's three chests are ticked there; none was run in this task).
    The list now names the catalogue features per file.
- [12-01-2026] (06:34:18) Open question 3 built on `feat/dbgate-lanes-max-connections`:
  `load_config` refuses, as `ConfigError::Invalid` on `lanes`, a `lanes` above a set
  `[dbgate.database] max_connections`, naming both values; refused rather than clamped, like every
  other `[dbgate]` value `validate` checks. An unset `max_connections` is not checked, since the
  default 16 lanes are above SQLite's default pool of 4 and every SQLite config without `lanes`
  would stop loading. Test `lanes_above_the_pool_max_connections_fail_to_load_naming_both` failed
  on a `todo!()` first. No in-game check: config loading only.
- [12-01-2026] (11:18:12) Review fixes on `feat/dbgate-lanes-max-connections`: `load_config`
  refuses `max_connections = 0` as `ConfigError::Invalid` on `[dbgate.database]`
  `max_connections`, before the `lanes` check, which had named `lanes` for it. The `lanes` test
  now loads a file SQLite URL, since an in-memory one always gets a pool of 1. Test
  `a_zero_max_connections_fails_to_load_under_its_own_key` failed first, on the `lanes` key.
- [12-02-2026] (21:30:00) On `feat/dbgate-finished-res-collections` (QST-295):
  `GetPlayerUidRsp` gains `finish_collection_id_list`, official's finished quest resource
  collections saved beside the player and copied into `GetPlayerTokenRsp`. The gate copies it.
  Not built: the player row column, the game writing it on save and dbgate filling it at the uid
  lookup, so it goes out empty.
- [12-02-2026] (22:40:00) On `feat/dbgate-finished-res-collection-column` (QST-295): the player
  row's `finished_res_collections` column (migration 0011 on SQLite, Postgres and MySQL, an array
  field on MongoDB, `SCHEMA_VERSION` 11), `SavePlayerReq.finish_collection_id_list` writing it on
  every save, and the uid lookup answering it in `GetPlayerUidRsp.finish_collection_id_list`. The
  game fills the save from player-quest's `finished_res_collections`. Tests: data
  `the_player_row_keeps_the_finished_res_collections_of_its_last_save` (SQLite run here; Postgres,
  MySQL and MongoDB need their test urls), dbgate
  `the_uid_lookup_carries_the_finished_res_collections_of_the_last_save` and
  `a_save_carries_its_finished_res_collections_onto_the_row`.
- [12-02-2026] (23:20:00) Review fixes on the same branch: `load_player` and `PlayerRecord` no
  longer read `finished_res_collections`, the uid lookup and the import answer a corrupt column as
  an empty list with a warning instead of failing, and the import keeps the stored list. Tests:
  dbgate `an_import_keeps_the_stored_finished_res_collections` and
  `a_corrupt_finished_res_collections_column_answers_none_and_still_imports`.
- [12-05-2026] (15:59:02) `fix/dbgate-player-import-blocks` (PLT-210, in-game fail D-33): `player.import` took only
  the row and the admin wrote blocks through `block.save`, which is game only, so a refused import
  left the export's row over the live blocks. `ImportPlayerReq` now carries every block (6); the
  import holds the uid offline in node, refuses a stale version or any bad blob before writing,
  then writes the blocks at stored + 1, deletes the stored blocks the import lacks and writes the
  row last. `block.save` stays game only; `block.delete` keeps serving but has no caller now.
  Tests: dbgate `a_refused_import_leaves_the_record_and_blocks_unchanged`,
  `an_import_replaces_the_record_and_every_block`,
  `an_admin_import_writes_the_blocks_once_node_grants_the_hold`,
  `an_import_holds_its_blocks_to_the_block_save_rules`.
- [12-06-2026] (02:05:08) Review fixes on `fix/dbgate-player-import-blocks`: the import is staged
  as `R.dbgate.player.import.begin`, `.blocks` (pages of at most 30) and `.commit`, since one
  request with every block went over the broker cap and `max_blocks_per_save` refused a player
  with more than 1000 blocks; the commit's `block_ids` has no cap. Each step holds the uid and
  rechecks the version; no step keeps state, so any instance serves any step. `player.import` is
  gone, so mixed old and new peers fail closed. A block refused as stale under a page is
  `FailStatus::Internal` "block <id> moved during import, rerun", not `STALE`. The docs say "row
  last, rerun to finish": there is no store transaction. The version map reads only
  `(block_id, data_version)` through the new `Store::block_versions`. `block.delete`,
  `DeleteBlocksReq/Rsp` and `[dbgate] max_blocks_per_delete` are removed, since the import was
  their only caller. Tests: dbgate `a_refused_import_step_writes_nothing`,
  `an_import_begin_writes_nothing_and_lets_a_current_version_go_on`,
  `a_staged_import_writes_pages_one_version_up_then_drops_old_blocks_and_writes_the_row`,
  `a_rerun_after_a_partial_import_finishes_it`,
  `an_import_page_holds_its_blocks_to_the_save_rules_and_the_page_cap`,
  `an_import_commit_keeps_more_blocks_than_one_save_may_carry`,
  `an_import_page_writes_its_blocks_only_once_node_grants_the_hold`,
  `an_import_commit_without_a_node_is_unavailable_and_deletes_nothing`,
  `an_import_step_gives_up_on_a_slow_node_before_the_caller_times_out`; data
  `block_versions_list_one_uids_ids_ascending_with_their_versions`.
- [12-06-2026] (02:39:44) Second review fixes on `fix/dbgate-player-import-blocks`: the commit's
  `WRITTEN` reply carried `stored_data_version` 0, so the admin reported version 0 after every
  import; it now carries `expected + 1`. Checks ran one page at a time, so a bad blob or a
  repeated id in a later page left a mixed save that a rerun could not finish:
  `ImportBlocksReq.check_only` (4) verifies a page without writing, the admin checks every id and
  sends every page check-only before the begin, and the begin carries every id. A config that
  still sets `[dbgate] max_blocks_per_delete` loads again, with a warning. Two imports of one uid
  at once stay unsupported (known issue). Tests: dbgate
  `a_check_only_page_verifies_every_blob_and_writes_nothing`,
  `a_rerun_after_a_partial_import_finishes_it`,
  `a_written_import_commit_reports_the_new_data_version`,
  `a_removed_max_blocks_per_delete_still_loads`.
