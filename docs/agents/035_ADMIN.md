# Human - Admin

"New `admin` binary, gRPC"

"Chat commands, Stdin console, A separate admin CLI built for compose use"

"Permissions on accounts + API tokens"

"Own folder `src/open-shen-cli`"

"Auto-create switch, admin create, and registration page. Auto-create & admin create are useful.
Registration for production deployments."

"Custom library for everything"

"Multi-region by design"

"Account ban (sdk)"

"Region ban (uid)"

"Account/player delete"

---

# Agent - Admin

## Scope

Builds four pieces:

- `crates/open-shen-transport/proto/admin.proto` and `open_shen_transport::admin`: the admin
  operations as broker messages, the `AdminRouter` that sends each to the server that owns it,
  permission nodes per operation, the grant guard (a caller grants only nodes it holds, to an
  account whose current set it covers), and the audit, as a log line and a row in sdk's audit
  table. Both frontends (034's chat and stdin, this plan's gRPC) go through it.
- `crates/open-shen-admin-api`: the gRPC schema and its tonic and prost generated code, shared by
  the admin server and the CLI only.
- `src/open-shen-admin`: the regional admin server: tonic service over TLS (plaintext only on a
  loopback address), bearer token auth, permission checks, translation to router calls, gRPC
  status mapping.
- `src/open-shen-cli`: the operator CLI over the gRPC API, for Compose deployments.

Operations beyond the game ones: account and player bans, deletes and reactivation, the bulk
permission replace, runtime maintenance windows (written to sdk's settings for dispatch), audit
reads, export and an import that replaces the whole player, moderation verdicts and charge-backs
as offline ops, the offline op dead-letter list (list, show, replay, discard), calendar entries,
global mail, the live quest report, and protocol remaps and runtime schemas on the region's
gates.

Human decisions this plan implements, in the ledger's words: a new admin binary serves gRPC
(tonic) and translates to broker requests, and the in-game console and commands are clients of
the same admin operations; chat commands, a stdin console and a separate admin CLI for Compose
deployments; accounts carry a permission set stored by sdk, and gRPC authenticates with static
bearer tokens from config, each bound to a permission set; the CLI is its own crate in
`src/open-shen-cli` over a small shared admin API proto crate; accounts are auto-created behind a
switch, created by admin, or registered on a page; internal protos use the custom library and only
the gRPC admin API uses prost; every server but sdk and dispatch belongs to a region; account bans
(timed or permanent, online sessions kicked; refused at the game server connection, not at sdk
login, by human answer 023#ban-vs-login), region bans of a uid (refused
at token exchange with the black-uid retcode) and soft deletes of accounts and players (grace
period, reactivation, then purge) are admin operations.

Left to other plans: commands, the chat contact and the game-side executor (`034_GAME_COMMANDS`);
accounts, the settings and audit tables (`023_SDK_ACCOUNTS`); permission matching
(`003_TYPES`); what dispatch does with a maintenance window (`025_DISPATCH`); the operations'
owners (node `028_NODE`, dbgate `029_DBGATE`, multi `036_MULTI_SERVICES`); config loading, the bootstrap and the
all-in-one binary (`022_SERVER_FACADE`); Compose files (`038_COMPOSE_DEPLOY`).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker::{request, publish}`, `Rpc`, `Rpc::to`, `PartitionRpc::to`,
  `Topic`, `Scope`, `Region`, `ServerId`, `BrokerError`, `Context`. Catalogue rows this plan owns:
  `G.sdk.account.create`, `G.sdk.account.set_permissions`, `R.game.{id}.admin.command`,
  `R.game.server.announce`; it adds `R.game.{id}.admin.run` (addressed to one game that
  registered the command) and renames the announce message to `ServerAnnounce` (the client's
  `ServerAnnounceNotify` is a different message). Admin serves nothing on the broker (011 note).
- `023_SDK_ACCOUNTS`: `CreateAccountReq { username, email, password, permissions }`,
  `SetPermissionsReq { account_id, permissions }`, `GetAccountReq` (a oneof of `account_id` and
  `username`), `AccountInfo` (with `banned_until_ms`, `ban_reason`, `deleted_at_ms`), the
  retcodes; `BanAccountReq { account_id, until_ms, reason }` on `G.sdk.account.ban`,
  `AccountIdReq { account_id }` on `G.sdk.account.{unban,delete,reactivate}`, both answered with
  `AccountRsp { retcode, account, reason }`. sdk publishes `G.sdk.account.changed` after each,
  and the gate (027) and the game (031) kick the account's sessions from it; the purge after the
  grace is sdk's own. Also `ReplacePermissionsReq { from, to }` on `G.sdk.account.replace_permissions`,
  `PutSettingReq` on `G.sdk.setting.put`, `AuditEntry` with `AppendAuditReq` on
  `G.sdk.audit.append` and `ListAuditReq/Rsp` on `G.sdk.audit.list`.
- `025_DISPATCH`: `open_shen_transport::settings::{StopServerWindow, maintenance_key}`.
- `003_TYPES`: `PermissionNode`, `PermissionSet::{parse, all, allows, covers, to_db_string}` with
  its grammar, negated nodes included (`*`, `word.word`, a trailing `.*`, a leading `-` that
  negates the node), and its serde string form (`"player.*,-player.delete,server.announce"`). A
  negated node always wins in `allows`, so `*,-admin.*` is everything except admin. The grant
  guard calls `PermissionSet::covers(&caller, &granted)`: every plain node of the granted set lies
  inside one plain node of the caller's set and shares no concrete node with any negated node of
  the caller's set; negated nodes of the granted set are always covered.
- `028_NODE`: `LocatePlayersReq/Rsp`, `PlayerLocation`, `PlayerPresence`,
  `KickPlayerReq/Rsp`, `OnlineCountReq/Rsp`, `ListServersReq/Rsp`, `ServerInfo`;
  `R.node.player.hold`, `HoldLoginsReq { uid, hold_ms }` to `HoldLoginsRsp { retcode }` (`SUCC`,
  or `ANOTHER_LOGIN` while the uid is online), refusing new logins of the uid until it expires
  (at most 60 s; a second hold extends it); and the per-server command lists each game reports
  (`034_GAME_COMMANDS`), read through `R.node.command.servers`, `CommandServersReq { name }` to
  `CommandServersRsp { retcode, repeated uint32 server_ids }`, lowest id first.
- `029_DBGATE`: `FindPlayerReq/Rsp`, `PlayerRowSummary`, `LoadPlayerReq/Rsp`,
  `LoadBlocksReq/Rsp`, `ImportPlayerReq`, `ImportBlocksReq`, `ImportPlayerRsp`, `SaveResult`;
  the staged import subjects `R.dbgate.player.import.{begin,blocks,commit}`, each of which takes
  the node hold itself first and answers `ANOTHER_LOGIN` when the uid cannot be held offline;
  the dead-letter subjects
  `R.dbgate.offline_op.dead.list` and `R.dbgate.offline_op.dead.delete` (015's messages);
  `BanUidReq { uid, until_ms, reason }` on `R.dbgate.player.ban`, `UidReq { uid }` on
  `R.dbgate.player.{unban,delete,reactivate}`, both answered with `UidStandingRsp`. dbgate purges
  deleted players itself after the grace.
- `036_MULTI_SERVICES`: subjects of the form `R.multi.{part}.*`, where `{part}` is the partition
  that owns the target uid for a per-uid call and `PartitionMap::REGION` (0) for a region-wide one,
  from `open_shen_transport::multi::PartitionMap::{from_servers, of_uid, REGION}`; the router reads
  the map with `from_servers` over node's server list. Per uid: `AddOfflineOpReq { uid, op,
  request_id }` on `offline_op.add` (answered `{ retcode, seq, duplicate }`), `SendMailReq` on
  `mail.send` (uid, title, content, sender, items, expiry, as 036 defines them). Partition 0:
  `SendGlobalMailReq` (with `created_before_ms`, accounts created at or after it never receive the
  mail) on `mail.global.send`, `RevokeGlobalMailReq` on `mail.global.revoke`, and the calendar's
  `activity.calendar.set` and `activity.calendar.remove` with `SetCalendarEntriesReq { repeated
  CalendarEntryBin entries }` and `RemoveCalendarEntriesReq { repeated CalendarKeyBin keys }` (both
  answered `{ retcode, revision }`), where `CalendarEntryBin { kind, id, ref_id, begin_ms, end_ms,
  repeated EntryConditionBin conditions, bytes payload, origin }`, `EntryConditionBin { uint32
  kind, repeated uint32 params }`, `CalendarKeyBin { kind, id }` and `CalendarKind` (`Activity` 1,
  `GachaBanner` 2, `BattlePassSeason` 3).
- `064_FEATURE_SHOP`: `grant_product(world, player, Product)`, run by 034's executor for
  `GrantProductOp`; purchases are granted by admin command only.
- `015_SAVE_FORMAT`: `OfflineOp { grant_items, audit_result, charge_back }`, `GrantItems`,
  `AuditResult { kind, content, pass }` with `AuditKind` (054's op), `ChargeBack { currency,
  amount, reason }` (055's op), the dead-letter messages `ListDeadOfflineOpsReq/Rsp`,
  `DeadOfflineOp`, `DeleteDeadOfflineOpReq/Rsp`, and the replay order.
- `010_INTERNAL_MESSAGES`: `ItemCount` from the common package `open_shen.common`
  (`open_shen/common.proto`, crate `open-shen-common`).
- `006_PROTOBUF_RUNTIME`: `Message::to_json` (unknown fields as base64), for showing a parked op.
- `026_GATE_SESSION`: `R.gate.{id}.proto.remap`, `R.gate.{id}.proto.clear_remaps` and
  `R.gate.{id}.proto.load_schema` with `ProtoRemapReq/Rsp`, `ProtoClearRemapsReq/Rsp` and
  `ProtoLoadSchemaReq/Rsp` (`gate.proto`), each running `Version::remap`, `clear_remaps` or
  `load_schema` on one gate.
- `058_QUEST_CORE`: `report_live`, `render_text`, `render_json`, run by the game (034's
  executor) for `QuestReportOp`; `force` on a quest accept is 058's `Gate::Skip`.
- `062_FEATURE_ACTIVITY`, `063_FEATURE_GACHA`, `064_FEATURE_SHOP`: what a calendar entry means
  for their kinds: an `Activity` entry's schedule id, activity and conditions (062, every one must
  hold), a `GachaBanner` entry's banner schedule id, `GachaBanner` row, conditions and
  `BannerOverridesBin` payload (063), and a `BattlePassSeason` entry's season id and
  `BattlePassScheduleExcelConfigData` row (064). Condition kinds are 017's `NewActivityCondType`
  codes for both kinds that take them.
- `034_GAME_COMMANDS`: executes `AdminCommandReq` and `RunCommandReq` on game servers.
- `022_SERVER_FACADE`: `AdminConfig` under `[admin]`, `pub async fn run(config, broker,
  shutdown)`, `bootstrap::main` for both binaries' exit codes.
- `003_TYPES`: `Uid`, `AccountId`, `Retcode`.
- Crates, checked on crates.io 2026-11-16: `tonic` 0.14.9 (features `tls-ring`, and
  `tls-native-roots` in the CLI), `tonic-prost` 0.14.9, `tonic-prost-build` 0.14.9, `prost`
  0.14.6, `protox` 0.10.0, `clap` 4.6.7 (`derive`, `env`), `serde` and `serde_json` 1.0.154,
  `time` 0.3.55 (the generated certificate's validity), `rcgen` 0.14.10 (the workspace's
  `default-features = false`, `crypto`, `ring`, plus `pem`, so ring, the workspace's rustls
  provider, serves the admin server too; it installs ring as the process default because other
  crates link aws-lc into rustls). No `protoc` is
  needed: `protox::compile` yields a `FileDescriptorSet` that `tonic_prost_build::configure()
  .compile_fds` accepts.

## Design

### Crate layout

```
crates/open-shen-transport/
  proto/admin.proto       internal admin messages, package open_shen.transport
  src/admin/mod.rs        Caller, AdminRequest, AdminOutcome, AdminError
  src/admin/router.rs     AdminRouter
  src/admin/nodes.rs      op_node, required_nodes, check_grant
  src/admin/audit.rs      the audit line and the AppendAuditReq write
crates/open-shen-admin-api/
  build.rs                protox + tonic_prost_build, serde derives
  proto/admin_api.proto   package open_shen.admin.v1
  src/lib.rs              pub mod v1 { tonic::include_proto!("open_shen.admin.v1"); }
src/open-shen-admin/
  src/main.rs             bootstrap::main(ServiceKind::Admin, load_config, run)
  src/lib.rs              run, AdminConfig, AdminServerError
  src/auth.rs             TokenAuth interceptor, TokenCaller, constant_time_eq
  src/tls.rs              AdminTlsConfig, load or generate the certificate
  src/service.rs          impl AdminService for Admin
  src/convert.rs          v1 messages <-> transport admin messages
  src/status.rs           AdminError -> tonic::Status
src/open-shen-cli/
  src/main.rs             parse, connect, dispatch, exit code
  src/args.rs             clap derive tree
  src/output.rs           text and JSON printing
```

The router sits in transport (agent) because both the game (034's chat and stdin) and the admin
server need it, it holds only broker calls, and the messages it sends are already transport's. It
names only transport and types (001): export and import travel as transport's own
`ExportedPlayer` message with plain fields (`bytes`, `uint32 data_version`), and the admin
server's `convert.rs` turns them into the API's `PlayerExport` and 014's `DataVersion`. tonic
and prost stay in `open-shen-admin-api`.

### Internal messages (`admin.proto`)

```proto
syntax = "proto3";
package open_shen.transport;

import "open_shen/common.proto";   // ItemCount (010)
import "offline_op.proto";   // AuditResult, ChargeBack (015)

message CallerInfo {
  oneof who {
    uint32 player_uid = 1;          // chat command
    uint32 console_server_id = 2;   // stdin of that game server
    string token_name = 3;          // gRPC
  }
}

message GrantItemsOp { repeated open_shen.common.ItemCount items = 1; }
// scene_id 0: the current scene
message TeleportOp { uint32 scene_id = 1; float x = 2; float y = 3; float z = 4; }
enum SpawnKind { SPAWN_KIND_NONE = 0; SPAWN_KIND_MONSTER = 1; SPAWN_KIND_GADGET = 2; }
message SpawnOp {
  SpawnKind kind = 1; uint32 id = 2; uint32 count = 3; uint32 level = 4;
  repeated uint32 affixes = 5;   // monster only, official GM -X
}
message SetPropOp { string prop = 1; int64 value = 2; }
enum QuestAction {
  QUEST_ACTION_NONE = 0; QUEST_ACTION_ACCEPT = 1; QUEST_ACTION_FINISH = 2; QUEST_ACTION_CLEAR = 3;
}
// force: accept past the startability gate (058's Gate::Skip); clear: quest_id is a main id
message QuestOp { QuestAction action = 1; uint32 quest_id = 2; bool force = 3; }
// main_id 0: every main quest
message QuestReportOp { bool json = 1; uint32 main_id = 2; }
message HealOp {}
message KickOp {}
message OnlineCountOp {}
message AnnounceOp { string text = 1; uint32 seconds = 2; }
message SendMailOp {
  string title = 1; string content = 2; string sender = 3;
  repeated open_shen.common.ItemCount items = 4; uint32 expire_days = 5;
  uint32 item_limit_type = 6;   // 0: none, as official muip mails
}
message CustomOp { string name = 1; repeated string args = 2; }
enum ProductKind { PRODUCT_KIND_NONE = 0; PRODUCT_KIND_MCOIN = 1; PRODUCT_KIND_CARD = 2;
  PRODUCT_KIND_BATTLE_PASS = 3; }   // battle pass: config_id ignored
message GrantProductOp { ProductKind kind = 1; uint32 config_id = 2; }   // 064's Product
message UnlockMapOp {}
message GodmodeOp { bool on = 1; }
// set: the clock reads it now; shift: added to the offset; reset: real time again
message ClockOp { oneof change { uint64 set_unix_ms = 1; int64 shift_ms = 2; bool reset = 3; } }

message AdminOp {
  oneof op {
    GrantItemsOp grant_items = 1;
    TeleportOp teleport = 2;
    SpawnOp spawn = 3;
    SetPropOp set_prop = 4;
    QuestOp quest = 5;
    HealOp heal = 6;
    KickOp kick = 7;
    OnlineCountOp online_count = 8;
    AnnounceOp announce = 9;
    SendMailOp send_mail = 10;
    CustomOp custom = 11;
    GrantProductOp grant_product = 12;
    UnlockMapOp unlock_map = 13;
    GodmodeOp godmode = 14;
    QuestReportOp quest_report = 15;
    AuditResult audit_result = 16;      // appended as an offline op
    ChargeBack charge_back = 17;        // appended as an offline op
    ClockOp clock = 18;                 // the region's sdk setting
    AvatarRenameAuditResult avatar_rename_audit_result = 19;  // appended as an offline op
    ResetAvatarRename reset_avatar_rename = 20;               // appended as an offline op
  }
}

enum AdminErrorCode {
  ADMIN_ERROR_CODE_NONE = 0;
  ADMIN_ERROR_CODE_NOT_HERE = 1;          // the game does not hold the uid; locate again
  ADMIN_ERROR_CODE_REJECTED = 2;          // the owning crate refused; game_retcode says why
  ADMIN_ERROR_CODE_UNKNOWN_COMMAND = 3;
  ADMIN_ERROR_CODE_WRONG_SERVER = 4;
  ADMIN_ERROR_CODE_BAD_ARGUMENT = 5;
  ADMIN_ERROR_CODE_PERMISSION_DENIED = 6;
  ADMIN_ERROR_CODE_PLAYER_OFFLINE = 7;    // game_retcode carries the uid's bits
  ADMIN_ERROR_CODE_NOT_FOUND = 8;
  ADMIN_ERROR_CODE_UNAVAILABLE = 9;       // message names the service
  ADMIN_ERROR_CODE_TIMEOUT = 10;          // message names the service
}

// R.game.{id}.admin.command
message AdminCommandReq { uint32 uid = 1; CallerInfo caller = 2; AdminOp op = 3; }
message AdminCommandRsp {
  int32 retcode = 1; AdminErrorCode error = 2; int32 game_retcode = 3; string message = 4;
  repeated string output = 5;
}
// R.game.{id}.admin.run
message RunCommandReq {
  CallerInfo caller = 1; string permissions = 2; uint32 target_uid = 3; string line = 4;
}
message RunCommandRsp { int32 retcode = 1; AdminErrorCode error = 2; string message = 3;
  repeated string output = 4; int32 game_retcode = 5; }
// R.game.server.announce, topic
message ServerAnnounce { string text = 1; uint32 seconds = 2; uint32 config_id = 3; }

// export and import, converted to the API's PlayerExport by the admin server
message ExportedBlock { uint32 block_id = 1; uint32 data_version = 2; bytes blob = 3; }
message ExportedPlayer {
  uint32 uid = 1; uint32 data_version = 2; string nickname = 3; uint32 level = 4;
  bytes player_blob = 5; repeated ExportedBlock blocks = 6; bool was_online = 7;
}
```

### Router (`router.rs`)

```rust
/// Who asked; `Display` is the audit form ("player 100000001", "console 1", "token ops").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caller {
    Player(Uid),
    Console { server: ServerId },
    Token(String),
}
impl From<&Caller> for CallerInfo { /* .. */ }
impl TryFrom<&CallerInfo> for Caller { /* an empty oneof is BadArgument */ }

