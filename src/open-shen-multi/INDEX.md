# Index of `open-shen-multi/`

The multi server: the region's mail, social, offline, calendar and match services in one binary,
picked by config, the player-keyed ones partitioned by uid over several processes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`.
- `proto/store.proto`: The stored payloads built so far: `GlobalMailBin` and `CalendarBin`, over
  common's `MailBody` and `CalendarEntryBin`; blueprint records store common's `BlueprintBin`.
- `src/blobs.rs`: `BlobStore`, the typed client for dbgate's `R.dbgate.multi.*` (load, load all,
  save at `version + 1`, delete, the 1 MiB cap); `BlobKind`, `Versioned`, `StoreError`.
- `src/config.rs`: `[multi]` (`MultiConfig`: services, partitions, serve, cache idle, in-flight
  cap), `load_config` and its checks; `[broker] heartbeat_interval_ms` as `heartbeat_interval`.
- `src/lib.rs`: `run` (no services refused, the count check, the `alive` guard, node presence
  with the `services` and `partitions` endpoints) and `MultiError`.
  - [ ] **In-game:** start the region and a multi with `services = ["mail"]`, log in; node's
    `/metrics` reads `open_shen_node_servers{kind="multi",state="live"} 1`. Start a second multi
    with the same `[multi]` and another server id; it exits with "another multi already serves
    Mail partition Partition(0)" and the first stays live.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/partition.rs`: The served partition list and the count check against node's server list.
- `src/proto.rs`: Includes the generated `open_shen.multi.rs`; lock and golden-byte tests.
- `src/push.rs`: `Pusher` and `Pushed`: one `R.node.player.locate`, then a publish to the game the
  player is online on; saving and pending players count as offline.
- `src/service.rs`: `MultiService` and its labels, the region-wide set, the `(service,
  partition)` assignments, the `alive` subjects and the guard that asks them.
- `src/slots.rs`: `Slots`, `Slot` and `SlotGuard`: per-key cache with one async lock per key,
  load on miss, `lock_pair` in key order, the idle sweep.
- `tests/run.rs`: `run` on the in-process broker against a stub node: a second multi on a served
  partition, another partition count, no services.
