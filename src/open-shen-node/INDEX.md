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
  begin, commit, abort, player status, locate, holds and pending expiry on `NodeStore`.
  - [ ] **In-game:** log in on client A, then log in to the same account on client B; A is
    disconnected as a relogin and B's avatar spawns where A stood.
  - [ ] **In-game:** kick a logged-in player through the admin CLI; the client shows the kick and
    `open_shen_node_players{state="online"}` on node's `/metrics` drops by one.
- `src/registry.rs`: `ServerRegistry`, `ServerRecord`, `HeartbeatOutcome`, `RegisteredCommand`,
  `CommandMatch`; register, heartbeat, unregister, `mark_down`, list, the merged command table and
  `command_servers` (names only for a `Custom` route) on `NodeStore`.
  - [ ] **In-game:** with two game servers running, log in four accounts; node's log shows the
    logins spread two and two, and every avatar spawns.
  - [ ] **In-game:** with two game servers, log in, kill the game holding the player, and log in
    again at once; the avatar spawns on the other game server at the last saved position, with no
    wait for the 15 s heartbeat TTL.
- `src/service.rs`: `run` and `NodeError`: the one-node-per-region check, `node.started`, the
  select loop over every `node.*` subject, liveness probes, kick and `DropHomeNotify` publishing
  and the replies.
- `src/store.rs`: `NodeStore`, `StoreConfig`, `Mode`, `StoreChange`, `DownReason`, re-announce and
  `online_count`; `testing` helpers for the other modules' tests.
  - [ ] **In-game:** while logged in and walking, restart node; keep walking for 30 s without a
    disconnect; then log in a second account; its avatar spawns once the recovery window has
    passed.
