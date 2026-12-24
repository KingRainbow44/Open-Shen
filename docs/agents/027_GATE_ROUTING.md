# Human - Gate Routing

"Tunnel negotiated over broker"

"New `node` binary, registry only"

"Official transfer"

"Ticket + first-packet fallback, mixed worlds allowed"

"Multi-region by design"

"Account ban (sdk)"

"Region ban (uid)"

"Account/player delete"

---

# Agent - Gate Routing

## Scope

Builds `src/open-shen-gate/src/routing/`: what a session does with decoded client packets and
what the gate does with tunnel traffic. Covers the `GetPlayerTokenReq` flow (sdk token check,
dbgate uid lookup or creation, the seed exchange), login arbitration through node on
`PlayerLoginReq`, opening the session on the chosen game's tunnel, forwarding both ways,
per-receiver re-encoding for mixed-version worlds, kicks and disconnects in both directions,
re-pointing a live session to another game for co-op and homes, load reports to node,
and what happens when a game or a tunnel dies.

Left to other plans: the session task, codec, keys and limits (026_GATE_SESSION); tunnel framing
and the connector pool (013_TRANSPORT_TUNNEL); node's arbitration and choice (028_NODE); what the
game does on session open, login, save and transfer (030, 031, 033); the token store (023), the
uid store (029), the gate list (025).

