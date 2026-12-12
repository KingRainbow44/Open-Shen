# Index of `open-shen-dbgate/`

The dbgate server: the region's only door to player, block and home rows, offline ops and their
dead-letter list, region bans, player deletes, wish history, multi's blobs and server plugins'
key-value rows, served as queue-group rpcs.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[dbgate]` (`DbgateConfig`, `[dbgate.database]`, the block save limit), `load_config` and its checks (`max_connections` above 0, `lanes` at most a set one;
  it also takes `[broker] heartbeat_interval_ms`, 0 refused, as `heartbeat_interval`, and
  `[broker] request_timeout_ms`, capped at `max_node_hold_ms`, as `node_hold_timeout`).
- `src/lib.rs`: `run` (node presence once every subject is served), `DbgateError` and the
  `load_config` re-export.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/ops/mod.rs`: One function per operation over a `Store`: uid lookup, loads, saves with blob
  verification, offline ops, find, the staged import (begin, block pages, commit), bans, deletes, wish history.
- `src/ops/paging.rs`: `BlockPage`, the block page cursor rule and `LoginPages`, the block pages
  each login took.
- `src/purge.rs`: `run_purge`, the hourly purge of deleted players past their grace.
- `src/service/convert.rs`: `InvalidRequest`, request validation and the proto to row conversions
  both ways, the uid lookup reply with a ban's end and reason, the multi blob key and record,
  the plugin key-value call (`PluginKvCall`) and entry.
- `src/service/lanes.rs`: `Lanes` (per-key worker queues, `reserve`, `drain`), `LaneKey` (player,
  home, account, multi blob `(kind, owner)`, plugin row, unkeyed), `Job`, `SupersedeTable`.
- `src/service/mod.rs`: `Shared`, `subscribe` and `Serving`: one listener per subject
  (`player.exists` for multi, the `player_uid` row official muip's `isUidExist` reads), the
  caller kind check, validation, lane submit, the supersede skip, each import step's node hold,
  replies, metrics and the shutdown drain; `plugin.kv` for the regional plugin hosts on lanes of
  its own, fanning each write out on `plugin.kv` from its row's lane.
- `tests/ops.rs`: The operations against an in-memory SQLite `Store`.
- `tests/service.rs`: `run` on the in-process broker: a uid existing before any save, undecodable
  requests, two instances on one
  SQLite file, node registration and supersede, import steps against a stub node.
