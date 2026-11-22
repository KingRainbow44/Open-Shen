# Index of `open-shen-dispatch/`

The dispatch server: region list, gate choice from each region's node list, the sealed cur
region answer with its signed gate ticket.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[dispatch]` (`DispatchConfig`, `RegionConfig`, `[[dispatch.hotfix]]` as
  transport's `HotfixConfig`, `[dispatch.http]` as bootstrap's `HttpConfig`), `load_config` and
  its checks (it also takes `[broker] heartbeat_interval_ms`), the default custom configs.
- `src/cur_region.rs`: `CurRegionQuery`, `Ask`, `Now`, `Decision`, `decide` and
  `build_cur_region`: retcodes, stop windows, the gate address, hotfix fields, region Ec2b, ticket.
  - [ ] **In-game:** with one region and one gate, start the 7.2 client; the region list shows the
    region title, choosing it reaches the door screen, and the gate log shows the first packet
    decrypted with the region's derived Ec2b.
  - [ ] **In-game:** log in with the signed ticket; the gate log shows the ticket verified and the
    version taken from it (v72 maps `ticket` as field 965); with a ticket altered in flight, the
    gate logs the signature failure and falls back to the cmd id.
  - [ ] **In-game:** with no `[[dispatch.hotfix]]` entry (every hotfix field empty), log in; the
    client starts no resource download and enters the world. If it downloads, record which fields
    it asked for.
    Run 2026-11-18, with the since removed built-in 7.2 revisions: it downloaded. It fetched
    `/output_49291486/client_silence/General/AssetBundles/data_versions` with no base URL and
    stopped on `-9000`; an all-zero entry entered the world.
  - [ ] **In-game:** set a `stop_server` window covering now without your IP in `allow_ips`, then
    log in; the client shows the maintenance dialog with the configured message and times. Add
    your IP; login works again. Behind a proxy listed in `dispatch.http.trusted_proxies`, the
    address matched is the one the proxy forwards, not the proxy's.
  - [ ] **In-game:** with no config window, set one through the admin CLI's maintenance command
    while dispatch runs; the next login shows the maintenance dialog without a dispatch restart.
    Clear it; login works again.
  - [ ] **In-game:** set `accept_versions = ["7.1"]`; the 7.2 client shows the update required
    dialog.
  - [ ] **In-game:** configure two regions with a gate each; the region list shows both and each
    login reaches the gate of the region chosen.
- `src/gate_list.rs`: `poll`, one `R.node.server.list` request per configured region every 5 s
  into the gate table; a failed list keeps the last good one until it is node's default
  `server_ttl_ms` (15 s) old, then clears the region; warnings throttled per region and kind.
- `src/gates.rs`: `GateTable` (`replace`, `clear`, `choose`), `GateEntry`, `GateAddress`,
  `Chosen`: node's gates by their `kcp` endpoint (`ip:port`, `[v6]:port`, bare IPv6 split at the
  last `:`, or `name:port`), least loaded live gate, pending picks for order.
  - [ ] **In-game:** with two gates in one region, restart the gate the client is not on, then log
    in again until a login lands on it; the first packet decrypts there with no dispatch restart.
  - [ ] **In-game:** run two gates, log in twice from two clients; each lands on a different gate
    (gate logs). Stop one gate and wait 20 s; a new login lands on the remaining one.
- `src/http.rs`: The routes (`/query_region_list`, `/query_cur_region/{region}`,
  `/query_security_file`, `/healthz`); the client address through bootstrap's `HttpConfig`;
  `/query_cur_region` limited per client address (`cur_region_limit_per_minute`, 429 past it),
  then its sealing capped across clients (`cur_region_max_in_flight`, 503 past it). Each request
  logged at debug, path only.
  - [x] **In-game:** launch the client fresh; the server log shows `GET /query_region_list -> 200`
    then `GET /query_cur_region/dev -> 200` before the door screen.
  - [ ] **In-game:** with the default limit, log out and back in five times in a row; every
    login reaches the door screen.
- `src/lib.rs`: `DispatchError`, `DispatchState`, the shared locks and clock, `Failures`
  (power-of-two warnings), `start` (per region a gate list poll and a node presence, the
  `G.sdk.setting.changed` subscription and maintenance follow, joined so the first error stops
  the rest) and `run`.
- `src/main.rs`: The binary entry point through `open_shen_bootstrap::main`.
- `src/maintenance.rs`: `Maintenance`, runtime `maintenance/<region>` windows over the config's,
  `MaintenanceError`; `follow`, sdk's `G.sdk.setting.list` at start and every 60 s and each
  `G.sdk.setting.changed` between.
  - [ ] **In-game:** with sdk and dispatch running and no config window, insert a
    `maintenance/dev` row covering now into sdk's `setting` table (`value` a `StopServerWindow`
    JSON with a `message`); within 60 s, choosing the region at the door screen makes the 7.2
    client show the maintenance prompt with that message, with no dispatch restart. Restart
    dispatch; the prompt is still shown. Delete the row; within 60 s login works again.
- `src/presence.rs`: `register_with_node`, dispatch's node `Presence` in one region (no
  endpoints, no load), `DispatchError::Superseded` when node reports a newer process.
- `src/region_list.rs`: `build_region_list` and `base_url` (`public_url`, a trusted proxy's last
  forwarded value, `Host`, else the listen address; host values checked); golden bytes for one
  region.
- `src/seal.rs`: `Sealed`, `seal_response` (RSA per `key_id`, else plain), `seal_region_config`,
  `xor_client_config`.
  - [ ] **In-game:** with the RSA-sealed `region_custom_config_encrypted`, log in with debug
    logging in the client tooling and confirm the custom config is applied (for example
    `showexception` changes the exception popup); if not, send the field empty, record that here,
    and confirm login still works.
- `src/version.rs`: `ClientVersion` (`OSRELWin7.2.0`), `major_minor`.
- `tests/dispatch.rs`: A fake node on the in-process broker lists a gate, which is served until
  node stops listing it or fails for 15 s (paused time); trusted proxy addresses, the cur region
  limit, and the region list, security file and health routes through the router; a fake sdk's
  listed and changed maintenance windows, kept over a failed list; register, heartbeat,
  unregister and superseded with each region's fake node.
- `tests/fixtures/keys/`: Test-only RSA-2048 keys from `openssl genpkey`: `server.pem` and
  `client/2.pem` (`openssl rsa -traditional`).
- `tests/fixtures/region_list.b64`: The pinned base64 region list of
  `region_list_golden_bytes_match_for_a_fixed_ec2b`.