Human decisions this plan follows, in the ledger's words: the broker carries control traffic only
and the gate opens one multiplexed tunnel per game server, negotiated over the broker; node is a
registry (online map, login arbitration, game choice for the gate) and routing is the broker; a
co-op transfer saves the guest and the gate re-points the session at the host's game server, the
same way in-process and across servers, homes included; dispatch puts the client version in the
gate ticket; the gate belongs to a region; an account ban kicks online sessions, a region (uid)
ban is refused at token exchange with the black-uid retcode, and a deleted account or player is
refused. Human answers: a banned account or uid is answered `BLACK_UID` (21) and a deleted one
`ACCOUNT_VEIRFY_ERROR` (12), codes the client has text for (031#ban-retcode); an account ban is
refused here, at the game server connection, not at sdk login (023#ban-vs-login, replacing the
ledger's "refused at sdk"): sdk answers a banned account's live combo `ACCOUNT_FREEZE` and the
gate answers it 21; an unreachable sdk is retried until the token request's deadline, then
answered `FAIL` (027#sdk-unreachable); the client's transfer fields pass on a fresh login unless
a `[gate]` switch zeroes them (027#zero-transfer-fields); a ban's 21 carries its end time and
reason, from sdk for an account ban and from dbgate for a region ban (027#ban-details); a
permanent ban ends 50 years from now, sent past `i32::MAX` in the unsigned field
(027#permanent-ban-time).

## Depends on

- 026_GATE_SESSION: `SessionTask` (its awaited `on_closed` hook and the `uid` span field),
  `SessionCore`, `SessionHandle` (`uid`, `account`, `version`, `peer()`, `game()`, `set_game`),
  `SessionTable` (with `load()`, the session count watch), `SessionInput`,
  `Outbound::{send, send_encoded, switch_to_session, close_after_flush, version, handle}`,
  `OutboundKey`, `Flush`, `count_left_out`, `LimitsConfig::{token_deadline_ms,
  login_deadline_ms}`, `GateConfig`, and `run`'s drain hook between the session join and the udp
  stop.
- 013_TRANSPORT_TUNNEL: `TunnelConnector::{new, get}`, `TunnelTx::{send, close}`, `TunnelEvent`,
  `OutboundBatch::{frames, session_open, session_close}`, `OutFrame::encode`,
  `TunnelSessionOpen`, `TransferTarget`, `TunnelSessionTransfer`, `LostReason`, `TunnelError`,
  `SessionId`, `FrameFlags`. `TunnelSessionOpen` is 013's `{ uid = 1, account_id = 2,
  login_epoch = 3, client_ip = 4, transfer = 5, client_version = 6 }`; `TunnelEvent::Frame` and
  `Fanout` carry `flags`; `TunnelError::Refused(TunnelOpenRefusal)` when the game refuses the
  tunnel. Every `tcp:` tunnel runs inside TLS with its single-use token (013); routing never sees
  either.
- 005_KCP: `KcpServer::close_after_flush(conv, reason, deadline)`, reached through 026's
  `Outbound::close_after_flush`.
- 028_NODE: `LoginBeginReq`/`Rsp` with `LoginOutcome` (`GRANTED`, `NODE_RECOVERING`,
  `NO_GAME_SERVER`, `TARGET_OFFLINE`, `STILL_ONLINE_ELSEWHERE`, `HELD`), `LoginAbortNotify`,
  `ServerChangedNotify`, `Presence::start`, `PresenceEvent`, `LoadReport`, `Load`, `ServerState`,
  `Endpoint`.
- 011_TRANSPORT_BROKER: `Broker`, `Context::for_player`, catalogue entries `G.sdk.token.verify`,
  `R.dbgate.player.uid`, `R.node.login.begin`, `R.node.login.abort`, `R.node.server.changed`,
  `G.sdk.account.changed` (the gate subscribes too).
- 004_CRYPTO: `RsaKeys::{exchange_seed, has_key}`, `KeyId`, `ServerSeed`, `SessionSeed`,
  `SeedRules`, `session_pad`.
- 003_TYPES: `Uid`, `AccountId`, `Retcode`, `CloseReason`, `ClientSeq`; this plan adds
  `TOKEN_PARAM_ERROR = 35` to the `Retcode` list.
- 008_PROTO_REPO: `Packet`, `Version`, `MessageKind` (stable command ids, so gate and game built
  from different protocol revisions share a tunnel), `game::{GetPlayerTokenReq,
  GetPlayerTokenRsp, PlayerLoginReq, PlayerLoginRsp, ServerDisconnectClientNotify,
  CombatInvocationsNotify, AbilityInvocationsNotify}` and the typed payload variants (007),
  whose `Raw` entries are delivered only to receivers on the version they were decoded under;
  `Version::encode_drops(self) -> EncodeDrops { raw_entries, entity_ids }` (007), each version
  crate's cumulative relaxed-atomic totals of what its encoders left out.
- 023_SDK_ACCOUNTS: `VerifyTokenReq { account_id, combo_token }`,
  `VerifyTokenRsp { retcode, account: AccountInfo, banned_until_ms, ban_reason }` with
  `ACCOUNT_FREEZE` and the ban's end and reason for a live combo of a banned account,
  `ACCOUNT_NOT_EXIST` only for a live combo of a deleted account (a revoke that failed) and
  `TOKEN_ERROR` for a revoked, missing, expired or foreign token;
  `AccountChangedNotify { account, change }`.
- 029_DBGATE: `GetPlayerUidReq { account_id }`,
  `GetPlayerUidRsp { retcode, uid, created, banned_until_ms, ban_reason,
  finish_collection_id_list }`, the last copied into `GetPlayerTokenRsp`, with `BLACK_UID` and
  the ban's end and reason for a region-banned uid and `ACCOUNT_NOT_EXIST` for a deleted player.
- 025_DISPATCH: reads this gate's `kcp` endpoint, load and state from node's
  `R.node.server.list`; the gate sends dispatch nothing (`GateHeartbeatNotify` is retired, human
  answer 025#6). Dispatch derives the region's key itself with `Ec2b::for_region` (004).
- 012_TRANSPORT_BACKENDS: `[broker] heartbeat_interval_ms`, the node presence heartbeat period.
- Assumed, not yet stated by their owners:
  - 030, 031, 033: the game forgets a session when it sends `SessionTransfer`, so a later
    `SessionOpen` for the same session id on the same tunnel is legal; a transfer login is
    `SessionOpen` with `transfer` set, followed by the cached `PlayerLoginReq` with
    `ClientSeq::NONE`.

## Design

### Module layout

```
src/open-shen-gate/src/routing/
  mod.rs        Routing (per session), Phase, RoutingDeps
  token.rs      GetPlayerTokenReq flow, GetPlayerTokenRsp building
  login.rs      PlayerLoginReq flow, the session open batch
  forward.rs    client -> tunnel, tunnel -> client
  router.rs     the tunnel router task, fan-out per version
  transfer.rs   re-pointing a session
  kick.rs       account ban and delete kicks before routing, game down handling
  report.rs     presence, drain
  refuse.rs     pure mappings from refusals to retcodes and close reasons
```

### Per-session state

```rust
pub(crate) struct Routing {
    deps: Arc<RoutingDeps>,             // broker, connector, keys, table, config
    phase: Phase,
    pending: Option<Pin<Box<dyn Future<Output = Step> + Send>>>,   // one broker step in flight
    parked: VecDeque<(Packet, ClientSeq)>,                         // see "Parking"
    login: Option<CachedLogin>,
}

pub(crate) enum Phase {
    AwaitToken,
    Verifying,
    Rejected { until: Instant },        // a failure response is out; the client closes, or `until`
    AwaitLogin { account: AccountId, account_uid: String, token: String, keys: IssuedKeys,
        deadline: Instant },
    Opening { epoch: LoginEpoch, game: ServerId },
    Routed { game: ServerId, tunnel: TunnelTx },
    Transferring { target: TransferTarget, deadline: Instant },
    Closed,
}

struct CachedLogin {
    packet: Packet, client_seq: ClientSeq, account: AccountId, account_uid: String,
}

/// What the success `GetPlayerTokenRsp` carried, so a repeated request gets the same answer.
struct IssuedKeys { seed: SessionSeed, server_rand_key: String, sign: String }

impl Routing {
    pub fn on_client_packet(&mut self, packet: Packet, seq: ClientSeq, out: &mut Outbound<'_>);
    pub fn on_tunnel(&mut self, input: TunnelInput, out: &mut Outbound<'_>);
    pub fn on_step(&mut self, step: Step, out: &mut Outbound<'_>);  // the pending future finished
    pub async fn on_closed(&mut self, reason: CloseReason);         // client side is gone
    pub fn pending(&mut self) -> Option<&mut Pin<Box<dyn Future<Output = Step> + Send>>>;
}
```

The handlers are sync: what they write through `Outbound` is queued on the session and sent by
the session task after the `select!` arm returns (026). `on_closed` is awaited by 026's
`on_closed` hook before the session's lease drops, within the 5 s drain on shutdown, so its
`session_close` and `LoginAbortNotify` go out before the session ends.

The session task (026) polls `pending` in its `select!`, so a broker round trip never blocks the
socket, other sessions, or this session's pings.

```
AwaitToken --GetPlayerTokenReq--> Verifying
Verifying --rsp sent, keys switched--> AwaitLogin
Verifying --refused--> Rejected --until--> Closed (LoginUnfinished)
AwaitLogin --PlayerLoginReq, node OK, tunnel ready--> Routed
AwaitLogin --PlayerLoginReq refused--> AwaitLogin (PlayerLoginRsp with a retcode)
AwaitLogin --deadline--> Closed (LoginUnfinished)
Routed --tunnel SessionTransfer--> Transferring --node OK, tunnel ready--> Routed (new game)
Transferring --refused or deadline--> Closed (TransferFailed)
Routed --tunnel SessionClose(r) | Lost | kick(r)--> Closed (r)
any --client disconnect--> Closed
```

`Opening` exists only between node's grant and the tunnel `send`; it is what decides whether a
client disconnect must send `LoginAbortNotify` (below).

### Token flow (`token.rs`)

`GetPlayerTokenReq` in `AwaitToken`. A second one follows the official `getPlayerToken`: once
the uid is set (`AwaitLogin` and later), a different `account_token` is answered
`Retcode::FAIL` ("token not fit") and the same token gets the success response again, rebuilt
from the cached fields ("resend token req, just create a succ rsp back to him"): the seed,
`server_rand_key` and `sign` come from `AwaitLogin`'s `IssuedKeys`, so the client derives the
same session pad, and no new seed is drawn. Both answers go out under `OutboundKey::Current`,
the session pad by then, since the client switched on the first response it processed. While
the first request is still `Verifying` a second is dropped at `debug!`, since a session runs one
broker step at a time.

Every refusal retcode below is the one the official gate, or the dbgate behind it, answers:

1. Validate: `account_uid` 1 to 64 bytes, `account_token` 1 to 512, `client_rand_key` at most 1024
   characters. Failure: response `Retcode::FAIL` (the official "invalid platform" and
   `isAccountValidLogin` failures), `Rejected`.
2. `account_uid` must parse as a decimal non-zero `u32`, else `Retcode::FAIL` (official
   `isAccountValidLogin`). `handle.account.set(account_id)` with the claimed account before sdk
   is asked, so a ban committed during the check reaches the session (Closing and kicks).
   `G.sdk.token.verify` with `VerifyTokenReq { account_id, combo_token: account_token }`. sdk's
   `ACCOUNT_FREEZE` (a banned account) is answered `Retcode::BLACK_UID` and every other sdk
   refusal, `ACCOUNT_NOT_EXIST` for a deleted account included, `Retcode::ACCOUNT_VEIRFY_ERROR`
   (`refuse::sdk_refusal`, human answer 031#ban-retcode). The official `converToProtoRetcode`
   maps every sdk failure to 12 but sdk's -108, which it answers 26 (`ANTI_ADDICT`) and this sdk
   never sends; 21 for a ban departs from it by the human answer, a code the client has text
   for. This is where an account ban is refused (human answer 023#ban-vs-login): sdk's ban
   revokes no combo token and a banned account still logs in at sdk, so its live combo reaches
   this step and sdk answers it `ACCOUNT_FREEZE`. A deleted account's combo is revoked, and a
   missing, expired or guessed token is `TOKEN_ERROR` whatever the account's standing; both are
   answered 12. The 21 carries sdk's `banned_until_ms` as `black_uid_end_time` and its
   `ban_reason` as `msg`, as official dbgate's `checkBlackUidList` fills both with its 21 (human
   answer 027#ban-details). The end is in seconds, rounded down, past `i32::MAX` when it is, up
   to `u32::MAX`; a permanent ban (`u64::MAX`) ends 50 years of 365.25 days after the refusal,
   which the 7.2 client renders right per human answer 027#permanent-ban-time
   (`refuse::ban_end_time`, the refusal's own `UnixMillis::now()`). Every other refusal leaves
   both empty. sdk's own retcode is logged at
   `info!`, throttled. A failure reply from sdk itself (broker `Remote`, any
   `FailStatus`) or one the gate cannot read (`Decode`, `Envelope`) proves sdk was reached and is
   answered `ACCOUNT_VEIRFY_ERROR` too, like the official sdk `FAIL`; a local broker fault every
   retry would repeat (`PayloadTooLarge`, `Subject`, `InProcessNeedsBus`) is answered `FAIL` at
   once (agent). The official gate answers
   `Retcode::TOKEN_PARAM_ERROR` (35) only when a successful check's `is_guest` or `account_type`
   differs from the request (`onAsynCheckCallback`); on an sdk HTTP error the token request goes
   on either way, and when `is_retry_when_http_error` is set the check is also retried in the
   background, which holds nothing up. Here the check is never skipped (human answer
   027#sdk-unreachable, own-infrastructure security): when the broker cannot reach sdk
   (`NoResponders`, `Timeout`, `Closed`, `Connect`, `Backend`) the request is sent again every
   `SDK_RETRY_INTERVAL` (1 s, agent) until the token request's deadline, `[gate.limits]
   token_deadline_ms` (026, 30 s) counted from the request's arrival (agent), and the client is
   then answered `Retcode::FAIL`. The window also ends one `SDK_RETRY_INTERVAL` before
   `[gate.kcp] idle_timeout_ms` (`token::sdk_retry_window`), since a client waiting on sdk sends
   nothing and KCP's idle close would otherwise end it first. Each broker failure logs through
   the sdk subject's throttle.
   A `SUCC` whose `AccountInfo.account_id` is the requested account goes on; a `SUCC` naming
   another account or none is refused like any sdk refusal (agent).
3. `R.dbgate.player.uid` with `GetPlayerUidReq { account_id: account.account_id }`. Dbgate's
   retcode is copied, as the official gate copies dbgate's (`BLACK_UID` for a region-banned
   uid), except its `ACCOUNT_NOT_EXIST` for a deleted player, answered `ACCOUNT_VEIRFY_ERROR`
   (`refuse::uid_refusal`, human answer 031#ban-retcode); dbgate's `BLACK_UID` carries the uid
   ban's `banned_until_ms` and `ban_reason` into the same two fields as step 2's (human answer
   027#ban-details). A broker error is `Retcode::FAIL`, dbgate's own answer to an internal
   failure.
4. Seed: `server = ServerSeed::random()`. When `key_id != 0` and `keys.has_key(KeyId(key_id))`:
   `keys.exchange_seed(.., rules)` gives `session`, `server_rand_key` and `sign`, where `rules`
   is `SeedRules::Strict` when 026's `[gate] strict_seed_exchange` is on and
   `SeedRules::Official` otherwise (the default); a `CryptoError` is `Retcode::FAIL` (the
   official server answers -1 when `client_rand_key` does not decrypt).
   Otherwise the official fallback: `session = SessionSeed::plain(server)`, the seed goes in
   `secret_key_seed`, and a `warn!` names the key id. This covers `key_id` 0 and an unknown
   `key_id` alike, as the official gate does (004).
5. Response `GetPlayerTokenRsp { retcode: 0, uid, account_uid, token: account_token, key_id,
   server_rand_key, sign, secret_key_seed (plain only), client_ip_str, platform_type,
   channel_id, sub_channel_id, country_code, client_version_random_key }`, echoing the request
   where named, sent with `OutboundKey::Region` and `Flush::Now`. `country_code` is the sdk's
   country (024's fixed `"US"`, or `sdk.country` once that config exists; no new broker field) and
   `client_version_random_key` is `const CLIENT_VERSION_RANDOM_KEY: &str = "c25-314dd05b0b5f"` in
   `token.rs`, the value the 7.x client computes `client_version_hash` with (Starlight
   (kitkat-multiverse) sets both and logs in).
6. `out.switch_to_session(session_pad(session))`: every frame queued after the response goes out
   under the session pad, and inbound moves to it on the client's first frame that opens under
   it (026). `out.handle().uid.set(uid)`, the session span records `uid` (026 declares the
   field), phase `AwaitLogin` with the request's `account_token`, the `IssuedKeys` of the
   response and `deadline = now + login_deadline_ms`.

A refusal sends `GetPlayerTokenRsp { retcode, msg }` under the region pad and moves to
`Rejected { until: now + login_deadline_ms }`, closing nothing: the official gate
(`onGetPlayerTokenRsp`, `onGetPlayerTokenReq`) sends a refused response and leaves the session to
the client, and the 7.2 client shows its prompt only while the session is up (a close right after
the response wins with "Server connection lost"). A session still open at `until` closes with
`LoginUnfinished`, the bound an unfinished login has (own-infrastructure security; the official
gate has none but KCP's idle close). A token request in `Rejected` is dropped.

The 7.2 client shows `msg` only as a reason code: the prompt (`UI_BLACKUID_CONTENT`, "Reason for
Ban: {2}") reads its manual text map entry `UI_BLACKUID_<msg>`, and an unknown `msg` shows
`UI_BLACKUID_FORBID_LOGIN_DEDFAUT`, "Account Banned (Default Reason)" (client recovery: the
client's `UI_BLACKUID_` literals and the manual text map). The codes it has text for are
`FORBID_ACCOUNT_EXCHAGE`, `FORBID_PLAYER_DATA_ERROR`, `FORBID_CHAT_INVALID`,
`FORBID_CHEATING_PLUGINS`, `FORBID_ABNORMAL_BEHAVIOR` and `FORBID_ACCOUNT_TRANSFER`; the last also
has its own prompt body, `UI_BLACKUID_CONTENT_FORBID_ACCOUNT_TRANSFER`. The gate sends the ban's
reason as it is, as official dbgate copies its black list row; an operator gives one of these
codes as `--reason` (035) for the prompt to show it.

Why the gate calls dbgate directly (agent, accepted): the official gate sent `GetPlayerTokenReq`
to any game server, which forwarded it through node to dbgate, because node was the only router
and dbgate's only peer. Here every server is on the broker, `R.dbgate.player.uid` is already in
011's catalogue as gate to dbgate, and the game server adds nothing to a uid lookup: its two
official checks (stop-server window, white-listed IPs) are deployment state the gate can read
from config. Going through a game would also force picking a game before the uid exists, while
node's arbitration needs the uid to pick one.

### Login flow (`login.rs`)

`PlayerLoginReq` in `AwaitLogin`:

1. Check it as the official `playerLogin` does: `token` must equal the `account_token` of the
   token request and `target_uid` must be 0 (only the gate's replay sets it), else
   `Retcode::FAIL`. Overwrite what the official `queryPlayerStatusResult` takes from the session
   before it caches the login, wherever the gate holds the value: `account_uid`, `gm_uid`,
   `account_type`, `channel_id`, `sub_channel_id`, `is_guest`, `tag`, `country_code`,
   `reg_platform` and `birthday` from the cached success `GetPlayerTokenRsp` (the official
   session copies them from its token response), `is_editor` false (KCP takes only the player
   connect data), `client_token` the session's KCP token and `client_port` the port of
   `handle.peer()`. Waiting on their sources: `login_rand` (node's login state, 028) and
   `extra_bin_data` (sdk's account data, 023) pass as the client sent them, and `gm_uid`,
   `account_type`, `is_guest`, `tag`, `reg_platform` and `birthday` stay 0 or empty in the token
   response until sdk supplies them: 023's `AccountInfo` carries none of them. `is_transfer`,
   `target_home_owner_uid` and `target_home_param` pass as the client sent them on a fresh
   login, as they do officially; `[gate] zero_fresh_transfer_fields` (off by default, stricter
   than official, human answer 027#zero-transfer-fields) zeroes all three. Only the transfer
   replay sets them (Transfer step 3). Cache it (`CachedLogin`), for the transfer replay.
2. `R.node.login.begin` with `LoginBeginReq { uid, session_id, fresh: true }` and
   `Context::for_player(uid)`, so one trace covers gate, node, dbgate and game (011).
3. Refusals answer `PlayerLoginRsp { retcode }` with the request's `ClientSeq` and stay in
   `AwaitLogin`; mapping in `refuse.rs`, each from the official `playerLogin` and
   `queryPlayerStatusResult`:

   | Outcome | Retcode | Official case |
   |---|---|---|
   | a second `PlayerLoginReq` while node is asked or the tunnel opens (during a transfer it is dropped like any client packet) | `REPEAT_LOGIN` | "wait for redis result" |
   | token mismatch, non-zero `target_uid` | `FAIL` | "token not fit", "target_uid is not 0" |
   | `NODE_RECOVERING` | `STOP_SERVER` with `stop_server_info` ("No game server", below) | `FAIL`, status lookup failed |
   | `NO_GAME_SERVER` | `STOP_SERVER` with `stop_server_info` | `FAIL`, "find gameserver_id failed" |
   | `HELD` (an admin import holds the uid, 028) | `WAIT_OTHER_LOGIN` | none; the hold is Open Shen's (agent) |
   | broker `Timeout`, `NoResponders`, `Remote` | `STOP_SERVER` with `stop_server_info` | `FAIL`, status lookup failed |
   | tunnel `get` fails (any `TunnelError`, `Refused(TunnelOpenRefusal)` logged with its refusal) | `STOP_SERVER` with `stop_server_info`, and `LoginAbortNotify { uid, epoch }` | `sendPacketToTargetService` failed |

   Which prompt the client shows for each is an in-game check. Every refusal of a pending login
   starts a new `login_deadline_ms`, so the session is not closed under the prompt.

   No game server: the 7.3 client leaves the login screen as soon as the token reply succeeds, so
   the token step asks first. Beside dbgate's uid lookup it asks `R.node.server.list` for games,
   again each second for up to 5 s, and with no `LIVE` one refuses with `STOP_SERVER`, `msg` (the
   dialog's title) and `stop_server { stop_begin_time, stop_end_time, content_msg }`. Official 3.4
   refuses a token request with the same code and fields inside a stop window. A full game counts
   as live, since node sends a returning player to the game that still holds it.

4. `GRANTED { game_server_id, login_epoch }`: phase `Opening`, `handle.set_game(Some(game))` so a
   node down notice for that game reaches the session, then `connector.get(game)`. A `GRANTED`
   with game id 0 or a non-zero retcode is refused with `FAIL`, aborted at node with its epoch and
   counted as `malformed_grant`.
5. Build one batch: `session_open(session, &TunnelSessionOpen { uid, account_id, login_epoch,
   client_ip, transfer: None, client_version, protocol_version })`, `account_id` from
   `handle.account`, the `AccountId` parsed in the token flow, `client_version` from
   `handle.client_version`, the text of the ticket detection verified (empty without one, 031),
   `protocol_version` the `Version::name` of `handle.version` (048's per-sender mark), then
   `frames(session, [login, parked...])` in order, then `tunnel.send(batch)`, phase `Routed`. A
   failed `get` or `send` puts `set_game(None)` back.

`client_ip` is the 4 or 16 address bytes of `handle.peer()` when the batch is built, the
session's current address (026), never the one from `Connected`. The game then loads, commits to
node (028) and answers `PlayerLoginRsp` through the tunnel, which the gate forwards like any
frame. Pings are the game's from the first one it receives (026, 031). A transfer's second
`PlayerLoginRsp` is forwarded to the client the same way, as the official gate does (033).

### Parking

Packets other than login packets that arrive before `Routed` (agent):

- Before `PlayerLoginReq`: dropped with a throttled `debug!`. Nothing can use them; the game only
  exists once node has chosen one.
- After `PlayerLoginReq`, while node and the tunnel are being asked: parked (at most 64; more
  closes with `LoginUnfinished`) and sent in the same batch, right after the login frame, so
  their order relative to the login is the client's.

### Forwarding (`forward.rs`)

Client to game, in `Routed`: each packet becomes `OutFrame::encode(&packet, seq)` in its own
`OutboundBatch::frames` call and `tunnel.send`. `TunnelError::Stalled` or `Closed` means the
tunnel is gone as a whole; the router's `Lost` event closes the session, so the error is only
logged at `debug!`.

Before encoding, `CombatInvocationsNotify` and `AbilityInvocationsNotify` entries whose payload
is `Raw` (an argument with no `payload` mapping in the base schema, 007) are counted per argument
(`open_shen_gate_raw_invoke_entries_total`). They are forwarded unchanged and keep the version
they were decoded under. On the way out, 007's encoder for the receiver's version keeps a `Raw`
entry for a receiver on that same version and leaves it out for a receiver on any other, which
would misread those bytes; 026's `count_left_out` logs and counts each one left out, per version
and argument. The encoder's own totals per receiver version, `raw_entries` and `entity_ids` (an
entity id too wide for the receiver's layout, also left out), are read from
`Version::encode_drops` (Reports).

Game to client: the router hands the session `TunnelInput::Frame { kind, client_seq, body,
flags }`; the session decodes with `Packet::decode_base(kind, &body)` and sends it with
`Outbound::send` in its own version, `Flush::Now` on `BATCH_END`. Typed invoke payloads are
re-numbered, and entity ids shifted to the receiver's layout (003), by the version encoder itself
(007 "Embedded payloads"), so a mixed-version world needs no gate code beyond choosing the
receiver's `Version`.

### Tunnel router (`router.rs`)

One task reads the connector's merged `(ServerId, TunnelEvent)` receiver (013) and never awaits
anything slow (013 backpressure rule):

```rust
pub(crate) enum TunnelInput {
    Frame { kind: MessageKind, client_seq: ClientSeq, body: Bytes, flags: FrameFlags },
    Encoded { cmd_id: CmdId, body: Bytes, flags: FrameFlags },   // fan-out, already per version
    Closed(CloseReason),
    Transfer(TunnelSessionTransfer),
    Lost,
}
```

- `Frame { session, .. }` from game G: look the session up; drop at `debug!` when missing or when
  `handle.game() != Some(G)` (a frame crossing a transfer, 013 O6). Else `try_send`.
- `Fanout { sessions, kind, body }`: decode the base body once; group the live target sessions of
  G by `handle.version`; per version, `count_left_out` (026) then encode once, which also applies
  that version's entity id shift; `try_send` an `Encoded` to each. This is the "once per distinct
  version" rule of 013.
- `Closed`, `Transfer`: delivered to the session like a frame.
- `GoAway`: G is draining; existing sessions stay until G closes them. Nothing else changes,
  because node already stops choosing G (028).
- `Lost(reason)`: every session with `handle.game() == Some(G)` gets `Lost`. `warn!` naming G
  and the reason. `Lost` names no tunnel, and one from a tunnel the connector already replaced
  can arrive after the redial, so a session whose own tunnel is still open ignores it. The gate
  holds each tunnel to G until a `Lost` takes it: tunnels to one game close in the order they
  open, so each `Lost` takes the oldest held tunnel once it is closed, and reports that tunnel's
  incarnation unreachable unless the reason is `PeerClosed` or `LocalClose`. A tunnel already
  closed when the connector hands it out is never held, nor is one held twice.
- A full session inbox closes that session with `CloseReason::WaitSndMax` (026).

### Closing and kicks

- Client quits or times out (`KcpEvent::Closed`, 005): `on_closed` sends, in `Routed`,
  `session_close(session, reason)` on the tunnel; in `Opening`, `LoginAbortNotify`; then the
  session task ends and its lease drop removes the table entry. A session closing while node is
  still being asked (`LoggingIn`, `Transferring`) hands the in-flight `login.begin` to a task on
  `RoutingDeps::late_aborts`, which awaits it (bounded by the broker request timeout) and aborts
  a grant it returns (human, open question 3); the session ends at once, so a slow node cannot
  hold the shutdown drain (agent). A transfer
  between retries asks node no more: `begin_transfer` watches the session's `closing` token,
  which `on_closed` cancels first, and gives up in its retry sleep.
- Gate limit (rate, bad frames, deadline; 026): as above, then KCP `Close` with the reason, at
  once.
- Game kicks (tunnel `SessionClose(r)`): `ServerDisconnectClientNotify` if the version has it
  (`out.version()` and its `cmd_id`), then `out.close_after_flush(r, now + 5 s)`, so the kick
  replies reach the client before the disconnect (agent; Starlight (kitkat-multiverse) awaits its
  kick replies the same way); nothing goes back to the game. Gate-limit closes keep the immediate
  `Close`, unless a `close_after_flush` came first, whose reason then stands (026).
- Game or tunnel dies (router `Lost`): KCP `Close(ServerShutdown)`.
- Account ban or delete (`G.sdk.account.changed` with `BANNED` or `DELETED`, fan-out, every
  gate): one subscriber task scans `SessionTable::snapshot()` and sends
  `SessionInput::AccountKick` to each session whose `handle.account` matches. When the inbox is
  full, KCP closes the session with `ServerKick` only while `handle.game()` is none; one pointed
  at a game is left open, since the handle cannot tell `Opening` from `Routed` (agent). The
  session closes with `ServerKick` in every phase before `Routed` (the token and login stages,
  `Verifying` included, `Opening` too, whose grant `on_closed` aborts at node, and a transfer)
  and ignores the kick once `Routed`: a session already in a game is kicked by that game (031),
  which closes it through the tunnel. `handle.account` holds the claimed account from before
  sdk's token check, so a ban sdk commits while it checks still finds the session. Gate and node
  keep no ban state; sdk publishes each instance's changes in commit order, `BANNED` and
  `DELETED` only while the row still shows them, so the gate re-checks nothing.
- Node declares G down (`R.node.server.changed`, DOWN for G naming incarnation I): I = 0 always
  counts. Else the gate compares I with the newest tunnel it holds to G or, holding none, the
  last one a `Lost` took. If that tunnel is open, a different I is a late DOWN for an old
  incarnation and is ignored; if it is closed or lost, an equal I is ignored, since sessions on G
  are then heading to a newer tunnel. Otherwise every session on G, opening ones included, closes
  with `ServerShutdown`, and every tunnel held to G is closed, staying held until its own `Lost`.

Client disconnect reasons map to `CloseReason::from_code(code)`, defaulting to `ClientClose`;
`Idle` and `DeadLink` are `Timeout`, `WaitSndMax` is `WaitSndMax`. `Evicted` (005: a pending
session closed for a new connect) is `Timeout` on the wire, but counts under its own `evicted`
label in `open_shen_gate_session_closes_total`, so a connect flood shows apart from idle closes.
Node declaring a game down closes that game's sessions even while its tunnel still looks open: a
game node gave up on may still hold players, and node may already be loading them elsewhere, so
the gate cuts them off rather than risk a double load (a double load corrupts saves, a disconnect
costs a relogin).

### Transfer (`transfer.rs`)

The guest's game saves the guest, reports it `Offline` to node, then sends `SessionTransfer
{ target }` as its last frame for the session (013 O3, 028, 033). The gate:

1. Phase `Transferring { target, deadline: now + 30 s }`; `handle.set_game(None)`. Client packets
   are handled as the official gate handles them (`onPlayerTransferNotify`,
   `asyncQueryTransferTargetStatusCallback`, `PlayerSession::initPacketHead`): the session keeps
   pointing at the old game until the target's game is known, every client packet meanwhile goes
   to that old game, and the old game, which has already logged the player out, discards it. Here
   the old game forgot the session when it sent `SessionTransfer`, so the gate drops those packets
   itself at `debug!`, pings included (they are the game's, 026). Nothing is parked. From step 4
   on, packets go to the target game, behind the replayed login. A `SessionTransfer` without a
   target, or before a login was cached, closes with `TransferFailed` and tells the game nothing,
   since it already forgot the session.
2. `R.node.login.begin` with `transfer_to_player: host` or `transfer_to_home: owner`. A
   `player_uid` target equal to `handle.uid` (back to one's own world: BackMyWorld, a kick, a
   dissolved world; 033) is sent as `LoginBeginReq { fresh: true }`, since node answers
   `TARGET_OFFLINE` for a transfer to oneself.
   - `STILL_ONLINE_ELSEWHERE` and `NODE_RECOVERING`: retry after 250 ms, doubling up to 2 s, until
     the deadline. The old game's `Offline` status and this request travel on different subjects,
     which the broker does not order (011), so the first try can lose the race (agent).
   - `TARGET_OFFLINE`, `NO_GAME_SERVER`, or the deadline: close `TransferFailed` (11, the official
     reason), `LoginAbortNotify` if an epoch was granted.
3. `handle.set_game(Some(game))` from node's grant, as for a fresh login, then
   `connector.get(game)`, then one batch: `session_open` with `transfer: Some(target)` and the new
   epoch, then the cached `PlayerLoginReq` with `ClientSeq::NONE`, `is_transfer` set and only the
   gate's target filled: `target_uid` or `target_home_owner_uid`, the other and
   `target_home_param` zeroed (the client's own request was answered at the
   first login; the official gate re-sends its cached login the same way). The target's
   `PlayerLoginRsp` is forwarded to the client (033).
4. Phase `Routed { game }`. A failed `get` or `send` puts `set_game(None)` back and closes with
   `TransferFailed`.

The same game may be chosen (host on the guest's game, or a home on it): the batch goes on the same
tunnel and the game treats it as a new session open, which is what "same mechanism in-process and
cross-server" asks for.

### Reports (`report.rs`)

- Node: `Presence::start(broker, region, vec![Endpoint { name: "kcp", address }], vec![], load,
  heartbeat_interval)`, `heartbeat_interval` being `[broker] heartbeat_interval_ms` (5 s),
  `region` the gate's own (`[server] region`, the broker's region), `address` 026's
  `gate.advertise_domain` when set, else `gate.advertise_host`, with `gate.advertise_port`, as
  `ip:port`, `[v6]:port` (bracketed IPv6 preferred; dispatch splits a bare one on its last `:`) or
  `name:port` (letters, digits, `-`, `.`, `_`), and `load` a
  `LoadReport { load: Load { current, max: max_sessions }, state }`, with `current` from 026's
  `SessionTable::load()` watch, so the report updates whenever a session opens or closes. Dispatch sends an IP literal
  as `gateserver_ip` and anything else as `gateserver_domain_name`, by the address alone, not
  by which key held it (025).
  `PresenceEvent::Superseded`: `error!` and shut the gate down (028). Node's `load_config` checks
  `server_ttl_ms` against node's own `[broker] heartbeat_interval_ms` (028), and its register
  reply carries the TTL, so `Presence` logs a gate or game heartbeat too slow for it at `error!`
  (human, open question 1).
- Dispatch: nothing is published. Dispatch picks a gate per region from node's
  `R.node.server.list` (025); the client secret it hands out is the region Ec2b that dispatch and
  every gate derive from the client-internal region id (004), so no key travels and a gate
  restart changes nothing.
- Encode drops: once a second, for each `Version::ALL`, read `version.encode_drops()` and set
  `open_shen_gate_encode_drops_total` with `Counter::absolute`, `kind` `raw_entry` from
  `raw_entries` and `entity_id` from `entity_ids`. When `entity_ids` rose since the last read, a
  `warn!` names the version and the increase: server indexes stay at or below `ENTITY_MAX_INDEX`,
  so it is an allocation bug or a client-allocated id forwarded to a narrower version (007).
- Drain on shutdown: 026's drain stops new connects and closes every session with
  `ServerShutdown`, each awaiting `on_closed`, which sends `session_close` to its game; the
  presence report moves to `Draining`. 026's drain hook, run after the session tasks end and
  before the udp task stops, sends `go_away` on every tunnel, calls `Presence::stop`, then waits
  for the late aborts still in flight, all within the same 5 s deadline.

### When a game or tunnel dies

- Tunnel lost (process killed, network cut, stalled): `Lost` closes every session on it with
  `ServerShutdown`; sessions do not survive their tunnel (013). Clients re-log in, node routes them
  by its online map once it has purged G (028 liveness probes: about a second after the
  connector's `unreachable` report).
- A login whose game dies between grant and open: `connector.get` fails, the client gets
  `FAIL`, node gets `LoginAbortNotify` and restores its previous entry.
- Node down: logins fail with `FAIL` (no responders); routed sessions keep working, since
  forwarding never touches node.
- sdk down: token requests wait, asking sdk again every second, and are answered `FAIL` at the
  token request's deadline or a second before KCP's idle close; sdk up but failing its check:
  `ACCOUNT_VEIRFY_ERROR`, or `BLACK_UID` with the ban's end and reason for a banned account's
  combo;
  dbgate down: token requests fail with `FAIL`; routed sessions are unaffected.

### Config

One key on 026's `[gate]` (`GateConfig`), read into `RoutingDeps` with
`[gate.limits] token_deadline_ms` and `[gate.kcp] idle_timeout_ms` (together the sdk retry
window) and `login_deadline_ms`. An `idle_timeout_ms` of 1000 or less is refused at load,
since it leaves no sdk retry window and every login would be answered `FAIL`.

```toml
[gate]
zero_fresh_transfer_fields = false  # true: a fresh login's is_transfer, target_home_owner_uid
                                    # and target_home_param are zeroed (stricter than official)
```

### Metrics

Through the `metrics` facade, exported by the bootstrap's `/metrics` (022), named under 022's
rules and with bounded labels only; the entries left out for other-version receivers are 026's
`open_shen_gate_raw_invoke_dropped_total`:

| Name | Kind | Labels | Measures |
|---|---|---|---|
| `open_shen_gate_token_requests_total` | counter | retcode | `GetPlayerTokenRsp` answers |
| `open_shen_gate_logins_total` | counter | outcome | node outcomes and `PlayerLoginRsp` refusals |
| `open_shen_gate_transfers_total` | counter | outcome | `routed`, `transfer_failed` |
| `open_shen_gate_raw_invoke_entries_total` | counter | argument | `Raw` invoke entries forwarded; enum name, `unknown` for a value the base enum lacks |
| `open_shen_gate_encode_drops_total` | counter | version, kind | `Version::encode_drops` totals, `raw_entry` or `entity_id`, set once a second |
| `open_shen_gate_tunnel_lost_total` | counter | none | `Lost` events |

### Errors

Routing never returns errors to the session task: every failure ends in a response retcode, a
close reason, or a logged drop. Broker failures are logged with the subject (`BrokerError`'s
`Display` names it) at `warn!`, throttled per subject.

## Persistence

None.

## Events and intents

None. The gate is below the logic crates.

## Packets

Handled: `GetPlayerTokenReq` (answered with `GetPlayerTokenRsp`), `PlayerLoginReq` (forwarded
after node's grant; refusals answered with `PlayerLoginRsp`). Sent by the gate itself:
`GetPlayerTokenRsp`, `PlayerLoginRsp` on refusal, `ServerDisconnectClientNotify` before a game kick.
Every other command passes through. Ordering the client depends on:

- `GetPlayerTokenRsp` goes out under the region pad and every frame after it under the session
  pad, as the official gate does; the gate reads the client's frames under the region pad until
  its first frame under the session pad arrives (026).
- A game kick reaches the client before the KCP disconnect (`CloseAfterFlush`); a token refusal
  leaves the session open (token flow).
- `SessionOpen`, then `PlayerLoginReq`, then parked packets, in one batch (013 O2, O4).
- After a transfer, nothing from the old game reaches the client (router drops frames whose game
  is not the session's).

## Data

None.

## Tests

Unit tests:

- `refuse.rs`: `node_refusals_map_to_the_expected_retcodes`,
  `a_banned_account_is_black_uid_and_other_sdk_refusals_account_verify_error`,
  `a_deleted_player_is_account_verify_error_and_other_uid_refusals_are_copied`,
  `a_ban_refusal_carries_its_end_time_and_reason_and_no_other_refusal_does`,
  `a_ban_end_time_is_whole_seconds_and_a_permanent_ban_ends_50_years_out`,
  `only_an_unreached_sdk_is_asked_again`,
  `client_disconnect_codes_map_to_close_reasons`, `unknown_client_code_maps_to_client_close`.
- `token.rs` (in-process broker, stub sdk and dbgate services, test keys from 004):
  `valid_token_gets_a_response_with_the_uid_and_switches_to_the_session_pad`,
  `token_response_carries_country_code_and_the_client_version_random_key`,
  `banned_account_is_refused_with_black_uid_its_end_time_and_reason`,
  `deleted_account_is_refused_with_account_verify_error`,
  `a_verified_answer_for_another_account_is_refused`,
  `unreachable_sdk_is_refused_with_fail_when_the_retry_window_ends` (paused time),
  `the_sdk_retry_window_ends_a_retry_before_the_kcp_idle_close`,
  `an_sdk_reached_before_the_deadline_is_asked_again_and_verifies` (paused time),
  `an_sdk_failure_is_refused_with_account_verify_error`,
  `an_account_ban_reaches_a_session_while_sdk_verifies_its_token`,
  `banned_uid_is_refused_with_black_uid_its_end_time_and_reason`,
  `deleted_player_is_refused_with_account_verify_error`,
  `unknown_key_id_falls_back_to_a_plain_seed`,
  `undecryptable_client_rand_key_is_refused_with_fail`,
  `second_token_request_with_the_same_token_gets_the_success_again`,
  `a_repeated_success_carries_the_cached_seed_under_the_session_pad`,
  `second_token_request_with_another_token_is_refused_with_fail`,
  `oversized_token_fields_are_refused`, `a_refused_session_stays_open_until_the_login_deadline`,
  `a_token_request_after_a_refusal_is_dropped`.
- `login.rs` (in-process broker, stub node, in-process tunnel from 013):
  `granted_login_opens_the_session_then_forwards_the_login`,
  `session_open_carries_uid_account_epoch_and_ip`,
  `packets_after_the_login_are_parked_and_sent_after_it`,
  `packets_before_the_login_are_dropped`, `parking_over_the_limit_closes_the_session`,
  `node_recovering_answers_fail_and_waits_for_a_retry`,
  `login_with_another_token_is_refused_with_fail`,
  `second_login_request_in_flight_is_refused_with_repeat_login`,
  `session_open_carries_the_current_peer_address`,
  `failed_tunnel_aborts_the_login_at_node`,
  `client_leaving_while_opening_sends_login_abort`,
  `client_leaving_while_logging_in_aborts_the_late_grant`,
  `a_close_while_logging_in_waits_for_no_answer_and_aborts_the_grant_after`,
  `an_account_ban_while_opening_aborts_the_grant_at_node`,
  `login_deadline_closes_with_login_unfinished`
  (paused time, through the session task), `a_malformed_grant_is_refused_and_aborted_at_node`,
  `a_granted_login_points_the_session_at_its_game_while_opening`,
  `a_failed_open_batch_points_the_session_back_at_no_game`,
  `fresh_login_carries_the_gates_gm_uid_and_account_uid`,
  `fresh_login_carries_the_session_fields_the_gate_holds`,
  `fresh_login_keeps_the_clients_transfer_fields_by_default`,
  `the_switch_zeroes_a_fresh_logins_transfer_fields`,
  `a_login_request_during_a_transfer_is_dropped`.
- `router.rs`: `frame_for_a_session_routed_elsewhere_is_dropped`,
  `fanout_is_encoded_once_per_distinct_version` (two versions, counting encoder calls),
  `lost_tunnel_closes_only_its_sessions`, `full_inbox_closes_with_wait_snd_max`,
  `go_away_leaves_existing_sessions_open`,
  `raw_invoke_entries_reach_same_version_receivers_only`,
  `fanout_counts_left_out_raw_entries_once_per_version`,
  `a_lost_for_a_replaced_tunnel_leaves_sessions_on_the_open_one`,
  `a_late_lost_reports_only_the_closed_tunnel`, `each_lost_reports_only_its_own_tunnel`,
  `a_lost_for_a_downed_tunnel_leaves_the_redials_report`,
  `a_tunnel_is_remembered_once_and_never_after_it_closed`.
- `transfer.rs`: `transfer_reopens_on_the_target_game_with_the_cached_login`,
  `still_online_elsewhere_is_retried_until_granted`,
  `a_client_leaving_mid_transfer_aborts_the_grant_node_returns`,
  `a_client_leaving_between_transfer_retries_asks_node_no_more`,
  `target_offline_closes_with_transfer_failed`, `transfer_deadline_closes_with_transfer_failed`,
  `transfer_to_the_same_game_reuses_its_tunnel`, `client_packets_during_transfer_are_dropped`,
  `pings_during_transfer_are_dropped`, `replayed_login_carries_is_transfer_and_the_target`,
  `a_home_transfer_replays_the_login_with_only_the_owner`,
  `transfer_to_the_own_uid_is_sent_as_a_fresh_login`,
  `a_transfer_without_a_target_tells_the_game_nothing`; the deadline test on paused time,
  through the session task.
- `kick.rs`: `account_ban_kicks_every_session_of_that_account`,
  `account_ban_closes_unrouted_sessions_of_that_account`,
  `account_ban_leaves_routed_sessions_to_their_game`,
  `a_routed_session_task_stays_open_through_an_account_kick`,
  `a_full_inbox_closes_a_banned_session_only_while_it_has_no_game`,
  `a_permissions_change_closes_nothing`, `node_down_for_a_game_closes_its_sessions`,
  `a_game_kick_closes_after_flush_with_a_five_second_deadline`,
  `a_down_for_another_incarnation_closes_nothing`,
  `a_late_down_for_a_lost_incarnation_leaves_sessions_opening_elsewhere`.
- `report.rs`: `the_load_report_carries_session_count_and_capacity`,
  `the_load_report_follows_sessions_opening_and_closing`,
  `drain_marks_draining_and_closes_every_session_with_server_shutdown` (paused time).
- `forward.rs`: `raw_invoke_payloads_are_counted_per_argument`.

In-game checks live in `docs/CATALOGUE.md` (14, the PLT gate features) under the feature each
proves:

- `routing/token.rs`: PLT-85 (a fresh login), PLT-87 (a wrong or expired combo token), PLT-88
  (sdk down), PLT-255 and PLT-256 (an account ban, with an end and permanent), PLT-257 (a
  deleted player), PLT-258 (a region ban).
- `routing/login.rs`: PLT-90 (game server or node down).
- `routing/transfer.rs`: PLT-93 (a join across two game servers and on one).
- `routing/kick.rs`: PLT-96 (an admin kick, and a ban during a node outage), PLT-95 (a killed
  game process).
- `routing/router.rs`, `report.rs`: PLT-262 (a gate restart with `SIGTERM`).

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  - `gateserver/src/service/login_handler.cpp` (`getPlayerToken`: "token not fit", the resent
    success response; `converToProtoRetcode`: sdk failures to 12 or 26; `onAsynCheckCallback`:
    35 for an `is_guest` or `account_type` mismatch, HTTP errors retried or skipped;
    `queryPlayerStatusResult`: the session's fields, its KCP token and port overwritten before
    the login is cached;
    `onGetPlayerTokenRsp`, `genSecretSeed`, `playerLogin`: -1, 14;
    `queryPlayerStatusResult`: -1 when no game server is found; `onPlayerTransferNotify`,
    `asyncQueryTransferTargetStatus` and its
    callback: the game id switched only once the target is known, the cached login re-sent with
    `is_transfer`, disconnect reason 11 on failure).
  - `gateserver/src/network/player_session.cpp` (`getCachedLoginReq`, `onDisconnect`, uid gate on
    commands, reason 8, `initPacketHead`: every client packet targets the session's current game
    id).
  - `dbgate/src/service/login_handler.cpp` (`onGetPlayerTokenReq`: 21, 17, -1;
    `checkBlackUidList`: 21 with `black_uid_end_time` and `msg`).
  - `gateserver/src/service/account_sdk_mgr.cpp` (sdk token verification),
    `gateserver/src/service/gameserver_mgr.cpp` (game choice, now node's),
    `gateserver/src/network/gameserver_connect.cpp` (one link per game, keepalive),
    `gateserver/src/network/dispatch_connect.cpp` (load reports to dispatch).
  - `dbgate/src/service/login_handler.cpp` (`onGetPlayerTokenReq`: uid lookup and creation).
- Grasscutter: `src/main/java/emu/grasscutter/server/packet/recv/HandlerGetPlayerTokenReq.java`
  (account check, uid creation, duplicate login kick, seed exchange),
  `src/main/java/emu/grasscutter/server/packet/send/PacketGetPlayerTokenRsp.java` (response
  fields), `src/main/java/emu/grasscutter/server/game/GameSession.java` (close and logout).
- AstaPS: `src/main/java/emu/grasscutter/server/packet/recv/HandlerGetPlayerTokenReq.java`
  (staged login, overload refusal, `switchWireKey` after the response).
- Starlight: `Source/Starlight.Gate/GateServerService.cs` (dispatch heartbeat every 15 s, the
  missing session list), `Libraries/Starlight.Rpc.Tunnel/TunnelClient.cs` (tunnel over a broker
  request).
- Starlight (kitkat-multiverse), 7.x evidence: `Source/Starlight.Gate/Session/Modules/
  LoginModule.cs` (`country_code`, `client_version_random_key`, `Reject` then a flushed
  disconnect, `Rekey` that only stages the pad), `Source/Starlight.Game/Player/StarlightPlayer.cs`
  (kick replies awaited before the disconnect).

## Tasks

- [x] Add `TOKEN_PARAM_ERROR = 35` to 003's `Retcode` list.
- [x] Fill 013's `TunnelSessionOpen.account_id` from the parsed `AccountId`.
- [x] `refuse.rs`: mapping tests, then the tables.
- [x] `mod.rs`: `Routing` and `Phase` with `todo!()` handlers; the session task (026) compiles
  against them.
- [x] `token.rs`: tests on the in-process broker with stub services, then the flow.
- [x] `login.rs`: tests with a stub node and the in-process tunnel, then the flow and parking.
- [x] `router.rs`: routing and fan-out tests, then the task.
- [x] `kick.rs` and the close table: tests, then code.
- [x] `transfer.rs`: retry and reuse tests on paused time, then the flow.
- [x] `report.rs`: presence and drain, tests first; the encode drop reader
  and the metrics above.
- [x] Record the in-game checks in `src/open-shen-gate/INDEX.md`; run the full gate.

## Open questions

1. Should a gate or game check its own `[broker] heartbeat_interval_ms` against the region's node
   `server_ttl_ms`? Node's check covers only its own copy of the key, so a split deploy can give
   a gate or game a heartbeat slower than node's TTL allows. Recommended: every server checks its
   heartbeat against the region's node TTL at startup. Alternative: document the constraint
   only. Answered (human, 11-28-2026): "Every server checks (recommended)". Built in 028's
   `Presence`, which every server runs: node's register reply carries `server_ttl_ms`, and a
   heartbeat interval over half of it is logged at `error!` on each registration, startup
   included. The server keeps running (agent pick: the plan names no consequence, and node, not
   the server, marks it down).
3. Should a session that closes while node is still being asked (`LoggingIn`, or `Transferring`
   between retries) abort the login node may grant a moment later? 028's `login_abort` matches an
   epoch, which the gate has only once node answers. Recommended: `on_closed` awaits the
   in-flight `login.begin` (bounded by the broker request timeout) and aborts a grant it returns.
   Alternative: leave it to node's `pending_login_ttl` expiry (60 s), during which a relogin of
   that uid lands on the same game. Answered (human, 11-28-2026): "Await and abort it
   (recommended)". Built as recommended, the wait on a task off the session's (Closing and
   kicks, above).

## Progress

- [11-16-2026] (13:31:58) From 004: step 4 passes `SeedRules` to `exchange_seed`, `Strict` only
  when 026's `[gate] strict_seed_exchange` is on.
- [11-17-2026] (20:28:58) From 005: the `CloseCause` to `CloseReason` mapping gains `Evicted`,
  `Timeout` on the wire with its own `evicted` label in `session_closes_total`.
- [11-17-2026] (21:33:46) From 025's fix round: `GateHeartbeatNotify` is retired (human answer
  025#6), so the gate publishes nothing to dispatch; the dependency, `report.rs` rule, drain step,
  tests and task drop it. The `kcp` address contract (bracketed IPv6 preferred) is written beside
  `Presence::start`.
- [11-17-2026] (22:01:52) The `kcp` address is now named by its keys, as 025 and 026 read them:
  `gate.advertise_domain` when set, else `gate.advertise_host`, with `gate.advertise_port`; the
  host or domain choice on the wire is dispatch's, by whether the address is an IP literal.
- [11-17-2026] (22:21:47) Post-merge cleanup: the `[broker] heartbeat_interval_ms` dependency
  dropped with the dispatch heartbeat is restored as the node presence period, and
  `Presence::start` takes it in place of a fixed 5 s, since node checks its `server_ttl_ms`
  against that key (012, 028). Node checks only its own copy of the key (open question 1).
- [11-18-2026] (00:02:24) From 026's review fixes: `Outbound` now borrows the session mutably, so
  the handlers here take `out: &mut Outbound<'_>`. Its `send` and `send_encoded` are sync and queue
  on the session (the task sends the queue after each handler returns), `out.switch_to_session`
  is token step 6, and `out.close_after_flush(reason, deadline)` queues the refusal and kick
  closes behind the frames before them. Shutdown reaches the session task as a close with
  `ServerShutdown`, where `on_closed` runs, while the udp task keeps KCP running until the 5 s
  drain ends; the presence `Draining` state and `GoAway` stay this plan's.
- [11-18-2026] (00:27:52) From 026's second review fixes: handlers take `&mut Outbound<'_>`,
  which now also gives `version()` and `handle()`; token step 6 and the refusal and kick closes
  go through `out.switch_to_session` and `out.close_after_flush`. Outbound moves to the session
  pad at the switch, as the official gate does, so a repeated `GetPlayerTokenReq` is answered
  under `OutboundKey::Current` from the `IssuedKeys` cached in `AwaitLogin`. `on_closed` is
  async and awaited before the lease drop, the load report reads `SessionTable::load()`, and the
  drain's `go_away` and `Presence::stop` run in 026's drain hook instead of `set_accepting`.
- [11-18-2026] (01:03:26) M1 slice built on `feat/gate-routing`: `routing/` with `refuse.rs`,
  `mod.rs`, `token.rs`, `login.rs`, `forward.rs`, `router.rs`, `kick.rs`, `transfer.rs` and
  `report.rs`; `run` wires the connector, router, node down watcher, load report, encode drop
  reader and presence, `serve` gives each session its `Routing`, and the item-level dead code
  expectations 026 left for routing are gone. `TOKEN_PARAM_ERROR = 35` was already in `Retcode`
  and `TunnelSessionOpen.account_id` already in 013's message, so the gate fills it and nothing
  outside the gate changed. Agent picks while building: `Verifying` holds the request,
  `LoggingIn` is node being asked, `Rejected` holds nothing (KCP's close after flush owns the
  10 s), `Routed` holds only the tunnel (the game is on the handle); the success response is
  cached whole instead of `IssuedKeys`; handlers return `Option<CloseReason>` and the session
  task polls `next_step` and `deadline`; a full inbox ending (`Gone`) tells the game
  `WaitSndMax`; `RoutingDeps` remembers each `TunnelTx` it got from the connector, since 013
  hands out no list, for the drain's `GoAway`, node's down close and the lost tunnel's
  incarnation; a `PlayerLoginReq` once routed is answered `REPEAT_LOGIN`; a refused
  `GetPlayerTokenRsp` carries no `msg`. Unreachable reports (013/028 answer): `tunnel.open`
  meeting `NoResponders` publishes incarnation 0, a tunnel lost other than `PeerClosed` or
  `LocalClose` publishes the incarnation its `TunnelTx` carries. Not built: the sdk token check
  (no `proto/sdk.proto`, `G.sdk.token.verify` or `G.sdk.account.changed` exists, 023), so every
  token is refused with `TOKEN_PARAM_ERROR` and the account ban subscriber,
  `banned_account_is_refused_with_account_verify_error`,
  `sdk_refusals_map_to_account_verify_error`, the two account ban tests and
  `a_permissions_change_closes_nothing` wait for it; nor open question 1's heartbeat check.
  Test changes: `fanout_is_encoded_once_per_distinct_version` checks the version grouping, since
  the gate builds only v72; the raw invoke tests use an argument no schema maps; 026's token
  deadline tests now allow the refusal's close after flush. In-game checks recorded, none run.
- [11-18-2026] (01:25:49) Review fixes: a fresh login's `gm_uid` and `account_uid` are the gate's,
  and the transfer replay carries only the gate's target, while a fresh login still forwards the
  client's `is_transfer`, `target_home_owner_uid` and `target_home_param` (open question 2); `Lost`
  is ignored by a session whose own tunnel is still open and `RoutingDeps` keeps every tunnel
  per game until its `Lost`, so a late `Lost` after a redial reports the closed tunnel's
  incarnation and nothing else; node's DOWN is compared with the held tunnel's incarnation; a
  session points at its game from node's grant, so node's DOWN also closes sessions still
  opening, and back to none when the tunnel or the open batch fails; a `GRANTED` with game id 0
  or a non-zero retcode is aborted at node; a transfer without a target closes without telling
  the game; a `PlayerLoginReq` during any transfer phase is dropped; a failed transfer open batch
  counts `transfer_failed`; broker failures are throttled per subject. Aborting a login node has
  not answered yet is open question 3, the answer to an unreachable sdk open question 4, and
  step 2 now states the official 35 (`is_guest` or `account_type` mismatch after a successful
  check) and HTTP retry. Test changes: `unreachable_sdk_is_refused_with_token_param_error` is
  written as `the_sdk_stub_refuses_every_token_with_token_param_error`, since it checks only the
  stub's placeholder, and the planned test waits for sdk; `pings_during_transfer_are_dropped`,
  `replayed_login_carries_is_transfer_and_the_target` and
  `drain_marks_draining_and_closes_every_session_with_server_shutdown` exist under their planned
  names (the last replaces `shutdown_marks_the_load_report_draining`); the home replay is
  `a_home_transfer_replays_the_login_with_only_the_owner`; the login and transfer deadline tests
  run through the session task on paused time; 026's token deadline tests assert the refusal's
  close after flush. Parking stays at 64 packets (`MAX_PARKED`, "Parking" above); the game on
  `feat/game-login-save` now holds 64 frames per login (`LOGIN_FRAMES`) to match.
- [11-18-2026] (01:54:51) Second review fixes: each `Lost` takes only the oldest held tunnel to
  its game, and only once closed, reporting it by that `Lost`'s own reason; a tunnel already
  closed when the connector hands it out is never held, so none is held or reported twice. Node's
  DOWN is also ignored when it names the incarnation of a closed or already lost newest tunnel,
  so a late DOWN no longer closes sessions opening toward a redialed game, and the tunnels it
  closes stay held until their own `Lost`. A residue: a `Lost` from a tunnel the gate never held,
  or two crossing in the connector's merged receiver, can take a neighbour's tunnel, since 013's
  `TunnelTx` exposes neither its own lost reason nor an identity to match on. A fresh login now
  overwrites every field the official `queryPlayerStatusResult` takes from the session that the
  gate holds, `client_token` from the KCP token (Login step 1); `login_rand` waits on node and
  `extra_bin_data` and the sdk account fields on 023. A `GRANTED` the gate cannot use counts as
  `malformed_grant`, not `granted`. Plan text: the ban subscriber closes sessions in every phase
  before `Routed` and aborts an `Opening` grant at node; transfer step 3 points the session at
  its game from the grant; the official sdk HTTP error lets the token request go on in both
  branches. Only the transfer replay sets the transfer fields; a fresh login still forwards the
  client's (open question 2); the subject of `cb2312e` overstates it.
- [11-18-2026] (02:19:14) Design for wiring sdk (023 merged): `verify_token` sends
  `G.sdk.token.verify` with `VerifyTokenReq { account_id, combo_token }`; `SUCC` whose
  `AccountInfo.account_id` is the requested account sets `handle.account`, any other answer from
  sdk maps through `refuse::sdk_refusal` to `ACCOUNT_VEIRFY_ERROR` with sdk's retcode at `info!`.
  `AccountInfo` carries none of the fields login step 1 waits on (`gm_uid`, `account_type`,
  `is_guest`, `tag`, `reg_platform`, `birthday`), so the token response is unchanged. A broker
  error keeps the old answer, `TOKEN_PARAM_ERROR`, until open question 4 is settled. Kicks:
  `kick::watch_account_changes` subscribes `G.sdk.account.changed` fan-out and sends
  `SessionInput::AccountKick` to every session whose `handle.account` matches a `BANNED` or
  `DELETED` change (a full inbox falls back to a KCP close with `ServerKick`); the session asks
  `Routing::on_account_kick`, which closes with `ServerKick` before `Routed` and ignores it once
  `Routed`, `Rejected` or `Closed`, so `on_closed` aborts an `Opening` grant at node. sdk
  publishes per instance in commit order and only while the row still shows the change, so the
  gate does not re-check standing. Unit tests: `sdk_refusals_map_to_account_verify_error`,
  `banned_account_is_refused_with_account_verify_error`,
  `a_verified_answer_for_another_account_is_refused`,
  `unreachable_sdk_is_refused_with_token_param_error` (the stub test, renamed), the token tests
  through a stub sdk, `account_ban_kicks_every_session_of_that_account`,
  `a_permissions_change_closes_nothing`, `account_ban_closes_unrouted_sessions_of_that_account`,
  `account_ban_leaves_routed_sessions_to_their_game` and
  `an_account_ban_while_opening_aborts_the_grant_at_node`. In-game: an unrouted session closed by
  a ban.
- [11-18-2026] (02:39:03) Review fixes for the sdk wiring. `handle.account` now takes the claimed
  account before `G.sdk.token.verify` is sent, so a ban sdk commits while it checks finds the
  session in `Verifying`; a refused session keeps it, which nothing reads once `Rejected`. A
  broker `Remote` from sdk (any `FailStatus`) is answered `ACCOUNT_VEIRFY_ERROR` like the official
  sdk `FAIL`; only no responders, a timeout or a transport error keeps open question 4's
  `TOKEN_PARAM_ERROR` (`refuse::sdk_failure`). The official mapping answers 26 for sdk's -108,
  which this sdk never sends. sdk refusals log at `info!` through a throttle. A full inbox falls
  back to a KCP close only for a session with no game, matching the routed rule; the phase table
  test covers `AwaitToken` and `Verifying`, and a routed session task is driven through an
  account kick. The ban-during-login in-game check names its dependencies. Not changed here,
  recorded for their owners: the game should refuse a login whose `banned_until_ms` or
  `deleted_at_ms` is set, since a ban between `Routed` and the game's session open reaches no
  one (031); no game consumes `G.sdk.account.changed` yet (031); a ban during `LoggingIn` or
  `Transferring` with node's rpc in flight closes the session but leaves a later grant to node's
  expiry (open question 3); the account change feed is fan-out and drops what overflows the
  subscription, and its end only warns, as node's `server.changed` feed does.
- [11-18-2026] (16:56:43) Design from the human answers (031#ban-retcode, 027#sdk-unreachable,
  027#zero-transfer-fields); open questions 2 and 4 move into the design, numbers 1 and 3 kept
  for the references above. sdk's `ACCOUNT_FREEZE` maps to `BLACK_UID`, every other sdk refusal
  to `ACCOUNT_VEIRFY_ERROR` (`refuse::sdk_refusal`); dbgate's `ACCOUNT_NOT_EXIST` maps to
  `ACCOUNT_VEIRFY_ERROR` and its other codes are copied (`refuse::uid_refusal`). An unreached sdk
  is retried every `SDK_RETRY_INTERVAL` (1 s) inside `verify_token`, bounded by
  `tokio::time::timeout_at` on `RoutingDeps::token_deadline` (`token_deadline_ms` from the
  request's arrival, agent), then `FAIL`; `refuse::sdk_failure` returns `Some` only for sdk's own
  failure reply. `[gate] zero_fresh_transfer_fields` reaches `RoutingDeps` and zeroes the three
  transfer fields in `on_login_request`. Tests and in-game checks as listed above.
- [11-18-2026] (17:03:43) Built as designed above on `feat/gate-ban-retcodes`. `RoutingDeps::new`
  takes `token_deadline` and `zero_fresh_transfer_fields`; `verify_token` loops inside
  `timeout_at` and `verified_account` reads sdk's answer; the deadline's `FAIL` logs `warn!`
  through its own throttle. `TOKEN_PARAM_ERROR` is no longer answered anywhere by the gate.
  `[gate] zero_fresh_transfer_fields` is in `resources/open-shen.example.toml`; 026's `[gate]`
  config block does not list it yet. Tests as listed above, the two retry tests on paused time
  through `Routing::next_step`; in-game checks recorded unticked in `src/open-shen-gate/INDEX.md`,
  none run.
- [11-18-2026] (17:21:19) Review fixes on `feat/gate-ban-retcodes`. The sdk retry window is
  `token::sdk_retry_window`: `token_deadline_ms`, cut to one `SDK_RETRY_INTERVAL` before
  `[gate.kcp] idle_timeout_ms`, so `FAIL` goes out before KCP's idle close ends a silent client
  (`RoutingDeps::sdk_retry_window`). `refuse::sdk_failure` retries only the broker errors that
  never reached sdk; an unreadable reply is 12 and a local broker fault `FAIL` at once. An account
  ban revokes the combo token, so the gate answers it 12; the in-game ban check says so, and 21
  from the gate stays the region ban's. Tests: `only_an_unreached_sdk_is_asked_again`,
  `the_sdk_retry_window_ends_a_retry_before_the_kcp_idle_close`; no in-game check run.
- [11-18-2026] (17:26:36) Second review fixes on `feat/gate-ban-retcodes`: config load refuses
  `[gate.kcp] idle_timeout_ms` of 1000 or less, which left `sdk_retry_window` at zero and failed
  every login with sdk up. Token step 2 now says 21 reaches the gate from an account ban only
  between sdk's ban write and its token revoke, or after a failed revoke. Test: the idle timeout
  cases in `zero_deadlines_head_limits_bad_frame_counts_and_send_windows_are_refused`.
- [11-18-2026] (17:42:21) Assumed, recommended, 027#account-ban-21: sdk's `verify_combo` answers
  a malformed, missing or expired combo with the account's standing, `ACCOUNT_FREEZE` for a ban
  and `ACCOUNT_NOT_EXIST` for a delete, so a banned account's revoked token reaches the gate as
  21 through the unchanged `refuse::sdk_refusal`. Built in sdk on `feat/sdk-ban-standing`; no
  gate code or test changed. The ban in-game check now expects `BLACK_UID`, unticked.
- [11-18-2026] (17:51:21) Review fix on `feat/sdk-ban-standing`: the account ban's 21 carries no
  end time or message, where official dbgate sends both; asked as open question 5, and the ban
  in-game checks here, in 023 and in both INDEX.md files now record what the prompt shows.
- [11-18-2026] (17:54:24) Review fix on `feat/sdk-ban-standing`: the ban end time question is
  renumbered to open question 5, since 4 already names the unreachable sdk answer above.
- [11-18-2026] (18:17:57) Human answer 027#ban-details closes open question 5: a ban's 21 carries
  `black_uid_end_time` and `msg`. Token steps 2 and 3 thread `refuse::Refusal` (retcode, end time,
  message) in place of a bare `Retcode`; `sdk_refusal` and `uid_refusal` read the whole reply and
  fill both fields only for a ban, the end through `ban_end_time` (seconds, rounded down, a
  permanent ban saturating to `u32::MAX`, agent). sdk's `VerifyTokenRsp` and dbgate's
  `GetPlayerUidRsp` gain `banned_until_ms` and `ban_reason` (023, 029). Built on
  `feat/gate-ban-details`. Tests:
  `a_ban_refusal_carries_its_end_time_and_reason_and_no_other_refusal_does`,
  `a_ban_end_time_is_whole_seconds_and_a_permanent_ban_ends_50_years_out`, and both ban token tests
  renamed to expect the end time and reason. The ban in-game checks here and in the gate's
  INDEX.md now expect the end date and reason on the prompt, unticked.
- [11-18-2026] (18:20:37) From 031: detection keeps the verified ticket's client version text in
  `SessionHandle.client_version`, and every `TunnelSessionOpen` carries it as `client_version`.
  Tests added: `a_verified_ticket_hands_over_its_client_version_text`,
  `session_open_carries_the_tickets_client_version`.
- [11-18-2026] (18:34:18) Review fixes on `feat/gate-ban-details`: sdk now sends the ban's end
  and reason only for a live combo token (023), so a pre-ban combo, which the ban revoked, gets a
  bare 21 and its in-game check expects no end date or reason. `ban_end_time` saturates at
  `i32::MAX` seconds (2038-01-19) instead of `u32::MAX`, open question 6; the permanent-ban
  in-game record moves to the region-ban check, and 035's `player ban` check now expects the end
  date and reason (human answer 027#ban-details). Tests:
  `a_ban_end_time_is_whole_seconds_and_a_permanent_ban_saturates` and
  `banned_account_is_refused_with_black_uid_its_end_time_and_reason` expect the new cap. The
  023 dependency summary above now says only a live combo token gets the end and reason (second
  review fix).
- [11-18-2026] (19:02:51) Human answers 023#ban-vs-login and 027#permanent-ban-time built on
  `feat/sdk-ban-at-connect`. sdk no longer refuses a banned account's login or revokes its combo, so
  token step 2 is where an account ban is refused: 21 with the ban's end and reason. A permanent ban
  (`u64::MAX` from sdk or dbgate) ends `PERMANENT_BAN` (50 years of 365.25 days) after the refusal's
  `UnixMillis::now()`, and the `i32::MAX` cap is gone: an end fills the `uint32` up to `u32::MAX`.
  `refuse::sdk_refusal` and `uid_refusal` take `now`. Open question 6 is answered and removed.
  Tests: `a_ban_end_time_is_whole_seconds_and_a_permanent_ban_ends_50_years_out`, and
  `banned_account_is_refused_with_black_uid_its_end_time_and_reason` expects an end 50 years out,
  past `i32::MAX`; both failed on a `todo!()` first. In-game: a new unticked permanent-ban check on
  `token.rs` (record the date the client shows); the account and region ban checks reworded,
  unticked. None run.
- [11-19-2026] (00:09:10) 013's answered open question 2 moved the trace out of the body: step 5's
  batch is now `session_open(session, &open, self.context.trace)`, the session's `Context.trace`
  as the third argument of `OutboundBatch::session_open`, sent in the `TRACE_ID` header.
- [11-21-2026] (13:50:00) From 048's per-sender client mark: every `TunnelSessionOpen` carries
  `protocol_version`, the session's detected `Version::name`. Test
  `session_open_carries_the_sessions_protocol_version`.
- [11-26-2026] (21:36:10) In-game fail L18-11: a token refusal no longer queues a close after flush,
  which the 7.2 client acked at once and then showed "Server connection lost" over the black-uid
  prompt. The official gate closes nothing after a refused `GetPlayerTokenRsp`; `Rejected` now
  closes with `LoginUnfinished` at `login_deadline_ms` unless the client goes first, and
  `REFUSAL_GRACE` is gone. The prompt's reason is the client's text for `UI_BLACKUID_<msg>`
  (token flow), so a free-text `--reason` shows the default; the gate still sends the reason as
  given, and the CLI's `--reason` help names a code. Tests
  `a_refused_session_stays_open_until_the_login_deadline` and
  `a_token_request_after_a_refusal_is_dropped` replace the two close-after-flush tests; 026's
  token deadline tests now see the refusal leave the session open until the login deadline.
- [11-26-2026] (21:58:30) On `fix/dbgate-black-uid-reply-uid`: token step 3's `BLACK_UID` also
  copies dbgate's uid into `GetPlayerTokenRsp.uid` (`refuse::Refusal.uid`), as the official gate
  forwards dbgate's refused reply whole, so the 7.2 prompt's UID line shows the banned uid. Step
  2's account ban keeps uid 0: the official gate builds that reply from sdk's answer alone, before
  any uid is known. The session's uid stays unset on a refusal. Tests
  `banned_uid_is_refused_with_black_uid_its_uid_end_time_and_reason` (renamed from
  `banned_uid_is_refused_with_black_uid_its_end_time_and_reason`),
  `a_ban_refusal_carries_its_end_time_and_reason_and_no_other_refusal_does` failed on a `todo!()`
  first; `banned_account_is_refused_with_black_uid_its_end_time_and_reason` now pins uid 0. In-game
  under PLT-258, PLT-301, not run.
- [11-28-2026] (09:05:00) Coverage sweep of the open items against main
  (`docs/plan-sweep-049-047-039-027-024-059`). No GAP, so no code changed.
  - STALE, the 15 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-85, PLT-87, PLT-88, PLT-90, PLT-93, PLT-95, PLT-96, PLT-255 to PLT-258 and
    PLT-262, where their state lives (PLT-85's and PLT-96's kick are ticked there; none was run
    here). The list now names the catalogue features per routing file. No task item was open.
- [12-02-2026] (21:30:00) On `feat/dbgate-finished-res-collections` (QST-295): the success
  `GetPlayerTokenRsp` carries dbgate's `finish_collection_id_list` from the uid lookup. Test
  `token_response_carries_the_finished_collections_dbgate_answered`.
- [12-02-2026] (22:40:00) On `feat/dbgate-finished-res-collection-column` (QST-295): dbgate now
  fills `GetPlayerUidRsp.finish_collection_id_list` from the player row the game saves (029); no
  gate change.
- [12-23-2026] (18:00:00) On `fix/gate-login-while-loading`: a login with no game server up gets the
  client's stop dialog on the login screen (PLT-372, "No game server" in the login flow).
  - Cause, from the server log of 7.3 logins during a slow start: the token reply succeeded, the
    client moved to its loading screen, and `PlayerLoginRsp` with -1 came one second before the
    session's own deadline, which then closed the session with `LoginUnfinished` (8). The 7.3
    client reconnects by itself after close reasons 0, 3, 10 and 11 (5 times) and 8 (3 times), so
    one client logged in again on the half-left loading screen and hung there.
  - What the 7.3 client does with a refusal, read in its reply handlers. `GetPlayerTokenRsp`: 25,
    26, 21, 40, 41, 43 and 45 have branches of their own, 11 opens the stop dialog from `msg` and
    `stop_server`, anything else the generic popup (`<retcode>-4301`). `PlayerLoginRsp`: 25, 48, 39
    and 42 have branches, 11 opens the same dialog from `stop_server_info`, anything else the
    popup (`<retcode>-4302`). The dialog throws on an absent stop info. Its button returns to the
    login screen after either reply; for a stop answered by dispatch it quits the client when the
    region list holds one region, and the client keeps the region answer between door clicks, so
    dispatch is the wrong place for this.
  - A game lost after it was sent the login closes the session with `ServerShutdown` (6), which the
    client never reconnects on: it shows its disconnect prompt. Unchanged.
  - Assumed: the 5 s wait, and the dialog's end time 5 minutes after the refusal (the dialog always
    prints one). Whether both dialogs draw over the loading screen is PLT-372's in-game check.
  - Waiting: `PlayerLoginRsp` has no `msg` in the base schema yet (both versions name it), so the
    dialog after the login reply has no title of ours, only its text.
  - Text in `locales/en-US/gate.ftl`, in the token request's `lang` once translated.
