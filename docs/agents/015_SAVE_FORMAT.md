# Human - Save Format

"Own schema, modelled on official"

"Blob per player. Support SQLite, Postgres, MySQL, MongoDB. The other databases can be later. At the
very least SQLite and Postgres. Make sure that it supports all kinds of databases in the future
(unless NoSQL comes with too many problems)."

"Official transfer"

"Pure logic, outbox + events"

---

# Agent - Save Format

## Scope

Specifies the bytes Open Shen persists for a player, a block and a home, and the rules around
them:

- the sealed blob frame (compression, integrity, size limits), implemented in
  `open-shen-data::blob` (014);
- the envelope: the on-disk form of 021's `SaveEnvelope` (one part of tag, version and bytes per
  tag), for the player, for each group of a block, and for the home;
- rules for tags, unknown parts, per-component migrations and envelope-wide migrations;
- which state is split into separate aggregates (player, per dirty block, home) and who owns each;
- how edits to a player who is not loaded (admin grants, cross-player gifts) are queued and
  applied: offline operations, and the dead-letter list where an op that cannot be applied waits
  for an operator.

Left to other plans: the `PersistEntry` contract, the registry, snapshots, dirty tracking and
per-part migration (`021_ECS_PERSIST_MOVE`); schema placement and naming rules
(`010_INTERNAL_MESSAGES`); each component's own payload schema (the plan of the crate that owns it);
save cadence, save-wait, kicking on a stale save (`031_GAME_LOGIN_SAVE`); dbgate operations
(`029_DBGATE`); the offline op service in `multi` (`036_MULTI_SERVICES`); mail, which lives in
multi's mailbox and is not part of any save (`065_FEATURE_MAIL`).

## Depends on

- `014_DATA_STORAGE`: `SealedBlob`, `DataVersion`, `OfflineOpSeq`, row models, the
  `offline_op_dead` table and its `Store` methods.
- `010_INTERNAL_MESSAGES`: rows a server keeps live in that server's crate under `proto/`, so the
  envelope `.proto` is `src/open-shen-game/proto/save.proto`, package `open_shen.game`;
  `<Component>CompBin` naming for component payloads; `InternalBuild`; the shared package
  `open_shen.common` (`crates/open-shen-common`, `open_shen/common.proto`) with `ItemCount`.
- `021_ECS_PERSIST_MOVE`: `PersistEntry` (`tag`, `scope`, `schema`, `steps`, `save`, `load`),
  `PersistScope`, `SchemaVersion`, `MigrationStep`, `migrate`, `MigrateError::Newer`,
  `PersistRegistryError::{DuplicateTag, BadTag}`, `SaveEnvelope`, `StoredBlob`,
  `PreservedComponents`, `Registry::{restore_player, snapshot_player}`.
