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
  bumping the revision; `pack_entries` from `Server/ActivitySchedule` rows and `merged`, an
  operator entry replacing the pack entry with its kind and id.
- `src/activity/mod.rs`: `start`: serves `activity.global.get`, `activity.calendar.set` and
  `activity.calendar.remove` on partition 0 from this multi's copy, which `activity.changed` (a
  fanout) drops on a newer revision.
- `src/activity/service.rs`: `ActivityService`: this multi's copy of the stored operator calendar
  (`CalendarBin`), loaded on first use and again after 60 s or a peer's newer revision, served
  merged over the pack entries, the pack's banner row ids read again when a set names one it
  doesn't know (an empty schedule keeps the old ids), write-through saves (a peer's save first
  reloads and edits again, up to three saves) and the `R.game.activity.changed` notice.
- `src/blueprint/index.rs`: `ShareCode` (ten ASCII digits, zero padded, the record key) and the
  256 KiB layout cap.
- `src/blueprint/mod.rs`: `start`: serves `blueprint.publish`, `blueprint.lookup`,
  `blueprint.delete` and `blueprint.update` on partition 0, on every multi.
- `src/blueprint/service.rs`: `BlueprintService`: publish (a random free key, redrawn when taken,
  deleted again, best effort, when its save fails), lookup (`HOME_BLUEPRINT_NOT_EXIST`),
  owner-only delete and owner-only update of the copy flag (`deny_copy`) over
  `BlobKind::Blueprint`, no cache.
- `src/config.rs`: `[multi]` (`MultiConfig`: services, partitions, serve, cache idle, in-flight
  cap), `[multi.mail]` (`MailConfig`, `strict_delete` off), `[multi.social]` (`SocialConfig`:
  friend, ask and blacklist caps over the pack's, `BlacklistCap` with `"unlimited"`, chat history,
  `friend_caps_at_ask`), `[multi.match]` (`MatchConfig`: the official match timings) and
  `[multi.gcg]` (`GcgConfig`: shards, reconnect window, AI think time, heartbeat, linger,
  `OperationTimers`),
  `load_config` and its checks; `[broker] heartbeat_interval_ms` as `heartbeat_interval`,
  `[resources]` as `resources`.
- `src/delivery/mod.rs`: Delivery module list: pushes to a player's game and offline ops.
- `src/delivery/offline.rs`: `append`: one offline op to dbgate under a request id, timeouts
  retried, the answer judged queued, refused or unsettled; `OfflineService` and `start` (the
  partition hooks): `offline_op.add` (a drawn request id for 0, one dbgate try, retcodes for a full queue or a missing
  player, the detached `OfflineOpNotify` push).
- `src/delivery/push.rs`: `Pusher` and `Pushed`: one `R.node.player.locate`, then a publish to the
  game the player is online on; saving and pending players count as offline, a refused locate as a
  drop.