#[derive(Clone)]
pub struct AdminRouter { broker: Broker }   // its own region is the broker's scope

pub struct AdminRequest {
    pub caller: Caller,
    pub region: Option<Region>,     // None: the router's own region
    pub target: Option<Uid>,
    pub server: Option<ServerId>,   // QuestReport: the game to ask; None: the lowest live one
    pub op: AdminOp,
}

pub struct AdminOutcome { pub lines: Vec<String> }

#[derive(Debug, thiserror::Error)]
pub enum AdminError {
    #[error("You do not have the permission {0}, which this request needs.")]
    PermissionDenied(String),
    #[error("Player {0} is offline. This command needs an online player.")]
    PlayerOffline(Uid),
    #[error("There is no {0}.")]
    NotFound(String),
    #[error("{0}")]
    BadArgument(String),
    #[error("{}", .0.refusal())]
    Rejected(Retcode),
    #[error("{0}")]
    UnknownCommand(String),
    #[error("This game server does not hold the player. Try again.")]
    NotHere,
    #[error("This request does not run on this server.")]
    WrongServer,
    #[error("The {0} is unavailable. Try again later.")]
    Unavailable(String),
    #[error("The {0} did not answer in time. Try again later.")]
    Timeout(String),
    #[error("The server failed to finish the request: {0}.")]
    Internal(String),
}

