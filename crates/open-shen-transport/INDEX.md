# Index of `open-shen-transport/`

The message broker: server identities, the subject grammar, the envelope header, typed routes,
the `Broker` handle and its NATS, hub and in-process backends, the key-value store and leases.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`, package `open_shen.transport`.
- `proto/admin.proto`: Admin operations: `CallerInfo` (a player, console, token or server plugin,
  with the caller's grants, unset when not sent, and language), `AdminOp` (grant, teleport, spawn, set prop, quest, quest report, heal,
  kick, online count, announce, mail, custom with its tree hash and canonical words, grant
  product, unlock map, godmode, audit result, charge-back, rename verdict, rename reset, world
  members, teleport to a player, which an older game answers `WRONG_SERVER`),
  `AdminErrorCode`, `AdminCommandReq/Rsp` and `RunCommandReq/Rsp` (the reply's `CommandStatus`,
  `output` in the plain form older readers print, with `Error: ` and carets, and the reply's own
  lines as `StyledLine`, `StyledSpan`, `TextStyle`, so the two may differ in line count),
  `SuggestCommandReq/Rsp` with `CommandSuggestion`, `ServerAnnounce`, `ExportedPlayer`
  and `ExportedBlock`.
- `proto/dbgate.proto`: Dbgate's operations: uid lookup, player, block and home loads and saves,
  offline ops and their dead-letter list, find, uid exists, import, bans and deletes, wish
  history, multi's `MultiBlob` records.
- `proto/envelope.proto`: `Envelope` (sender, trace id, uid, reply status, error, an operator's
  `OperatorProof`) and `ReplyStatus`.
- `proto/game.proto`: Game to game messages, the co-op ones `MpApplyReq/Rsp` with `ApplyKind` and
  `ApplyOutcome`, `MpApplyResultNotify`, `MpMatchJoinReq/Rsp`, `HomeEnterReq/Rsp` with
  `HomeEnterOutcome`, `HomeEnterTarget` and `HomeOwnerFacts` (with the blueprint friend option),
  `HomeOwnerFactsReq/Rsp`, and `GachaReloadReq/Rsp` for `gacha reload`.
- `proto/gate.proto`: The gate's protocol operations: `ProtoRemapReq`, `ProtoClearRemapsReq`,
  `ProtoLoadSchemaReq` and their replies, `FieldRemapEntry`.
- `proto/kv.proto`: `LeaseBin`, a lease key's value (its owner); node's state values in
  `<region>_node`, region-wide or under a uid partition's `p<k>.` (`NodeMetaBin`, `NodeServerBin`,
  `NodePlayerBin`, `NodePreviousBin`,
  `NodeHomeBin`, `NodeHoldBin`), their times in wall-clock ms; `LimitAttemptsBin` and
  `LimitAttempt`, an sdk limit key's attempts (time and id).
- `proto/multi.proto`: What game and admin send multi: `ServiceAliveReq`, the mailbox calls
  (`GetMailsReq`, `UpdateMailsReq`, `ClaimMailsReq`, `SendMailReq`, global mail) and its pushes
  (`NewMailNotify`, `GlobalMailNotify`), `AddOfflineOpReq`, the calendar set, remove and get
  requests and `ActivityChangedNotify`, blueprint publish, lookup, delete and update (the slot
  copy flag), the social calls
  (friends, asks, deals, blacklist, `PeerEditReq`, briefs and their peek, the show avatar details
  `GetShowAvatarsReq`, private chat and its peek) and `SocialPushNotify`, the co-op directory (`MpListingBin`, its update, remove, list and
  get) and matching (`MatchKindBin`, `MatchRemoveReason`, `MatchPlayerInfo`, the unit add,
  remove, confirm, member and sync calls, `MatchResultNotify`); the mail, calendar entry,
  blueprint, brief, friend and chat shapes are common's.
- `proto/node.proto`: Node's registry, login, presence, kick, hold, home and command table
  messages (`CommandServersReq.names_only` for a `Custom` route, `ListCommandsReq.stock`),
  `Endpoint`, `ServerStatus` and `CommandInfo` with its flat tree (`CommandTreeNode`,
  `CommandArgType`, `CommandDurationArg`, `CommandPositionArg` and `CommandLocationArg` among its
  kinds), summary and tree hash;
  `PlayerNickname`, `NicknameChangedNotify`, `ListOnlineReq/Rsp`, `SdkBackNotify`,
  `NodeResyncNotify`, and `NodeRelayReq/Rsp` with `NodeRelayOp`, a uid request one node passes to
  the node owning its partition.
- `proto/offline_op.proto`: `OfflineOp` (its oneof numbers are the game's `OfflineOpKind`),
  `GrantItems`, `FurnitureMakeHelp` (a friend's craft help, with its time), `SendMail` (an
  item-carrying system mail), `AuditResult`, `AuditKind`, `ChargeBack`,
  `AvatarRenameAuditResult`, `ResetAvatarRename` with `ResetAvatarRenameReason`,
  `ExpeditionAssist` (a friend's finished path that took the player's avatar), `VintageDividend`
  (a friend's market settle that took the player's help), and multi's `OfflineOpNotify` push.
- `proto/payload.proto`: `GamePayload`, a client command's stable kind and base-numbered body.
- `proto/schema.lock`: Field numbers of every message in `proto/`, checked by
  `schema_matches_the_lock_file` in `src/lib.rs`.
- `proto/plugin.proto`: `PluginMessage` (target and sending plugin ids, channel, payload),
  `PluginReply` and `PluginReplyStatus` (ok, failed, not loaded, unavailable); the key-value
  call `PluginKvReq` (`PluginKvOp`: get, put, delete, list, cas), `PluginKvRsp` with
  `PluginKvResult` and `PluginKvEntry`, and the `PluginKvChanged` fan-out; admin's per-server
  `PluginAdminReq` (`PluginAdminOp`: list, enable, disable, reload) and `PluginAdminRsp` with
  `PluginAdminResult` and `PluginStatus` (`PluginMount`, `PluginRunState`).
- `proto/sdk.proto`: Sdk's operations: token verify, account lookup (one, or up to 100 with
  `GetAccountsReq`), create, permissions, bans, delete and reactivate, `AccountChangedNotify`
  (numbered per sdk incarnation), authkeys, runtime settings, the admin audit and the `/api/v1`
  key create, list and revoke.
- `proto/tunnel.proto`: Tunnel negotiation (`TunnelOpenReq`, `TunnelOpenRsp`, `TunnelHello`,
  `TunnelHelloOk`) and session control bodies (`TunnelSessionOpen` with the hash of the
  session's combo token as `operator_key`; its trace rides the frame's `TRACE_ID` flag, field 7
  reserved).
- `src/address/identity.rs`: `Region`, `Scope`, `ServiceKind` (labels, discriminants, global kinds),
  `ServerId`, `Incarnation` (start milliseconds above 20 random bits), `Identity` and
  `IdentityError`.
- `src/address/mod.rs`: Address module list: identities, the subject grammar and typed routes.
- `src/address/subject.rs`: `Subject` grammar (any, instance and partition forms, the last for
  multi and node only, `parse`, `parts`;
  a global kind's instance form only for `plugin.msg` and `plugin.admin`), `SubjectError`, `QueueGroup`, `Delivery`,
  `ReplyTo`.
- `src/address/typed.rs`: `Rpc`, `InstanceRpc`, `KindRpc`, `PartitionRpc`, `Topic`, `InstanceTopic`,
  `PartitionTopic` (subject constants bound to message types) and the `Route` and `TopicRoute`
  they resolve to.
- `src/admin/`: `Caller` (`plugin:<id>` for a server plugin), `AdminRequest` (with the `CommandLine` it came from and the caller's
  grants and language, sent on in `CallerInfo`), `AdminOutcome` (the status, the plain lines
  older readers print and the reply's styled ones, `from_reply`, `texts` and `reply`),
  `styled_lines` (none when all plain or past 1 MiB encoded), `AdminError` and its reply codes
  (`typed_set` and `caller_set` word a set that does not parse),
  `StandingChange`, `ProtoOp` (`mod.rs`); `op_node` (a subcommand's node where the op has one),
  `flag_node` (a forced quest's `command.quest.force`), `required_nodes` (`.others` from the
  command's node), `AdminNode` and the `check_grant` guard (`nodes.rs`);
  `AdminRouter` (`router.rs`, `signed_by` signing its `sdk::SIGNED_RPCS` calls): `run` (locate, the `NotHere` retry, the names-only check for a custom
  op, kick and count through node, the announce topic, a quest report on the named or lowest live
  game, mail, an offline grant, audit result, charge-back, rename verdict and rename reset through
  the uid's multi partition, a named region), `run_command` (audited here only when no game
  answers, waiting `RUN_TIMEOUT`), `list_online`, `world_members`, `commands` (node's table with
  the stock rows) and `suggest` (on the target's game, else the lowest live one), none of them
  audited, the account calls behind the grant guard
  (`replace_permissions` too, a typed line's row carrying it), `find_players`, `player_status`,
  `list_servers`, export and the whole-player import, account and uid bans, deletes and
  reactivation, global mail and calendar entries on partition 0, the dead-letter list, show, replay
  and discard, `proto_op` on every gate (a typed call's row carrying both lines),
  `set_maintenance`, `list_audit`, `create_api_key`, `list_api_keys` and `revoke_api_key` (the
  key in the reply only, never its row), the region clock op on
  sdk's `clock/<region>`; `next_offset` and `clock_lines`, the clock op's arithmetic and reply
  (`clock.rs`); `audit` and the one row each call ends with, a routed custom op named by its
  command and carrying both lines, `audit_local` (the row of an op a caller on this process ran
  itself) and `audit_outcome` (a reply's row: "ok", or a warning's or error's first line)
  (`audit.rs`); `plugins`, a plugin list, enable, disable or reload asked of every server of the
  region but admin and dbgate, `send_plugin_message` (sent as `ADMIN_SENDER`),
  `ServerPlugins`, one server's answer, and `plugin_op_name` (`plugins.rs`).
- `src/broker/in_process.rs`: `InProcessBus` and its client, the router behind the all-in-one
  binary; the in-memory KV buckets its servers share by name.
- `src/broker/incoming.rs`: `Subscription`, `Service`, `Request` (with the NATS account a request
  crossed in from and its unverified `OperatorClaim`), `Responder` (`wants_reply` tells a request from a publish, `pass` leaves a
  fanned-out request to another subscriber), `Incoming`,
  `FailStatus`; undecodable messages skipped or answered `BAD_REQUEST`.
- `src/broker/mod.rs`: `Broker` (connect, `in_process`, publish, request, `request_signed`,
  subscribe, serve,
  `serve_ping`, close, `reconnects`, a count that never moves in-process, `is_in_process`), the
  `Backend` enum, `RawSubscription` (a NATS subscriber or a channel); broker-level behaviour tests
  on the in-process backend.
- `src/broker/nats.rs`: `NatsBackend` behind the `nats` feature (on by default): `async-nats`
  connect, event log, publish and request error mapping, the `Nats-Request-Info` account of a
  request from another account, a `close` that waits for the connection to close; S11 and publish-then-close against a live server via `OPEN_SHEN_TEST_NATS_URL`.
- `src/catalogue.rs`: Subject constants, one module per serving service; `dbgate::*`,
  `gate::PROTO_REMAP`, `gate::PROTO_CLEAR_REMAPS` and `gate::PROTO_LOAD_SCHEMA`,
  `game::ADMIN_COMMAND`, `game::ADMIN_RUN`, `game::ADMIN_SUGGEST`, `game::SERVER_ANNOUNCE`, `game::GACHA_RELOAD`, `game::HOME_DROP`,
  `game::ACTIVITY_CHANGED`, `game::HOME_ENTER`, `game::HOME_OWNER_FACTS`, `game::MAIL_GLOBAL`,
  `game::MATCH_RESULT`,
  `game::MP_APPLY`, `game::MP_APPLY_RESULT`, `game::MP_MATCH_JOIN`, `game::PLAYER_KICK`,
  `game::PUSH_MAIL`, `game::PUSH_OFFLINE_OP`, `game::PUSH_SOCIAL` and `game::TUNNEL_OPEN`, the
  mail, social, `OFFLINE_OP_ADD`, calendar, blueprint, `MP_STATUS_*` and `MATCH_UNIT_*` subjects
  in `multi::*`, every `node::*` subject and `node::DEFAULT_SERVER_TTL_MS`, every `G.sdk.*`
  subject in `sdk::*` with `REGION_RPCS` and `REGION_TOPICS` (what a region's own NATS account
  reaches) and `SIGNED_RPCS` (what it reaches with an operator's signature), `server::PING`; `PLUGIN_KV` (`plugin.kv.call`) and its
  `PLUGIN_KV_CHANGED` fan-out (`plugin.kv`) in both `dbgate` and `sdk`.
- `src/command_tree.rs`: `CommandInfo::with_tree`, `flat_tree` (an empty tree reads as a
  legacy command, a builtin's row as none), `legacy_tree` (its usage as a missing summary) and
  `row_tree`, the `RowTree` every reader of node's table installs (a tree with no hash, or one
  this build can't read or refuses, as raw words; the empty-tree and raw-word paths serve
  tree-less peers, kept for one release), the `FlatTree` proto conversions (an argument
  type with no kind this build knows reads as `Unknown`), `TargetRule` to `CommandTargetRule`,
  `CommandTreeError`.
- `src/config.rs`: `BrokerConfig`, `BackendConfig`, `NatsConfig` (a token, a credentials file or
  `user` with `password`, at most one; token, password and URL credentials redacted from Debug;
  `jetstream_domain`, `kv_replicas`, `lease_ttl_ms`), `HubConfig`, `HubAddress` (`unix:` and
  `tcp:` forms) and their defaults; the 10 MiB payload cap.
- `src/error.rs`: `BrokerError` and `BackendError`, and the mapping between them.
- `src/hotfix.rs`: `HotfixConfig` and `ResVersionConfigToml` (a `[[dispatch.hotfix]]` entry),
  `hotfix_for`, the entry for the exact client version (no built-in revisions), and
  `check_hotfix`, which refuses an empty or duplicate `version`.
- `src/hub/`: The socket hub: frames, shared-secret handshake, `serve_hub` and the hub client.
- `src/kv/lease.rs`: `Lease` and `Kv::acquire`, `renew` (a renewal that landed unanswered is found again
  by its owner), `release`; `StateKv::take_over`, which
  renews the lease, then bumps its fence key (named after the bucket's incarnation); `Tenure`,
  what every `StateKv` write checks; `LeaseTerm` (incarnation and fence revision, `LOCAL` for the all-in-one)
  and `Fence`, which drops an answer from an older term.
- `src/kv/leases.rs`: `Leases` (`shared`, `split`, `run`) and `LeaseEvent`: one runner claims its
  share of each service's `PartitionMap` (counted among the instances whose one
  `member.<owner>.<services>` key names it, after a grown count held for one ttl, at once after a
  drop, 16 claims at a time beside the renewals, one lease scan), renews all leases at once every ttl / 3, gives each
  up on its own timer five sixths of a ttl after its last renew (so one bad renewal loses nothing), serves
  as long after winning, on a timer of its own, looks for free leases every ttl / 6, drops and
  reclaims any partition whose fence moved or belongs to an older bucket incarnation (one fence
  scan per state bucket, all at once), releases on stop. `split` puts partition k's fence in
  state bucket `k % count`.
- `src/kv/memory.rs`: `MemoryKv`, the in-process bucket with revisions, delete markers (a state
  bucket's expire after `DELETE_MARKER_TTL`) and expiry (every 1024th write drops all expired
  keys).
- `src/kv/mod.rs`: `Kv`, a plain bucket (`open`, `open_capped`, `open_leases`, `get`, `create`,
  `update`, `delete`, `scan`), and `StateKv`, a partition state bucket (`in_memory` for one of
  this process alone) whose `put`, `update`, `delete` and `write_all` take a `Tenure`, and
  `write_grouped` several (at most `BATCH_WRITES`), all refusing `fence.` keys;
  `BATCH_WRITES`, `DELETE_MARKER_TTL`, `Revision`, `KvEntry`, `KvConfigError`, `KvError` and the
  key rule both backends share; `Kv::set_delay` and `StateKv::set_delay` under the `fixtures`
  feature.
- `src/kv/nats.rs`: `NatsKv`, a JetStream KV bucket in the broker's `jetstream_domain`, every
  call (each scan step on its own) bounded by a timeout under the bucket's ttl; fenced writes go
  out as atomic batches, a check per fence then up to 500 writes, deletes with a per-message ttl a
  state bucket allows (turned on when an older one is opened).
- `src/lib.rs`: Re-exports and the lock test.
- `src/metrics.rs`: Broker and hub metric names and the helpers that record them.
- `src/multi.rs`: `Partition`, `PartitionMap` (`of_uid`, `of_key`, `all`, `REGION`,
  `SPLIT_DEFAULT` of 64, `ALL_IN_ONE` of 1) and the `partitions` endpoint a multi registers,
  written by `endpoint` and read by `from_servers`.
- `src/plugin.rs`: `PluginTarget` (instance, any, every), the `plugin.msg` and `plugin.cast`
  subjects it resolves to under the sender's region or `global`, their delivery and routes;
  `admin_route`, each server's `plugin.admin` subject.
- `src/presence.rs`: `Presence`, the registration and heartbeat client every server runs against
  its region's node (a heartbeat node's `server_ttl_ms` cannot cover twice is logged at `error!`;
  `command_list` takes a new command list to register again with),
  `PresenceEvent`, and the `Load`, `ServerState` and `LoadReport` it reports.
- `src/proto.rs`: Includes the generated `open_shen.transport.rs`; the `SendMail` op golden test.
- `src/router/client.rs`: `ClientCore`, the demux of deliveries to subscriptions and pending
  requests shared by the hub and in-process clients; `RawMessage`.
- `src/router/mod.rs`: `Router`, the subscription table of the hub and in-process backends: fan-out,
  queue group round robin, reply inboxes, no-responders.
- `src/settings/clock.rs`: `ClockOffset`, the region's admin offset shared by every clone (`shift`,
  `now`), and `follow_clock`, sdk's `clock/<region>` setting into it, listed at start and every
  60 s and taken from `G.sdk.setting.changed` between; a non-zero one logs at `warn!`. Game and
  multi follow it.
- `src/settings/mod.rs`: `StopServerWindow`, the `maintenance/<region>` sdk setting value, and
  `maintenance_key`; `ClockSetting`, the `clock/<region>` value (an empty one is offset 0), and
  `clock_key`; `SettingStamp`, the `updated_at_ms` a receiver last applied for a key.
- `src/styled.rs`: `Text` to `StyledLine` and back, `Style` to `TextStyle`, `Status` to
  `CommandStatus` and back.
- `src/ticket.rs`: `GateTicket` (`os1:<client_version>:<region>:<sig>`, signed with the server
  key) and `TicketError`.
- `src/tunnel/`: The gate to game tunnel: frames, connection, TLS, endpoints, listener and
  connector.
- `src/wire/envelope.rs`: Payload codec (`u16` header length, `Envelope`, body sliced without a
  copy), `Context` and its `rpc` span, `TraceId`, `Sender`, `EnvelopeError`; golden-byte tests.
- `src/wire/mod.rs`: Wire module list: the envelope codec, operator signatures and the game
  payload.
- `src/wire/operator.rs`: `OperatorKey` (SHA-256 of a login token, the hash sdk stores),
  `OperatorClaim`, `OperatorTokenKind`, the signing input and its HMAC-SHA256, `OPERATOR_SKEW`;
  golden-vector tests.
- `src/wire/payload.rs`: `GamePayload::from_packet` and `to_packet`, `GamePayloadError`; golden
  tests.
- `tests/conformance.rs`: Delivery rules S1 to S11 against the in-process and hub backends, S1 to
  S10 against NATS when `OPEN_SHEN_TEST_NATS_URL` is set.
- `tests/fixtures/`: Test-only RSA-2048 keys from `openssl genpkey`, `keys/` and `other-keys/`, each
  a `server.pem` and a `client/2.pem` (`openssl rsa -traditional`).
- `tests/kv.rs`: KV and lease rules against the in-process backend, and JetStream with
  `--ignored` and `OPEN_SHEN_TEST_JETSTREAM_URL`.
- `tests/kv_partition.rs`: A lease owner and KV calls against a JetStream server paused through
  `OPEN_SHEN_TEST_JETSTREAM_CONTAINER`, run with `--ignored`.
- `tests/tunnel_end_to_end.rs`: Session messages over memory, TCP with TLS (by IP and by an
  advertised host name) and Unix tunnels; a gate pinned to another certificate.
