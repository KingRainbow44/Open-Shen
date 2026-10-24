# Index of `open-shen-admin/`

The admin server: the region's operator gRPC API over TLS, bearer tokens bound to permission
sets, each call checked and handed to `AdminRouter`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/auth.rs`: `TokenAuth` (token validation at start, the bearer interceptor), `TokenCaller`
  and `constant_time_eq`.
- `src/config.rs`: `[admin]` (`AdminConfig`, `AdminTlsConfig`, `TokenConfig` with the token
  redacted from Debug) and `load_config`, which refuses a non-loopback `listen` without TLS.
- `src/convert.rs`: `v1` requests to the transport admin messages and the replies back: ops,
  accounts, player rows, presence, servers, region names, server kind labels, the export file,
  bans and standings, global mail, calendar entries, dead ops, proto ops, maintenance windows
  and audit rows.
- `src/lib.rs`: `run` (tokens, TLS, ping, node presence, the tonic server) and
  `AdminServerError`.
  - [ ] **In-game:** start a region with `[admin] listen = "0.0.0.0:22400"` and
    `[admin.tls] dir` empty; the log shows the generated certificate's fingerprint, and
    `open-shen-cli --endpoint https://localhost:22400 --ca <dir>/cert.pem server list` lists
    the region's servers with admin among them.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/service.rs`: `Admin`, the `AdminService` methods: the token's node check, then the router
  call; a refusal before the router (a missing node, a bad export or maintenance window) is
  audited.
- `src/status.rs`: `AdminError` to `tonic::Status`.
- `src/tls.rs`: The loopback-only plaintext rule, loading or generating `cert.pem` and `key.pem`
  (ECDSA P-256, key mode 0600).
- `tests/service.rs`: Client to fake game round trips, plaintext and over TLS with the generated
  certificate, the token refusals and the audit rows of refused calls.