impl AdminRouter {
    pub fn new(broker: Broker) -> Self;
    pub async fn run(&self, req: AdminRequest) -> Result<AdminOutcome, AdminError>;
    /// The router sets `req.caller` from `caller`.
    pub async fn run_command(&self, caller: &Caller, region: Option<Region>, req: RunCommandReq)
        -> Result<AdminOutcome, AdminError>;
    /// A non-empty `req.permissions` passes the grant guard against an empty current set
    /// (agent pick, awaiting an answer: see Open questions).
    pub async fn create_account(&self, caller: &Caller, held: &PermissionSet, req: CreateAccountReq)
        -> Result<AccountInfo, AdminError>;
    /// `held` is the caller's own set, for the grant guard.
    pub async fn set_permissions(&self, caller: &Caller, held: &PermissionSet,
        req: SetPermissionsReq) -> Result<AccountInfo, AdminError>;
    /// Returns how many accounts changed.
    pub async fn replace_permissions(&self, caller: &Caller, held: &PermissionSet,
        req: ReplacePermissionsReq) -> Result<u32, AdminError>;
    pub async fn get_account(&self, caller: &Caller, req: GetAccountReq)
        -> Result<AccountInfo, AdminError>;
    pub async fn find_players(&self, caller: &Caller, region: Option<Region>, req: FindPlayerReq)
        -> Result<Vec<PlayerRowSummary>, AdminError>;
    pub async fn player_status(&self, caller: &Caller, region: Option<Region>, uids: Vec<Uid>)
        -> Result<Vec<PlayerLocation>, AdminError>;
    pub async fn list_servers(&self, caller: &Caller, region: Option<Region>, kind: u32)
        -> Result<Vec<ServerInfo>, AdminError>;
    pub async fn export_player(&self, caller: &Caller, region: Option<Region>, uid: Uid)
        -> Result<ExportedPlayer, AdminError>;
    /// Returns the stored data version after the import.
    pub async fn import_player(&self, caller: &Caller, region: Option<Region>, uid: Uid,
        player: ExportedPlayer, expected_data_version: u32) -> Result<u32, AdminError>;
    pub async fn ban_account(&self, caller: &Caller, req: BanAccountReq)
        -> Result<AccountInfo, AdminError>;
    /// `G.sdk.account.unban`, `.delete` or `.reactivate`.
    pub async fn account_standing(&self, caller: &Caller, change: StandingChange,
        account: AccountId) -> Result<AccountInfo, AdminError>;
    pub async fn ban_uid(&self, caller: &Caller, region: Option<Region>, req: BanUidReq)
        -> Result<UidStandingRsp, AdminError>;
    /// `R.dbgate.player.unban`, `.delete` or `.reactivate`.
    pub async fn uid_standing(&self, caller: &Caller, region: Option<Region>,
        change: StandingChange, uid: Uid) -> Result<UidStandingRsp, AdminError>;
    /// Returns the mail's id.
    pub async fn send_global_mail(&self, caller: &Caller, region: Option<Region>,
        req: SendGlobalMailReq) -> Result<u32, AdminError>;
    pub async fn revoke_global_mail(&self, caller: &Caller, region: Option<Region>,
        req: RevokeGlobalMailReq) -> Result<(), AdminError>;
    pub async fn set_calendar_entries(&self, caller: &Caller, region: Option<Region>,
        req: SetCalendarEntriesReq) -> Result<(), AdminError>;
    pub async fn remove_calendar_entries(&self, caller: &Caller, region: Option<Region>,
        req: RemoveCalendarEntriesReq) -> Result<(), AdminError>;
    pub async fn list_dead_ops(&self, caller: &Caller, region: Option<Region>,
        req: ListDeadOfflineOpsReq) -> Result<Vec<DeadOfflineOp>, AdminError>;
    /// The parked payload decoded as `OfflineOp`, in 006's JSON form.
    pub async fn show_dead_op(&self, caller: &Caller, region: Option<Region>, uid: Uid,
        seq: u64) -> Result<String, AdminError>;
    /// Returns the op's seq in the live queue and whether multi saw it as a duplicate.
    pub async fn replay_dead_op(&self, caller: &Caller, region: Option<Region>, uid: Uid,
        seq: u64) -> Result<(u64, bool), AdminError>;
    pub async fn discard_dead_op(&self, caller: &Caller, region: Option<Region>, uid: Uid,
        seq: u64) -> Result<(), AdminError>;
    /// Sends the op to every live gate of the region; one output line per gate.
    pub async fn proto_op(&self, caller: &Caller, region: Option<Region>, op: ProtoOp)
        -> Result<AdminOutcome, AdminError>;
    /// `None` clears the runtime window, so dispatch falls back to the config's.
    pub async fn set_maintenance(&self, caller: &Caller, region: Region,
        window: Option<StopServerWindow>) -> Result<(), AdminError>;
    pub async fn list_audit(&self, caller: &Caller, req: ListAuditReq)
        -> Result<Vec<AuditEntry>, AdminError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandingChange { Unban, Delete, Reactivate }

/// 026's per-gate requests.
pub enum ProtoOp {
    Remap(ProtoRemapReq),
    ClearRemaps(ProtoClearRemapsReq),
    LoadSchema(ProtoLoadSchemaReq),
}
```

Bans and deletes (human): an account ban or delete goes to sdk, which publishes
`G.sdk.account.changed`; the gate and the game kick its sessions from that, so the router sends no
kick itself. A deleted account's logins are refused at sdk; a banned account still logs in, and the
gate refuses its connection with `BLACK_UID`, the ban's end and reason (023#ban-vs-login). A uid ban
or player delete goes to the region's dbgate, which refuses the uid at token exchange (`BLACK_UID`,
or `ACCOUNT_NOT_EXIST` while deleted); after a `SUCC` the router also sends
`R.node.player.kick { uid, reason: ServerKick }`, and `NOT_ONLINE` there is not an error; any
other kick failure is `Internal("player <uid> banned, but the kick failed: <error>")` (or
`deleted`), since dbgate already took the change. A uid ban whose `until_ms` is set and already
past is `BadArgument("The ban ends in the past. Give an end in the future.")` before dbgate.
Reactivation works only inside the grace; after it, sdk and dbgate have purged the row and answer
`ACCOUNT_NOT_EXIST`, which is `NotFound`. `until_ms` 0 is permanent.

```rust
```

`run` routes by op:

| Op | Needs target | Route | Offline target |
|---|---|---|---|
| `GrantItems` | yes | locate; online: `R.game.{game}.admin.command` | `R.multi.{part}.offline_op.add` with `OfflineOp { grant_items }`; "queued for next login" |
| `Teleport`, `Spawn`, `SetProp`, `Quest`, `Heal` | yes | locate; online: game | `PlayerOffline` |
| `Custom` | yes | locate; online on game G: `R.node.command.servers { name }`; G listed: game G; else `UnknownCommand("<name> is not registered on game <G>")`, nothing sent | `PlayerOffline` |
| `AuditResult`, `ChargeBack` | yes | `R.multi.{part}.offline_op.add` with `OfflineOp { audit_result }` or `{ charge_back }`; multi pushes it to an online player's game | same; applied at the next login |
| `QuestReport` | no | `R.game.{id}.admin.command` (uid 0) to `server`, else the lowest live game in `R.node.server.list`; the game renders 058's `report_live` as text or JSON | none |
| `Kick` | yes | `R.node.player.kick { uid, reason: ServerKick }` | `NOT_ONLINE` is `PlayerOffline` |
| `SendMail` | yes | `R.multi.{part}.mail.send` (multi stores it either way) | same |
| `GrantProduct` | yes | locate; online: game (064's `grant_product`) | `PlayerOffline` |
| `UnlockMap`, `Godmode` | yes | locate; online: game (034) | `PlayerOffline` |
| `OnlineCount` | no | `R.node.player.count` | none |
| `Announce` | no | publish `R.game.server.announce` with a random nonzero `config_id` | none |
| `Clock` | no | `G.sdk.setting.list` for `clock/<region>`, then `G.sdk.setting.put` of the new offset (below) | none |

`Clock` (034's `time`) moves the region's game clock. `ClockOp.change` is `set_unix_ms` (the
clock reads that instant now), `shift_ms` (added to the current offset) or `reset`. The router
needs a region scope (`BadArgument("The clock belongs to a region. Name one.")` otherwise),
lists sdk's `clock/<region>` setting (transport's `ClockSetting { offset_ms }`; absent is 0),
computes the new offset against its own real clock (`admin::clock::next_offset`), refuses one
whose clock would read before 1970 or past `u32::MAX` seconds (the client keeps times in `u32`
seconds), and puts it, an offset of 0 as the empty value that deletes the setting, so real time leaves only 023's
empty-value row, which no list returns. It answers `The clock of region <r> now reads <RFC
3339>, <n> seconds ahead of real time.` (or behind, or in step), plus, when the offset went
down, `Times saved at the later clock, such as cooldowns, wait out the difference.` and
`Connected 7.2 clients keep forward-dated state, such as the resin dialog throttle, until they
restart.` (human, 11-24-2026: "ADD a warning line to the clock/time console reply on a backward
move"). A stored value
that does not read logs at `warn!` and counts as unknown: `set` and `reset` still write (no
warning line, the old offset unknown), `shift` is refused with `Internal`. Two shifts at once may
lose one: the list and the put are two sdk calls and sdk's settings store has no compare-and-set
(known; an operator tool, one writer at a time). Every game reads the
setting at start and every 60 s and follows `G.sdk.setting.changed` between (030). sdk lets games
list and put settings for this (023, agent).

Online means `PLAYER_PRESENCE_ONLINE` in `LocatePlayersRsp`. `PLAYER_PRESENCE_SAVE_WAIT` and
absent are offline. A game
answering `NOT_HERE` (the player moved between locate and call, for example a co-op transfer) gets
one more locate and call; a second `NOT_HERE` is `PlayerOffline` (agent), so a grant is queued.
A queued grant carries a random nonzero `request_id` and is resent once under it when the add
times out or multi answers `Unavailable` (op maybe queued), so dbgate queues it once (agent).

`run_command` routes to a game that registered the command (each game reports its command list to
node, 034): the first word of `line` is the command name; `R.node.command.servers { name }` lists
the games that have it; none is `UnknownCommand` without calling any game. When `target_uid` is
online on one of the listed games, that game gets it; otherwise the lowest server id. The game
parses the line with its registry, checks the carried permissions, then calls `run` itself (034).

Multi subjects take the `R.multi.{part}.*` form: `SendMail`, an offline `GrantItems`,
`AuditResult`, `ChargeBack` and a dead-letter replay go to the partition that owns the target
uid (`PartitionMap::of_uid`); global mail and calendar entries go to `PartitionMap::REGION`.
The map comes from `PartitionMap::from_servers` over node's server list, and each route is
011's `PartitionRpc::to(&scope, part.0)`. Global mail carries
`created_before_ms`; the router sets it to the send time when the caller leaves it 0, so accounts
created later never receive the mail (036's official filter).

`AuditResult` is the endpoint the operator's moderation service calls with its verdict on a
nickname or signature (054: the outbound audit callout only acknowledges, and the verdict comes
back as this offline op, so an offline or moved player still gets it). The service holds a token
with `admin.player.audit` and calls `RunOp` with `audit_result`, or with
`avatar_rename_audit_result` for an item rename (056); `reset_avatar_rename` clears a set
avatar name under `admin.player.rename`, both appended as offline ops. `ChargeBack` takes a
currency's item id and an amount and leaves `reason` 0; 055's handler takes it even past zero
into debt.

Calendar entries: `set_calendar_entries` sends one `SetCalendarEntriesReq` to partition 0;
multi sets each entry's `origin` to operator and replaces an entry with the same kind and id.
The kinds are 036's `CalendarKind`:

| Kind | `id` | `ref_id` | Conditions | Payload |
|---|---|---|---|---|
| `Activity` | activity schedule id | activity id | 062's | none |
| `GachaBanner` | banner schedule id (`gacha_schedule_id`) | `GachaBanner` row | 063's | 063's `BannerOverridesBin`, or empty for the row's lists |
| `BattlePassSeason` | season id | `BattlePassScheduleExcelConfigData` row | none | none |

The router checks what multi checks, `begin < end` and a known kind, and passes conditions and
payload through untouched; the game crate that owns the kind checks the rest when it applies the
calendar, logging and skipping an entry it cannot use. `remove_calendar_entries` removes by kind
and id.

Dead-letter list (015's parked offline ops, served by dbgate):

- list: `R.dbgate.offline_op.dead.list` with the uid filter and the `(after_uid, after_seq)`
  cursor, printed one line per op: uid, seq, kind, parked time, reason. A `limit` of 0 asks for
  dbgate's cap of 100; the CLI asks 100 by default and ends a full page with the next cursor.
- show: read the one row with `dead.list { uid, after_uid: uid, after_seq: seq - 1, limit: 1 }`;
  no row, or a first row with another seq, is `NotFound("dead op <seq> for player <uid>")`.
  The payload is decoded as `OfflineOp` and printed through 006's JSON output
  (`Message::to_json`, unknown fields as base64); a payload that does not decode prints as base64
  with the decode error.
- replay: the same read, then `R.multi.{part}.offline_op.add { uid, op, request_id:
  replay_request }`, then `R.dbgate.offline_op.dead.delete { uid, seq }`, run back to back with
  nothing in between (015's order: a retried replay reuses the request id and appends once). A
  payload that does not decode is `BadArgument("Dead op <seq> for player <uid> does not decode, so
  it cannot be replayed. Discard it with offline-op dead discard <uid> <seq>.")`.
- discard: `dead.delete` alone; `deleted = false` is `NotFound`.

Protocol remaps (026): `proto_op` lists the region's live gates with `R.node.server.list` and
sends the request to each `R.gate.{id}.proto.<op>` in server id order, so every gate reads the
same numbering. One gate failing does not stop the rest: each gate gets a line (`Gate 1 applied the
remaps for v72.`, `Gate 2 could not apply the remaps for v72: <gate's error>.`, a sentence error
after a period instead, a refusal without text as `The gate refused it (<retcode>).`, load
warnings indented below), and the audit outcome counts the failures.
When every gate fails, the call is `BadArgument` with the lines joined by a space, or
`Unavailable("gate")` when every failure was unavailable or timed out, so a script can retry.
Dispatch, which also encodes per version, is not reached; a `RegionInfo` remap belongs in the
protocol repository.

Grant guard (`check_grant`): `set_permissions` and `replace_permissions` first require
`held.covers(&new_set)` and `held.covers(&current_set)`, so nobody strips or replaces the set of
an account more privileged than itself. For `set_permissions` the current set is the target
account's, read with `G.sdk.account.get` before the write; for a bulk replace the new set is `to`
and the current set is `from` (human ruling). A miss is `PermissionDenied` naming the first
uncovered node, audited like any refusal. A typed set that does not parse is `BadArgument`
naming the bad node and what to write (`AdminError::typed_set`); a target's stored set that does
not parse is `Internal`, its parse error logged at `warn!`. Denials in either set never need cover, since they only
take power away. A console caller holds what 034 gives the console. Besides the
gRPC methods, 034's chat and stdin `permission` command (node `admin.account.permissions`) calls
`set_permissions` and `replace_permissions`.

Cross-region: when `region` names another region, every call uses `Rpc::to(Scope::Region(r))`,
or `PartitionRpc::to` with that scope for multi (011); sdk calls are global already.

Timeouts: the broker's 5 s per hop; `NoResponders` maps to `Unavailable(service)`, `Timeout` to
`Timeout(service)`, `Remote { status: BadRequest }` to `BadArgument`, other remote failures to
`Internal`.

### Export and import

```proto
// in admin_api.proto (the file format the CLI writes is this message, protobuf encoded)
message PlayerExport {
  uint32 format = 1;                 // 1
  uint32 uid = 2;
  uint32 data_version = 3;
  string nickname = 4;
  uint32 level = 5;
  bytes player_blob = 6;             // sealed, as stored (015)
  repeated ExportBlock blocks = 7;
  uint64 exported_at_ms = 8;
}
message ExportBlock { uint32 block_id = 1; uint32 data_version = 2; bytes blob = 3; }
```

Export: `R.dbgate.player.load` and `block.load` pages into an `ExportedPlayer`; it reads the
last saved state, so an online player's unsaved minute is not in it (`was_online` says so).

Import (`uid`, the `ExportedPlayer`, `expected_data_version`), in this order:

1. `export.uid != uid` is `BadArgument`: a sealed blob is opened against its own uid (015), and
   re-sealing for another uid is not offered. A block id 0 or one listed twice in the export is
   `BadArgument("The export holds a block with id 0.")` or `("The export holds block <id> twice.")`.
2. `R.node.player.hold { uid, hold_ms: 30000 }`; node refuses an online, pending or save-wait
   uid with `ANOTHER_LOGIN`, which is `BadArgument("Player <uid> must be offline to import a
   save.")`; any other refusal is `Unavailable("node")`.
3. `R.node.player.locate`; anything but absent or `PLAYER_PRESENCE_OFFLINE` is the same
   `BadArgument` (a second guard, since a granted hold means offline).
4. `R.dbgate.player.import.blocks { uid, expected_data_version, blocks, check_only: true }` for
   every 16 exported blocks, in export order: dbgate verifies every blob and writes nothing, so a
   bad blob anywhere in the export is refused before any block is written.
5. `R.dbgate.player.import.begin { uid, expected_data_version, nickname, level, blob, block_ids }`
   with every exported id: dbgate checks the version, the ids and the record blob and writes
   nothing.
6. The same pages again without `check_only`, so no request nears the broker cap however large
   the save.
7. `R.dbgate.player.import.commit`, the begin's request: dbgate deletes the stored blocks
   `block_ids` does not name and writes the row last. Its `stored_data_version`,
   `expected_data_version + 1`, is what the import returns.
   Each step's answer maps the same way: `STALE` is
   `BadArgument("The save changed since the export. Pass its current version.")`; `REJECTED` is
   `BadArgument("The save failed verification, so nothing was written.")`; `ANOTHER_LOGIN`
   (dbgate's own hold) is step 2's `BadArgument`; `FailStatus::Unavailable` (node unreachable or
   a full lane) is `Unavailable("node or dbgate")`; `FailStatus::Internal` is `Internal` with
   dbgate's text, such as `block <id> moved during import, rerun`. Each step waits 30 s, past the 5 s
   broker default. The first refusal stops the import. Every check that depends on the export alone
   runs before the first write; a failure after it (a timeout, a moved block, dbgate or node going
   away) leaves the row at `expected` over some imported blocks, since the row is written last and
   the store has no transaction, so the operator reruns the same import to finish it. The admin
   never calls `block.save`, which stays game only.
8. The hold expires by itself; the next login loads the imported save.

Two imports of one uid at the same time are not supported and not guarded: the steps carry no
import identity, so their pages can interleave and the first commit wins over a mix of both
exports. Import is operator-only; run one import per player at a time
(`docs/release/KNOWN_ISSUES.md`).

### Permission nodes (`nodes.rs`)

```rust
/// The node an op needs; game ops share 034's command nodes; `None` for `Custom`.
pub fn op_node(op: &admin_op::Op) -> Option<&'static str>;
/// The op's node, plus "<node>.others" when the target is not the caller's own uid;
/// `OnlineCount` and `Announce` ignore the target, so they never need `.others`.
pub fn required_nodes(caller: &Caller, op: &admin_op::Op, target: Option<Uid>)
    -> Vec<PermissionNode>;
/// The grant guard; a miss is `PermissionDenied` naming the first uncovered node.
pub fn check_grant(held: &PermissionSet, granted: &PermissionSet, current: &PermissionSet)
    -> Result<(), AdminError>;
```

| Operation | Node |
|---|---|
| grant, teleport, spawn, setprop, quest, heal, kick, online count, announce, mail, recharge, unlock map, godmode | `command.give`, `command.tp`, `command.spawn`, `command.setprop`, `command.quest`, `command.heal`, `command.kick`, `command.list`, `command.announce`, `command.mail`, `command.recharge`, `command.unlockmap`, `command.godmode` |
| custom | `CommandSpec.node` (checked by the game in `run_line`) |
| quest with `force` | `command.quest` and `command.quest.force` (058) |
| quest report | `command.questreport` (058, the console's `quest-report --live` node) |
| clock | `command.time` (034's `time`) |
| moderation verdict (`audit-result`) | `admin.player.audit` |
| item rename verdict (`rename-audit-result`) | `admin.player.audit` |
| rename reset (`rename-reset`) | `admin.player.rename` |
| charge-back | `admin.player.chargeback` |
| dead-letter list, show | `admin.offline_op.read` |
| dead-letter replay | `admin.offline_op.replay` |
| dead-letter discard | `admin.offline_op.discard` |
| create account | `admin.account.create` |
| set permissions | `admin.account.permissions` |
| get account | `admin.account.read` |
| find players, player status, list servers | `admin.player.find`, `admin.player.status`, `admin.server.list` |
| export, import | `admin.player.export`, `admin.player.import` |
| account ban, unban | `admin.account.ban` |
| account delete, reactivate | `admin.account.delete` |
| bulk permission replace | `admin.account.permissions` |
| maintenance window set, clear | `admin.region.maintenance` |
| audit read | `admin.audit.read` |
| uid ban, unban | `admin.player.ban` |
| player delete, reactivate | `admin.player.delete` |
| global mail send, revoke | `admin.mail.global` |
| calendar entry set, remove (activity, gacha banner and battle pass kinds) | `admin.activity.calendar` |
| protocol remap, clear remaps | `admin.proto.remap` |
| protocol schema load | `admin.proto.schema` |
| `/api/v1` key create | `admin.api_key.create`, and the token must hold `*` |
| `/api/v1` key list | `admin.api_key.read` |
| `/api/v1` key revoke | `admin.api_key.revoke` |
| run a command line | `admin.run`, then the command's own nodes |

`.others` applies to the `command.*` nodes only; an `admin.*` node always acts on someone else.
A token caller has no uid, so every targeted command op needs `.others` too. A token meant for full
control holds `*`; `*,-admin.*` is everything but admin. `admin.account.permissions` grants only
what its holder already holds (the grant guard above), so it is not a way to full control.

### Audit (`audit.rs`)

Every router method ends with one line and one row:

```rust
info!(target: "audit", caller = %caller, op = name, region = %region, target = ?uid,
      outcome = %outcome);   // "ok", or the AdminError's display

impl AdminRouter {
    /// Sends `AppendAuditReq` to sdk; a failure logs `warn!` with the entry and never fails the op.
    pub async fn audit(&self, entry: AuditEntry);
}
```

- The row goes to sdk's `admin_audit` table (023) over `G.sdk.audit.append`: one global table
  with a `region` column, so every region's operations are one query away. sdk keeps rows for
  `sdk.audit_keep_days`.
- The append is awaited after the op's answer is known and before the router returns, so the
  frontend's reply never precedes its row; the broker's 5 s timeout bounds the wait.
- Refusals by a frontend's permission check, and commands a frontend runs without the router
  (034's local commands), are logged and written to the audit table the same way, by the
  frontend through `AdminRouter::audit`, before it replies. Passwords and blobs never appear; `CreateAccount` records the
  username only, and a setting's value is not copied into `outcome`.
- Reading is `list_audit` (`admin.audit.read`), newest first, filtered by time range, caller and
  target uid.

### gRPC API (`admin_api.proto`)

```proto
syntax = "proto3";
package open_shen.admin.v1;

service AdminService {
  rpc CreateAccount(CreateAccountRequest) returns (AccountReply);
  rpc SetPermissions(SetPermissionsRequest) returns (AccountReply);
  rpc GetAccount(GetAccountRequest) returns (AccountReply);
  rpc FindPlayers(FindPlayersRequest) returns (FindPlayersReply);
  rpc GetPlayerStatus(PlayerStatusRequest) returns (PlayerStatusReply);
  rpc RunOp(RunOpRequest) returns (OpReply);
  rpc RunCommand(RunCommandRequest) returns (OpReply);
  rpc ListServers(ListServersRequest) returns (ListServersReply);
  rpc ExportPlayer(ExportPlayerRequest) returns (PlayerExport);
  rpc ImportPlayer(ImportPlayerRequest) returns (ImportPlayerReply);
  rpc BanAccount(BanAccountRequest) returns (AccountReply);
  rpc UnbanAccount(AccountIdRequest) returns (AccountReply);
  rpc DeleteAccount(AccountIdRequest) returns (AccountReply);
  rpc ReactivateAccount(AccountIdRequest) returns (AccountReply);
  rpc BanPlayer(BanPlayerRequest) returns (PlayerStandingReply);
  rpc UnbanPlayer(PlayerIdRequest) returns (PlayerStandingReply);
  rpc DeletePlayer(PlayerIdRequest) returns (PlayerStandingReply);
  rpc ReactivatePlayer(PlayerIdRequest) returns (PlayerStandingReply);
  rpc SendGlobalMail(SendGlobalMailRequest) returns (GlobalMailReply);
  rpc RevokeGlobalMail(RevokeGlobalMailRequest) returns (Empty);
  rpc SetCalendarEntries(SetCalendarEntriesRequest) returns (Empty);
  rpc RemoveCalendarEntries(RemoveCalendarEntriesRequest) returns (Empty);
  rpc ListDeadOps(ListDeadOpsRequest) returns (ListDeadOpsReply);
  rpc ShowDeadOp(DeadOpRequest) returns (DeadOpJson);
  rpc ReplayDeadOp(DeadOpRequest) returns (ReplayDeadOpReply);
  rpc DiscardDeadOp(DeadOpRequest) returns (Empty);
  rpc RemapProto(RemapProtoRequest) returns (OpReply);
  rpc ClearProtoRemaps(ProtoVersionRequest) returns (OpReply);
  rpc LoadProtoSchema(LoadProtoSchemaRequest) returns (OpReply);
  rpc ReplacePermissions(ReplacePermissionsRequest) returns (ReplacePermissionsReply);
  rpc SetMaintenance(SetMaintenanceRequest) returns (Empty);
  rpc ClearMaintenance(RegionRequest) returns (Empty);
  rpc ListAudit(ListAuditRequest) returns (ListAuditReply);
}

message Empty {}
message Account { uint32 account_id = 1; string username = 2; string permissions = 3;
  uint64 created_at_ms = 4; reserved 5; uint64 banned_until_ms = 6; string ban_reason = 7;
  uint64 deleted_at_ms = 8; }
message BanAccountRequest { uint32 account_id = 1; uint64 until_ms = 2; string reason = 3; }
message AccountIdRequest { uint32 account_id = 1; }
message BanPlayerRequest { string region = 1; uint32 uid = 2; uint64 until_ms = 3;
  string reason = 4; }
message PlayerIdRequest { string region = 1; uint32 uid = 2; }
message PlayerStandingReply { uint32 uid = 1; uint64 banned_until_ms = 2; uint64 deleted_at_ms = 3;
  uint64 purge_after_ms = 4; }
// mail and calendar fields mirror 036's SendGlobalMailReq and CalendarEntryBin
message SendGlobalMailRequest { string region = 1; SendMail mail = 2; uint64 begin_at_ms = 3;
  uint64 end_at_ms = 4; uint64 created_before_ms = 5; }   // 0: the send time
message GlobalMailReply { uint32 id = 1; }
message RevokeGlobalMailRequest { string region = 1; uint32 id = 2; }
enum CalendarKind { CALENDAR_KIND_UNSPECIFIED = 0; CALENDAR_KIND_ACTIVITY = 1;
  CALENDAR_KIND_GACHA_BANNER = 2; CALENDAR_KIND_BATTLE_PASS_SEASON = 3; }   // 036's codes
message CalendarCondition { uint32 kind = 1; repeated uint32 params = 2; }   // NewActivityCondType
message CalendarEntry { CalendarKind kind = 1; uint32 id = 2; uint32 ref_id = 3;
  uint64 begin_at_ms = 4; uint64 end_at_ms = 5; repeated CalendarCondition conditions = 6;
  bytes payload = 7; }
message SetCalendarEntriesRequest { string region = 1; repeated CalendarEntry entries = 2; }
message CalendarKey { CalendarKind kind = 1; uint32 id = 2; }
message RemoveCalendarEntriesRequest { string region = 1; repeated CalendarKey keys = 2; }
message ListDeadOpsRequest { string region = 1; uint32 uid = 2; uint32 after_uid = 3;
  uint64 after_seq = 4; uint32 limit = 5; }
message DeadOp { uint32 uid = 1; uint64 seq = 2; uint32 kind = 3; string reason = 4;
  uint64 created_at_ms = 5; uint64 parked_at_ms = 6; uint32 payload_bytes = 7; }
message ListDeadOpsReply { repeated DeadOp ops = 1; }
message DeadOpRequest { string region = 1; uint32 uid = 2; uint64 seq = 3; }
message DeadOpJson { string json = 1; }
message ReplayDeadOpReply { uint64 seq = 1; bool duplicate = 2; }
message ProtoRemapEntry { string message = 1; string field = 2; uint32 number = 3; }
message RemapProtoRequest { string region = 1; string version = 2;
  repeated ProtoRemapEntry entries = 3; }
message ProtoVersionRequest { string region = 1; string version = 2; }
message LoadProtoSchemaRequest { string region = 1; string version = 2; string dir = 3; }
message CreateAccountRequest { string username = 1; string email = 2; string password = 3;
  string permissions = 4; }
message SetPermissionsRequest { uint32 account_id = 1; string permissions = 2; }
message ReplacePermissionsRequest { string from = 1; string to = 2; }
message ReplacePermissionsReply { uint32 changed = 1; }
// times in unix seconds, as dispatch's windows
message SetMaintenanceRequest { string region = 1; int64 begin = 2; int64 end = 3; string url = 4;
  string message = 5; repeated string allow_ips = 6; }
message RegionRequest { string region = 1; }
message ListAuditRequest { uint64 since_ms = 1; uint64 until_ms = 2; string caller = 3;
  uint32 target_uid = 4; uint32 limit = 5; }
message AuditRow { uint64 id = 1; uint64 at_ms = 2; string caller = 3; string op = 4;
  string region = 5; uint32 target_uid = 6; string outcome = 7; }
message ListAuditReply { repeated AuditRow rows = 1; }
message GetAccountRequest { oneof by { uint32 account_id = 1; string username = 2; } }
message AccountReply { Account account = 1; }

message FindPlayersRequest { string region = 1;
  oneof by { uint32 uid = 2; uint32 account_id = 3; string nickname = 4; } uint32 limit = 5; }
message PlayerRow { uint32 uid = 1; string nickname = 2; uint32 level = 3; uint32 data_version = 4;
  uint64 updated_at_ms = 5; uint32 sealed_bytes = 6; }
message FindPlayersReply { repeated PlayerRow players = 1; }

enum PresenceState { PRESENCE_STATE_UNSPECIFIED = 0; PRESENCE_STATE_OFFLINE = 1;
  PRESENCE_STATE_ONLINE = 2; PRESENCE_STATE_SAVE_WAIT = 3; }
message PlayerStatusRequest { string region = 1; repeated uint32 uids = 2; }
message PlayerPresence { uint32 uid = 1; PresenceState state = 2; uint32 game_id = 3;
  uint32 gate_id = 4; }
message PlayerStatusReply { repeated PlayerPresence players = 1; }

message ItemStack { uint32 item_id = 1; uint32 count = 2; }
message RunOpRequest {
  string region = 1;
  uint32 target_uid = 2;           // 0: none
  uint32 server_id = 3;            // quest_report: the game; 0: the lowest live one
  oneof op {
    GiveItems give = 10; Teleport teleport = 11; Spawn spawn = 12; SetProp set_prop = 13;
    Quest quest = 14; Heal heal = 15; Kick kick = 16; OnlineCount online_count = 17;
    Announce announce = 18; SendMail send_mail = 19; GrantProduct grant_product = 20;
    UnlockMap unlock_map = 21; Godmode godmode = 22; QuestReport quest_report = 23;
    AuditResult audit_result = 24; ChargeBack charge_back = 25;
    AvatarRenameAuditResult avatar_rename_audit_result = 26;
    ResetAvatarRename reset_avatar_rename = 27;
  }
}
message QuestReport { bool json = 1; uint32 main_id = 2; }
message AuditResult { enum Kind { KIND_UNSPECIFIED = 0; NICKNAME = 1; SIGNATURE = 2; }
  Kind kind = 1; string content = 2; bool pass = 3; }
message AvatarRenameAuditResult { uint32 rename_id = 1; string name = 2; bool pass = 3; }
message ResetAvatarRename { enum Reason { REASON_UNSPECIFIED = 0; IP_BLACK_LIST = 1;
  QUEST_AUDIT = 2; ACTIVE = 3; } uint32 avatar_id = 1; Reason reason = 2; }
message ChargeBack { uint32 currency = 1; uint32 amount = 2; }   // currency: its item id
message UnlockMap {}
message Godmode { bool on = 1; }
message GrantProduct { enum Kind { KIND_UNSPECIFIED = 0; MCOIN = 1; CARD = 2; BATTLE_PASS = 3; }
  Kind kind = 1; uint32 config_id = 2; }
message GiveItems { repeated ItemStack items = 1; }
message Teleport { uint32 scene_id = 1; float x = 2; float y = 3; float z = 4; }
message Spawn { enum Kind { KIND_UNSPECIFIED = 0; MONSTER = 1; GADGET = 2; } Kind kind = 1;
  uint32 id = 2; uint32 count = 3; uint32 level = 4; }
message SetProp { string prop = 1; int64 value = 2; }
message Quest { enum Action { ACTION_UNSPECIFIED = 0; ACCEPT = 1; FINISH = 2; } Action action = 1;
  uint32 quest_id = 2; bool force = 3; }
message Heal {}
message Kick {}
message OnlineCount {}
message Announce { string text = 1; uint32 seconds = 2; }
message SendMail { string title = 1; string content = 2; string sender = 3;
  repeated ItemStack items = 4; uint32 expire_days = 5; uint32 item_limit_type = 6; }
message RunCommandRequest { string region = 1; uint32 target_uid = 2; string line = 3; }
message OpReply { repeated string output = 1; }

message ListServersRequest { string region = 1; string kind = 2; }   // "" = every kind
message Server { string kind = 1; uint32 id = 2; uint32 load = 3; uint32 max_load = 4;
  string state = 5; }
message ListServersReply { repeated Server servers = 1; }

message ExportPlayerRequest { string region = 1; uint32 uid = 2; }
message ImportPlayerRequest { string region = 1; uint32 uid = 2; PlayerExport export = 3;
  uint32 expected_data_version = 4; }
message ImportPlayerReply { uint32 data_version = 1; }
```

The gRPC schema is a second copy of the operation shapes, because internal schemas are compiled
by `open-shen-protobuf` and only this crate may use prost (human decision; the one exception is a
gate built with its off-by-default `runtime-schema` feature, which links prost through protox, 007
and 026). `convert.rs` maps one
to the other; the enums use gRPC's `UNSPECIFIED` convention since outside tools read this API.

`build.rs`:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fds = protox::compile(["proto/admin_api.proto"], ["proto"])?;
    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        .type_attribute(".", "#[derive(serde::Serialize)]")
        .compile_fds(fds)?;
    Ok(())
}
```

### Admin server (`src/open-shen-admin`)

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default)]
pub struct AdminConfig {               // [admin]
    pub listen: SocketAddr,            // 127.0.0.1:22400
    pub tls: Option<AdminTlsConfig>,   // required unless listen is a loopback address
    pub tokens: Vec<TokenConfig>,
    pub max_message_bytes: usize,      // 64 MiB, for exports
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct AdminTlsConfig {            // [admin.tls]
    pub dir: PathBuf,                  // cert.pem and key.pem
    #[serde(default = "defaults::tls_names")]
    pub names: Vec<String>,            // ["localhost", "admin"], for a generated certificate
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct TokenConfig {
    pub name: String,                  // shown in audit lines
    pub token: Option<String>,
    pub token_env: Option<String>,     // read the token from this variable instead
    pub permissions: PermissionSet,    // 003's string form, "player.*,server.announce"
}

#[derive(Debug, thiserror::Error)]
pub enum AdminServerError {
    #[error("config: {0}")]
    Config(String),
    #[error("listen on {addr}: {source}")]
    Listen { addr: SocketAddr, source: tonic::transport::Error },
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
}

pub async fn run(config: AdminConfig, broker: Broker, shutdown: CancellationToken)
    -> Result<(), AdminServerError>;
```

`run`: validate tokens; load or generate the certificate; build `AdminRouter`; start `Presence`
(028), since every regional server registers; serve
`AdminServiceServer::with_interceptor(Admin { router }, auth)` with the message size limits and,
when `tls` is set, `Server::builder().tls_config(ServerTlsConfig::new().identity(..))`, on
`serve_with_shutdown(listen, shutdown.cancelled())`.

TLS (`tls.rs`):

- `listen` on a non-loopback address without `[admin.tls]` is a `Config` error: bearer tokens
  never cross a network in clear. `load_config` refuses it too, so it exits 2 before anything
  starts, the all-in-one included (022). A loopback listen may be plaintext, and is TLS when
  `tls` is set.
- `dir/cert.pem` and `dir/key.pem` (PEM) are loaded when both exist; an operator puts a
  CA-signed pair there. When both are absent, `run` generates a self-signed ECDSA P-256 pair with
  `rcgen` for `names`, valid ten years, writes the key with mode 0600, and logs the certificate's
  SHA-256 fingerprint at `info!` so it can be pinned. Both are written under temporary names
  unique to the certificate and hard-linked into place, `cert.pem` first, so an existing file is
  never replaced: a run that finds one placed by another admin loads that pair, and a failed
  write removes what it wrote (agent). A run killed between the two links leaves `cert.pem` and
  its temporary key, which the next start links as `key.pem`. Any other lone file is a `Config`
  error.
- The CLI trusts a self-signed certificate by its file (`--ca`, below).

Token validation at start (agent), each failure a `Config` error naming the token: exactly one of
`token` and `token_env` set; the variable present; at least 32 bytes; names unique; tokens unique.
Permissions parse at config load through 003's serde form, denials included. No tokens at all is
a `Config` error, so an admin server is never open. A token's set is also the `held` set the
grant guard checks.

Auth (`auth.rs`):

```rust
#[derive(Clone)]
pub struct TokenAuth { tokens: Arc<[TokenEntry]> }
struct TokenEntry { name: String, secret: Box<[u8]>, permissions: PermissionSet }

/// Put in request extensions by the interceptor.
#[derive(Clone)]
pub struct TokenCaller { pub name: String, pub permissions: PermissionSet }

impl tonic::service::Interceptor for TokenAuth {
    fn call(&mut self, req: tonic::Request<()>) -> Result<tonic::Request<()>, tonic::Status>;
}

/// Length check, then a xor fold over every byte; no early exit.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool;
```

The interceptor reads `authorization: Bearer <token>`, compares against every entry (all of them,
whatever matched first), and inserts the `TokenCaller`. Missing or malformed header and no match
are `Status::unauthenticated("The token is missing or not valid. Send one of the tokens in
[[admin.tokens]] as the bearer token.")`, the same text for both. Each
method then runs `required_nodes` against the token's set; a miss is
`Status::permission_denied("You do not have the permission <node>, which this request needs.")`
and an audit line.

Status mapping (`status.rs`):

| `AdminError` | `tonic::Code` |
|---|---|
| `PermissionDenied` | `PermissionDenied` |
| `PlayerOffline` | `FailedPrecondition` |
| `NotFound` | `NotFound` |
| `BadArgument`, `UnknownCommand` | `InvalidArgument` |
| `Rejected(r)` | `FailedPrecondition`, message names `r` |
| `Unavailable` | `Unavailable` |
| `Timeout` | `DeadlineExceeded` |
| `NotHere`, `WrongServer`, `Internal` | `Internal` |

sdk retcodes map in `convert.rs`: `ACCOUNT_NOT_EXIST` is `NotFound`; `FAIL` on create carries
023's reason text as `BadArgument`, and so does `FAIL` on ban, with `AccountRsp.reason` (023's
`BanEndPassed`, an end already past), so both answer `InvalidArgument`. dbgate's
`ACCOUNT_NOT_EXIST` for a uid is `NotFound`.

### CLI (`src/open-shen-cli`)

```
open-shen-cli [--endpoint URL] [--token TOKEN] [--ca FILE] [--region NAME] [--output text|json]
              <command>

  account create <username> [--email E] [--permissions P,...]   password read from stdin
  account get <username | --id ID>
  account permissions <account_id> <P,...>
  account permissions-replace <FROM> <TO>                         every account holding FROM
  account ban <account_id> [--until RFC3339] [--reason R]          no --until: permanent
  account unban <account_id>
  account delete <account_id>
  account reactivate <account_id>
  player find (--uid U | --account A | --nickname N) [--limit L]
  player status <uid>...
  player give <uid> <item_id> [count]
  player tp <uid> <x> <y> <z> [--scene S]
  player spawn <uid> (monster|gadget) <id> [count] [--level L]
  player setprop <uid> <prop> <value>
  player quest <uid> (accept|finish) <quest_id> [--force]
  player heal <uid>
  player kick <uid>
  player mail <uid> <title> <content> [--item ID:COUNT]... [--expire-days D] [--item-limit-type T]
  player recharge <uid> (mcoin|card) <config_id>
  player recharge <uid> battle-pass
  player unlockmap <uid>
  player godmode <uid> (on|off)
  player audit-result <uid> (nickname|signature) <content> (pass|fail)
  player rename-audit-result <uid> <rename_id> <name> (pass|fail)
  player rename-reset <uid> <avatar_id> (ip-black-list|quest-audit|active)
  player charge-back <uid> <currency> <amount>                     currency: its item id
  player ban <uid> [--until RFC3339] [--reason R]
  player unban <uid>
  player delete <uid>
  player reactivate <uid>
  player export <uid> <file>
  player import <uid> <file> --expected-version V
  server list [--kind K]
  server count
  server announce <seconds> <text>
  server quest-report [--server ID] [--json] [--main ID]
  mail global send <title> <content> [--item ID:COUNT]... [--begin T] --end T
                   [--created-before T]                           defaults: the send time
  mail global revoke <id>
  activity calendar set activity <schedule_id> <activity_id> <begin> <end> [--cond KIND:P,...]...
  activity calendar set banner <schedule_id> <banner_id> <begin> <end> [--cond KIND:P,...]...
                               [--payload FILE]
  activity calendar set battle-pass <season_id> <schedule_row> <begin> <end>
  activity calendar remove (activity|banner|battle-pass) <id>
  activity calendar disable-banner <schedule_id> <banner_id>      a banner entry from 0 to now
  activity calendar enable-banner <schedule_id> <banner_id> [--end T]   now to T, 2031-01-01 UTC
  offline-op dead list [--uid U] [--limit N] [--after-uid U --after-seq S]
  offline-op dead show <uid> <seq>
  offline-op dead replay <uid> <seq>
  offline-op dead discard <uid> <seq>
  proto remap <version> <Message>.<field>=<number>...
  proto clear <version>
  proto load <version> <dir>                                       dir on the gate hosts
  maintenance set <region> --begin RFC3339 --end RFC3339 [--message M] [--url U] [--allow-ip IP]...
  maintenance clear <region>
  audit list [--since RFC3339] [--until RFC3339] [--caller C] [--uid U] [--limit N]
  run [--uid U] -- <command line>
```

- `--endpoint` falls back to `OPEN_SHEN_ADMIN_ENDPOINT`, then `http://127.0.0.1:22400`;
  `--token` to `OPEN_SHEN_ADMIN_TOKEN`, required. Tokens on the command line show up in process
  lists, so the variable is the documented way.
- `https://` endpoints use TLS, trusting the system roots plus `--ca` (`OPEN_SHEN_ADMIN_CA`), a
  PEM certificate such as the admin server's generated `cert.pem`. An `http://` endpoint whose
  host is not a loopback address is refused as a usage error (exit 2) before any connection, so
  the CLI never sends a token in clear across a network; so is any endpoint with userinfo
  (`http://127.0.0.1@host`), which would hide the real host.
- `run` quotes each word for the game's line grammar (`"` groups, `\"` is a quote) before joining
  them, so `run -- give "Mystic Enhancement Ore" 10` reaches the game as three words.
  `run -- time set 2026-11-30T04:00:00Z`, `run -- time shift +7d` and `run -- time reset` move
  the region's clock through 034's `time` (agent: no subcommand of its own).
- `--cond KIND:P,...` is one condition of an activity or banner entry, a `NewActivityCondType`
  code and its params (062's and 063's kinds); every condition must hold.
- `--payload FILE` is a banner entry's payload, the encoded bytes of 063's `BannerOverridesBin`
  sent as is (`protoc --encode=open_shen.feature_gacha.BannerOverridesBin` writes it from text);
  without it the payload is empty and the banner keeps its row's lists.
- The password for `account create` is one line read from stdin (`printf '%s\n' "$PW" |
  open-shen-cli account create alice`), never an argument.
- `--output text` prints one line per result (`uid  nickname  level  version`), op output lines
  as the server sent them. `--output json` prints the reply message with `serde_json`.
- Exit codes: 0 success; 1 a server error (`InvalidArgument`, `NotFound`,
  `FailedPrecondition`, `Internal`); 2 usage (clap's own); 3 `Unauthenticated` or
  `PermissionDenied`; 4 `Unavailable`, `DeadlineExceeded` or connection failure. Errors print
  `Error: <message>` on stderr; clap's own usage errors keep clap's `error:`.
- One request per invocation, no retries, client message limit 64 MiB.

Compose use (038): the CLI runs in a one-off container on the region's network, with the admin
server's generated certificate from the shared `admin-tls` volume as its `--ca`:
`docker compose run --rm cli player give 100000001 202 1000`.

## Persistence

None of its own. Accounts, runtime settings and audit rows are sdk's (`023_SDK_ACCOUNTS`'s
`setting` and `admin_audit` tables, its migration `0007_sdk_settings_audit.sql` in 014's ledger),
saves and parked offline ops dbgate's, live offline ops, mail and the calendar multi's. A generated
admin certificate and key live in `[admin.tls] dir`. Export files are written by the CLI wherever
the operator says.

## Events and intents

None. Admin is a server binary; the game-side effects are 034's.

## Packets

None directly. Announcements and op effects reach clients through 034 and the owning crates.

## Data

None.

## Tests

Unit tests:

- `transport/admin/nodes.rs`: `each_op_needs_its_command_node`,
  `targeting_another_player_also_needs_the_others_node`,
  `a_token_caller_always_needs_the_others_node`, `a_star_satisfies_every_op`,
  `a_denial_in_the_callers_set_refuses_that_op`,
  `each_ban_and_delete_op_needs_its_admin_node`,
  `the_guard_refuses_a_node_the_caller_does_not_hold`,
  `the_guard_refuses_a_subtree_the_caller_holds_only_partly`,
  `the_guard_lets_any_caller_add_denials`, `a_forced_quest_also_needs_the_force_node`,
  `offline_ops_need_their_admin_nodes_without_others`,
  `each_dead_letter_command_needs_its_own_node`, `proto_remap_and_schema_load_need_separate_nodes`,
  `a_star_minus_admin_set_refuses_every_admin_op`.
- `transport/admin/clock.rs`: `set_shift_and_reset_give_the_new_offset`,
  `an_unreadable_stored_clock_still_takes_a_set_or_reset_but_no_shift`,
  `a_clock_before_1970_or_past_2106_is_refused`,
  `the_reply_names_the_time_and_warns_when_the_offset_went_down`.
- `transport/settings.rs`: `a_clock_offset_round_trips_and_zero_is_no_setting`,
  `an_unreadable_clock_value_is_an_error`.
- `transport/admin/router.rs` (in-process broker, paused time, fake node, game, multi, dbgate):
  `an_online_grant_goes_to_the_game_holding_the_player`,
  `an_offline_grant_is_queued_through_multi`, `a_save_wait_player_counts_as_offline`,
  `an_offline_teleport_is_player_offline`, `not_here_locates_again_once`,
  `a_second_not_here_is_player_offline`, `kick_of_an_offline_player_is_player_offline`,
  `announce_publishes_one_topic_with_a_nonzero_config_id`,
  `a_named_region_routes_every_call_to_that_region`, `no_responders_is_unavailable`,
  `an_online_recharge_goes_to_the_game_and_an_offline_one_is_player_offline`,
  `an_account_ban_goes_to_sdk_and_sends_no_kick`,
  `a_uid_ban_goes_to_dbgate_then_kicks_through_node`,
  `a_uid_ban_of_an_offline_player_succeeds`, `a_uid_ban_that_ends_in_the_past_is_a_bad_argument`,
  `a_failed_kick_after_a_uid_ban_or_delete_says_the_change_was_stored`,
  `reactivation_after_the_purge_is_not_found`,
  `global_mail_and_calendar_entries_go_to_partition_zero`,
  `global_mail_without_created_before_gets_the_send_time`,
  `calendar_set_carries_kind_id_ref_window_conditions_and_payload`,
  `a_calendar_entry_with_begin_after_end_is_bad_argument`,
  `an_unspecified_calendar_kind_is_bad_argument`,
  `a_custom_op_goes_only_to_a_game_that_registered_it`,
  `a_custom_op_for_a_game_without_the_command_is_unknown_command_naming_the_game`,
  `audit_result_and_charge_back_are_appended_through_the_uids_partition`,
  `quest_report_goes_to_the_named_game_else_the_lowest_live_one`,
  `dead_replay_adds_with_the_replay_request_then_deletes`,
  `a_retried_dead_replay_appends_once`, `dead_show_prints_the_payload_as_json`,
  `dead_show_of_a_missing_row_is_not_found`, `dead_discard_deletes_only`,
  `a_dead_list_without_a_limit_asks_for_the_most_dbgate_lists`,
  `proto_remap_reaches_every_live_gate_and_reports_each`,
  `a_failing_gate_does_not_stop_the_remap_on_the_others`,
  `a_proto_op_no_gate_took_is_an_error_naming_each_gate`,
  `a_proto_op_no_gate_answered_is_unavailable`,
  `mail_and_offline_grants_go_to_the_partition_owning_the_uid`,
  `run_command_goes_to_a_game_that_registered_the_command`,
  `run_command_prefers_the_registered_game_holding_the_target`,
  `run_command_for_a_command_no_game_registered_is_unknown_command`,
  `set_maintenance_puts_the_window_under_the_region_key`,
  `clear_maintenance_puts_an_empty_value`,
  `replace_permissions_is_refused_when_the_caller_does_not_cover_the_new_set`,
  `replace_permissions_is_refused_when_the_caller_does_not_cover_from`,
  `set_permissions_is_refused_when_the_caller_does_not_cover_the_current_set`,
  `every_op_appends_one_audit_row_with_its_outcome`,
  `a_frontend_refusal_is_recorded_through_audit`,
  `a_request_refused_after_the_node_check_is_audited`,
  `an_audit_append_failure_does_not_fail_the_op`.
- Import: `import_into_another_uid_is_refused`, `import_of_an_online_player_is_refused`,
  `a_player_located_online_despite_the_hold_is_refused`,
  `a_hold_refused_for_anything_but_another_login_is_node_unavailable`,
  `import_after_the_save_changed_is_stale`,
  `an_import_past_the_broker_cap_goes_in_pages_then_commits_every_id`,
  `an_export_with_a_zero_or_repeated_block_id_is_refused_before_any_step`,
  `a_bad_blob_in_the_last_page_is_refused_before_any_block_is_written`,
  `an_import_dbgate_cannot_hold_is_refused_as_online`,
  `a_block_moved_mid_import_is_internal_and_never_commits`,
  `an_import_step_dbgate_cannot_serve_is_unavailable`,
  `an_import_step_may_run_past_the_default_request_timeout`.
- `open-shen-admin/auth.rs`: `a_valid_bearer_token_is_accepted`,
  `a_wrong_token_and_a_missing_header_get_the_same_error`,
  `tokens_of_different_lengths_never_compare_equal`,
  `a_token_shorter_than_32_bytes_fails_startup`, `no_tokens_fails_startup`,
  `token_env_reads_the_named_variable`.
- `open-shen-admin/tls.rs`: `a_non_loopback_listen_without_tls_fails_startup`,
  `a_loopback_listen_may_be_plaintext`, `an_empty_dir_gets_a_generated_pair_with_the_names`,
  `a_generated_key_file_is_mode_0600`, `a_dir_with_only_one_of_the_two_files_fails_startup`,
  `an_existing_pair_is_loaded_unchanged`.
- `status.rs`: `every_admin_error_maps_to_its_grpc_code`.
- `convert.rs`: `every_run_op_variant_converts_to_the_internal_op`,
  `a_battle_pass_product_converts_to_the_battle_pass_kind`,
  `an_op_without_a_variant_is_invalid_argument`,
  `a_failed_ban_is_a_bad_argument_with_its_reason`,
  `an_exported_player_round_trips_through_the_api_export`.
- `open-shen-admin/config`: `token_permissions_parse_from_the_string_form`.
- `open-shen-cli/args.rs`: `the_cli_definition_is_consistent` (clap `debug_assert`),
  `give_parses_uid_item_and_default_count`, `mail_items_parse_as_id_and_count`,
  `the_token_falls_back_to_the_environment`,
  `a_plain_http_endpoint_to_a_remote_host_is_a_usage_error`,
  `maintenance_times_parse_as_rfc3339`, `calendar_conditions_parse_as_kind_and_params`,
  `proto_remap_entries_parse_as_message_field_and_number`,
  `audit_result_parses_kind_content_and_verdict`,
  `a_dead_list_asks_for_a_full_page_and_takes_a_cursor`,
  `recharge_battle_pass_needs_no_config_id_and_the_others_do`.
- `output.rs`: `json_output_is_the_reply_message`, `exit_codes_follow_the_status_table`,
  `a_full_dead_page_ends_with_the_next_cursor`.
- `open-shen-admin/tests/service.rs`:
  `a_full_round_trip_from_client_to_fake_game_returns_its_output`,
  `a_round_trip_over_tls_with_the_generated_certificate_as_ca`.

In-game checks live in `docs/CATALOGUE.md` (14.19 Operator tools: admin API and CLI) under the
feature each proves:

- Accounts and permissions: PLT-203; the forced quest node: PLT-201.
- `player give`, `kick` and `export` / `import`: PLT-204, PLT-207, PLT-210.
- Bans, deletes and reactivation: PLT-211, PLT-301, PLT-302, PLT-303.
- `player recharge`, `audit-result` and `charge-back`: PLT-295, PLT-296, PLT-297.
- `player quest`, `server quest-report` and `player unlockmap`: PLT-291, PLT-300, PLT-294.
- `server announce`, `maintenance` and `audit list`: PLT-298, PLT-212, PLT-304.
- The activity calendar and banner shorthands: PLT-213, PLT-305, PLT-306.
- Dead offline ops: PLT-214.

## References

- hk4e-sources (paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `muipserver/src/handler/request_handler.cpp` and `request_handler.api.hpp` (the official
  operator API: one request per command, routed to the owning server, kick through node),
  `muipserver/src/service/muipserver_service.cpp`.
- Grasscutter: `src/main/java/emu/grasscutter/command/commands/AccountCommand.java` (create,
  delete), `command/commands/PermissionCommand.java` (grant and revoke nodes),
  `command/commands/SendMailCommand.java`, `command/commands/KickCommand.java`,
  `command/commands/ListCommand.java`, `src/main/java/emu/grasscutter/command/CommandMap.java`
  (`logCommands`, the audit idea).
- Starlight: `Source/Starlight/Console/ConsoleService.cs` (operator console over the same command
  registry as chat).
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_activity.proto` (`ServerAnnounceNotify`).
- Grasscutter: `src/main/java/emu/grasscutter/game/Account.java` (`hasPermission`: `-` prefixed
  denials).

## Tasks

- [x] `admin.proto` per `010_INTERNAL_MESSAGES`, with its lock file entries; catalogue rows in
  011's table, including `R.game.{id}.admin.run` and the `ServerAnnounce` rename.
- [x] `nodes.rs` with `check_grant`: tests with `todo!()` bodies, watch them fail, implement
  (after 003's `covers`).
- [x] `router.rs`: routing tests with fake services, then `AdminRouter::run` and `run_command`.
- [x] Router account, find, status and server methods with their tests.
- [x] Heal, Quest (accept and finish) and UnlockMap ops (`admin.proto` 5, 6 and 13;
  `RunOpRequest` 14, 15 and 21): their nodes, router rows, `convert.rs` mappings and CLI
  commands. The game's `UnlockMap` executor is 034's; until it lands the game answers
  `WrongServer`.
- [x] GrantProduct (recharge) op (`admin.proto` 12; `RunOpRequest` 20): its node, router row,
  `convert.rs` mapping and CLI command (after 064's `grant_product`).
- [x] A `BATTLE_PASS` kind on `GrantProduct` and `ProductKind`, mapped to 064's
  `Product::BattlePass`, the paid battle pass track's only unlock (with the op above).
- [x] Export and import tests, then both flows (needs 028's hold and 029's block delete).
- [x] `audit.rs`, `set_maintenance`, `list_audit` and `replace_permissions`: router tests, then
  the methods, rpcs and CLI commands (after 023's settings and audit subjects).
- [x] Ban, delete and reactivate router tests, then the methods (after 023's and 029's subjects),
  the rpcs and the CLI commands.
- [x] Global mail (with `created_before`) and calendar entry methods, rpcs and CLI commands
  (after 036's calendar subjects).
- [x] `activity calendar disable-banner` and `enable-banner`: `GachaBanner` entries over the
  existing `SetCalendarEntries` rpc, args tests (063's operator control of every banner).
- [x] `QuestOp.force`, `QuestReportOp`, `AuditResult` and `ChargeBack` ops: node and routing
  tests, then the router rows, rpcs and CLI commands (after 015's ops and 058's `report_live`).
  The game's answer to a `QuestReport` on uid 0 is 034's.
- [x] Dead-letter list, show, replay and discard: router tests, then methods, rpcs and CLI
  commands (after 015's and 029's dead-letter subjects).
- [x] `proto_op`: router tests with fake gates, then the method, rpcs and CLI commands (after
  026's `proto.*` subjects).
- [x] `crates/open-shen-admin-api`: proto, `build.rs`, crate; workspace dependency lines in
  sorted position.
- [x] `open-shen-admin`: `auth.rs`, `tls.rs` and config validation tests, then the interceptor
  and the TLS listener.
- [x] `status.rs` and `convert.rs` tests, then the mappings; `service.rs` and `run`; the round
  trip test.
- [x] `open-shen-cli`: args and output tests, then `main.rs`.
- [x] Create both `INDEX.md` files with the in-game items; run the full gate.
- [x] `ClockOp` (`AdminOp.clock = 18`) with its lock file entries; `admin/clock.rs` tests
  (`next_offset`, `clock_lines`) with `todo!()` bodies, then the router's `Clock` row; transport's
  `ClockSetting` round trip.

## Open questions

- `create_account` with a non-empty permission set: the plan guards only `set_permissions` and
  `replace_permissions`. Built (agent pick): the new set passes the grant guard against an empty
  current set, since a holder of `admin.account.create` could otherwise mint a `*` account and log
  in with it. Answered (human, 11-20-2026): keep the guard.

## Progress

- [11-17-2026] (19:35:45) Human answer applied: the grant guard also requires the caller to cover
  the target's current set (`from` for a bulk replace). Review fix: the prost rule names its one
  exception, a gate built with the off-by-default `runtime-schema` feature (007, 026).
- [11-17-2026] (22:07:10) Post-merge cleanup, from 023's answer on a ban whose end has passed: ban's
  `FAIL` carries 023's `BanEndPassed` text in `AccountRsp.reason`, and `convert.rs` maps it to
  `BadArgument` (`InvalidArgument`) like create's `FAIL`; its test is listed above.
- [11-18-2026] (19:02:51) From human answer 023#ban-vs-login (023, 027): an account ban no longer
  refuses sdk login; the gate refuses the connection with `BLACK_UID`, the ban's end and reason. The
  Scope ledger line, the bans paragraph and the `account ban` in-game check now say so. A delete is
  unchanged. A permanent ban's end is 50 years out (027#permanent-ban-time).
- [11-18-2026] (23:52:07) Minimal M2 slice, from the human decision to pull it into M2 (built on
  034's branch): `admin.proto` with `CallerInfo`, `AdminOp` holding only `grant_items`,
  `teleport`, `spawn`, `set_prop` and `custom` (the other numbers held), `AdminErrorCode`,
  `AdminCommandReq/Rsp`, `RunCommandReq/Rsp` and `ServerAnnounce`; the catalogue rows
  `R.game.{id}.admin.command`, `R.game.{id}.admin.run` and `R.game.server.announce`;
  `open_shen_transport::admin::{Caller, AdminRequest, AdminOutcome, AdminError, AdminRouter}`
  with `AdminRouter::{new, run, audit}`. `run` locates the target (save-wait and absent are
  offline), asks `R.node.command.servers` with `names_only` for a custom op, sends
  `admin.command` and locates once more after a `NotHere`; every run writes one audit row. Not
  built: `AdminRequest.region` and `.server`, `run_command`, `nodes.rs`, the account, ban, mail,
  calendar, dead-letter, proto, maintenance and audit-read methods, the admin server and the CLI;
  an offline grant answers `PlayerOffline` until multi's `offline_op.add` exists.
- [11-19-2026] (09:56:00) `GodmodeOp { bool on = 1; }` and `AdminOp.godmode = 14` added on
  `feat/game-godmode` for 034's `godmode` command, as designed above; the router audits it as
  `godmode`.
- [11-19-2026] (19:51:18) Slice A on `feat/admin-core`, the admin path end to end with the account
  and server methods. Built: `KickOp` (7), `OnlineCountOp` (8), `AnnounceOp` (9) and `SendMailOp`
  (10) in `admin.proto`, routed to node's kick and count, the announce topic and the uid's multi
  partition (`mail.send`); `AdminRequest.region`; `RunCommandRsp.game_retcode` (5), so a run reply
  rebuilds the game's error as a command reply does; `AdminError::NotFound`; `nodes.rs`
  (`op_node`, `required_nodes`, `AdminNode`, `check_grant`); `run_command`, `create_account`,
  `set_permissions`, `get_account`, `find_players`, `player_status` and `list_servers`, each
  audited (account rows name the account in `op`, never the password); the admin-api crate
  with only those rpcs and the built `RunOp` variants (the other numbers held); the admin server
  (tokens, TLS, interceptor, status and convert mappings, ping and node presence) and the CLI
  (`account create|get|permissions`, `player find|status|give|tp|spawn|setprop|kick|mail|godmode`,
  `server list|count|announce`, `run`). Agent picks: ring instead of aws-lc (the workspace's
  provider); `AdminRouter::new(broker)` keeps its one argument, so the game's console needs no
  change; `run_command` takes the caller and region like the other methods; `create_account`
  passes a non-empty set through the grant guard, since a create holder could otherwise mint a
  `*` account and log in with it. Not built (later slices): the heal, quest, recharge and unlock
  map ops (no game executor yet; 5, 6, 12 and 13 held), an offline grant through multi's
  `offline_op.add` (built in the first review fixes below, once main served it), export and
  import, audit read,
  maintenance and the bulk replace, bans, deletes and reactivation, global mail and the calendar,
  the offline op kinds, the dead-letter list and `proto_op`. The facade gained the `admin`
  feature and `servers::admin` (its server-library test requires them); starting admin in the
  all-in-one and the compose `admin` and `cli` services (022, 038) wait for their own tasks.
- [11-19-2026] (20:35:31) First review fixes on `feat/admin-core`, after merging main (which
  catalogues and serves multi's `offline_op.add`). An offline `GrantItems` (absent, save-wait, or
  a second `NotHere`) goes to `R.multi.{part}.offline_op.add` as `OfflineOp { grant_items }`
  under the `GM` action reason and answers "queued for next login"; `PLAYER_NOT_EXIST` there is
  `NotFound`. `AdminErrorCode` gained `NOT_FOUND` (8), `UNAVAILABLE` (9) and `TIMEOUT` (10), and
  `PLAYER_OFFLINE` carries the uid in `game_retcode`, so every `AdminError` survives a game reply
  (`Unavailable` and `Timeout` now hold a `String`). `required_nodes` asks only the op's node for
  `OnlineCount` and `Announce`, whatever the target. The CLI quotes each `run` word and refuses
  endpoints with userinfo; the generated certificate pair is staged under temporary names. Not
  built: the compare-and-set on `set_permissions` (the read, guard and write are not tied
  together, so a concurrent raise of the account's set can be overwritten). It needs an
  `expected_permissions` on `SetPermissionsReq` and an `UPDATE ... WHERE permissions = expected` in
  the account store, outside sdk's handler; follow-up for 023.
- [11-19-2026] (21:05:05) Second review fixes on `feat/admin-core`. The generated certificate pair
  is staged under names unique to the certificate and hard-linked into place, so another admin's
  file is never replaced and a run that loses the race loads the winner's pair; a start that
  finds `cert.pem` with the staged key of a killed run links it as `key.pem`. An offline grant
  draws its own `request_id` and resends once under it on a timeout or `Unavailable`. Tests now
  cover a grant queued after a second `NotHere` and multi's `PLAYER_NOT_EXIST` and
  `OFFLINE_OP_FULL_LENGTH` answers.
- [11-20-2026] (07:31:51) On `feat/game-console-quest-heal`, for 034's `quest` and `heal`:
  `QuestOp` (with `QuestAction`, `AdminOp.quest = 5`) and `HealOp` (`AdminOp.heal = 6`) added to
  `admin.proto` with their `schema.lock` lines; `op_node` maps them to `command.quest` and
  `command.heal`, the router audits them as `quest` and `heal`, and the new
  `nodes::flag_node(op) -> Option<&'static str>` names `command.quest.force` for a forced accept,
  which `required_nodes` adds. `force` skips 058's startability gate (`Gate::Skip`), not the
  accept conds, so the proto snippet above now says so. Left for this plan's tasks: the
  `convert.rs` mappings, `RunOpRequest` 14 and 15 and the CLI commands for both ops.
- [11-20-2026] (08:04:29) On `feat/transport-admin-quest-heal`, the admin API end of `quest` and
  `heal`: `RunOpRequest.quest = 14` (`Quest` with `Action` and `force`) and `heal = 15` (`Heal`)
  in `admin_api.proto`, their `convert.rs` mappings with tests, and the CLI commands
  `player quest <uid> (accept|finish) <quest_id> [--force]` and `player heal <uid>` with their
  parse tests. Agent pick: `convert.rs` refuses an `ACTION_UNSPECIFIED` quest and a forced finish
  as `BadArgument`, as the console refuses `quest finish --force`, so a finish never asks for
  `command.quest.force`. The admin path reaches player-quest's `force_finish` only through the
  game's `exec`, behind the same not-running refusal as the console, so the guard stays there.
  Still open in that task: the `GrantProduct` and `UnlockMap` ops. This also finishes the
  `QuestOp.force` part of the `QuestOp.force`, `QuestReportOp`, `AuditResult` and `ChargeBack`
  task (`command.quest.force` through `flag_node` from the earlier branch, the RPC field and the
  CLI `--force` here); `QuestReportOp`, `AuditResult` and `ChargeBack` remain.
- [11-20-2026] (08:15:40) Review fixes on `feat/transport-admin-quest-heal`: the `--force` in-game
  check now uses a quest the startability gate blocks, since a GM accept skips the accept conds
  with or without `force`, and the CLI index gains an unticked check that `--force` is denied
  without `command.quest.force`.
- [11-20-2026] (23:22:03) On `feat/transport-admin-router-ops`, the router's remaining methods end
  to end (router tests, the methods, rpcs, `convert.rs` mappings and CLI commands): `UnlockMapOp`
  (13), `QuestReportOp` (15, `AdminRequest.server`, the lowest live game when unset),
  `AuditResult` (16) and `ChargeBack` (17) in `admin.proto` with their nodes; export and the
  whole-player import; account and uid bans, deletes and reactivation; global mail and calendar
  entries on partition 0; the dead-letter list, show, replay and discard; `proto_op`;
  `set_maintenance`, `list_audit` and `replace_permissions`; `audit.rs` (the row, and `record` for
  `proto_op`'s failure count). `send_global_mail` returns the mail id the API's reply carries.
  Agent picks: `proto_op` sends to every listed gate, draining ones too; a kick after a uid ban
  or delete that fails for any reason but `NOT_ONLINE` is the call's error, though dbgate already
  took the change (a rerun is idempotent, and since the review round the error says the change
  was stored); a maintenance window that does not end after it
  begins is `BadArgument` before sdk; an imported block dbgate answers other than `WRITTEN` is
  `Internal`; `SetMaintenance` and `ClearMaintenance` with an empty region act on the admin
  server's own; the CLI's `mail global send` takes `--end` (multi refuses an empty window) and
  defaults `--begin` to the send time, and `--output json` on `player export` prints the export
  without its blobs. `a_failed_ban_is_a_bad_argument_with_its_reason` sits in `router.rs`, where
  the mapping is. Not built: `GrantProduct` (waits on 064); the game's `UnlockMap` executor and its
  uid 0 `QuestReport` answer (034): until then `UnlockMap` gets the game's `WrongServer`, and
  `QuestReport` gets `NotHere` from `serve.rs`'s world lookup for uid 0, shown as an `Internal`
  error; the API's `PlayerExport` has no `was_online`, so the CLI cannot say an export missed
  unsaved changes.
- [11-21-2026] (00:16:36) Review fixes on `feat/transport-admin-router-ops`: node's
  `ANOTHER_LOGIN` hold refusal is "player must be offline" (import step 2); a dead list without a
  limit asks for 100 and the CLI pages with `--after-uid`/`--after-seq`; a uid ban ending in the
  past is refused before dbgate; a kick failing after a uid ban or delete says the change was
  stored; a proto op no gate took is `BadArgument`; the audit log line names the region; an
  import's bad export format and a maintenance window's bad `allow_ips` are audited. Agent picks:
  the all-gates-failed error is `BadArgument` with the gate lines joined, and the kick failure is
  `Internal`. Not taken: mapping `QuestReport`'s `NotHere` to `Unavailable("game")` before 034,
  which would read as an outage.
- [11-21-2026] (00:31:12) Second review fixes on `feat/transport-admin-router-ops`: a proto op
  whose every gate was unavailable or timed out is `Unavailable("gate")` (CLI exit 4), not
  `BadArgument`; the in-game list gains the uid unban, uid delete and reactivate, and unlock map
  checks the CLI index already had, and the quest report check waits on 034's executor.
- [11-21-2026] (07:06:18) From 064: the paid battle pass track is unlocked only by
  `grant_product(Product::BattlePass)`, which `GrantProduct` cannot name yet; a task adds a
  `BATTLE_PASS` kind.
- [11-21-2026] (12:17:46) `GrantProductOp` (12, with `ProductKind`) and the API's `GrantProduct`
  (`RunOpRequest` 20) are built as designed: node `command.recharge`, the generic online route
  (offline is `PlayerOffline`), audited as `grant_product`, an unspecified API kind answering
  `BadArgument` in `convert.rs`, and `player recharge <uid> mcoin|card <config_id>` in the CLI.
  Tests seen failing first: `an_online_recharge_goes_to_the_game_and_an_offline_one_is_player_offline`,
  the node tests over the new op, `every_run_op_variant_converts_to_the_internal_op` and
  `an_unspecified_product_kind_is_a_bad_argument`. 064 refuses every mcoin product, so the
  `player recharge <uid> mcoin` in-game check above cannot pass yet; a `card 101` check is
  recorded unticked in the CLI's index, not run.
- [11-21-2026] (12:48:20) The all-in-one starts admin in its `Services` stage when `[admin]` is
  present (022). `load_config` now refuses a non-loopback `listen` without `[admin.tls]` as
  `ConfigError::Invalid` on `listen`, so the lone admin exits 2 there instead of 1; `run` keeps
  its own check. Test added: `a_non_loopback_listen_without_tls_fails_the_config`, seen failing
  first.
- [11-21-2026] (17:22:19) `QuestAction` gains `QUEST_ACTION_CLEAR = 3` (034's `quest clear`,
  official GM `QUEST CLEAR FATHER`, on `fix/player-quest-rollback-reaccept`): `QuestOp.quest_id`
  holds the main quest id and `force` is refused. The HTTP v1 API and the CLI do not expose it
  yet.
- [11-22-2026] (22:28:19) 063's operator control of every banner: the CLI gains `activity calendar
  disable-banner <schedule_id> <banner_id>` (an entry from 0 to now) and `enable-banner
  <schedule_id> <banner_id> [--end T]` (now to `T`, 2031-01-01 UTC without it), both sent through
  `SetCalendarEntries`; no rpc or node changed.
- [11-23-2026] (02:32:08) `BATTLE_PASS = 3` on `GrantProduct.Kind` and `ProductKind` built on
  `feat/feature-shop-battle-pass-unlock`: `convert.rs` maps it, the CLI's `player recharge <uid>
  battle-pass` needs no config id while `mcoin` and `card` still do. Gate passed; the in-game
  check is unticked, not run.
- [11-23-2026] (12:37:42) Design on `feat/game-admin-clock-and-gm-commands`: `ClockOp` (`oneof
  change { uint64 set_unix_ms = 1; int64 shift_ms = 2; bool reset = 3; }`) as `AdminOp.clock = 18`,
  node `command.time`, untargeted; the router's `Clock` row and `admin/clock.rs`
  (`next_offset`, `clock_lines`); transport's `CLOCK_PREFIX`, `clock_key` and `ClockSetting`
  beside the maintenance ones. No API op or CLI subcommand: the CLI's `run -- time ...` reaches
  034's `time` (agent).
- [11-23-2026] (13:09:19) Built on `feat/game-admin-clock-and-gm-commands`: `ClockOp`, its
  blessed lock entries, `admin/clock.rs` and the router's `Clock` row; gate green. The stubs were
  written before a compile slot was free, so the red run was never seen.
- [11-23-2026] (16:12:55) Integration R review fixes on `fix/game-integration-r-review`: a stored clock value that does
  not read no longer blocks `time set` or `time reset` (`next_offset` takes the old offset as
  unknown, only a shift is refused); the lowered-offset warning names saved times; two concurrent
  shifts losing one is documented as known (no compare-and-set in sdk's store). Failed first and
  passed the gate.
- [11-24-2026] (19:59:15) Human, 11-24-2026: "ADD a warning line to the clock/time console reply
  on a backward move (clients keep forward-dated state until restarted)". On
  `fix/round3-answers`, `clock_lines` adds `connected 7.2 clients keep forward-dated state, such
  as the resin dialog throttle, until restarted` after the saved-times line whenever the offset
  went down. The reply test changed first and failed. In-game check on the game console's
  `time.rs` reworded, not run.
- [11-26-2026] (21:34:34) L18-9 and L18-10 on `fix/node-cli-stock-commands-and-player-find`:
  - `run_command` is unchanged; node now lists stock commands for its lookup (028, 034).
  - `player_status`: a uid node does not hold is looked up with one dbgate `player.find` by uid;
    a stored one answers `PLAYER_PRESENCE_OFFLINE`, an unknown one is still left out. Test:
    `player_status_reports_a_stored_uid_node_lacks_as_offline`.
  - `player find`: `--limit` sat in the clap group of the three keys, so `--limit` alone passed
    clap and hit the `unreachable!` and a key with `--limit` was refused; the keys are their own
    flattened group now. Test: `find_takes_exactly_one_key_and_a_limit_beside_it`.
  - `player find --nickname` found nothing because the game saved every player row with an empty
    nickname and level 0 (031's entry of the same time). In-game reruns under PLT-209, not run.
- [11-26-2026] (21:58:30) The 7.2 client shows a ban's `msg` only as a reason code
  (`UI_BLACKUID_<msg>`), so the `account ban` and `player ban` in-game checks above run with
  `--reason FORBID_CHEATING_PLUGINS` in place of `--reason test`, and expect the reason "Use of
  external plug-ins and/or third-party software". A `player ban` prompt shows the banned uid on its
  UID line; an `account ban` prompt shows 0, as official (027's entry of the same time). The
  catalogue's PLT-211 and PLT-301 hold the live checks.
- [11-28-2026] (07:47:58) Coverage sweep of the 26 open items against main
  (`docs/plan-sweep-064-063-035`). No item is a GAP, so no code changed.
  - STALE, the 26 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-201 to PLT-306, where their state lives (the `player recharge mcoin` one no
    longer waits on 064's crystal amounts: PLT-295 holds it). The list now names the catalogue
    features.
- [12-02-2026] (02:32:32) `feat/feature-mail-item-limit-type`: `SendMail` and `SendMailOp` take
  `item_limit_type` (6), the CLI's `player mail` `--item-limit-type`, so a hand-sent mail's claim
  counts under that type (065's entry of this date, FEA-72).
- [12-05-2026] (00:24:46) `QuestAction` gains `QUEST_ACTION_FINISH_PARENT = 4` (034's `quest
  finish-parent`, official GM `QUEST FINISH FATHER`, on `fix/game-console-quest-finish-parent`):
  `QuestOp.quest_id` is a main id, as for `CLEAR`. The admin HTTP API and the CLI keep accept and
  finish only.
- [12-05-2026] (15:59:02) `fix/dbgate-player-import-blocks` (PLT-210, in-game fail D-33): import step 4 sends
  every exported block in `ImportPlayerReq` and dbgate replaces row and blocks as one unit (029's
  entry of this date); the router no longer calls `block.save` or `block.delete`, and dbgate's
  `ANOTHER_LOGIN` is "player must be offline". Tests: transport
  `an_import_sends_every_block_in_the_one_request`,
  `an_import_dbgate_cannot_hold_is_refused_as_online`.
- [12-06-2026] (02:05:08) Review fixes on `fix/dbgate-player-import-blocks`: one
  `ImportPlayerReq` with every block failed `PayloadTooLarge` for a large save, so import steps 4
  to 6 stage it through `R.dbgate.player.import.{begin,blocks,commit}` (029's entry of this date)
  in pages of 16 blocks, each step with a 30 s timeout; `player.import` is gone, so an old admin
  and a new dbgate (or the reverse) fail with no responder instead of half importing. dbgate's
  `Unavailable` is `Unavailable("node or dbgate")` and its `Internal` text is passed through.
  Tests: transport `an_import_past_the_broker_cap_goes_in_pages_then_commits_every_id`,
  `a_block_moved_mid_import_is_internal_and_never_commits`,
  `an_import_step_dbgate_cannot_serve_is_unavailable`,
  `an_import_step_may_run_past_the_default_request_timeout`.
- [12-06-2026] (02:39:44) Second review fixes on `fix/dbgate-player-import-blocks`: the import
  checks every block id and sends every page check-only before the begin, and the begin carries
  every id, so a bad blob or id anywhere in the export writes nothing (steps 1, 4 and 5). The
  import returns the commit's `expected + 1`, no longer 0. Concurrent imports of one uid are
  documented as unsupported, not locked. Tests: transport
  `an_export_with_a_zero_or_repeated_block_id_is_refused_before_any_step`,
  `a_bad_blob_in_the_last_page_is_refused_before_any_block_is_written`,
  `an_import_past_the_broker_cap_goes_in_pages_then_commits_every_id`.
- [12-09-2026] (09:30:33) Plan 088 removed `CommandSpec`: a custom command's node is its tree's,
  checked by the frontend's line path and again by the target game.
- [12-09-2026] (10:58:08) An offline `GrantItems` now answers "Player <uid> is offline, so the
  items wait for their next login." instead of "queued for next login"; the other queued offline
  ops answer "Queued change <seq> for player <uid>. It applies on their game now, or at their next
  login."
