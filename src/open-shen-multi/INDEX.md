# Index of `open-shen-multi/`

The multi server: the region's mail, social, offline, calendar and match services in one binary,
picked by config, the player-keyed ones partitioned by uid over several processes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`.
- `proto/store.proto`: The stored payloads built so far: `MailboxBin`, `GlobalMailBin` and
  `CalendarBin`, over common's `MailBin`, `MailBody` and `CalendarEntryBin`; blueprint records
  store common's `BlueprintBin`.
- `src/activity/calendar.rs`: `CalendarKind` and the set check (a known kind, `begin < end`);
  set by kind and id, remove, each change bumping the revision.
- `src/activity/mod.rs`: `start`: serves `activity.global.get`, `activity.calendar.set` and
  `activity.calendar.remove` on partition 0.
- `src/activity/service.rs`: `ActivityService`: the stored operator calendar (`CalendarBin`),
  loaded on first use, write-through saves and the `R.game.activity.changed` notice.
  - [ ] **In-game:** set an `Activity` calendar entry through admin for an activity whose type
    has a client code, open from now for a day; without relogging the activity shows in the
    events list, and once the entry is removed it is gone.
- `src/blobs.rs`: `BlobStore`, the typed client for dbgate's `R.dbgate.multi.*` (load, load all,
  save at `version + 1`, delete, the 1 MiB cap); `BlobKind`, `Versioned`, `StoreError`.
- `src/config.rs`: `[multi]` (`MultiConfig`: services, partitions, serve, cache idle, in-flight
  cap) and `[multi.mail]` (`MailConfig`), `load_config` and its checks; `[broker]
  heartbeat_interval_ms` as `heartbeat_interval`.
- `src/lib.rs`: `run` (no services refused, the count check, the `alive` guard, the mail and
  offline services, the calendar on partition 0, node presence with the `services` and
  `partitions` endpoints) and `MultiError`.
  - [ ] **In-game:** start the region and a multi with `services = ["mail"]`, log in; node's
    `/metrics` reads `open_shen_node_servers{kind="multi",state="live"} 1`. Start a second multi
    with the same `[multi]` and another server id; it exits with "another multi already serves
    Mail partition Partition(0)" and the first stays live.
- `src/mail/bin.rs`: `Mailbox` and `Mail` to and from `MailboxBin` and `MailBin`, `GlobalMail` from
  `GlobalMailBin`.
- `src/mail/fake.rs`: Test-only fake dbgate (multi blobs, offline op append, player find) that
  refuses callers outside dbgate's lists, with failing saves, refused or unanswered appends, and
  the `Fixture` around a `MailService`.
- `src/mail/global.rs`: `GlobalMail`, its window, creation filter, revoked tombstone and the
  copy a mailbox takes (expiring at the window's end), and `next_id` (above every stored id,
  never behind the clock).
- `src/mail/mailbox.rs`: The pure mailbox rules: `Mailbox`, `Mail`, `NewMail`, ids, the text
  limits, the cap, the byte budget and making room, expiry, global delivery with its cursor,
  updates, the claim states and `insert_from_op`.
- `src/mail/mod.rs`: `start`: serves the mail subjects of each served partition (global send and
  revoke on partition 0) and runs the global-changed follower, the retry task and the slot sweep.
- `src/mail/retry.rs`: The stuck-claim task: resends each `Claiming` claim's append under its
  stored request id, settles it and pushes `NewMailNotify` and the grant's `OfflineOpNotify`.
  - [ ] **In-game:** claim a mail's items, kill the game server before the next save, log in
    again; the items are in the bag once and the mail shows as claimed.
- `src/mail/service.rs`: `MailService`: the partition owner check, list, update, claim (append
  through dbgate, retries, put back on a refusal, partial answers), send (`PLAYER_NOT_EXIST` and
  the mail limit retcodes, offline op duplicates), global send (refusing a copy no mailbox can
  hold) and tombstone revoke, write-through saves and `NewMailNotify` pushes.
  - [ ] **In-game:** send a mail with two items to an online player through admin; the mail icon
    badge appears without relogging, and claiming adds both items to the bag.
  - [ ] **In-game:** claim an unstarred mail's items, then reopen the mailbox; the mail shows as
    read and the unread badge drops; a starred mail stays unread.
  - [ ] **In-game:** send a global mail through admin; an existing account receives it at next
    login, and an account created afterwards does not.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/offline.rs`: `append`: one offline op to dbgate under a request id, timeouts retried, the
  answer judged queued, refused or unsettled; `OfflineService` and `start`: `offline_op.add` (a
  drawn request id for 0, one dbgate try, retcodes for a full queue or a missing player, the
  detached `OfflineOpNotify` push).
  - [ ] **In-game:** with the player logged out, grant items through admin; at the next login
    they are in the bag, once.
  - [ ] **In-game:** with content audit on and the player online, change the signature, then send
    a passing `AuditResult` for that text through admin; the new signature shows without
    relogging.
- `src/partition.rs`: The served partition list and the count check against node's server list.
- `src/proto.rs`: Includes the generated `open_shen.multi.rs`; lock and golden-byte tests.
- `src/push.rs`: `Pusher` and `Pushed`: one `R.node.player.locate`, then a publish to the game the
  player is online on; saving and pending players count as offline.
- `src/service.rs`: `MultiService` and its labels, the region-wide set, the `(service,
  partition)` assignments, the `alive` subjects and the guard that asks them; `Fail` and
  `serve_rpc`, a partition subject served under the in-flight cap.
- `src/slots.rs`: `Slots`, `Slot` and `SlotGuard`: per-key cache with one async lock per key,
  load on miss, `lock_pair` in key order, the idle sweep.
- `tests/run.rs`: `run` on the in-process broker against a stub node: a second multi on a served
  partition, another partition count, no services, the mail subjects of served partitions only.
