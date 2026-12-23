# Index of `open-shen-gate/`

The gate server: the client UDP socket over KCP, one task per session, frame keys, version
detection, the per-version decode and encode, limits and the operator protocol commands.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[gate]` (`GateConfig`, `zero_fresh_transfer_fields` off by default,
  `udp_shards` and `shard_count`: unset is the core count up to 8 on Linux, else 1),
  `[gate.kcp]` (`KcpSection`, mapped onto `KcpConfig`), `[gate.limits]` (`LimitsConfig`, official
  500 frames per 5000 ms, `close_on_packet_flood` off by default, `cmd_frequency` rows by
  command name, none by default),
  `max_inbound_bytes`, `max_message_bytes`, `kcp_endpoint` (the advertised `kcp` address, port 0 refused) and
  `load_config` with its checks; `heartbeat_interval` from `[broker] heartbeat_interval_ms`;
  `stdin_commands`, set only in code, off when the all-in-one leaves stdin to the game;
  `plugins` from `[plugins]`.
- `src/lib.rs`: `run` (keys, region pad, one UDP socket and driver per shard with its share of the
  session caps, the udp task over them, the tunnel connector, routers, node
  down watcher, sdk account change watcher, the proto operations service, the stdin `proto`
  reader when `stdin_commands` is on, load report, encode drop reader and node presence,
  one session task with its `Routing` per connect, the 5 s drain on shutdown over a live KCP with
  routing's drain hook before the udp stop, an error when the udp task dies, during the drain
  too) and `GateError`.
- `src/main.rs`: The binary entry point through `open_shen_bootstrap::main_with`, asking about
  new plugins first with feature `plugins`.
- `src/metrics.rs`: The `open_shen_gate_*` metric names and labels, `DropReason`, `Direction` and
  `Peaks` (peak frames per window, largest body per message kind), and a test-only `Counters`
  recorder.
- `src/plugin.rs`: `GatePlugins` behind the `plugins` feature: the gate's `PluginHost`, `workers`
  instances per plugin (started at load through `warm_up` only for a plugin with a packet hook or
  the token check, else on their first call), with a session pinned to `session % workers`, the session
  events queued for the service instances, the `session.token` check and the packet hook chain
  (`Kept`), each rebuilt as `Routing` after a reload, and `connect`, its broker link for plugin
  messages; `console_line`, a stdin `plugin` line run on this process's plugins in en-US; a
  test-only `Fixtures` writing
  `services = ["gate"]` manifests.
- `src/proto_ops.rs`: `ProtoCommand`, `run_proto_command` (live remap and clear; runtime schema
  loading behind the off-by-default `runtime-schema` feature, else refused as `NotBuilt`),
  `ProtoService` answering `R.gate.{id}.proto.remap`, `.clear_remaps` and `.load_schema`, the
  stdin `proto remap|clear|load` lines, and with `plugins` the `plugin` lines.
- `src/routing/forward.rs`: Client packets to the game's tunnel with their head's `sent_ms` and the
  KCP rtt (`Raw`
  invoke entries counted per argument), game frames and fan-out bodies back to the client in its
  own version.
- `src/routing/hooks.rs`: Where a session meets `GatePlugins`: its events, the token check, the
  to-server hook before routing and the to-client hook before the version encode, then what the
  plugins sent (`Sent`, an injection through the other plugins' to-server hooks), and
  `session.logged_in` once the game accepts the login.
- `src/routing/kick.rs`: `game_kick` (`ServerDisconnectClientNotify`, then a 5 s close after
  flush), `close_game_sessions` and `watch_node_downs` for node's `server.changed` DOWN notices,
  `watch_account_changes` and `Routing::on_account_kick` for sdk's `BANNED` and `DELETED`
  (unrouted sessions closed with `ServerKick`, routed ones left to their game, a full inbox
  closed by KCP only while the session has no game, a change older than the session's token
  check skipped).
- `src/routing/login.rs`: `PlayerLoginReq`: token and `target_uid` checks, the session's fields
  overwritten (the client's transfer fields pass unless `zero_fresh_transfer_fields`), node's
  `login.begin`, a refusal with a new deadline, the open batch (`TunnelSessionOpen` with uid, account, epoch, current peer
  address, the ticket's client version, the detected protocol version's name, the hash of the
  session's combo token as `operator_key` and the session's trace, the login, then parked
  packets),
  `LoginAbortNotify`
  and the unreachable report on a failed tunnel.
- `src/routing/mod.rs`: `Routing` (one per session: `Phase`, the one `Step` in flight, the login
  or transfer deadline, the cached token response and login, parked packets), `RoutingDeps`
  (broker, connector, keys, every tunnel handed out per game until its own `Lost`, the last lost
  incarnation for node's DOWN), `TunnelInput`, `Grant`; test harness.
- `src/routing/no_game.rs`: The token step's wait of up to 5 s for node to list a live game, the
  `STOP_SERVER` refusal with the client's stop dialog in its language, and that language's `Locale`.
- `src/routing/refuse.rs`: `Refusal`; sdk's ban to `BLACK_UID` and its other refusals, failure
  and unreadable replies to `ACCOUNT_VEIRFY_ERROR`, a ban's end time and reason from sdk or dbgate
  (`ban_end_time`, a permanent ban 50 years out), which broker errors are retried, dbgate's
  deleted player to `ACCOUNT_VEIRFY_ERROR`, node outcomes to `PlayerLoginRsp` refusals, KCP close
  causes to the reason the game is told, metric labels.
- `src/routing/report.rs`: `follow_load` (session count and `Draining` into the presence load
  report), `watch_presence` (shut down when superseded), the `drain` hook (`GoAway`, presence
  stop) and the once a second encode drop counters.
- `src/routing/router.rs`: `Router`, one per udp shard (`spawn_routers`, behind a dispatcher
  splitting events by `session % routers` when there are several): frames, closes and
  transfers to the session on that game, fan-out encoded once per version, `Lost` closing that
  game's sessions with an unreachable report, full inboxes closed with `WaitSndMax`, its queue
  depth sampled each second.
- `src/routing/token.rs`: `GetPlayerTokenReq`: field checks, the claimed account set on the
  session, sdk's `G.sdk.token.verify` (an unreached sdk asked again every second, `FAIL` once
  the retry window ends, before KCP's idle close), dbgate's uid beside `no_game`'s wait, the
  seed exchange or plain seed, the response, the key switch, repeats answered from the cached
  response.
- `src/routing/transfer.rs`: `SessionTransfer`: node's `login.begin` for the host or home owner
  (a fresh login back to one's own uid) retried while the old game is still online, the open on
  the target game with the cached login replayed, `TransferFailed` at 30 s.
- `src/session/chunk.rs`: `plain_frames`: a frame within the KCP message limit as is, a longer
  one written whole and plain, cut into 2 or more chunk frames (same cmd id, `chunk_id` from 0,
  the count on every part, the part as `bytes` at 1), golden bytes.
- `src/session/cipher.rs`: `Cipher`: the region pad both ways until the switch; then outbound
  `Current` on the session pad, inbound too from the first frame that opens under it.
- `src/session/cmd_frequency.rs`: `CmdWindows` and `Verdict`, official's per-command limits: a
  window per named command, discard inside it, log, discard or disconnect when the next frame
  judges it.
- `src/session/detect.rs`: `detect_version`: the first frame under each candidate version, the
  signed ticket verified for this region (its client version text kept), the cmd id fallback.
- `src/session/frame.rs`: The client frame codec (`0x4567`, cmd id, head and body lengths,
  `0x89AB`), `FrameError`, golden bytes.
- `src/session/inbound.rs`: `process_inbound`: size, rate, keys, `PacketHead` (kept as
  `ClientHead`: the seq, `sent_ms` and, on a ping or scene init finish, the rtt), compressed and chunked drops, detection, decode,
  the outer command's frequency limit,
  `UnionCmdNotify` split, and with `log_packets` every undecodable frame or entry as hex.
- `src/session/limits.rs`: `RateWindow` and `Judged`, official's per-session receive count: a
  window from its first frame, judged by the first frame past its end, the limit pro-rated.
- `src/session/mod.rs`: `SessionInput` (client, tunnel, transport close, kick, account kick),
  `DriverCmd`, `Drivers` (a conv's shard's command channel), `Flush`, `GateShared`, `SessionCore` and `SessionTask`, the per-session loop with
  the token deadline, routing's step in flight and deadline, a flush after every arm, the first
  close kept, and `on_closed` awaiting routing's close work.
- `src/session/outbound.rs`: `Outbound` (`send`, `send_encoded`, `switch_to_session`,
  `close_after_flush`, `version`, `handle`): encode per version, head (a response's request seq,
  else the session's next pushed seq from 1, which a pushed `CombatInvocationsNotify` also gets
  appended as its body `client_sequence_id`), frame (chunked past the KCP limit), seal each,
  queue on the session for
  `flush_queued`; `count_left_out` for `Raw` invoke entries another version cannot read. With
  `log_packets`, a fan-out body is decoded back for its log line, kind and body included.
- `src/session/table.rs`: `SessionTable` (with the `load` watch), `SessionLease` (drop removes the
  entry) and `SessionHandle` (session id from 1 skipping live ids, the current peer, version,
  the ticket's client version, uid, account and its `updated_at_ms` at the token check, KCP
  token, routed game, last KCP rtt).
- `src/throttle.rs`: `Throttle`, the power-of-two gate for hot-path log lines.
- `src/udp.rs`: `UdpDriver`: one shard's socket and `KcpServer`, `ShardLink` (a datagram for a
  conv another shard owns forwarded to it), `bind_shards` (`SO_REUSEPORT`, Linux), connects to
  session tasks with their KCP
  token, peer address moves, full inbox closes, `DriverCmd`s, rejection and retransmit counters,
  the busy ratio per shard, connects
  refused while draining, the drain run out on stop; loopback tests with a real KCP client.
