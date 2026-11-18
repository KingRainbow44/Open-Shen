# Index of `src/`

The crate's modules. Every function is synchronous and pure apart from key file reads and the OS
random source (RSA padding and blinding, salts, random seeds).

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
- `error.rs`: `CryptoError`, the crate's one error type (`Ec2bError` stays separate).
- `lib.rs`: Re-exports only.
- `mt64.rs`: `Mt19937_64` (std::mt19937_64), the login seeds and `session_pad`, the big-endian
  session pad.
  - [x] **In-game:** log in fresh; the gate log shows the first frame after `GetPlayerTokenRsp`
    decoding under the session pad, and the avatar spawns.
- `pad.rs`: `XorPad`, the 4096-byte XOR pad applied to every frame, offset reset per message.
- `password.rs`: Argon2id `hash_password` and `verify_password` over PHC strings.
- `rsa.rs`: `RsaKeys` (key directory loading, `seal_region`, `exchange_seed`, `encrypt_to_server`,
  `sign_server`), `SeedRules`, `verify_server`, and `PasswordKey` for sdk passwords.
  - [ ] **In-game:** with `[gate] strict_seed_exchange = true`, log in fresh; the login gets past
    `GetPlayerTokenRsp` and the avatar spawns (this checks whether the 7.2 client sends one
    block and an 8-byte seed).
  - [x] **In-game:** with the default `keys_dir` and the patched 7.2 client, start the client
    against dispatch; the region list loads and the login screen offers the region (the client
    accepted the Ec2b blob and the signed region payload).
  - [ ] **In-game:** register an account through the sdk page, log out, log in with the same
    password; the login succeeds, and a wrong password is refused with the client's error prompt.
