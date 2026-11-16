# Index of `hub/`

The socket hub: one router per host that every server reaches over a Unix or TCP socket.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `auth.rs`: `HubSecret` and the HMAC-SHA256 handshake proofs; golden proof tests.
- `client.rs`: `HubClient`, its connection task, reconnect backoff, resubscribe and liveness.
- `frame.rs`: Hub wire frames (`Frame`, `HubErrCode`, `FrameError`), the codec and `FrameReader`.
- `server.rs`: `serve_hub`, `HubHandle`, per-connection handshake, reader and writer.
  - [ ] **In-game:** on one host without Docker, start node with `broker.hub.serve = true` and
    every other server with `broker.kind = "hub"` on the same Unix socket, log in; the avatar
    spawns.
  - [ ] **In-game:** in hub mode, walk around, restart node, keep walking for 30 s, then log in a
    second client; the first client was never disconnected and the second avatar spawns.
  - [ ] **In-game:** serve the hub on `tcp:127.0.0.1:4223` with one `secret_file` shared by every
    server, log in; the avatar spawns. Restart one game server with a different secret; its log
    shows the hub refusing it with `Unauthorized`, and logging in still works on the others.
