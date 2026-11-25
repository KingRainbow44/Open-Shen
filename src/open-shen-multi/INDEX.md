# Index of `open-shen-multi/`

The multi server: the region's mail, social, offline, calendar and match services in one binary,
picked by config, the player-keyed ones partitioned by uid over several processes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`.
- `proto/store.proto`: The stored payloads built so far: `MailboxBin`, `GlobalMailBin`,
  `CalendarBin`, `SocialBin`, `BriefBin` (with the published show avatar blobs), `ChatBin` and the
  duel snapshot `RoomBin` (`SeatBin`,
  `OpBin`, `SettleBin`), over common's `MailBin`, `MailBody`,
  `CalendarEntryBin`, `PlayerBrief`, `FriendBin`, `FriendAskBin` and `ChatMessageBin`; blueprint
  records store common's `BlueprintBin`.
- `src/activity/calendar.rs`: `CalendarKind` and the set check (a known kind, `begin < end`, a
  `GachaBanner` entry naming a banner row the pack has); set by kind and id, remove, each change
  bumping the revision.
- `src/activity/mod.rs`: `start`: serves `activity.global.get`, `activity.calendar.set` and
  `activity.calendar.remove` on partition 0.
- `src/activity/service.rs`: `ActivityService`: the stored operator calendar (`CalendarBin`),
  loaded on first use, write-through saves and the `R.game.activity.changed` notice.
  - [x] **In-game:** set an `Activity` calendar entry through admin for an activity whose type
    has a client code, open from now for a day; without relogging the activity shows in the
    events list, and once the entry is removed it is gone.
- `src/blobs.rs`: `BlobStore`, the typed client for dbgate's `R.dbgate.multi.*` (load, load all,
  save at `version + 1`, delete, the 1 MiB cap); `BlobKind`, `Versioned`, `StoreError`.
- `src/blueprint/index.rs`: `ShareCode` (ten ASCII digits, zero padded, the record key) and the
  256 KiB layout cap.
- `src/blueprint/mod.rs`: `start`: serves `blueprint.publish`, `blueprint.lookup`,
  `blueprint.delete` and `blueprint.update` on partition 0.
- `src/blueprint/service.rs`: `BlueprintService`: publish (a random free key, redrawn when taken,
  deleted again, best effort, when its save fails), lookup (`HOME_BLUEPRINT_NOT_EXIST`),
  owner-only delete and owner-only update of the copy flag (`deny_copy`) over
  `BlobKind::Blueprint`, no cache.
  - [ ] **In-game:** publish a home blueprint on account A and search its share code from
    account B; B sees A's layout in the preview.
- `src/config.rs`: `[multi]` (`MultiConfig`: services, partitions, serve, cache idle, in-flight
  cap), `[multi.mail]` (`MailConfig`), `[multi.social]` (`SocialConfig`: friend, ask and
  blacklist caps over the pack's, `BlacklistCap` with `"unlimited"`, chat history,
  `friend_caps_at_ask`), `[multi.match]` (`MatchConfig`: the official match timings) and
  `[multi.gcg]` (`GcgConfig`: shards, reconnect window, AI think time, heartbeat, linger,
  `OperationTimers`),
  `load_config` and its checks; `[broker] heartbeat_interval_ms` as `heartbeat_interval`,
  `[resources]` as `resources`.
- `src/gcg/create.rs`: `plan`: a `CreateGcgDuelReq` into a `DuelSetup` and seats (a lone player
  against the game row's enemy deck or the match's AI deck, game 0 as the default PvP game),
  `room_times` from the rule's init and disconnect timeouts, `setup_retcode`.
- `src/gcg/mod.rs`: `start`: loads `Area::Gcg` and the engine catalog, restores each partition's
  rooms, runs `gcg.shards` actors per partition and serves the `gcg.duel.*` subjects.
- `src/gcg/room.rs`: `Room` around an engine `Duel`: `DuelId`, `VerifyCode`, `Seat`, `Link`,
  init, operate (packs, then the operator's answer), ask (the first ask from a seated player
  starts the duel, as the 7.2 client leaves `START` while loading only through an asked
  snapshot; before any start, `START` allows each player seat still loading, as official), back,
  `rejoin` (a seat away since a restore), give up, disconnects, the AI seat (the engine's
  `default` AI tree after the think time), heartbeats, settles and the operation log; the side
  whose turn opens gets a bare `GCGSkillPreviewNotify` after its packs. An operation's die
  indices are client slots, turned into engine positions before `apply`.
  - [x] **In-game:** start a world NPC duel fresh (no relog); the first `GCGAskDuelRsp` shows
    `REDRAW`, the VS screen clears, the client sends `GCGAskDuelReq` 21866 and
    `GCGInitFinishReq` 28305, and the table shows both sides' characters and the opening hand
    with the redraw choice.
  - [ ] **In-game:** once a duel can start from the 7.2 client (834 mapped) and authored
    scripts exist, challenge a tavern NPC to a card duel; the table loads, the opening hand and
    dice appear, a played skill deals its damage, and the NPC takes its turns.
  - [ ] **In-game:** once a duel can start from the 7.2 client, mid-duel kill the client and log
    in again within two minutes; the duel resumes at the same state. Stay away past the client's
    countdown; the duel ends as a loss, and the countdown matches the rule's
    `disconnectTimeOut`.
- `src/gcg/service.rs`: `Shard`: rooms of one actor, duel id allocation (`DuelIds`, congruent to
  the partition), the process-wide seated uids, pushes on `R.game.{id}.push.gcg`, coalesced
  snapshot writes with a retry backoff, restore, settle appends (request id from the duel) with
  their `OfflineOpNotify` once the settles are stored in the snapshot (or its writes stopped or
  kept failing), the unqueued ones kept there, its delete once all are queued, linger and drop;
  its tests cover settles, push order, restarts, coalesced and retried snapshot writes.
  - [ ] **In-game:** once a duel can start from the 7.2 client, finish an NPC duel with a win;
    after returning to the tavern the win is recorded (challenge list, experience), and a second
    login shows it once.
- `src/gcg/snapshot.rs`: `room_bin`, `pending_bin` (a finished room's settles not yet queued),
  `restore` into `Restored` (stored settles before any replay, an undecodable one dropped
  alone; refused under another rules fingerprint, a logged operation the engine refuses fails
  it) and `failed_settles`.
  - [ ] **In-game:** once a duel can start from the 7.2 client, mid-duel restart multi; the client
    reconnects through `back` and the duel continues from the same state.
- `src/gcg/testing.rs`: Test-only `Region`, one partition on the in-process bus with a fake
  dbgate and node, time paused, for the service tests in `service.rs`.
- `src/gcg/wire.rs`: Engine packs, views and operations as base `GCGMessagePackNotify`,
  `GCGDuel` (its phase's allowed seats given by the room), `GCGGameBriefData` (each seat's
  characters and their faces only) and `GCGOperation`; an `OpTimer` stop carries only its
  controller, a `NoDamageSkillResult` names its reaction skill on no card, an `UpdateController`
  lists its allowed seats both as the 7.2 pair list and the map, and a `CostRevise` sends its
  skill and switch costs as pair lists (with `GCGDuel` carrying the viewer's).
  - [ ] **In-game:** start a world NPC duel and press Confirm on Switch Hand; after Switch Hand,
    the active-character choice appears and confirming it starts the duel.
  - [ ] **In-game:** start a world NPC duel; the VS screen before the table shows only the
    three character cards of each side, no action cards and no stray card art.
  - [ ] **In-game:** once a duel runs, deal elemental damage; the client shows the element
    the engine dealt (`GCGElement` read as the dice side order, physical and piercing as 0).
  - [ ] **In-game:** with Chiori in your deck, use Fluttering Hasode; the client shows the three
    offered dolls, and picking one (or the turn timer) summons it.
- `src/lib.rs`: `run` (no services refused, the count check, the `alive` guard, the pack's item
  and dungeon areas read into `Limits` on a blocking thread, the mail, social
  and offline services, the calendar, the blueprint index, the co-op directory and the match
  pools on partition 0, the duel rooms of each gcg partition, node presence with the `services` and `partitions` endpoints) and
  `MultiError`; the region's admin clock (`follow_clock`), which mail, social, the blueprint
  index, the match confirm deadlines and the duel rooms read wall time through.
  - [ ] **In-game:** with two 7.2 clients, type `time shift +1d` on stdin, then have both match
    Domain 5008; the confirm prompt counts down from its full time instead of closing at once.
  - [ ] **In-game:** start the region and a multi with `services = ["mail"]`, log in; node's
    `/metrics` reads `open_shen_node_servers{kind="multi",state="live"} 1`. Start a second multi
    with the same `[multi]` and another server id; it exits with "another multi already serves
    Mail partition Partition(0)" and the first stays live.
- `src/limits.rs`: `Limits`, the pack's banner row ids, the mail cap (`CONST_VALUE_MAIL_MAX_NUM` slot 0) and the friend,
  ask and blacklist caps (`CONST_VALUE_SOCIAL_CONFIG` slots 0 to 2) from the pack, each social
  cap `[multi.social]` sets left unread; `MissingConst`; `MatchSizes` (2 for a
  `DUNGEON_CHESS` match, else 4; the mp play caps, 4 without a row; `GeneralTeam`, the general
  match's min and max players and confirm time; `new_player`, a dungeon's
  `MatchNewRuleExcelConfigData` rule, official `rewriteMatchNewRuleConfig`); the real-pack test
  of the 7.2 caps, the match sizes, a boss domain's new player rule and the chat length.
  - [ ] **In-game:** open the friend list of an account with a few friends; the 7.2 client shows
    200 as its cap next to the count.
  - [ ] **In-game:** clients A (adventure rank below 55) and B (55 or above) each host co-op
    matching for the same weekly boss domain; client C (below 55) starts matching for it and is
    offered to B's team, not A's.
- `src/mail/bin.rs`: `Mailbox` and `Mail` to and from `MailboxBin` and `MailBin`, `GlobalMail` from
  `GlobalMailBin`.
- `src/mail/fake.rs`: Test-only fake dbgate (multi blobs, offline op append, player exists) that
  refuses callers outside dbgate's lists, with failing saves, refused or unanswered appends, and
  the `Fixture` around a `MailService`; the social tests use its dbgate too.
- `src/mail/global.rs`: `GlobalMail`, its window, creation filter, revoked tombstone and the
  copy a mailbox takes (expiring at the window's end), and `next_id` (above every stored id,
  never behind the clock).
- `src/mail/mailbox.rs`: The pure mailbox rules: `Mailbox`, `Mail`, `NewMail`, ids, the text
  limits, the item caps (20 for admin and global sends as official muip, 50 for game mails and a
  stored global reloaded), the
  mailbox cap, the byte budget and making room, expiry, global delivery with its cursor, updates,
  the claim states and `insert_from_op`.
- `src/mail/mod.rs`: `start`: serves the mail subjects of each served partition (global send and
  revoke on partition 0) and runs the global-changed follower, the retry task and the slot sweep.
- `src/mail/retry.rs`: The stuck-claim task: resends each `Claiming` claim's append under its
  stored request id, settles it and pushes `NewMailNotify` and the grant's `OfflineOpNotify`.
  - [ ] **In-game:** claim a mail's items, kill the game server before the next save, log in
    again; the items are in the bag once and the mail shows as claimed.
- `src/mail/service.rs`: `MailService`: the partition owner check, list, update, claim (append
  through dbgate, retries, put back on a refusal, partial answers), send (`PLAYER_NOT_EXIST` from
  dbgate's `player.exists`, so a player not yet saved gets the mail, and the mail limit retcodes,
  offline op duplicates), global send (refusing a copy no mailbox can hold) and tombstone revoke,
  write-through saves and `NewMailNotify` pushes.
  - [ ] **In-game:** send a mail with two items to an online player through admin; the mail icon
    badge appears without relogging, and claiming adds both items to the bag.
  - [ ] **In-game:** claim an unstarred mail's items, then reopen the mailbox; the mail shows as
    read and the unread badge drops; a starred mail stays unread.
  - [ ] **In-game:** send a global mail through admin; an existing account receives it at next
    login, and an account created afterwards does not.
  - [ ] **In-game:** create an account and log in, then before its first save send it a text mail
    through admin; the send succeeds and the mailbox lists it.
  - [ ] **In-game:** send a mail with 21 items through admin; it is refused with
    `MAIL_ITEM_NUM_EXCEED`. With 20 items it arrives and claiming adds all twenty.
- `src/main.rs`: The binary, `open_shen_bootstrap::main` over `load_config` and `run`.
- `src/matching/bin.rs`: `MatchKind`, `RemoveReason` and `MatchPlayer` from and to `multi.proto`,
  and `notifies`, each effect as one `MatchResultNotify` per player it concerns.
- `src/matching/mod.rs`: `start`: serves the `match.unit.*` subjects on partition 0 through one
  actor with a 1 s match pass.
- `src/matching/pool.rs`: `Pool`, one official match pool: host and guest placement (world level,
  room, blacklists, the 20-host sample, official 3.4's new player comparator), slots, finish,
  timeouts, confirm timeouts and rematches, member reports and syncs; team pools (general, formed
  from its minimum, and card game) with their confirm, dismissal and AI seat; `MatchEffect`,
  `RemoveReason`, `MatchError`.
- `src/matching/service.rs`: `MatchService`: the pools by kind (dungeon, with its new player rule,
  mp play, general sized by `MatchSizes`, and card game teams of two; a general id without a row
  refused; a pool left idle dropped after each pass), the `Match` duel a formed card game team gets before its push,
  unit checks (players, distinct non-zero uids), the game of each queued player, and
  `MatchResultNotify` pushes to it.
  - [ ] **In-game:** waits on 074's card game matching (`check_can_match`, `on_match_formed`)
    and the game's `StartMatch` executor, which refuses card game matches until then. Two
    clients start card game matching; both get the confirm prompt, both accept and both load
    into one duel table.
  - [ ] **In-game:** Two clients start the general match of an open minigame event; both get
    the confirm prompt, and after both accept the team forms.
  - [ ] **In-game:** Two clients start general match 103801 (a ley line challenge row); both get
    the confirm prompt with two players queued, and the team forms without a third or fourth.
  - [ ] **In-game:** Clients A, B, C each start co-op matching for the same domain; one becomes
    the host and the other two get the confirm prompt; after they accept, they load into the
    host's world, the host opens the domain team at the entrance, and all three enter together.
  - [ ] **In-game:** In the same setup, C declines; C's matching stops and the host keeps
    matching.
  - [ ] **In-game:** Clients A, B, C each start co-op matching for the same `DUNGEON_CHESS`
    domain; only one guest is offered to the host, and the third player waits for another match.
- `src/matching/unit.rs`: `MatchUnitId`, `MatchKind`, `MatchPlayer`, `Identity`, `Slot`,
  `GcgUnit`, `MatchUnit`, `NewPlayerRule` and `PoolRules`.
- `src/metrics.rs`: Metric names and recorders: requests, failures and in-flight per service and
  partition, slot loads and evictions, stale saves, the mail retry set, offline appends per
  service and partition, pushes and the calendar revision.
- `src/mp.rs`: `MpDirectory` (listings, `host_of`, the joinable sample of all but the viewer and
  its blacklist, expiry, `ListingVersion` and the removal tombstones that drop a versioned status
  older than the last one seen for its uid; an unversioned one from an older game is applied) and
  `start`, the
  `mp.status.*` actor on partition 0.
  - [ ] **In-game:** set world to "enter freely" on client A; client B opens the co-op list and
    sees A with the right level and name card; B joins and A's world shows two players.
  - [ ] **In-game:** B, alone and entering freely, blacklists A; A refreshes the co-op list and
    sees B, and A's join attempt shows the client's blacklist message without B receiving a
    request.
  - [ ] **In-game:** A, entering freely, changes the co-op setting and logs out through the
    Paimon menu at once; B refreshes the co-op list right away and again a minute later, and A is
    listed neither time.
- `src/offline.rs`: `append`: one offline op to dbgate under a request id, timeouts retried, the
  answer judged queued, refused or unsettled; `OfflineService` and `start`: `offline_op.add` (a
  drawn request id for 0, one dbgate try, retcodes for a full queue or a missing player, the
  detached `OfflineOpNotify` push).
  - [ ] **In-game:** with the player logged out, grant items through admin; at the next login they
    are in the bag exactly one time.
  - [ ] **In-game:** with content audit on and the player online, change the signature, then send
    a passing `AuditResult` for that text through admin; the new signature shows without
    relogging.
- `src/partition.rs`: The served partition list and the count check against node's server list.
- `src/proto.rs`: Includes the generated `open_shen.multi.rs`; lock and golden-byte tests.
- `src/push.rs`: `Pusher` and `Pushed`: one `R.node.player.locate`, then a publish to the game the
  player is online on; saving and pending players count as offline, a refused locate as a drop.
- `src/service.rs`: `MultiService` and its labels, the region-wide set, the `(service,
  partition)` assignments, the `alive` subjects and the guard that asks them; `Fail`,
  `serve_rpc` (a partition subject served under the in-flight cap), `serve_topic` (a
  queue-group topic that waits for a permit) and `serve_topic_in_order` (one message at a time,
  in delivery order).
- `src/slots.rs`: `Slots`, `Slot` and `SlotGuard`: per-key cache with one async lock per key,
  load on miss, `lock_pair` in key order, the idle sweep.
- `src/social/bin.rs`: `SocialRecord` and `Conversation` to and from `SocialBin` and `ChatBin`,
  `ChatMessage` to and from `ChatMessageBin`, `Half` to and from `PeerEditKind`.
- `src/social/brief.rs`: `MAX_BRIEF_UIDS`, `StoredBrief` (the brief and its show avatar blobs),
  `show_avatars` (official `PLAYER_NOT_EXIST`, then 7034 for hidden details, then `FAIL` for a row
  stored before the list), a brief's entry with
  the viewer's relation, uids grouped by owning partition.
- `src/social/chat.rs`: `ChatKey` (the pair, stored under the lower uid), `ChatSeq`,
  `ChatMessage`, `ChatBody`, `Conversation` (history trim, pages, read marks, unread counts) and
  common's `check_chat_text` again with its retcodes.
- `src/social/mod.rs`: `start`: serves the social subjects and topics of each served partition
  and runs the slot sweep.
- `src/social/record.rs`: `SocialRecord`, `SocialLimits`, the per-record `Half` of each pair
  operation and its checks (official 3.4's ask and block order), `apply_resent` for a resent
  half, `Applied`, `SocialError` and its 066 retcodes.
- `src/social/service.rs`: `SocialService`: the partition owner check, pair operations (the
  higher half locally or through `peer.apply` resent on a timeout, the lower record saved last),
  remark, unblock, briefs with `brief.peek`, the show avatar details (`brief.avatars`), chat
  send, pull and read (friends only) and recent with `chat.peek`, a brief older than the stored
  one dropped, write-through saves and `SocialPushNotify` pushes.
  - [x] **In-game:** with two clients on two game servers, A asks B to be friends; B sees the
    request at once, accepts, and both friend lists show each other online.
  - [ ] **In-game:** with A and B friends on different game servers, A sends B a private
    message; it appears in B's chat within a second, and after B logs out and A sends another,
    B sees it with an unread badge at next login.
  - [ ] **In-game:** with B offline, open B's profile from A's friend list; nickname,
    signature, name card and showcased characters match what B last had.
  - [ ] **In-game:** B blocks A; A's friend list no longer shows B and A's next request to B
    shows the client's in-target-blacklist message and never reaches B.
  - [ ] **In-game:** A asks B twice; the second ask shows the client's already-sent message and
    B sees one request.
  - [ ] **In-game:** with `partitions = 2` and two multi processes, A and B in different
    partitions become friends and chat; both lists and both histories match, and after
    restarting one multi both still do.
- `src/status.rs`: `follow_offline`, node's `player.status` read once per process as a fanout
  and its offline players (`Offline`: uid and the login epoch it ended) sent to the directory and
  the pools.
- `tests/run.rs`: `run` on the in-process broker against a stub node, over the resources
  crate's `pack-minimal`: a second multi on a served
  partition, another partition count, no services, the mail and social subjects of served
  partitions only.
