# Index of `tunnel/`

The gate to game tunnel: one multiplexed stream per gate and game pair, negotiated over the broker
and carried inside TLS on `tcp:` endpoints.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `connection.rs`: `FrameReader`, `Handshake` and the connection task: reader and writer, pings
  and the 15 s liveness timeout (`Silence`, leaving out the process's own stall), the byte
  budget, received frames turned into `TunnelEvent`s; ordering and liveness tests on paused time
  over duplex streams.
- `connector.rs`: `TunnelConnector` (gate side): the pool, `tunnel.open` negotiation, dial and
  `Hello`, backoff, the merged event receiver; `TunnelDialConfig`.
- `endpoint.rs`: `TunnelEndpoint` (`tcp:` with an IP or a host name resolved at dial and never
  bound, `unix:`, `mem:<region>/<game id>`), dial with TLS on `tcp:`, bind and accept.
- `frame.rs`: The 16-byte frame header, `FrameType`, `FrameFlags` (`SENT_MS` puts the client
  head's `sent_ms` ahead of a gate `Data` body, `RTT` the gate's KCP round trip after it,
  `TRACE_ID` the gate session's trace ahead of a `SessionOpen` body), `Frame`, `WireFrame`, `MAX_FRAME` (8 MiB), the codec; golden-byte,
  round-trip and rejection tests.
- `ids.rs`: `SessionId`, `SessionKey`, the `ClientSeq` and `CloseReason` re-exports.
- `listener.rs`: `TunnelListener` (game side): serves `tunnel.open` (protocol version 4),
  single-use tokens with a 10 s TTL, the game-side handshake and its `max_handshakes` cap
  (dialers past it closed at once), replacement by gate id, drain, the advertised `endpoint`;
  `TunnelListenConfig` and `DEFAULT_MAX_HANDSHAKES`.
- `mod.rs`: `Tunnel`, `TunnelTx`, `TunnelRx`, `TunnelEvent`, `OutFrame` (`fits` the frame cap,
  the gate's `sent_ms` and `rtt_ms`), `OutboundBatch`, `Role`, `LostReason`, `TunnelError`, `ProtocolError`;
  `BATCH_END` marking and role checks.
- `tls.rs`: `TunnelIdentity` (per-process self-signed certificate), `PinnedVerifier` and the
  TLS 1.3 client config.
