# Index of `src/`

Sources of `open-shen-kcp`. Nothing here opens a socket or reads the clock; time arrives as
`Instant` from the caller.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `handshake.rs`: `Handshake`, the 20-byte connect, establish and disconnect frames, and their
  magics.
- `lib.rs`: Re-exports only.
- `server.rs`: `Conv` and `Token`.
