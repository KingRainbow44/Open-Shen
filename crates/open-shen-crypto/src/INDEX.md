# Index of `src/`

The crate's modules. Every function is synchronous; only key loading and the random constructors
touch the OS.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `lib.rs`: Re-exports only.
- `mt64.rs`: `Mt19937_64` (std::mt19937_64), the login seeds and `session_pad`, the big-endian
  session pad.
- `pad.rs`: `XorPad`, the 4096-byte XOR pad applied to every frame, offset reset per message.
