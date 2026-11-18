# Index of `open-shen-gate/`

The gate server: the client UDP socket over KCP, one task per session, frame keys, version
detection, the per-version decode and encode, limits and the operator protocol commands.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[gate]` (`GateConfig`), `[gate.kcp]` (`KcpSection`, mapped onto `KcpConfig`),
  `[gate.limits]` (`LimitsConfig`), `max_message_bytes`, `kcp_endpoint` (the advertised `kcp`
  address, port 0 refused) and `load_config` with its checks.
- `src/lib.rs`: `run` (keys, region pad, UDP bind, udp task, one session task per connect, the
  5 s drain on shutdown over a live KCP with routing's drain hook before the udp stop, an error
  when the udp task dies, during the drain too) and `GateError`.
  - [ ] **In-game:** log in, then stop the gate with Ctrl+C; the client shows its server
    shutdown disconnect at once, not a timeout after the idle limit.
- `src/main.rs`: The binary entry point through `open_shen_bootstrap::main`.
- `src/metrics.rs`: The `open_shen_gate_*` metric names and labels, `DropReason`, `Direction` and
  `Peaks` (peak frames per window, largest body per message kind), and a test-only `Counters`
  recorder.
- `src/proto_ops.rs`: `ProtoCommand`, `run_proto_command` (live remap and clear; runtime schema
  loading refused as `NotBuilt`), the stdin `proto remap|clear|load` lines.
  - [ ] **In-game:** while logged in, remap one field of a message the client sends often to a
    wrong number through stdin, then clear the remaps; the gate logs both commands, the message
    decodes wrongly while the remap is in place and correctly again after the clear, and the
    session stays up.
- `src/session/cipher.rs`: `Cipher`: the region pad both ways until the switch; then outbound
  `Current` on the session pad, inbound too from the first frame that opens under it.
  - [ ] **In-game:** log in fresh with the 7.2 client; the gate log shows the first frame under
    the session pad after `GetPlayerTokenRsp`, and the avatar spawns.
  - [ ] **In-game:** log in twice on two gates of one region; both accept the first packet under
    the region Ec2b dispatch handed out.
- `src/session/detect.rs`: `detect_version`: the first frame under each candidate version, the
  signed ticket verified for this region, the cmd id fallback.
  - [ ] **In-game:** log in fresh with the 7.2 client; the gate log shows `V72` detected by
    `Ticket` (by `CmdId` while the client sends no ticket).
- `src/session/frame.rs`: The client frame codec (`0x4567`, cmd id, head and body lengths,
  `0x89AB`), `FrameError`, golden bytes.
- `src/session/inbound.rs`: `process_inbound`: size, rate, keys, `PacketHead`, compressed and
  chunked drops, detection, decode, `UnionCmdNotify` split.
  - [ ] **In-game:** with `log_packets = true` and the gate at `debug`, log in; every decoded
    message appears both ways with its direction, union entries marked, in the order the client
    saw them.
  - [ ] **In-game:** walk, sprint, glide and fight for five minutes; the session stays up, the
    compressed and chunked frame counters stay at 0, and the peak packet rate the gate logs at
    `debug!` stays under `packets_per_window`.
  - [ ] **In-game:** open the character, inventory and map screens repeatedly for a minute; no
    frame is dropped as undecodable and no rate-limit close happens.
  - [ ] **In-game:** with `RUST_LOG` at `trace` for the gate, log in; the unknown-field trace
    lines appear for the M1 commands the v72 schema leaves out, and the largest-body log for the
    login burst is under half of the KCP limit.
  - [ ] **In-game:** log in and stay idle for two minutes with `log_packets` on; every `PingReq`
    after the login is forwarded, each `PingRsp` comes from the game, none from the gate, and
    the session stays up.
- `src/session/limits.rs`: `RateWindow`, the sliding per-session frame count.
- `src/session/mod.rs`: `SessionInput`, `DriverCmd`, `Flush`, `GateShared`, `SessionCore` and
  `SessionTask`, the per-session loop with the token deadline, a flush after every arm, the
  first close kept, and the awaited `on_closed` hook.
- `src/session/outbound.rs`: `Outbound` (`send`, `send_encoded`, `switch_to_session`,
  `close_after_flush`, `version`, `handle`): encode per version, head, frame, seal, queue on the
  session for `flush_queued`; `count_left_out` for `Raw` invoke entries another version cannot
  read.
- `src/table.rs`: `SessionTable` (with the `load` watch), `SessionLease` (drop removes the
  entry) and `SessionHandle` (session id from 1 skipping live ids, the current peer, version,
  uid, account, routed game).
- `src/throttle.rs`: `Throttle`, the power-of-two gate for hot-path log lines.
- `src/udp.rs`: `UdpDriver`: the socket and `KcpServer`, connects to session tasks, peer address
  moves, full inbox closes, `DriverCmd`s, rejection counters, connects refused while draining,
  the drain run out on stop; loopback tests with a real KCP client.
  - [ ] **In-game:** with two clients logged in on the same gate, walk both at once for a minute;
    each sees the other move and neither disconnects.
