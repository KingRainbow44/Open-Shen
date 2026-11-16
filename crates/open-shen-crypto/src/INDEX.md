# Index of `src/`

The crate's modules. Every function is synchronous; only key loading and the random constructors
touch the OS.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `ec2b/aes.rs`: The client's inverted AES-128 round function (Starlight `EncryptMhy`).
- `ec2b/mod.rs`: `Ec2b` blob parse, seeded `generate`, per-region `for_region`, and `derive_pad`,
  the client's little-endian region pad.
  - [ ] **In-game:** with two gates in one region, log in until each gate has been chosen once;
    both logins get past `GetPlayerTokenReq` (every server derived the same region Ec2b).
- `ec2b/tables.rs`: `KEY_XORPAD` and `AES_XORPAD` ported from Starlight, the FIPS-197 inverse
  S-box and `gf_mul`.
- `lib.rs`: Re-exports only.
- `mt64.rs`: `Mt19937_64` (std::mt19937_64), the login seeds and `session_pad`, the big-endian
  session pad.
  - [ ] **In-game:** log in fresh; the gate log shows the first frame after `GetPlayerTokenRsp`
    decoding under the session pad, and the avatar spawns.
- `pad.rs`: `XorPad`, the 4096-byte XOR pad applied to every frame, offset reset per message.
