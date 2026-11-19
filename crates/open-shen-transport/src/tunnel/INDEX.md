# Index of `tunnel/`

The gate to game tunnel: one multiplexed stream per gate and game pair, negotiated over the broker
and carried inside TLS on `tcp:` endpoints.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `connection.rs`: `FrameReader`, `Handshake` and the connection task: reader and writer, pings
  and the 15 s liveness timeout, the byte budget, received frames turned into `TunnelEvent`s;
  ordering and liveness tests on paused time over duplex streams.
  - [ ] **In-game:** with gate and game as separate processes (`listen = "tcp:..."`), log in
    fresh and walk for a minute; the avatar spawns and moves, and the gate log shows one TLS
    tunnel to the game.
  - [ ] **In-game:** log in two clients on two accounts through the same gate to the same game;
    both avatars spawn and the gate log still shows one tunnel.
  - [x] **In-game:** run the all-in-one binary (`listen = "mem"`), log in and walk; the avatar
    spawns and moves.
- `connector.rs`: `TunnelConnector` (gate side): the pool, `tunnel.open` negotiation, dial and
  `Hello`, backoff, the merged event receiver; `TunnelDialConfig`.
  - [ ] **In-game:** while logged in, kill the game process; the client shows a disconnect
    within 20 s, and the prompt is the one the 7.2 client shows for `ServerShutdown` (6);
    screenshot it and note its text on this item. Start a game server again and log in; the
    avatar spawns at the last saved position.
  - [ ] **In-game:** while logged in, kill the gate process and restart it; log in again; the
    avatar spawns at the position it had when the gate died.
- `endpoint.rs`: `TunnelEndpoint` (`tcp:` with an IP or a host name resolved at dial and never
  bound, `unix:`, `mem:<region>/<game id>`), dial with TLS on `tcp:`, bind and accept.
  - [ ] **In-game:** with gate and game as separate processes, `listen = "tcp:127.0.0.1:22301"`
    and `advertise = "tcp:localhost:22301"`, log in fresh; the avatar spawns, and the gate log
    shows one TLS tunnel to the game.
- `frame.rs`: The 16-byte frame header, `FrameType`, `FrameFlags` (`SENT_MS` puts the client
  head's `sent_ms` ahead of a gate `Data` body, `TRACE_ID` the gate session's trace ahead of a
  `SessionOpen` body), `Frame`, `WireFrame`, `MAX_FRAME` (8 MiB), the codec; golden-byte,
  round-trip and rejection tests.
- `ids.rs`: `SessionId`, `SessionKey`, the `ClientSeq` and `CloseReason` re-exports.
- `listener.rs`: `TunnelListener` (game side): serves `tunnel.open` (protocol version 3),
  single-use tokens with a 10 s TTL, the game-side handshake and its `max_handshakes` cap
  (dialers past it closed at once), replacement by gate id, drain, the advertised `endpoint`;
  `TunnelListenConfig` and `DEFAULT_MAX_HANDSHAKES`.
  - [ ] **In-game:** with gate and game as separate processes and `listen = "tcp:127.0.0.1:0"`
    with no `advertise`, log in fresh; the avatar spawns, and node's server list shows the game's
    `tunnel` endpoint with a port other than 0.
- `mod.rs`: `Tunnel`, `TunnelTx`, `TunnelRx`, `TunnelEvent`, `OutFrame` (`fits` the frame cap,
  the gate's `sent_ms`), `OutboundBatch`, `Role`, `LostReason`, `TunnelError`, `ProtocolError`;
  `BATCH_END` marking and role checks.
- `tls.rs`: `TunnelIdentity` (per-process self-signed certificate), `PinnedVerifier` and the
  TLS 1.3 client config.
