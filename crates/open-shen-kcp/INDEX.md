# Index of `open-shen-kcp/`

The client's KCP variant (conv plus token, 28 or 32-byte header) as a sans-IO server library the
gate drives.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `STARLIGHT-LICENSE`: MIT notice for the ARQ state machine ported from Starlight.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/interop.rs`: Differential tests against `ys-kcp` (dev-dependency, `byte-check`): each
  side accepts the other's segments, plus a seeded lossy link in the plain form.
