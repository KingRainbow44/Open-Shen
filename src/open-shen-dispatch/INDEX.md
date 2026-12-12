# Index of `open-shen-dispatch/`

The dispatch server: region list, gate choice from each region's node list, the sealed cur
region answer with its signed gate ticket.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[dispatch]` (`DispatchConfig`, `RegionConfig`, `[[dispatch.hotfix]]` as
  transport's `HotfixConfig`, `[dispatch.http]` as bootstrap's `HttpConfig`), `load_config` and
  its checks (it also takes `[broker] heartbeat_interval_ms`), the default custom configs.
- `src/gates/list.rs`: `poll`, one `R.node.server.list` request per configured region every 5 s into
  the gate table; a failed list keeps the last good one until it is node's default `server_ttl_ms`
  (15 s) old, then clears the region; warnings throttled per region and kind.
- `src/gates/mod.rs`: `GateTable` (`replace`, `clear`, `choose`), `GateEntry`, `GateAddress`,
  `Chosen`: node's gates by their `kcp` endpoint (`ip:port`, `[v6]:port`, bare IPv6 split at the
  last `:`, or `name:port`), one open gate drawn with odds by its free slots, pending picks
  counted against them.
- `src/http.rs`: The routes (`/query_region_list`, `/query_cur_region/{region}`,
  `/query_security_file`, `/healthz`); the client address through bootstrap's `HttpConfig`;
  `/query_cur_region` limited per client address (`cur_region_limit_per_minute`, 429 past it),
  then its sealing capped across clients (`cur_region_max_in_flight`, 503 past it). Each request
  logged at debug, path only.
- `src/lib.rs`: `DispatchError`, `DispatchState`, the shared locks and clock, `Failures`
  (power-of-two warnings), `start` (per region a gate list poll and a node presence, the
  `G.sdk.setting.changed` subscription and maintenance follow, joined so the first error stops
  the rest) and `run`.
- `src/main.rs`: The binary entry point through `open_shen_bootstrap::main_with`, asking about
  new plugins first with feature `plugins`.
- `src/plugin.rs`: Feature `plugins`: `region.list` (the plugins' list, a listed region keeping
  its type, empty or denied answering `FAIL`) and `region.current` (a replaced gate by IP or
  name, a deny answered as no gate).
- `src/presence.rs`: `register_with_node`, dispatch's node `Presence` in one region (no
  endpoints, no load), `DispatchError::Superseded` when node reports a newer process.
- `src/region/cur.rs`: `CurRegionQuery`, `Ask`, `Now`, `Decision`, `decide` and `build_cur_region`:
  retcodes, stop windows, the gate address, hotfix fields, region Ec2b, ticket.
- `src/region/list.rs`: `build_region_list` and `base_url` (`public_url`, a trusted proxy's last
  forwarded value, `Host`, else the listen address; host values checked); golden bytes for one
  region.
- `src/region/maintenance.rs`: `Maintenance`, runtime `maintenance/<region>` windows over the
  config's, `MaintenanceError`; `follow`, sdk's `G.sdk.setting.list` at start and every 60 s and
  each `G.sdk.setting.changed` between.
- `src/region/mod.rs`: Region module list: the region list, the cur region answer, its sealing
  and the maintenance windows.
- `src/region/seal.rs`: `Sealed`, `seal_response` (RSA per `key_id`, else plain),
  `seal_region_config`, `xor_client_config`.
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