- `src/gcg/create.rs`: `plan`: a `CreateGcgDuelReq` into a `DuelSetup` and seats (a lone player
  against a pick draft's `ai_seat`, else the match's AI deck, else the game row's enemy deck, game
  0 as the default PvP game; the AI seat of a `PVE` game carries its deck's `PveRule`, from
  `Server/Gcg/PveRule.json` or the default; any AI seat starts `ai_hp_bonus` above its cards' HP,
  and an Endless Swarm one carries its deck's reserve lineup and its stage's round count as the
  duel's last round;
  `duel_mode`, any game row's `DuelMode`, refusing a Heated Battle Mode with no rules and
  starting Automatic Artistry's `PVE_ABC` games as automatic duels;
  `first_hand` from the game's `initHand`; `match_ai_game`, the match row's `aiGameId` a lone
  player's `ai_match_id` plays),
  `playable_pick_groups` (the pick groups the engine runs), `room_times` from the rule's init and
  disconnect timeouts and its `Server/Gcg/RuleAi.json` think times, `setup_retcode`.
- `src/gcg/draft.rs`: `DraftRoom`, a pick team of two's draft over resources' `PickDraft` (the
  first player picks first; only a `MATCH` row): `open` (sends nothing; each seat asks for the
  detail), `call` (a seat's select, confirm, detail or give up, the select shown to the other
  seat; a rejoin delivers nothing), `seat_on` (a seat's call moves it to its server unless an
  older login's), `expire`, `stop` (the force stop to both), `disconnected` (an older login's
  offline ignored) and `is_abandoned` (both seats offline), and `duel_request`, the picks
  as both seats' fixed decks.
- `src/gcg/mod.rs`: `start`: loads `Area::Gcg`, the engine catalog and AI trees (each refused
  tree file logged, its decks on the default) once; each partition won restores its rooms, runs
  `gcg.shards` actors, registers its offline sink and serves the `gcg.duel.*` subjects
  (`gcg.duel.gm` the console's HP and dice change) and `gcg.pick.call`; a lost one frees its seats.
- `src/gcg/room.rs`: `Room` around an engine `Duel`: `DuelId`, `VerifyCode`, `Seat`, `Link`,
  init, operate (packs, then the operator's answer), ask (the first ask from a seated player
  starts the duel, pushed to every ready seat but the asker's, as the 7.2 client leaves `START`
  while loading only through an asked snapshot; before any start, `START` allows each player
  seat still loading, as official), back (a seat back before the start stays loading),
  `rejoin` (a seat away since a restore), give up, `gm` (the console's `GcgGmReq` as the engine's
  `Operation::Gm`, logged, pushed and answered with the operation retcodes), disconnects, the AI seat (its deck's AI tree
  after the think time drawn when the wait opens), heartbeats, settles and the operation log; the side
  whose turn opens gets the engine's skill preview as `GCGSkillPreviewNotify` after its packs
  (nothing when its active character cannot attack); as a round begins each seat's round
  challenge gets a `GCGChallengeUpdateNotify` on a sequence of its own. An operation's die
  indices are client slots, turned into engine positions before `apply`.
- `src/gcg/service.rs`: `Shard`: rooms of one actor, duel id allocation (`DuelIds`, congruent to
  the partition), the process-wide seated uids, pushes on `R.game.{id}.push.gcg`, coalesced
  snapshot writes with a retry backoff (a failed one resent unchanged first, a new row created at
  a clock-seeded version), restore, settle appends (request id from the duel) with
  their `OfflineOpNotify` once the settles are stored in the snapshot (or its writes stopped or
  kept failing), the unqueued ones kept there, its delete at the stored version once all are
  queued (one version on when a failed write landed after all), linger and drop;
  a lone pick player's create answered with `GcgPickStart` and no room, a pick team of two
  drafting under the duel id it takes over at the finish with both seats claimed in `seated`
  (runtime only; a give up, both seats offline or a refused duel frees it, the last with a force
  stop, both games pushed `pick_ended`); its tests cover settles, push order, restarts, coalesced
  and retried snapshot writes and two-seat drafts.
- `src/gcg/snapshot.rs`: `room_bin`, `pending_bin` (a finished room's settles not yet queued),
  `restore` into `Restored` (stored settles before any replay, an undecodable one dropped
  alone; refused under another rules fingerprint, a logged operation the engine refuses fails
  it) and `failed_settles`.
- `src/gcg/testing.rs`: Test-only `Region`, one partition on the in-process bus with a fake
  dbgate and node, time paused, for the service tests in `service.rs`; two playable pick groups,
  overlay drafts for match 108, timed match 110 and match 111 on a missing game, the region
  clock and node's offline notice.
- `src/gcg/think.rs`: `ThinkTimes` and `Wait`, the AI seat's delay per wait (official
  `getThinkTime`, a whole-second draw from the rule's range; a monster seat's flat
  `monsterThinkMs`), or `gcg.ai_think_ms` for a rule without a row.
- `src/gcg/wire.rs`: Engine packs, views and operations as base `GCGMessagePackNotify`,
  `GCGDuel` (its phase's allowed seats given by the room), `GCGGameBriefData` (each seat's
  characters and their faces only) and `GCGOperation`; an `OpTimer` stop carries only its
  controller, a `NoDamageSkillResult` names its reaction skill on no card, a `SkillResult` lists
  the skills that changed the hit as its `detail_list`, an `UpdateController`
  lists its allowed seats both as the 7.2 pair list and the map, and a `CostRevise` sends its
  skill and switch costs as pair lists (with `GCGDuel` carrying the viewer's); every shown card,
  new, updated, turned by a henshin or in the snapshot, lists its skills and its tags (client
  `GCGTagType` values, ascending); a skill preview as
  official `GCGSkillPreviewInfo::toClient` fills it, hand card previews in `play_card_list`;
  PvE intentions as `GCGMsgPVEIntentionInfo`, `GCGMsgPVEIntentionChange` (`RM`) and the snapshot's
  `intention_list`; a seat's challenges as the snapshot's `challenge_list`, a round challenge
  at the round (`challenge_progress`), any other at 0; a discover refresh, its count and a
  character order as the 7.2 `GCGMessage` cases the base schema names.
- `src/lease.rs`: `Mode` (static on the in-process and hub brokers, else shared leases over
  `<region>_multi_leases` and `<region>_multi_state`) and `Mode::follow` (wins every static
  partition and every replicated service's partition 0 at once, and starts the one `Runner`
  holding the other services' leases), `owner_name` (server id and incarnation), `Owned` (the held partitions, `check` before every blob
  write), `PartitionHooks` and `Follower` (serves a partition from `Won`, aborts and forgets it on
  `Lost`); tests of the split, the failover budget and a replicated service on every multi.
- `src/lib.rs`: `run` (the lease `Mode`, no services refused, the count check, the `alive` guard
  on static partitions, the pack's item, dungeon, gacha and activity areas read into `Limits` on
  a blocking thread, each service's partition hooks and lease follower: the mail, social and
  offline services, the duel rooms and the match pools per partition, the calendar, the
  blueprint index and the co-op directory on partition 0 of every multi, node presence with the `services` and
  `partitions` endpoints, the leases released by their own token after the subjects stop, a
  `serve` pin refused on leases) and `MultiError`; its tests include two multis on shared
  in-process leases answering the replicated services alike and splitting the match pools; the region's admin clock (`follow_clock`), which mail, social, the blueprint
  index, the match confirm deadlines and the duel rooms read wall time through.
- `src/limits.rs`: `Limits`, the pack's banner row ids and calendar entries, the mail cap (`CONST_VALUE_MAIL_MAX_NUM` slot 0) and the friend,
  ask and blacklist caps (`CONST_VALUE_SOCIAL_CONFIG` slots 0 to 2) from the pack, each social
  cap `[multi.social]` sets left unread; `MissingConst`; `MatchSizes` (2 for a
  `DUNGEON_CHESS` match, else 4; the mp play caps, 4 without a row; `GeneralTeam`, the general
  match's min and max players and confirm time; `new_player`, a dungeon's
  `MatchNewRuleExcelConfigData` rule, official `rewriteMatchNewRuleConfig`); the real-pack test
  of the 7.2 caps, the match sizes, a boss domain's new player rule and the chat length.
- `src/mail/bin.rs`: `Mailbox` and `Mail` to and from `MailboxBin` and `MailBin`, `GlobalMail` from
  `GlobalMailBin`.
- `src/mail/fake.rs`: Test-only fake dbgate (multi blobs, offline op append, player exists) that
  refuses callers outside dbgate's lists, with failing, unanswered or conflicting saves, refused or
  unanswered appends, and the `Fixture` around a `MailService`, and `online_on_game_four` (a fake
  node locating every uid on game 4); the social tests use its dbgate too.
- `src/mail/global.rs`: `GlobalMail`, its window, creation filter, revoked tombstone and the
  copy a mailbox takes (expiring at the window's end), and `next_id` (above every stored id,
  never behind the clock).
- `src/mail/mailbox.rs`: The pure mailbox rules: `Mailbox`, `Mail`, `NewMail`, ids, the text
  limits, the item caps (20 for admin and global sends as official muip, 50 for game mails and a
  stored global reloaded), the
  mailbox cap, the byte budget and making room, expiry, global delivery with its cursor, a
  revoked global's copies dropped (`drop_revoked`), updates
  (a delete keeps only a mail being claimed; `strictly_deletable` also keeps unclaimed and
  starred mails), the claim states and `insert_from_op`.
- `src/mail/mod.rs`: `start`: runs the global-changed follower (`on_global_changed`), the retry
  task and the slot sweep, and returns the hooks serving the mail subjects of each partition won
  (global send and revoke on partition 0).
- `src/mail/retry.rs`: The stuck-claim task: resends each `Claiming` claim's append under its
  stored request id, settles it and pushes `NewMailNotify` and the grant's `OfflineOpNotify`.
- `src/mail/service.rs`: `MailService`: the partition owner check, list, update, claim (append
  through dbgate, retries, put back on a refusal, partial answers), send (`PLAYER_NOT_EXIST` from
  dbgate's `player.exists`, so a player not yet saved gets the mail, and the mail limit retcodes,
  offline op duplicates), global send (refusing a copy no mailbox can hold) and tombstone revoke
  (every game told to refetch, as on a send, and again by each peer process once its globals cache
  forgets), write-through saves and `NewMailNotify` pushes (with the revoked copies an update or
  claim dropped).
- `src/main.rs`: The binary, `open_shen_bootstrap::main_with` over `load_config` and `run`,
  asking about new plugins first with feature `plugins`.
- `src/matching/bin.rs`: `MatchKind`, `RemoveReason` and `MatchPlayer` from and to `multi.proto`,
  and `notifies`, each effect as one `MatchResultNotify` per player it concerns.
- `src/matching/mod.rs`: `start`: serves the `match.unit.*` subjects of one partition, the pools
  of the match ids it holds, through one actor with a 1 s match pass.
- `src/matching/pool.rs`: `Pool`, one official match pool: host and guest placement (world level,
  room, blacklists, the 20-host sample, official 3.4's new player comparator), slots, finish,
  timeouts, confirm timeouts and rematches, member reports and syncs; team pools (general, formed
  from its minimum of units sharing a param, one drawn at the confirm, and card game) with their
  confirm, dismissal and AI seat; `MatchEffect`,
  `RemoveReason`, `MatchError`.
- `src/matching/service.rs`: `MatchService`: the pools by kind (dungeon, with its new player rule,
  mp play, general sized by `MatchSizes`, and card game teams of two; a general id without a row
  refused; a pool left idle dropped after each pass), the duel a formed card game team gets
  (`MATCH`, or `ARENA` when its seats name it) before its push, on its first member's game
  (`duel_request`; a lone player's names its
  match for the AI game; a pick game's team asks for its draft instead; a lone pick unit waits
  `gcg_pick_ai_ms` for the AI seat), unit checks (players,
  distinct non-zero uids), the game of each queued player, and `MatchResultNotify` pushes to it.
- `src/matching/unit.rs`: `MatchUnitId`, `MatchKind`, `MatchPlayer`, `Identity`, `Slot`,
  `GcgUnit`, `MatchUnit`, `NewPlayerRule` and `PoolRules`.
- `src/metrics.rs`: Metric names and recorders: requests, failures and in-flight per service and
  partition, slot loads and evictions, stale saves, the mail retry set, offline appends per
  service and partition, pushes and the calendar revision.
- `src/mp.rs`: `MpDirectory` (listings, `host_of`, the joinable sample of all but the viewer and
  its blacklist, expiry, `ListingVersion` and the removal tombstones that drop a versioned status
  older than the last one seen for its uid; an unversioned one from an older game is applied) and
  `start`, this multi's copy on partition 0: the `mp.status.*` topics as a fanout, list and get
  answered at once, or after 65 s (one game refresh) while node lists another multi running mp.
- `src/plugin.rs`: `Plugins`, a no-op without feature `plugins` or a loaded plugin: the
  `mail.send` check, `social.friend_requested` and `match.matched`.
- `src/proto.rs`: Includes the generated `open_shen.multi.rs`; lock and golden-byte tests.
- `src/service/mod.rs`: `MultiService` and its labels, the replicated set (activity, blueprint,
  mp), multi's `queue` group, the `(service,
  partition)` assignments, the `alive` subjects and the guard that asks them (static partitions
  only); a moved partition's `Fence` error is `Unavailable`; `Fail`,
  `serve_rpc` (a partition subject served under the in-flight cap), `serve_topic` (a
  queue-group topic that waits for a permit) and `serve_topic_in_order` (one message at a time,
  in delivery order, queued or fanned out).
- `src/service/partition.rs`: The served partition list and the count check against node's server
  list.
- `src/social/bin.rs`: `SocialRecord` and `Conversation` to and from `SocialBin` and `ChatBin`,
  `ChatMessage` to and from `ChatMessageBin`, `Half` to and from `PeerEditKind`.
- `src/social/brief.rs`: `MAX_BRIEF_UIDS`, `StoredBrief` (the brief and its show avatar blobs),
  `show_avatars` (official `PLAYER_NOT_EXIST`, then 7034 for hidden details, then `FAIL` for a row
  stored before the list), `merge` (an older publish dropped, one without show avatars or a home
  brief keeping the stored ones), a brief's entry with
  the viewer's relation, uids grouped by owning partition.
- `src/social/chat.rs`: `ChatKey` (the pair, stored under the lower uid), `ChatSeq`,
  `ChatMessage`, `ChatBody`, `Conversation` (history trim, pages, read marks, unread counts) and
  common's `check_chat_text` again with its retcodes.
- `src/social/mod.rs`: `start`: runs the slot sweep and returns the hooks serving the social
  subjects and topics of each partition won.
- `src/social/record.rs`: `SocialRecord`, `SocialLimits`, the per-record `Half` of each pair
  operation and its checks (official 3.4's ask and block order), `apply_resent` for a resent
  half, `Applied`, `SocialError` and its 066 retcodes.
- `src/social/service.rs`: `SocialService`: the partition owner check, pair operations (the
  higher half locally or through `peer.apply` resent on a timeout, the lower record saved last),
  remark, unblock, briefs with `brief.peek`, the show avatar details (`brief.avatars`), chat
  send, pull and read (friends only) and recent with `chat.peek`, a brief older than the stored
  one dropped, write-through saves and `SocialPushNotify` pushes.
- `src/status.rs`: `follow_offline`, node's `player.status` read once per process as a fanout
  and its offline players (`Offline`: uid and the login epoch it ended) sent to the `OfflineSinks`
  of the directory, the pools and the duel rooms served right now.
- `src/store/blobs.rs`: `BlobStore`, the typed client for dbgate's `R.dbgate.multi.*` (load, load
  all, save at `version + 1`, sent again up to three times without an answer, delete at the version it expects, the 1 MiB cap, each write refused
  as `Fence` unless its partition is held here; dbgate refuses a stalled former owner's write as
  `Stale`); `BlobKind`, `Versioned`, `StoreError`.
- `src/store/mod.rs`: Storage module list: the dbgate blob client and the per-key cache over it.
- `src/store/record.rs`: `Stored`, a record cached in slots, and `BlobStore`'s `load_record`,
  `save_record` (write-through, a stale or unanswered save evicts the slot) and `edit_record`
  (reloads and edits again when another writer stored it first, up to three saves).
- `src/store/slots.rs`: `Slots`, `Slot` and `SlotGuard`: per-key cache with one async lock per key,
  load on miss, `lock_pair` in key order, the idle sweep, `evict` for a partition that moved.
- `tests/run.rs`: `run` on the in-process broker against a stub node, over the resources
  crate's `pack-minimal`: a second multi on a served
  partition, another partition count, no services, the mail and social subjects of served
  partitions only; two multis on JetStream splitting the partitions and failing over, and sharing
  the co-op directory while splitting the match pools (ignored without
  `OPEN_SHEN_TEST_JETSTREAM_URL`).
