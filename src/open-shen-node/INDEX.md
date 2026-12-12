# Index of `open-shen-node/`

The region's node server: the server registry and command table, the online and home maps, login
arbitration, kick routing and the rebuild after a node restart. The state lives in the region's
JetStream bucket with a standby node, or in this process when the broker shares no store.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[node]` as `NodeConfig`, `load_config` and its checks against the broker
  heartbeat interval.
- `src/lib.rs`: Re-exports.
- `src/main.rs`: `open_shen_bootstrap::main_with(ServiceKind::Node, ...)` over `load_config` and
  `run`, asking about new plugins first with feature `plugins`; the bootstrap hosts the hub here
  when `broker.hub.serve` is set.
- `src/metrics.rs`: The `open_shen_node_*` counters and gauges.
- `src/plugin.rs`: Feature `plugins`: `Presence`, the players last raised online, diffed after each
  message into `node.player_online` and `node.player_offline`.
- `src/service.rs`: `run` and `NodeError`: the placement (the region's bucket and lease, or a store
  of its own with the one-node-per-region check), the standby loop between lease terms, each term
  reading the store back and writing every change through before it answers, `node.started`, the
  select loop over every `node.*` subject (`player.nickname` and `player.online` too), liveness probes,
  kick and `DropHomeNotify` publishing, `node.sdk.back` when an sdk registers with none live, and
  the replies.
- `src/store/chooser.rs`: `choose`, the least-loaded live game server under its max, ties to the
  lowest id.
- `src/store/epoch.rs`: `LoginEpoch`, `HomeEpoch` and `EpochClock`, started and raised by the stored
  state.
- `src/store/homes.rs`: `HomeEntry`, `HomeClaim`; `NodeStore::home_claim` (a new epoch on every
  grant, the holder's own re-claim included), `home_release`, `home_locate`.
- `src/store/mod.rs`: `NodeStore`, `StoreConfig`, `Mode`, `StoreChange`, `DownReason`, re-announce
  and `online_count`; `testing` helpers for the other modules' tests.
- `src/store/kv.rs`: `NodeKv` and `Seed`: the store read back from `<region>_node` (`meta`,
  `server.<kind>.<id>`, `online.<uid>`, `home.<uid>`, `hold.<uid>`) or opened empty and recovering,
  each flush's changed keys written under the lease's tenure, and epochs kept above the bucket's
  base plus its revisions.
- `src/store/online.rs`: `PlayerEntry`, `PlayerState`, `LoginIntent`, the refusals and `MAX_HOLD`;
  login begin, commit, abort, player status, locate (a pending relogin as the entry it replaces),
  holds and pending expiry on `NodeStore`; each entry's nickname (`set_nickname`, from the
  holding game only, kept across a relogin) and `list_online` by a case-insensitive prefix.
- `src/store/registry.rs`: `ServerRegistry`, `ServerRecord`, `HeartbeatOutcome`,
  `RegisteredCommand`, `CommandMatch`, `CommandListing`; register, heartbeat, unregister,
  `mark_down`, `forgive_stall`, list, the merged command table (stock rows on request, trees as
  sent, a name games sent otherwise marked, a row with hash 0 from a tree-less peer compared whole,
  kept for one release) and `command_servers` (names only for a `Custom` route) on `NodeStore`;
  the records changed since the last flush, load and liveness left out.
- `src/store/tracked.rs`: `Tracked`, a map remembering the keys written since the last flush.
- `tests/jetstream.rs`: Ignored without `OPEN_SHEN_TEST_JETSTREAM_URL`: a standby node takes over
  from a real JetStream server within the failover budget.
