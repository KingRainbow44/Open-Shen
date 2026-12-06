# Index of `open-shen-node/`

The region's node server: the server registry and command table, the online and home maps, login
arbitration, kick routing and the rebuild after a node restart. In memory only.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/chooser.rs`: `choose`, the least-loaded live game server under its max, ties to the lowest
  id.
- `src/config.rs`: `[node]` as `NodeConfig`, `load_config` and its checks against the broker
  heartbeat interval.
- `src/epoch.rs`: `LoginEpoch`, `HomeEpoch` and `EpochClock`, seeded from wall-clock microseconds.
- `src/homes.rs`: `HomeEntry`, `HomeClaim`; `NodeStore::home_claim` (a new epoch on every
  grant, the holder's own re-claim included), `home_release`, `home_locate`.
- `src/lib.rs`: Re-exports.
- `src/main.rs`: `open_shen_bootstrap::main(ServiceKind::Node, load_config, run)`; the bootstrap
  hosts the hub here when `broker.hub.serve` is set.
- `src/metrics.rs`: The `open_shen_node_*` counters and gauges.
- `src/online.rs`: `PlayerEntry`, `PlayerState`, `LoginIntent`, the refusals and `MAX_HOLD`; login
  begin, commit, abort, player status, locate (a pending relogin as the entry it replaces), holds
  and pending expiry on `NodeStore`.
- `src/registry.rs`: `ServerRegistry`, `ServerRecord`, `HeartbeatOutcome`, `RegisteredCommand`,
  `CommandMatch`; register, heartbeat, unregister, `mark_down`, `forgive_stall`, list, the merged
  command table and `command_servers` (names only for a `Custom` route) on `NodeStore`.
- `src/service.rs`: `run` and `NodeError`: the one-node-per-region check, `node.started`, the
  select loop over every `node.*` subject, liveness probes, kick and `DropHomeNotify` publishing
  and the replies.
- `src/store.rs`: `NodeStore`, `StoreConfig`, `Mode`, `StoreChange`, `DownReason`, re-announce and
  `online_count`; `testing` helpers for the other modules' tests.
