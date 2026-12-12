# Index of `src/`

User-exposed code: the server binaries and the root `open-shen` crate, one folder per crate.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `docker-compose.yml`: The development stack, built from the checkout: node hosting the hub on a
  Unix socket in the `hub` volume, sdk, dispatch, dbgate, game, gate, multi, admin on
  `127.0.0.1:22400` (token from `ADMIN_TOKEN`, a local default), the `tools`-profile `cli` and
  Caddy on 8080; config and Caddyfile inlined under `configs:`, SQLite in the `data` volume,
  `OPEN_SHEN_PACK` required, `PUBLIC_IP` the gate's advertised IP and sdk's `gate_address` host.
- `open-shen-admin/`: The admin server: the region's operator gRPC API, bearer tokens with
  permission sets, TLS with a generated certificate, calls handed to the admin router.
- `open-shen-cli/`: The operator CLI over the admin gRPC API: accounts, player lookups and
  ops, server lists and command lines with a completing `shell`, text or JSON output.
- `open-shen-client/`: The client patch submodule: the DLL `openshen.dll` the 7.2 client loads
  in place of its `Astrolabe.dll`: server key swap, signature check, SDK key, HTTP redirect.
- `open-shen-dbgate/`: The dbgate server: the region's only door to player, block and home rows,
  offline ops, region bans, player deletes and wish history.
- `open-shen-dispatch/`: The dispatch server: region list, gate choice from each region's node
  list, the sealed cur region answer with its signed gate ticket.
- `open-shen-game/`: The game server: world tasks, login and save, offline operations.
- `open-shen-gate/`: The gate server: the client UDP socket over KCP, one task per session, frame
  keys, version detection, the per-version decode and encode.
- `open-shen-multi/`: The multi server: uid partitions, the per-partition guard, dbgate-backed
  records, the slot cache and pushes to a player's game.
- `open-shen-node/`: The region's node server: the server registry and command table, the online
  and home maps, login arbitration, kick routing.
- `open-shen-plugin-proto/`: The base-schema messages for guest plugins, re-exported from the
  generated `open-shen-proto-base`; builds for `wasm32-wasip2`.
- `open-shen-plugin-sdk/`: The server plugin SDK: the `open-shen:plugin` WIT package, the Rust
  guest crate (`Plugin`, `export_plugin!`), example plugins and their committed components.
- `open-shen-robot/`: The packet replay tool: a recorded client session replayed through sdk,
  dispatch and gate, the replies compared with the recorded ones per check.
- `open-shen-sdk/`: The sdk server: accounts, password logins, session, combo and authkey tokens,
  runtime settings and the registration page.
- `open-shen/`: The published facade crate: the logic crates and servers behind Cargo features,
  and the all-in-one `open-shen` binary.
