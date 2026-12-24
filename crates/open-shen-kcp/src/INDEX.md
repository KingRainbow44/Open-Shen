# Index of `src/`

Sources of `open-shen-kcp`. Nothing here opens a socket or reads the clock; time arrives as
`Instant` from the caller.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `config.rs`: `KcpConfig` (MTU, windows, idle timeout, session and connect limits, wait-send
  limit, `pin_peer_address`, `max_pending_sessions`, `evict_oldest_pending`, `cap_push_length`,
  `conv_shard`)
  and the fixed `nodelay` constants.
- `error.rs`: `KcpError` for callers, `Rejection` for dropped inbound datagrams and
  segments.
- `frame/handshake.rs`: `Handshake`, the 20-byte connect, establish and disconnect frames, and their
  magics.
- `frame/mod.rs`: Datagram layout module list: segments and handshake frames.
- `frame/segment.rs`: `SegmentHeader` codec in the `Plain` 28-byte and `Checked` 32-byte forms,
  `Command`, `check_code` (low word of xxh3_64) and `detect_form`.
- `lib.rs`: Re-exports only.
- `server/clock.rs`: `millis_since`, an `Instant` as KCP's wrapping u32 millisecond `ts`.
- `server/control.rs`: `Control`, one session's ARQ state ported from Starlight's `Kcp`: message
  mode, `nodelay`, no cwnd, push check words enforced as the 7.2 client does, the age of
  the oldest unacked segment, questions instead of resends to a silent peer, a retransmit count.
- `server/mod.rs`: `KcpServer`, the session table keyed by `Conv`, `ConvShard` (the convs of one
  of several drivers, `conv % count`), `datagram_conv`: connects, limits, pending
  eviction, peer address moves, idle, dead link and wait-send closes, `close_after_flush`, events,
  transmits and the total `retransmits`.
