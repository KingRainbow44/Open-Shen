# Index of `hub/`

The socket hub: one router per host that every server reaches over a Unix or TCP socket.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `auth.rs`: `HubSecret` and the HMAC-SHA256 handshake proofs; golden proof tests.
- `client.rs`: `HubClient`, its connection task, reconnect backoff, resubscribe and liveness.
- `frame.rs`: Hub wire frames (`Frame`, `HubErrCode`, `FrameError`), the codec and `FrameReader`.
- `server.rs`: `serve_hub`, `HubHandle`, per-connection handshake, reader and writer.