- `008_PROTO_REPO`: `open_shen_proto::DecodeError` (006's, re-exported).
- `003_TYPES`: `Uid`, `Guid`, `BlockId`, `GroupId`, `ItemId`.
- `022_SERVER_FACADE`: `GameBuilder::offline_op`, where offline op handlers are registered.
- `028_NODE`: `R.node.player.hold`, for raw save import.
- `029_DBGATE`: serves the dead-letter subjects below; `request_id` deduplication of appends.
- `036_MULTI_SERVICES`: `R.multi.{part}.offline_op.add` with `AddOfflineOpReq.request_id`
  (`fixed64`, field 3); `R.multi.{part}.mail.send` with
  `SendMailReq { to_uid, mail, from_offline_op_seq }` and its `MAIL_FULL`
  (`MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH`), `PLAYER_NOT_EXIST`, `MAIL_ITEM_NUM_EXCEED` and
  `MAIL_*_LEN_EXCEED` retcodes, for the `SendMail` op; each parks the row.
- `065_FEATURE_MAIL`, `054_PLAYER_BASIC`, `055_PLAYER_ITEM`: the bodies of the `SendMail`,
  `AuditResult` and `ChargeBack` ops and the functions their handlers call.
- `035_ADMIN`: the operator commands over the dead-letter list.
- `006_PROTOBUF_RUNTIME`: the generated message-to-JSON output the admin uses to show a parked op.
- `030_GAME_RUNTIME` and `022_SERVER_FACADE`: world timers, and the bootstrap's `/metrics`
  endpoint.

## Design

### Aggregates

| Aggregate | Row (014) | Saved when | Owner of the row | Envelope |
|---|---|---|---|---|
| Player | `player` | when dirty, on 031's cadence, logout, transfer | the player | `PlayerData` |
| Block | `block` | per dirty block only | the owner of the world | `BlockData` |
| Home | `home` | dirty, by the home world task | the home owner | `HomeData` |

This is the official split (`PlayerDataBin`, `BlockBin` per block, `HomeDataBin`), kept because
group state is large and changes in few blocks at a time, and because a home runs in its own world
task with visitors while its owner may be offline. Everything else a player owns that the official
server keeps in Redis (mail, friends, offline messages) lives in `multi` and is not saved here.

### Sealed blob frame

Implemented once in `open-shen-data::blob`; the game seals, dbgate verifies, the game opens.

```
offset size field
0      4    magic "OSSV" (4F 53 53 56)
4      1    frame version, 1
5      1    kind: 1 player, 2 block, 3 home
6      2    reserved, 0
8      4    uncompressed length, u32 little-endian
12     ..   one zstd frame, level 3, content checksum on
```

zstd at level 3 with the content checksum on, instead of the official zlib (agent, accepted):
nothing outside Open Shen reads the blobs, so the official zlib framing buys nothing; zstd is
faster at equal ratio, and its frame checksum gives the integrity check the official
`isUncompressValid` does, with no extra crate. Measured on a 10.4 MB
excel JSON: level 3 compresses to 1.2 MB in 18 ms and decompresses in 7 ms.

```rust
// open-shen-data/src/blob.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BlobKind { Player = 1, Block = 2, Home = 3 }

impl BlobKind {
    /// Sealed size ceiling, kept far under the 10 MiB broker payload cap (011).
    pub const fn max_sealed(self) -> usize {
        match self { Self::Player | Self::Home => 896 * 1024, Self::Block => 256 * 1024 }
    }
}

pub const MAX_UNCOMPRESSED: usize = 16 * 1024 * 1024;

pub struct SealedBlob(Vec<u8>);

impl SealedBlob {
    pub fn seal(kind: BlobKind, payload: &[u8]) -> Result<Self, BlobError>;
    /// Checks header and checksum by decompressing into a counting sink; dbgate calls this.
    pub fn verify(&self, kind: BlobKind) -> Result<(), BlobError>;
    pub fn open(&self, kind: BlobKind) -> Result<Vec<u8>, BlobError>;
    pub fn from_stored(bytes: Vec<u8>) -> Self;
    pub fn as_bytes(&self) -> &[u8];
}

#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    #[error("blob shorter than its 12-byte header")]
    Truncated,
    #[error("blob magic {0:02x?} is not OSSV")]
    BadMagic([u8; 4]),
    #[error("blob frame version {0} is unknown")]
    UnknownVersion(u8),
    #[error("blob is a {found:?}, expected {expected:?}")]
    WrongKind { expected: BlobKind, found: u8 },
    #[error("blob declares {0} uncompressed bytes, over the limit")]
    TooLargeUncompressed(u32),
    #[error("sealed {kind:?} blob is {size} bytes, over {limit}")]
    TooLargeSealed { kind: BlobKind, size: usize, limit: usize },
    #[error("blob decompressed to {actual} bytes, header says {declared}")]
    LengthMismatch { declared: u32, actual: usize },
    #[error("zstd: {0}")]
    Zstd(#[from] std::io::Error),
}
```

The sealed limits, 896 KiB for a player or home and 256 KiB per block (agent, accepted), sit far
under the 10 MiB broker payload cap (011), so a runaway save is caught early instead of only at the
broker; they are raised only if a real save comes close.

`open` rejects a declared length over `MAX_UNCOMPRESSED` before allocating, so a corrupt header
cannot make the game allocate gigabytes. A save over its limit fails with `TooLargeSealed`: the
game logs `error!` with the uid and the five largest components, keeps the aggregate dirty and
never truncates (031 decides what happens to the session).

### Envelope

The envelope is the on-disk form of 021's `SaveEnvelope`: one part of `(tag, version, bytes)` per
tag, sorted by tag. Collections (avatars, weapons) are one part per owning crate keyed by guid
inside its bytes (021). 015 owns the mapping; nothing below the game binary sees it.

```proto
// src/open-shen-game/proto/save.proto, package open_shen.game (010: rows a server keeps)
// Field numbers are part of the save format and never change; 010's lock file test pins them.
message PlayerData {
  uint32 format = 1;                  // envelope format, currently 1
  repeated PartData parts = 2;        // sorted by tag
}
message PartData {
  string tag = 1;                     // PersistEntry.tag, "<crate>/<component>"
  uint32 version = 2;                 // StoredBlob.schema at save time
  bytes bytes = 3;                    // the owning crate's own encoding
}
message GroupData {
  uint32 group_id = 1;
  repeated PartData parts = 2;        // sorted by tag
}
message BlockData {
  uint32 format = 1;
  repeated GroupData groups = 2;      // sorted by group id
}
message HomeData {
  uint32 format = 1;
  repeated PartData parts = 2;        // sorted by tag
}
```

```rust
// src/open-shen-game/src/save/envelope.rs
pub const PLAYER_FORMAT: u32 = 1;

pub fn encode_player(envelope: &SaveEnvelope) -> Vec<u8>;
pub fn decode_player(uid: Uid, bytes: &[u8]) -> Result<SaveEnvelope, EnvelopeError>;
pub fn seal_player(envelope: &SaveEnvelope) -> Result<SealedBlob, EnvelopeError>;
pub fn open_player(uid: Uid, blob: &SealedBlob) -> Result<SaveEnvelope, EnvelopeError>;

#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    #[error("blob: {0}")]
    Blob(#[from] BlobError),
    #[error("envelope decode: {0}")]
    Decode(#[from] open_shen_proto::DecodeError),
    #[error("envelope format {stored} is newer than {current}")]
    NewerFormat { stored: u32, current: u32 },
    #[error("envelope format {from} to next: {message}")]
    FormatStep { from: u32, message: String },
    #[error("part version {0} does not fit u16")]
    BadVersion(u32),
}
```

- `PlayerData` carries no `data_version` and no uid: the uid is the row key, and the version and
  the promoted columns are row columns (014), so dbgate never looks inside. `decode_player` takes
  the uid for its error context and for the format steps.
- `encode_player` writes parts in byte order of the tag string, which is `SaveEnvelope`'s own
  order, so unchanged state encodes to identical bytes and goldens are stable. Entity structure
  (which object belongs where) lives inside each part and is rebuilt by 021's `restore_player`.
- Each group root of a block and the home root is one `SaveEnvelope` (021's `restore_into` and
  `snapshot`, called by 046 and 052). `encode_block`/`decode_block` map a block's
  `(GroupId, SaveEnvelope)` pairs to `BlockData`, and `encode_home`/`decode_home` one envelope to
  `HomeData`, next to the player functions, with `BLOCK_FORMAT` and `HOME_FORMAT` starting at 1.
- The promoted columns are filled by the game binary from player-core's live profile components
  when it builds the save request (054 names them), not by decoding parts.

### Component payloads

As 010 and 021 define: a component's bytes are a message from its crate's own `proto/save.proto`,
named `<Component>CompBin`, encoded with open-shen-protobuf's base codec. Additive changes keep
`PersistEntry.schema`; a change in meaning bumps it.

### Tags

Tags are 021's `PersistEntry.tag` strings, with this grammar (agent):

```
tag       = crate "/" component
crate     = the crate name without "open-shen-", exactly as in Cargo: player-core, world-scene,
            feature-gcg, game
component = lowercase words joined by "-": avatars, scene-progress, offline-op-cursor
```

Grammar and uniqueness are checked when the registry is finished
(`PersistRegistryError::BadTag`, `DuplicateTag`), at startup. A tag is never reused once released
(agent): the game binary keeps `RETIRED_TAGS: &[&str]` in `src/save/retired.rs`, appended when a
component is removed, and a test asserts no registered tag appears in it. The binary's own parts
use the crate `game` (`game/offline-op-cursor`).

### Unknown and dormant parts

021's `PreservedComponents` keeps every part whose tag no registered entry owns and writes it back
unchanged. That covers a compose-your-own server built without a feature, a tag from a newer
binary during a rolling restart, and the guest's own `WorldOwner` parts, which 021 moves and leaves
dormant in the host's world. A registered tag with no part gets `load` with empty bytes, which
protobuf reads as its defaults (021).

### Schema versions and migrations

Migration is 021's: each step is a `MigrationStep` in `PersistEntry.steps`, and 021's `migrate`
runs them from the stored `SchemaVersion` up to `PersistEntry.schema` before `load` sees the bytes.
Rules on top of that contract (agent):

1. Each step's function is private and pure in the owning crate,
   `fn upgrade_v<n>(bytes: &[u8]) -> Result<Vec<u8>, PartError>`. Every step gets a unit test on a
   payload saved at the old version.
2. A stored version above `schema` refuses the login (`MigrateError::Newer`, 021); the player gets
   031's login-failed retcode and nothing is written, so a downgrade never destroys a save.
3. A failing step refuses the login the same way and logs `error!` with uid, tag and versions.
4. Loading never writes; 021 re-encodes a migrated part at the next ordinary save.
5. Changes spanning several components (moving data from one part to another) are envelope
   steps: `PLAYER_FORMAT` bumps and the game binary adds
   `fn(&mut SaveEnvelope) -> Result<(), String>` for the old format, run by `decode_player`
   before 021 sees the envelope. This replaces the official `addAllModifyDataFunc` and
   `checkVersionAndModifyPlayerData`, which ran fixups keyed on one global version.

### data_version

Each aggregate row has its own `DataVersion` (014). The game remembers the version it loaded, `D`,
and sends `D + 1`, `D + 2`, ... for each save of that aggregate. A `Stale` outcome means another
process wrote a newer state: the game must not retry, logs `error!` and drops its copy (031 kicks
the session). Block rows have independent versions, so one stale block does not block the rest.

### Offline operations

An edit to a player who is not loaded is never applied to the stored blob, because only the game
binary can decode components (agent). It is queued and applied when the player is next loaded.

```proto
// crates/open-shen-transport/proto/offline_op.proto: crosses admin, multi, dbgate and game
import "open_shen/common.proto";

message OfflineOp {
  oneof op {
    GrantItems grant_items = 1;
    GcgSettle gcg_settle = 2;                    // 074
    FurnitureMakeHelp furniture_make_help = 3;   // 075
    SendMailOp send_mail = 4;                    // 065: item-carrying system mail
    AuditResult audit_result = 5;                // 054
    ChargeBack charge_back = 6;                  // 055
    AvatarRenameAuditResult avatar_rename_audit_result = 7;  // 056
    ResetAvatarRename reset_avatar_rename = 8;               // 056
  }
}
message GrantItems {
  repeated open_shen.common.ItemCount items = 1;
  uint32 reason = 2;              // the ActionReason the grant is logged under
  uint32 item_limit_type = 3;     // the ItemLimitType the grant counts against, 0 none (055)
}
message SendMailOp { MailBody mail = 1; }   // 036's MailBody, items included
message AuditResult {
  AuditKind kind = 1;
  string content = 2;             // the nickname or signature the verdict is about
  bool pass = 3;
}
enum AuditKind { AUDIT_KIND_NICKNAME = 0; AUDIT_KIND_SIGNATURE = 1; }
message ChargeBack {
  uint32 currency = 1;            // the currency's item id
  uint32 amount = 2;
  uint32 reason = 3;              // ActionReason
}
message AvatarRenameAuditResult {
  uint32 rename_id = 1;
  string name = 2;                // the name the verdict is about
  bool pass = 3;
}
message ResetAvatarRename { uint32 avatar_id = 1; ResetAvatarRenameReason reason = 2; }
// Official `ResetAvatarRenameReason`, each prefixed RESET_AVATAR_RENAME_REASON_.
enum ResetAvatarRenameReason { NONE = 0; IP_BLACK_LIST = 1; QUEST_AUDIT = 2; ACTIVE = 3; }
```

`offline_op.proto` is a persisted message, so 010's lock file covers it as it covers `save.proto`:
its `schema.lock` in `crates/open-shen-transport/proto/` lists `OfflineOp` fields 1 to 6 in the
oneof `op`, `GrantItems`, `SendMailOp`, `AuditResult`, `ChargeBack` and the `AuditKind` values,
and the transport crate's `schema_matches_the_lock_file` test pins them. `open-shen-transport`
depends on `open-shen-common` (010) for the import.

```rust
// src/open-shen-game/src/save/offline.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum OfflineOpKind {
    GrantItems = 1, GcgSettle = 2, FurnitureMakeHelp = 3, SendMail = 4, AuditResult = 5,
    ChargeBack = 6, AvatarRenameAuditResult = 7, ResetAvatarRename = 8,
}

impl OfflineOpKind {
    /// Applied by another server, so no `OfflineOpHandler`; true for `SendMail` only.
    pub const fn is_handoff(self) -> bool;
}

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct OfflineOpCursor(pub OfflineOpSeq);   // PersistEntry "game/offline-op-cursor", v1

/// Runs inside one transaction (032); a rejection parks the op in the dead-letter list.
pub type OfflineOpHandler = fn(&mut World, Entity, &OfflineOp) -> Result<(), OfflineOpRejected>;

#[derive(Debug, thiserror::Error)]
#[error("offline op rejected: {0}")]
pub struct OfflineOpRejected(pub String);

/// Ops to apply, in order, skipping those the cursor already covers.
pub fn pending(cursor: OfflineOpSeq, rows: &[OfflineOpRow]) -> impl Iterator<Item = &OfflineOpRow>;

/// `Handoff`: another server applies the op, so the run stops before it like a rejection.
pub enum OpOutcome { Applied, Rejected { reason: String }, Handoff }

/// Why a run stopped: every pending op applied, an op to park, or a handed-off op to relay.
pub enum RunStop<'a> {
    Done,
    Park { op: &'a OfflineOpRow, reason: String },
    Relay(&'a OfflineOpRow),
}

/// Applies pending ops until one must leave the world task: `Rejected` parks, `Handoff` relays.
pub fn run<'a>(
    cursor: OfflineOpSeq,
    rows: &'a [OfflineOpRow],
    apply: impl FnMut(&OfflineOpRow) -> OpOutcome,
) -> (OfflineOpSeq, RunStop<'a>);
```

`Park` and `Relay` are finished by the caller off the world task. Once dbgate confirms the park,
or multi answers the relay with `SUCC`, the caller sets the cursor to that op's seq and calls `run`
again.

`OfflineOpKind` numbers equal the oneof field numbers.

This oneof is the allocation list for kinds: a plan adds its row here, with the next number and
the matching `OfflineOpKind` variant, in the same change (agent). Numbers are never reused.
`SendMail` (4) carries the system mails that hold items (first-login and overflow mails), so they
survive a multi outage; its body is 065's and the mailbox insert 036's. `AuditResult` (5) carries
a moderation verdict on a nickname or signature (054's `on_result`), and `ChargeBack` (6) a
currency debt (055's `charge_back`); 035's admin API appends both, and the item rename verdict
(7) and the rename reset (8) of 056's `rename_audit.rs`. Handlers live in the game
binary, which calls the owning crate's plain function (074's settle, 075's help, 054's audit
result, 055's charge back, 056's rename verdict and reset), and are registered through
`GameBuilder::offline_op(OfflineOpKind, OfflineOpHandler)` (022); a kind registered twice fails
the build. `SendMail` is a handoff kind (`OfflineOpKind::is_handoff`) and registers no handler,
since a handler is synchronous and cannot wait on multi: the game's apply closure answers it
`OpOutcome::Handoff`, and `run` stops before it with `RunStop::Relay` as it stops before a
rejected op (step 4 below). An op whose kind is not a handoff kind and has no handler in this
build (an op queued by a newer build during a rolling upgrade, or a feature this build leaves
out) is parked like a rejected op, with the reason `no handler for kind <n>`.

Flow:

1. A sender (admin, another player's game server, multi itself) asks multi to queue the op
   (`R.multi.{part}.offline_op.add`); multi appends it through dbgate (`append_offline_op`),
   getting `seq`. 065's item-carrying mails are appended straight through dbgate instead, so a
   multi outage cannot lose them.
2. If node reports the uid online, multi pushes `OfflineOpNotify { uid, seq }` to that game
   server; the world task fetches and applies as in step 4.
3. On login, after the envelope is loaded and migrated and before the login response and data
   burst (031), the game pages through `offline_ops_after(uid, cursor, 100)`.
4. Ops apply in `seq` order, each as one transaction (032) by the `OfflineOpHandler` registered for
   its kind. A seq at or below `OfflineOpCursor` is skipped, which makes the push in step 2 and the
   fetch in step 3 safe to overlap; a push that lands before the login has attached finds no
   player and is dropped, so the login lists once more after its attach (031). A rejected op
   (unknown item in this pack, bag full) or one of a non-handoff kind with no handler is logged
   at `warn!` with uid, seq and reason and parked (below): the game sends
   `R.dbgate.offline_op.park` and waits for the reply before the cursor moves past it. Applying stops at a rejected op until its park is confirmed, so later ops keep
   their order. If the park fails, the cursor stays before the op and the run ends; it is retried
   on the next push, the next login, or a 60 s world timer while the player stays online. The
   cursor never passes an op that is neither applied nor parked, and a failed park never fails a
   login.
   A `SendMail` op is a handoff, applied by multi: the game glue sends
   `R.multi.{part}.mail.send` with `SendMailReq { to_uid: uid, mail, from_offline_op_seq: seq }`
   and waits for the reply before the cursor passes it, the same way it waits for a park (036
   and 065 spell out the glue). `SUCC` (a duplicate included, since multi inserts once per seq)
   counts as applied: the cursor moves to `seq` and `run` is called again for the rest.
   `MAIL_FULL` or `PLAYER_NOT_EXIST` parks the op with the retcode's name as its reason. A
   timeout, no responders or any other broker failure leaves the cursor before the op and ends
   the run, retried like a failed park.
5. `OfflineOpCursor(OfflineOpSeq)`, saved through a `PersistEntry` of the game binary on the player
   entity (`tag: "game/offline-op-cursor"`, scope `Player`), moves to the last applied or parked
   seq and rides in the next player save.
6. After that save returns `Written`, the game sends `R.dbgate.offline_op.trim`
   (`TrimOfflineOpsReq { uid, upto_seq: cursor }`, 029) with an empty `dead` list, since every op
   below the cursor was applied or already parked through `R.dbgate.offline_op.park`. A lost trim
   only leaves rows the cursor already skips.

### Dead-letter list

A parked op lives in 014's `offline_op_dead` table (migration `0006_offline_op_dead.sql`), keyed
by the uid and its original seq, until an operator replays or discards it. Its messages are in
`dbgate.proto`, with the fields owned here; dbgate serves the subjects (029):

```proto
message ParkOfflineOpReq {
  uint32 uid = 1;
  uint64 seq = 2;
  uint32 kind = 3;
  bytes payload = 4;              // offline_op.payload as stored
  string reason = 5;              // at most 1024 bytes, cut at a char boundary
  fixed64 replay_request = 6;     // random, nonzero, chosen by the game
  uint64 created_at = 7;          // the op's queue time, Unix ms
}
message ParkOfflineOpRsp { int32 retcode = 1; }
message ListDeadOfflineOpsReq {
  uint32 uid = 1;                 // 0: every uid
  uint32 after_uid = 2;           // paging cursor, (0, 0) for the first page
  uint64 after_seq = 3;
  uint32 limit = 4;               // clamped to 1..=100
}
message DeadOfflineOp {
  uint32 uid = 1; uint64 seq = 2; uint32 kind = 3; bytes payload = 4; string reason = 5;
  fixed64 replay_request = 6; uint64 created_at = 7; uint64 parked_at = 8;
}
message ListDeadOfflineOpsRsp { int32 retcode = 1; repeated DeadOfflineOp ops = 2; }
message DeleteDeadOfflineOpReq { uint32 uid = 1; uint64 seq = 2; }
message DeleteDeadOfflineOpRsp { int32 retcode = 1; bool deleted = 2; }
```

| Subject | Caller | Store call |
|---|---|---|
| `R.dbgate.offline_op.park` | game | `park_offline_op`, a no-op when `(uid, seq)` is already parked |
| `R.dbgate.offline_op.dead.list` | admin | `dead_offline_ops` |
| `R.dbgate.offline_op.dead.delete` | admin | `delete_dead_offline_op` |

Operator commands (035 builds them and names their permission nodes): list, show, replay and
discard. Show decodes the payload as `OfflineOp` and prints it through 006's JSON output, unknown
fields as base64. Replay:

1. Read the row with `dead.list`.
2. `R.multi.{part}.offline_op.add` with the row's op and `request_id = replay_request`
   (`AddOfflineOpReq.request_id`, 036); multi appends it to the live queue and pushes it if the
   player is online, as for any op.
3. `dead.delete`.

A replay retried after a failure between steps 2 and 3 reuses the same request id, and 029's
unique `(uid, request_id)` makes the append happen once, also after the replayed op was applied
and trimmed, since the trim keeps its request id (029, 014's `offline_op_trimmed_request`). A
replayed op that is rejected again is parked again under its new seq. Discard is `dead.delete`
alone. Parked rows are kept until replayed, discarded or purged with the player (014).

Repairing a broken save (raw export, edit, import of a sealed blob) is an admin tool in 035: it
goes through dbgate with the same `data_version` rule, and holds logins for the uid in node while
it runs (`R.node.player.hold`, 028).

### Metrics

Recorded by the game binary through the `metrics` facade and exported on `/metrics`
(030, 022):

| Name | Kind | Labels | Counts |
|---|---|---|---|
| `open_shen_game_save_sealed_bytes` | histogram | kind | sealed size of each `player`, `block`, `home` save; `block` and `home` once 046 and 052 seal them |
| `offline_ops_applied_total` | counter | kind | ops applied by their handler, or by multi for `SendMail` |
| `offline_ops_parked_total` | counter | kind | ops parked after a rejection, a mail refusal or a missing handler |
| `offline_op_holds_total` | counter | step (`park`, `relay`) | parks and mail relays that failed and held the cursor |

## Persistence

| Envelope | Row | Frame kind | Limit (sealed) |
|---|---|---|---|
| `PlayerData` | `player.blob` | 1 | 896 KiB |
| `BlockData` | `block.blob` | 2 | 256 KiB |
| `HomeData` | `home.blob` | 3 | 896 KiB |
| `OfflineOp` | `offline_op.payload` (not sealed) | none | 64 KiB, checked by multi |
| `OfflineOp`, parked | `offline_op_dead.payload` (not sealed) | none | as queued |

`PLAYER_FORMAT`, `BLOCK_FORMAT` and `HOME_FORMAT` start at 1; every `PersistEntry.schema` starts at
`SchemaVersion(1)`.
Saved parts of the game binary itself: `game/offline-op-cursor`, and 033's `game/mp-block`.

## Events and intents

Offline op application runs as transactions (seam mechanism 5, `032_GAME_SEAM`) driven by the
game binary. This plan publishes and consumes no events itself.

## Packets

None. The client never sees a save. Login ordering of the offline op step relative to the data
burst is stated in the flow above and owned by 031.

## Data

Offline op handlers validate item ids against `MaterialExcelConfigData` and the weapon and relic
tables (017); otherwise none.

## Tests

`open-shen-data::blob`:

- `a_sealed_player_blob_opens_to_the_same_bytes`
- `the_header_of_a_sealed_blob_matches_the_documented_layout` (golden first 12 bytes)
- `opening_a_blob_with_a_foreign_magic_fails_with_bad_magic`
- `opening_a_block_blob_as_a_player_blob_fails_with_wrong_kind`
- `a_flipped_byte_in_the_payload_fails_the_zstd_checksum`
- `a_declared_length_over_the_limit_is_rejected_before_decompressing`
- `sealing_over_the_kind_limit_fails_with_too_large_sealed`

`src/open-shen-game/src/save/envelope.rs` (021 tests the snapshot side):

- `a_player_envelope_encodes_to_the_golden_bytes`
- `decoding_an_encoded_envelope_returns_it_unchanged`
- `parts_are_written_in_tag_byte_order`
- `an_unknown_part_survives_an_encode_and_decode_unchanged`
- `an_envelope_with_a_newer_format_is_rejected_with_newer_format`
- `envelope_format_steps_run_before_the_snapshot_is_returned`
- `block_and_home_envelopes_round_trip`
- `no_registered_tag_appears_in_retired_tags`

Migration step convention, in each owning crate (example for the first crate that bumps):

- `upgrade_v1_turns_a_saved_v1_payload_into_the_v2_shape`

Offline ops (game binary, plain functions extracted per testing.md):

- `offline_ops_at_or_below_the_cursor_are_skipped`
- `offline_ops_apply_in_sequence_order_and_advance_the_cursor`
- `a_rejected_offline_op_is_parked_before_the_cursor_passes_it`
- `an_offline_op_kind_without_a_handler_is_parked_with_its_kind_in_the_reason`
- `ops_after_a_rejected_op_wait_for_its_park`
- `a_failed_park_leaves_the_cursor_before_the_op`
- `a_handoff_outcome_stops_the_run_before_the_op_for_relay`
- `a_handoff_kind_without_a_handler_is_not_parked`
- `a_relayed_op_answered_succ_moves_the_cursor_and_the_run_resumes`
- `a_send_mail_op_refused_with_mail_full_is_parked_with_the_retcode_as_its_reason`
- `a_send_mail_op_without_a_reply_leaves_the_cursor_before_it`
- `a_long_rejection_reason_is_cut_at_1024_bytes_on_a_char_boundary`
- `offline_op_kind_numbers_match_the_oneof_field_numbers`

In-game checks live in `docs/CATALOGUE.md` (1.3 Leaving, saving and offline grants) under the
feature each proves: ACC-37 (offline and live grants), ACC-38 (a parked grant), ACC-33 (a chest
across a restart and across a co-op visit).

## References

- hk4e-sources: `hk4e_proto/src/server_only/bin.server.pb.cc` (`PlayerData`, `PlayerDataBin`, one
  field per player comp; `PlayerOfflineOpBin.index_map`).
- hk4e-sources: `hk4e_proto/src/server_only/bin.block.pb.cc` (`BlockBin`, `GroupBin`,
  `GroupGadgetBin`), `bin.home.pb.cc` (`HomeData`, `HomeDataBin`).
- hk4e-sources: `hk4e_proto/src/server_only/cmd_offline_op.server.pb.cc` (`OfflineOpData`,
  `max_length`), `bin_common.server.pb.cc` (`OfflineOpBin` oneof).
- hk4e-sources: `gameserver/src/player/player.cpp` (`fromBin`, `toBin`,
  `checkVersionAndModifyPlayerData`), `gameserver/src/player/block_data.cpp` (`checkSave`),
  `gameserver/src/player/player_mgr.cpp` (save queue, save-wait).
- hk4e-sources: `dbgate/src/service/login_handler.cpp` (`isUncompressValid` before writing).
- Grasscutter: `src/main/java/emu/grasscutter/database/DatabaseHelper.java` (whole-document saves
  per entity type, the pattern replaced here).

## Tasks

- [x] `open-shen-data::blob`: tests first (`todo!()` bodies), then `seal`, `verify`, `open`.
- [x] `src/open-shen-game/proto/save.proto` with the envelope messages; build wiring per 010.
- [x] `save/envelope.rs`: tests red, then `encode_player`, `decode_player`, `seal_player`,
  `open_player`; goldens.
- [x] Block and home envelope functions once 046 and 052 save their roots. Built:
  `encode_block` to `open_home` in `src/open-shen-game/src/save/envelope.rs`.
- [x] `save/retired.rs` with `RETIRED_TAGS` and its test against the finished registry.
- [x] `OfflineOp` `.proto` with its `schema.lock` lines, `OfflineOpKind`, `OfflineOpHandler`,
  `GrantItems` handler in the game binary; cursor tests. The `AuditResult` and `ChargeBack`
  handlers land with 054 and 055.
- [x] `OpOutcome::Handoff`, `OfflineOpKind::is_handoff` and the `SendMail` relay step in the
  offline runner, tests first; lands with 065. Built: `save/offline.rs` `relay` and
  `multi/mail.rs` `relay`.
- [x] Dead-letter messages in `dbgate.proto`, the park step in the game's offline runner, park
  tests; the dbgate handlers land with 029, the operator commands with 035. Built:
  `DeadLetter` in `crates/open-shen-transport/proto/dbgate.proto`, `park` in `save/offline.rs`.
- [x] Metrics above. Built: `save/queue.rs` (the sealed size of all three kinds) and
  `save/offline.rs` (`describe_metrics` and the three counters).
- [x] Record the in-game checks in the owning folders' `INDEX.md` files.

## Open questions

None.

## Progress

- [11-16-2026] (10:26:39) M1 slice. The blob task was already built by 014; its seven tests are in
  `open-shen-data::blob` and pass. Added `src/open-shen-game/proto/save.proto` with
  `build.rs`, `src/proto.rs`, a blessed `schema.lock`, the lock test and
  `player_data_`, `block_data_` and `home_data_encoding_matches_the_golden_bytes`, seen failing
  with `PartData.version` and `GroupData.group_id` renumbered. `open-shen-game` gained `lib.rs`
  for these modules; `main.rs` is unchanged.
- Offline runner, partial: `pending`, `run`, `OpOutcome { Applied, Rejected }` and
  `RunStop { Done, Park }` in `save/offline.rs`, with the two cursor tests,
  `a_rejected_offline_op_is_parked_before_the_cursor_passes_it`,
  `ops_after_a_rejected_op_wait_for_its_park` and the 1024-byte reason test, all seen failing on
  `todo!()` first.
  `open-shen-data` joined `[workspace.dependencies]` without its backend features.
- Not built, waiting on code not on this branch: `save/envelope.rs` and `save/retired.rs` (021's
  `SaveEnvelope` and registry); `offline_op.proto`, its lock lines and the dead-letter messages
  (011's transport `build.rs` and `src/proto.rs`); `OfflineOpKind`, `OfflineOpCursor`,
  `OfflineOpHandler`, `OfflineOpRejected` and the `GrantItems` handler (the generated `OfflineOp`,
  021's `PersistEntry`, 022's `GameBuilder::offline_op`, 055's grant);
  `an_offline_op_kind_without_a_handler_is_parked_with_its_kind_in_the_reason` (the handler
  table); `a_failed_park_leaves_the_cursor_before_the_op` (the park step, which needs the
  dead-letter messages); the metrics (031's save path and the offline glue). Handoff and `SendMail` wait for 065.
- Gate passed for this slice; the gate task stays open until the rest lands.
- [11-16-2026] (10:31:04) Review fixes. `run` skips a seq at or below the cursor it has reached,
  not the one it started from, so a repeated or lower seq in the slice is no longer applied twice
  or moves the cursor back (`a_seq_the_run_already_passed_is_skipped`). `run` cuts the park reason
  to 1024 bytes itself and `park_reason` is gone; the reason test now goes through `run`. Removed
  the earlier `a_failed_park_leaves_the_cursor_before_the_op`, which modelled no park and repeated
  the two park tests above.
- [11-16-2026] (10:55:04) Critique fix. `pending` now skips by the seq it last yielded and
  `run` iterates it, so the skip test covers the path that applies ops; the test gained a
  repeated and a lower seq.
- [11-17-2026] (21:24:45) From 011: the broker payload cap is 10 MiB (human, for 029's
  `block_page` of 30); the figures above that meant the 8 MiB cap now say 10 MiB.
- [11-18-2026] (01:38:15) 031 built the player envelope functions in `src/open-shen-game/src/save/envelope.rs`
  (`encode_player`, `decode_player`, `seal_player`, `open_player`, `EnvelopeError` without
  `FormatStep`), since its login cannot open a blob without them, with the golden, round trip,
  tag order and newer format tests. Still missing: `FormatStep` and the envelope format steps,
  `save/retired.rs` with `RETIRED_TAGS`, and four tests
  (`an_unknown_part_survives_an_encode_and_decode_unchanged`,
  `envelope_format_steps_run_before_the_snapshot_is_returned`,
  `block_and_home_envelopes_round_trip`, `no_registered_tag_appears_in_retired_tags`). Open
  question 1 is new.
- [11-18-2026] (17:06:24) Open question 1 answered (human): the envelope carries no uid; 031 drops
  `a_blob_sealed_for_another_uid_refuses_the_login`.
- [11-18-2026] (19:42:19) Envelope format steps and retired tags. `EnvelopeError::FormatStep`
  and the envelope step table `FORMAT_STEPS` (empty at `PLAYER_FORMAT` 1, its length pinned to
  the format by a compile-time assert) in `save/envelope.rs`; `decode_player` runs the steps from
  the stored format up, format 0 read as 1, and logs a failing step at `error!` with the uid.
  `save/retired.rs` holds the empty `RETIRED_TAGS`. Tests, seen failing on `todo!()` first:
  `an_unknown_part_survives_an_encode_and_decode_unchanged`,
  `envelope_format_steps_run_before_the_snapshot_is_returned`,
  `only_the_steps_from_the_stored_format_up_run`, `a_failing_format_step_is_refused_with_format_step`,
  `no_registered_tag_appears_in_retired_tags` (against `stock_registry`). The `save_sealed_bytes`
  histogram is recorded as `open_shen_game_save_sealed_bytes` (022's naming rule), `kind` `player`
  only, since no block or home save is sealed yet. Still open: `block_and_home_envelopes_round_trip`
  with 046 and 052, and the offline op counters (another branch).
- [11-18-2026] (19:55:30) Offline ops built for M1.
  `crates/open-shen-transport/proto/offline_op.proto` with its lock lines: `OfflineOp` with oneof
  fields 1, 5 and 6 (`GrantItems`, `AuditResult`, `ChargeBack`) and 2 to 4 left unused, not
  `reserved` (the lock would retire them for good), since `GcgSettle`, `FurnitureMakeHelp` and
  `SendMailOp` (036's `MailBody`) have no bodies yet;
  `AuditKind`; 036's `OfflineOpNotify { uid, seq }`. In `save/offline.rs`: `OfflineOpKind` (`ALL`,
  `from_raw`, `of`, `label`), `OfflineOpCursor` with its `OFFLINE_OP_CURSOR` part
  (`OfflineOpCursorBin` in the game's `save.proto`), `OfflineOpHandler`, `OfflineOpRejected`,
  `OfflineOpTable` through 022's `GameBuilder::offline_op`, `apply` (no handler parks with `no
  handler for kind <n>`, an undecodable payload or one of another kind is rejected too), the
  `GrantItems` handler (`check_grant` with the exceed notify off, then `grant`), the park step, the
  trim after an acknowledged save and the three counters, named
  `open_shen_game_offline_ops_applied_total`, `open_shen_game_offline_ops_parked_total` and
  `open_shen_game_offline_op_holds_total` per 022's rule. Tests:
  `offline_op_kind_numbers_match_the_oneof_field_numbers`,
  `an_offline_op_kind_without_a_handler_is_parked_with_its_kind_in_the_reason`,
  `a_failed_park_leaves_the_cursor_before_the_op`,
  `an_op_whose_payload_is_another_kind_is_rejected`, `a_grant_of_an_item_the_pack_lacks_is_rejected`
  and `the_cursor_part_encodes_to_the_envelope_golden_bytes`, each seen failing on `todo!()` first.
  Agent picks: the trim follows any acknowledged save (written, superseded, or stale at or below the
  highest version sent), as the saver's ack does not tell them apart; a superseded save is followed
  by the newer one dbgate queued. No 032 `transact` exists yet, so a handler checks, then applies.
  Not built: `OpOutcome::Handoff`, `is_handoff`, `RunStop::Relay` and the `SendMail` relay with its
  tests (065); the `ChargeBack` handler (055's `charge_back` does not exist, so such an op parks);
  `save_sealed_bytes` (the other save branch).
- [11-18-2026] (20:20:59) Review fixes (031 has the driver ones). `OfflineOp` no longer carries
  `reserved 2, 3, 4`: the lock never drops a reserved number, so 074, 075 and 065 could not add
  their bodies there; the numbers are left unused and the lock lines are gone. Step 4 says a push
  before the login's attach is dropped and the login lists again after it. The trim is asked by
  every save until dbgate confirms one up to the cursor, so a save replaced in the queue, retried
  or failed no longer loses it.
- [11-18-2026] (22:37:17) Trim timing (human, trim-timing): step 6 holds as written, the trim
  follows only a save dbgate answered `Written`. This replaces the agent pick above that trimmed
  after any acknowledged save; a superseded or stale ack no longer trims, and the next save asks
  again. 031 has the saver change and its tests.
- [11-18-2026] (23:07:11) Block envelope functions built for 031's block saves: `BLOCK_FORMAT`,
  `BlockGroups`, `encode_block`, `decode_block`, `seal_block`, `open_block` and
  `EnvelopeError::NewerBlockFormat`, with a golden, a sealed round trip, a newer format refusal and
  a player blob refused as a block. Home functions still wait on 052.
- [11-19-2026] (16:34:05) 065 built the handoff: `SendMail send_mail = 4` (065's name for
  `SendMailOp` above) with its lock lines and a golden test, `OfflineOpKind::is_handoff`,
  `OpOutcome::Handoff`, `RunStop::Relay` and the driver's relay (`save/offline.rs`, the multi call
  in the game's `multi/mail.rs`). A relayed op answered `SUCC` counts as applied; a refusal parks
  with the retcode's name; any other failure holds under the `relay` step and retries on the 60 s
  timer. Tests: `a_handoff_outcome_stops_the_run_before_the_op_for_relay`,
  `a_handoff_kind_without_a_handler_is_not_parked` (written with the code, not before it), and
  065's glue tests for the relay, which were seen failing on `todo!()` first.
- [11-20-2026] (17:21:07) 055 built the `ChargeBack` handler on
  `feat/player-core-level-reward-and-charge-back`: `save/offline.rs` `charge_back`, registered by
  `GameBuilder::stock` next to `AuditResult`, so a `ChargeBack` op applies instead of parking. An
  item id that is no currency, or a currency that carries no debt, still parks it.
- [11-28-2026 (09:20:26)] Coverage sweep of the 10 open items against main
  (`docs/plan-sweep-015-045-040-029-005-051-036`). No GAP, so no code changed.
  - DONE, block and home envelopes: `src/open-shen-game/src/save/envelope.rs`; tests
    `a_sealed_block_opens_to_the_same_groups`, `a_sealed_home_opens_to_the_same_envelope` and
    their golden and newer format neighbours (they replace the planned
    `block_and_home_envelopes_round_trip`).
  - DONE, the handoff and `SendMail` relay: `save/offline.rs` (`relay`, `RunStop::Relay`) and
    `multi/mail.rs`; tests `a_handoff_outcome_stops_the_run_before_the_op_for_relay`,
    `a_send_mail_op_waits_for_multi_before_the_cursor_moves`,
    `a_full_mailbox_parks_the_op_with_its_retcode` and
    `multi_down_leaves_the_op_queued_and_the_retry_inserts_it_once` (065's names for the three
    planned relay tests).
  - DONE, dead letters: `DeadLetter` and the dead list messages in
    `crates/open-shen-transport/proto/dbgate.proto`, the park step in `save/offline.rs`; tests
    `a_rejected_offline_op_is_parked_before_the_cursor_passes_it`,
    `a_failed_park_leaves_the_cursor_before_the_op`; dbgate and the operator side are PLT-116.
  - DONE, metrics: `open_shen_game_save_sealed_bytes` for `player`, `block` and `home` in
    `save/queue.rs`, the three offline op counters in `save/offline.rs`.
  - STALE, removed: "Full gate". It closed the M1 slice; each later slice that built a part ran
    its own gate.
  - STALE, the 5 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under ACC-33, ACC-37 and ACC-38, all ticked there (none was run in this task). The list
    now names the catalogue features.
