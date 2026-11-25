# Index of `open-shen-gate/`

The gate server: the client UDP socket over KCP, one task per session, frame keys, version
detection, the per-version decode and encode, limits and the operator protocol commands.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[gate]` (`GateConfig`, `zero_fresh_transfer_fields` off by default),
  `[gate.kcp]` (`KcpSection`, mapped onto `KcpConfig`), `[gate.limits]` (`LimitsConfig`, official
  500 frames per 5000 ms, `close_on_packet_flood` off by default),
  `max_message_bytes`, `kcp_endpoint` (the advertised `kcp` address, port 0 refused) and
  `load_config` with its checks; `heartbeat_interval` from `[broker] heartbeat_interval_ms`.
- `src/lib.rs`: `run` (keys, region pad, UDP bind, udp task, the tunnel connector, router, node
  down watcher, sdk account change watcher, the proto operations service, load report, encode
  drop reader and node presence,
  one session task with its `Routing` per connect, the 5 s drain on shutdown over a live KCP with
  routing's drain hook before the udp stop, an error when the udp task dies, during the drain
  too) and `GateError`.
  - [ ] **In-game:** log in, then stop the gate with Ctrl+C; the client shows its server
    shutdown disconnect at once, not a timeout after the idle limit.
- `src/main.rs`: The binary entry point through `open_shen_bootstrap::main`.
- `src/metrics.rs`: The `open_shen_gate_*` metric names and labels, `DropReason`, `Direction` and
  `Peaks` (peak frames per window, largest body per message kind), and a test-only `Counters`
  recorder.
- `src/proto_ops.rs`: `ProtoCommand`, `run_proto_command` (live remap and clear; runtime schema
  loading behind the off-by-default `runtime-schema` feature, else refused as `NotBuilt`),
  `ProtoService` answering `R.gate.{id}.proto.remap`, `.clear_remaps` and `.load_schema`, the
  stdin `proto remap|clear|load` lines.
  - [ ] **In-game:** while logged in, remap one field of a message the client sends often to a
    wrong number through stdin, then clear the remaps; the gate logs both commands, the message
    decodes wrongly while the remap is in place and correctly again after the clear, and the
    session stays up.
  - [ ] **In-game:** with the gate built with `runtime-schema`, send `R.gate.{id}.proto.remap`
    moving a field the client sends at login to its own v72 number; the reply is `SUCC` and the
    client still logs in.
  - [ ] **In-game:** with the gate built with `runtime-schema`, send `R.gate.{id}.proto.load_schema`
    with the protocol's `v72/proto` directory; the reply is `SUCC` with the build's warnings, and
    a fresh login still spawns the avatar.
- `src/routing/forward.rs`: Client packets to the game's tunnel with their head's `sent_ms` (`Raw`
  invoke entries counted per argument), game frames and fan-out bodies back to the client in its
  own version.
- `src/routing/kick.rs`: `game_kick` (`ServerDisconnectClientNotify`, then a 5 s close after
  flush), `close_game_sessions` and `watch_node_downs` for node's `server.changed` DOWN notices,
  `watch_account_changes` and `Routing::on_account_kick` for sdk's `BANNED` and `DELETED`
  (unrouted sessions closed with `ServerKick`, routed ones left to their game, a full inbox
  closed by KCP only while the session has no game).
  - [ ] **In-game:** kick a logged-in player through the admin CLI; the client shows the kick
    prompt and the gate log shows `ServerDisconnectClientNotify` before the close.
  - [ ] **In-game:** (needs 035's admin CLI) stop node and log in; within the 30 s login
    deadline of the client's login `FAIL` prompt, ban the account through the admin CLI. The
    gate log shows the session closing with `ServerKick`, not `LoginUnfinished`, and the client
    shows a disconnect; if the client drops the connection at its `FAIL` prompt, record that
    instead.
- `src/routing/login.rs`: `PlayerLoginReq`: token and `target_uid` checks, the session's fields
  overwritten (the client's transfer fields pass unless `zero_fresh_transfer_fields`), node's
  `login.begin`, the open batch (`TunnelSessionOpen` with uid, account, epoch, current peer
  address, the ticket's client version, the detected protocol version's name and the session's
  trace, the login, then parked packets),
  `LoginAbortNotify`
  and the unreachable report on a failed tunnel.
  - [ ] **In-game:** stop the game server, then log in; the gate answers `PlayerLoginRsp` with
    `FAIL` and the client shows a prompt (record which), and logging in again after starting the
    game server works.
  - [ ] **In-game:** stop node, then log in; the client shows the prompt for `FAIL` (record
    which); start node, wait out its recovery window, and logging in works.
- `src/routing/mod.rs`: `Routing` (one per session: `Phase`, the one `Step` in flight, the login
  or transfer deadline, the cached token response and login, parked packets), `RoutingDeps`
  (broker, connector, keys, every tunnel handed out per game until its own `Lost`, the last lost
  incarnation for node's DOWN), `TunnelInput`, `Grant`; test harness.
- `src/routing/refuse.rs`: `Refusal`; sdk's ban to `BLACK_UID` and its other refusals, failure
  and unreadable replies to `ACCOUNT_VEIRFY_ERROR`, a ban's end time and reason from sdk or dbgate
  (`ban_end_time`, a permanent ban 50 years out), which broker errors are retried, dbgate's
  deleted player to `ACCOUNT_VEIRFY_ERROR`, node outcomes to `PlayerLoginRsp` retcodes, KCP close
  causes to the reason the game is told, metric labels.
- `src/routing/report.rs`: `follow_load` (session count and `Draining` into the presence load
  report), `watch_presence` (shut down when superseded), the `drain` hook (`GoAway`, presence
  stop) and the once a second encode drop counters.
  - [ ] **In-game:** restart the gate with `SIGTERM` while a client is logged in; the client
    shows the server shutdown prompt, dispatch stops handing out that gate, and logging in again
    works after it is back.
- `src/routing/router.rs`: `Router`, the one task over every tunnel's events: frames, closes and
  transfers to the session on that game, fan-out encoded once per version, `Lost` closing that
  game's sessions with an unreachable report, full inboxes closed with `WaitSndMax`.
  - [ ] **In-game:** while logged in, kill the game process; the client shows a disconnect
    within 20 s, and a new login lands on another running game server.
  - [ ] **In-game:** restart-free recovery after a stall. When the gate logs `tunnel to game 1
    lost: PingTimeout` while the game keeps running (node logs no `game 1 down`), screenshot
    the client's prompt, return to the title screen and click the door. The gate logs `session
    <n> connected`, node `login of <uid> granted on game 1`, then `tunnel to game 1 open`, and
    the avatar spawns with no server restart. If the client shows a prompt with no `connected
    from` line after `GET /query_cur_region/dev`, record its text.
- `src/routing/token.rs`: `GetPlayerTokenReq`: field checks, the claimed account set on the
  session, sdk's `G.sdk.token.verify` (an unreached sdk asked again every second, `FAIL` once
  the retry window ends, before KCP's idle close), dbgate's uid, the seed exchange or plain
  seed, the response, the key switch, repeats answered from the cached response.
  - [ ] **In-game:** log in fresh on a new account; the gate log shows the uid created by dbgate,
    node's grant, the session open, and the avatar spawns.
  - [ ] **In-game:** log in fresh on a new account; the gate's lines for that session, dbgate's
    `created uid <uid> for account <id>` and node's `login of <uid> granted` all show one `trace`
    (gate's in its `session` span, the others in their `rpc` span), and node's span carries the uid.
  - [ ] **In-game:** log in with a wrong or expired combo token (edit the stored token in sdk's
    database); the gate answers `ACCOUNT_VEIRFY_ERROR`, the client shows its prompt for it and
    returns to the title screen.
  - [ ] **In-game:** ban the account through the admin CLI with a reason and an end, and log in;
    the account login passes, the gate answers `BLACK_UID` and the client shows the black-uid
    prompt with the ban's end date and reason, then stays on the title screen.
  - [ ] **In-game:** ban the account permanently through the admin CLI and log in; the gate's
    `BLACK_UID` carries an end 50 years out, past 2038. Record the date the client's prompt shows.
  - [ ] **In-game:** delete the player through the admin CLI and log in with a still-valid combo
    token; the gate answers `ACCOUNT_VEIRFY_ERROR` and the client shows its prompt for it
    (record which) and stays on the title screen.
  - [ ] **In-game:** region-ban the uid through the admin CLI with a reason and log in; the client
    shows the black-uid prompt with the ban's end date and reason. Ban it permanently and record
    the date the prompt shows for the end 50 years out.
  - [ ] **In-game:** stop sdk, then log in with a still-valid combo token; the client waits on
    the title screen, the gate log shows the sdk request failing about once a second, and after
    about 29 s the client shows its prompt for `FAIL` (record which) instead of a timeout; with
    sdk started again within that time, the login goes through.
- `src/routing/transfer.rs`: `SessionTransfer`: node's `login.begin` for the host or home owner
  (a fresh login back to one's own uid) retried while the old game is still online, the open on
  the target game with the cached login replayed, `TransferFailed` at 30 s.
  - [ ] **In-game:** with host and guest on two different game servers (two game processes),
    join the host's world from the guest's client; the loading screen clears and the guest
    appears in the host's world (needs 033).
  - [ ] **In-game:** with the same two clients on one game server, join again; the guest appears
    in the host's world and the gate log shows the transfer reusing the tunnel.
- `src/session/cipher.rs`: `Cipher`: the region pad both ways until the switch; then outbound
  `Current` on the session pad, inbound too from the first frame that opens under it.
  - [x] **In-game:** log in fresh with the 7.2 client; the gate log shows the first frame under
    the session pad after `GetPlayerTokenRsp`, and the avatar spawns.
  - [ ] **In-game:** log in twice on two gates of one region; both accept the first packet under
    the region Ec2b dispatch handed out.
- `src/session/detect.rs`: `detect_version`: the first frame under each candidate version, the
  signed ticket verified for this region (its client version text kept), the cmd id fallback.
  - [x] **In-game:** log in fresh with the 7.2 client; the gate log shows `V72` detected by
    `Ticket` (by `CmdId` while the client sends no ticket).
- `src/session/frame.rs`: The client frame codec (`0x4567`, cmd id, head and body lengths,
  `0x89AB`), `FrameError`, golden bytes.
- `src/session/inbound.rs`: `process_inbound`: size, rate, keys, `PacketHead` (kept as
  `ClientHead`: the seq and `sent_ms`), compressed and chunked drops, detection, decode,
  `UnionCmdNotify` split, and with `log_packets` every undecodable frame or entry as hex.
  - [ ] **In-game:** with `log_packets = true` and the gate at `debug`, log in; every decoded
    message appears both ways with its direction, union entries marked, in the order the client
    saw them.
  - [ ] **In-game:** with `log_packets = true`, press Ascend on an avatar at its level cap; each
    press logs one `undecodable client packet` line with the same `cmd_id`.
  - [ ] **In-game:** on a freshly started gate, walk, sprint, glide and fight for five minutes;
    the session stays up, the compressed and chunked frame counters stay at 0, and the gate logs
    no `over the rate limit` line.
  - [ ] **In-game:** open the character, inventory and map screens repeatedly for a minute; no
    frame is dropped as undecodable and no rate-limit close happens.
  - [ ] **In-game:** on a freshly started gate with `[gate.limits] packets_per_window = 50`, run
    `openstate all` on an account in the opening quests; the gate logs an `over the rate limit,
    kept` line and the session stays up. With `close_on_packet_flood = true` as well, the line
    ends in `closing` and the client shows a disconnect (record which prompt).
  - [ ] **In-game:** with `RUST_LOG` at `trace` for the gate, log in; the unknown-field trace
    lines appear for the M1 commands the v72 schema leaves out, and the largest-body log for the
    login burst is under half of the KCP limit.
  - [ ] **In-game:** log in and stay idle for two minutes with `log_packets` on; every `PingReq`
    after the login is forwarded, each `PingRsp` comes from the game, none from the gate, and
    the session stays up.
- `src/session/limits.rs`: `RateWindow` and `Judged`, official's per-session receive count: a
  window from its first frame, judged by the first frame past its end, the limit pro-rated.
- `src/session/mod.rs`: `SessionInput` (client, tunnel, transport close, kick, account kick),
  `DriverCmd`, `Flush`, `GateShared`, `SessionCore` and `SessionTask`, the per-session loop with
  the token deadline, routing's step in flight and deadline, a flush after every arm, the first
  close kept, and `on_closed` awaiting routing's close work.
- `src/session/outbound.rs`: `Outbound` (`send`, `send_encoded`, `switch_to_session`,
  `close_after_flush`, `version`, `handle`): encode per version, head (a response's request seq,
  else the session's next pushed seq from 1, which a pushed `CombatInvocationsNotify` also gets
  appended as its body `client_sequence_id`), frame, seal, queue on the session for
  `flush_queued`; `count_left_out` for `Raw` invoke entries another version cannot read. With
  `log_packets`, a fan-out body is decoded back for its log line, kind and body included.
  - [ ] **In-game:** with `log_packets = true` and the gate at `debug`, have a guest join a
    co-op world; the guest's `SceneTeamUpdateNotify` lines show `kind=` and a `body=`, and no
    `encoded elsewhere` line appears.
  - [x] **In-game:** with two 7.2 clients in one co-op world, B walks; on A's client B's avatar
    walks to the same spot, and the reverse.
- `src/table.rs`: `SessionTable` (with the `load` watch), `SessionLease` (drop removes the
  entry) and `SessionHandle` (session id from 1 skipping live ids, the current peer, version,
  the ticket's client version, uid, account, KCP token, routed game).
- `src/throttle.rs`: `Throttle`, the power-of-two gate for hot-path log lines.
- `src/udp.rs`: `UdpDriver`: the socket and `KcpServer`, connects to session tasks with their KCP
  token, peer address moves, full inbox closes, `DriverCmd`s, rejection counters, connects
  refused while draining, the drain run out on stop; loopback tests with a real KCP client.
  - [ ] **In-game:** with two clients logged in on the same gate, walk both at once for a minute;
    each sees the other move and neither disconnects.
