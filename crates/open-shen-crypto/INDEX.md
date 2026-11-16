# Index of `open-shen-crypto/`

Region and session XOR pads, Ec2b, RSA key loading and signing, Argon2id password hashing.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `STARLIGHT-LICENSE`: MIT notice for the Ec2b tables ported from Starlight.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/keys/`: Test-only keys from `openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048`
  (`password.der` 1024, `exponent-3.pem` e = 3); `formats/` holds `server.pem` re-encoded.
- `tests/vectors.rs`: Golden vectors for MT19937-64, the session pad and Ec2b.
