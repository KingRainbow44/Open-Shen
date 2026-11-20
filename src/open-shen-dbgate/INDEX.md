# Index of `open-shen-dbgate/`

The dbgate server: the region's only door to player, block and home rows, offline ops and their
dead-letter list, region bans, player deletes, wish history and multi's blobs, served as
queue-group rpcs.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/config.rs`: `[dbgate]` (`DbgateConfig`, `[dbgate.database]`, the block save and delete
  limits), `load_config` and its checks (it also takes `[broker] heartbeat_interval_ms`, 0
  refused, as `heartbeat_interval`, and `[broker] request_timeout_ms`, capped at
  `max_node_hold_ms`, as `node_hold_timeout`).
- `src/convert.rs`: `InvalidRequest`, request validation and the proto to row conversions both
  ways, the uid lookup reply with a ban's end and reason, the multi blob key and record.
- `src/lanes.rs`: `Lanes` (per-key worker queues, `reserve`, `drain`), `LaneKey` (player,
  home, account, multi blob `(kind, owner)`, unkeyed), `Job`, `SupersedeTable`.
- `src/lib.rs`: `run` (node presence once every subject is served), `DbgateError` and the
  `load_config` re-export.
  - [ ] **In-game:** start the region and log in; node's `/metrics` reads
    `open_shen_node_servers{kind="dbgate",state="live"} 1`. Stop dbgate; it reads 0.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/ops.rs`: One function per operation over a `Store`: uid lookup, loads, saves with blob
  verification, offline ops, find, import, bans, deletes, wish history.
  - [x] **In-game:** log in on a new account; the avatar spawns and the dbgate log shows the uid
    created once. Log out and in again; the same uid shows in the bottom-right corner.
  - [ ] **In-game:** with a world explored enough to touch several blocks (open three chests in
    different areas), log out, restart dbgate and game, log in; all three chests stay opened.
  - [ ] **In-game:** region-ban a uid through the admin CLI with a reason, log in with its
    account; the client shows the black-uid prompt with the ban's end date and reason. Unban it;
    login works.
  - [ ] **In-game:** delete a player through the admin CLI, try to log in (refused), reactivate it
    and log in; the avatar spawns where it stood.
  - [ ] **In-game:** with the player logged out, queue an offline op its handler rejects (an item
    id the 7.2 data lacks) through the admin CLI, log in; the login completes, the admin
    dead-letter list shows the op with its reason, and discarding it empties the list.
  - [ ] **In-game:** export a logged-out player, log in and open a chest in a new area, log out,
    import the export; logging in shows the chest closed again (its block was deleted).
- `src/paging.rs`: `BlockPage`, the block page cursor rule and `LoginPages`, the block pages
  each login took.
- `src/purge.rs`: `run_purge`, the hourly purge of deleted players past their grace.
- `src/service.rs`: `Shared`, `subscribe` and `Serving`: one listener per subject (`player.exists`
  for multi, the `player_uid` row official muip's `isUidExist` reads), the caller kind check, validation, lane submit, the supersede skip, the block delete's node hold, replies,
  metrics and the shutdown drain.
  - [ ] **In-game:** run two dbgate instances on Postgres, play for five minutes with saves going
    through both (log lines from each), log out and in; progress from the last minute is there.
  - [ ] **In-game:** while walking, kill one of two dbgate instances; keep playing for a minute,
    log out and in; the avatar spawns where it logged out.
- `tests/ops.rs`: The operations against an in-memory SQLite `Store`.
- `tests/service.rs`: `run` on the in-process broker: a uid existing before any save, undecodable
  requests, two instances on one
  SQLite file, node registration and supersede, block delete against a stub node.
