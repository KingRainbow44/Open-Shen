# Index of `open-shen-admin/`

The admin server: the region's operator gRPC API over TLS, bearer tokens bound to permission
sets, each call checked and handed to `AdminRouter`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/auth.rs`: `TokenAuth` (token validation at start, the bearer interceptor, the
  `x-operator-token` header made an `OperatorCaller`), `TokenCaller`
  and `constant_time_eq`.
- `src/config.rs`: `[admin]` (`AdminConfig`, `AdminTlsConfig`, `TokenConfig` with the token
  redacted from Debug) and `load_config`, which refuses a non-loopback `listen` without TLS and
  a `language` that is no client language's BCP 47 tag; the server's own refusals and command
  summaries are `locales/en-US/admin-server.ftl` messages in that language.
- `src/lib.rs`: `run` (binds `listen`), `run_on` (tokens, TLS, ping, node presence, the tonic
  server on a bound listener) and `AdminServerError`.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/service/convert.rs`: `v1` requests to the transport admin messages and the replies back: ops,
  accounts, API keys, player rows, presence, servers, region names, server kind labels, the export file,
  bans and standings, global mail, calendar entries, dead ops, proto ops, maintenance windows,
  audit rows with their command lines, styled lines, command statuses and suggestions.
- `src/service/mod.rs`: `Admin`, the `AdminService` methods: the token's node check, then the router
  call (signed by the operator's key for the account calls); a refusal before the router (a missing node, a bad export or maintenance window, a `run`
  line that cannot parse, or node failing the check) is audited. `ListCommands` and `SuggestCommand` need `admin.run`.
  `RunOp` sends the token's set as the request's grants, which the target game checks again.
- `src/service/plugins.rs`: The plugin calls (list, enable, disable, reload, send) and each
  server's answer as `v1::ServerPlugins`, a server without a plugin host left empty.
- `src/service/tree.rs`: Node's command trees as a registry, each row read by
  `CommandInfo::row_tree` as a game reads it: the shape check of a `run` line (any
  word a name or a player, a location's scene name read as id 0; a command the token holds no node of, or games list with different
  trees, left to the game), the commands a token may run with their usage.
- `src/service/status.rs`: `AdminError` to `tonic::Status`.
- `src/tls.rs`: The loopback-only plaintext rule, loading or generating `cert.pem` and `key.pem`
  (ECDSA P-256, key mode 0600).
- `tests/service.rs`: Client to fake game round trips, plaintext and over TLS with the generated
  certificate, the token refusals and the audit rows of refused calls, API keys against a fake sdk.
