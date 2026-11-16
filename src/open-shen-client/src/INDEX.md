# Index of `src/`

The crate's modules. Everything outside `win/` is pure and tested on Linux.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `config.rs`: `PatchConfig` (`config.toml`, `--ps-addr`, `--ps-port`), `Origin`, `Scheme`,
  `Domain`, `Console`.
- `keys.rs`: `PatchKeys`, the embedded keys, `parse_patch_config` for `/starlight/patchConfig`,
  `server_key_blob_from_pem`, `fingerprint`.
- `lib.rs`: Module list only.
- `pattern.rs`: `Pattern`, hex byte signatures with `?` wildcards, `find_all`.
- `pe.rs`: `PeHeaders` and `SectionHeader`, the AMD64 PE section table.
- `redirect.rs`: `rewrite_url`, `host_is_redirected`, `is_blocked_dispatch_host`, `secure_flag`.
- `scan.rs`: `resolve`, `ScanReport`; a signature resolves only when it matches exactly once.
- `sites.rs`: `Site`, `Signature` and the `SIGNATURES` table, in resolve order.
- `syscall.rs`: `protect_stub_head`, a system call stub rebuilt from its neighbour.
