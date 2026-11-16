# Index of `open-shen-crypto/`

Region and session XOR pads, Ec2b, RSA key loading and signing, Argon2id password hashing.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `STARLIGHT-LICENSE`: MIT notice for the Ec2b tables ported from Starlight.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/keys/`: Test-only keys from `openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048`
  (`password.der` 1024 bits, `exponent-3.pem` adds `-pkeyopt rsa_keygen_pubexp:3`); `client/` and
  `password.der` piped through `openssl rsa -traditional [-outform DER]` for PKCS#1. `formats/` is
  `server.pem` through `openssl pkey [-pubout]` and `openssl rsa -traditional | -RSAPublicKey_out`,
  each as PEM and DER.
- `tests/vectors.rs`: Golden vectors for MT19937-64, the session pad and Ec2b.
