# Index of `open-shen-node/`

The region's node server: the server registry and command table, the online and home maps, login
arbitration, kick routing and the rebuild after a node restart. The state lives in the region's
JetStream bucket, split by uid partition between the region's nodes, or in this process when the
broker shares no store.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[node]` as `NodeConfig` (`partitions` as a `PartitionMap`, `buckets` at most
  one per partition), `load_config` and its checks against the broker heartbeat interval.
- `src/lib.rs`: Re-exports.
- `src/main.rs`: `open_shen_bootstrap::main_with(ServiceKind::Node, ...)` over `load_config` and
  `run`, asking about new plugins first with feature `plugins`; the bootstrap hosts the hub here
  when `broker.hub.serve` is set.
- `src/metrics.rs`: The `open_shen_node_*` counters and gauges.
- `src/plugin.rs`: Feature `plugins`: `Presence`, the players last raised online, diffed after each
  batch into `node.player_online` and `node.player_offline`; a lost partition's players forgotten
  unraised.
- `src/service.rs`: `run` and `NodeError`: the placement (the region's `Buckets` and leases over
  `[node] partitions`, or a store of its own with the one-node-per-region check and a warning),
  the layout check (refusing another partition or bucket count, or a live `lease.node.0`), each
  partition won read off the loop and then served on its relay subject, one opened empty
  recovering alone after asking games to re-announce it, lost ones forgotten. Uid requests are
  answered for owned partitions and relayed to the owner otherwise; locate, count, online and
  re-announce ask each other node once on its `gather` subject, naming partitions nobody served.
  Only partition 0's owner answers registrations, expires and probes servers and publishes the
  registry, the others applying its downs. `node.started`, the re-announce ask and `node.resync`
  name their partitions, takeovers within 200 ms sharing them. The select loop takes each ready
  message into a batch whose writes go out per state bucket before its held replies, changes and
  kicks (none for a partition past its lease's local deadline, no read handled before a loss);
  liveness probes, `DropHomeNotify`, `node.sdk.back` when an sdk registers with none live.
- `src/store/chooser.rs`: `choose`, the least-loaded live game server under its max, ties to the
  lowest id.
- `src/store/epoch.rs`: `LoginEpoch`, `HomeEpoch` and `EpochClock`, started and raised by the stored
  state.
- `src/store/homes.rs`: `HomeEntry`, `HomeClaim`; `NodeStore::home_claim` (a new epoch on every
  grant, the holder's own re-claim included), `home_release`, `home_locate`.
- `src/store/mod.rs`: `NodeStore`, `StoreConfig`, `Mode`, `StoreChange`, `DownReason`, re-announce,
  `online_count` and `forget_partition`; `testing` helpers for the other modules' tests.
- `src/store/kv.rs`: `NodeKv`, one owned partition's keys (`p<k>.meta`, `p<k>.online.<uid>`,
  `p<k>.home.<uid>`, `p<k>.hold.<uid>`, wall-clock deadlines), `LoadError` and `Unsaved`:
  `open_store` with the region's `server.<kind>.<id>` records (each given a full ttl),
  `check_layout`, a partition read into a `Loaded` from a `LoadPlan` (its own uids only, empty
  when it holds nothing) and put in the store by `Loaded::apply`, partition 0 also taking `meta`
  (incarnation, partition and bucket counts) and the registry. `changes` sorts each changed key
  under its partition; `write_owned` writes them oldest change first, all state buckets at once,
  one atomic batch per `BATCH_WRITES` with a fence check per partition, each partition alone (8 at
  once, within 2 s) after a fenced batch, all failed after any other error. Epochs stay above
  each partition's base plus its bucket's revisions.
- `src/store/online.rs`: `PlayerEntry`, `PlayerState`, `LoginIntent`, `Remote` (what another
  partition's owner said of a transfer target), the refusals and `MAX_HOLD`;
  login begin, commit, abort, player status, locate (a pending relogin as the entry it replaces),
  holds and pending expiry on `NodeStore`; each entry's nickname (`set_nickname`, from the
  holding game only, kept across a relogin) and `list_online` by a case-insensitive prefix.
- `src/store/registry.rs`: `ServerRegistry`, `ServerRecord`, `HeartbeatOutcome`,
  `RegisteredCommand`, `CommandMatch`, `CommandListing`; register, heartbeat, unregister,
  `mark_down`, `apply_down`, `take_registry` (the ups and downs a new partition 0 owner
  publishes), `forgive_stall`, list, the merged command table (stock rows on request, trees as
  sent, a name games sent otherwise marked, a row with hash 0 from a tree-less peer compared whole,
  kept for one release) and `command_servers` (names only for a `Custom` route) on `NodeStore`;
  the records changed since the last flush, load and liveness left out.
- `src/store/tracked.rs`: `Tracked`, a map remembering the keys written since the last flush,
  each with the number of its first change (`mark`, `last_change`, shared with the registry),
  `insert_stored` and `forget` leaving nothing to write.
- `tests/jetstream.rs`: Ignored without `OPEN_SHEN_TEST_JETSTREAM_URL`: a standby node takes over
  from a real JetStream server within the failover budget and asks for a resync; a dead node's
  share of 64 partitions moves to two others within it while their own partitions keep serving;
  logins per second over `OPEN_SHEN_TEST_NODES` nodes, `OPEN_SHEN_TEST_PARTITIONS` and
  `OPEN_SHEN_TEST_NODE_BUCKETS` on several threads, node optionally behind a delay proxy
  (`OPEN_SHEN_TEST_NODE_JETSTREAM_URL`).
