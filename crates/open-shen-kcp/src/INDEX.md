# Index of `src/`

Sources of `open-shen-kcp`. Nothing here opens a socket or reads the clock; time arrives as
`Instant` from the caller.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `clock.rs`: `millis_since`, an `Instant` as KCP's wrapping u32 millisecond `ts`.
- `config.rs`: `KcpConfig` (MTU, windows, idle timeout, session and connect limits, wait-send
  limit, `pin_peer_address`, `max_pending_sessions`, `evict_oldest_pending`, `cap_push_length`)
  and the fixed `nodelay` constants.
- `control.rs`: `Control`, one session's ARQ state ported from Starlight's `Kcp`: message mode,
  `nodelay`, no cwnd, push check words enforced as the 7.2 client does, late-ack `LinkState`.
  - [ ] **In-game:** log in and play for ten minutes with check words enforced; the client stays
    connected, and the `CheckCode` count in `KcpServer::rejections()` stays at 0.
  - [ ] **In-game:** with `cap_push_length` on, log in and play for ten minutes; no disconnect,
    and the `PushTooLong` count in `KcpServer::rejections()` stays at 0.
- `error.rs`: `KcpError` for callers, `Rejection` for dropped inbound datagrams and
  segments.
- `handshake.rs`: `Handshake`, the 20-byte connect, establish and disconnect frames, and their
  magics.
- `lib.rs`: Re-exports only.
- `segment.rs`: `SegmentHeader` codec in the `Plain` 28-byte and `Checked` 32-byte forms,
  `Command`, `check_code` (low word of xxh3_64) and `detect_form`.
- `server.rs`: `KcpServer`, the session table keyed by `Conv`: connects, limits, pending
  eviction, peer address moves, idle, dead link and wait-send closes, `close_after_flush`, events
  and transmits.
  - [ ] **In-game:** start the 7.2 client against the gate; the login screen proceeds past
    connecting, and the gate's debug log shows `connected` then `form: Checked` for the session.
  - [ ] **In-game:** with the client behind a NAT, delete its UDP mapping on the NAT host
    (`conntrack -D -p udp --dport <gate port>`) while logged in, then keep walking; the session
    continues from the new source port with no disconnect.
  - [ ] **In-game:** quit to the title screen from the in-game menu; the gate log shows `Closed`
    with `Peer { code: 1 }` (client close) within a second.
  - [ ] **In-game:** while logged in, kick the player through the admin CLI; the client shows the
    kick prompt for reason `ServerKick` instead of a timeout.
  - [ ] **In-game:** while logged in, block the client's UDP traffic for 40 s (firewall rule) and
    restore it; the gate closes the session as `Idle` after 30 s and the client reports a
    disconnect.
  - [ ] **In-game:** with `evict_oldest_pending` on and `max_pending_sessions` at a small value,
    flood the gate with spoofed connects and log in; the client still gets in and stays connected.
