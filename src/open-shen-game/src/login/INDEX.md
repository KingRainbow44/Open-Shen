# Index of `login/`

Player login: the per-session driver from tunnel open to `PlayerLoginRsp`, the online directory,
node bookkeeping, kicks, ping and the client language.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `account.rs`: sdk's `account.get` ban and delete check at login (a ban refused `BLACK_UID`, a
  delete `ACCOUNT_VEIRFY_ERROR`, an unreached sdk logs in unchecked) that also reads the
  account's permission set; `kick_account`, the `AccountChangedNotify` ban and delete kicks and
  the permissions refresh (copied into each player's world `Grants` too), each dropped for a
  login or player that already read a newer `updated_at_ms`; `run_rechecks` and `recheck`, the
  online accounts read back through `account.get_many` in batches after a cut link (one run at a
  time, a trigger during one queues another, a failed batch retried with a jittered backoff),
  each newer row applied as its notify, an account sdk left out kicked; `SdkSequences`, the gap
  check on each sdk's numbered account changes.
- `born.rs`: `AwaitingBornData` and the `SetPlayerBornDataReq` handler: 054's checks, the
  deferred born nickname audit, `set_born_data`, then the burst and the scene entry before the
  response, then the offline ops the born screen held; `AutoBorn` (`[game.debug] auto_born`) and
  `auto_born`, the same born as Aether named `AUTO_BORN_NICKNAME` inside the login, no audit.
- `burst.rs`: `RANK_*` login burst ranks, 100 times the official player component index.
- `driver.rs`: `drive`, one task per login attempt: `PlayerLoginReq`, sdk account check, node
  commit, load, offline op list from the saved cursor, a fresh world for a load from dbgate,
  world call (a transfer login enters the world `coop::admit` picks); `LoginError`, its retcodes,
  failure response, node abort or status.
- `enter.rs`: `enter_world` (the loaded blocks into the block store, restore, silent stage with the listed offline ops, attach and an
  offline op catch-up list, then the born notify for a player without an avatar (or with
  `AutoBorn` the born itself), else the burst
  and 041's `begin_login_enter`, `PlayerLoginRsp` last with the saved total tick time) and
  `rebind` (a guest's relogin enters through `coop::rejoin`), both on the world task; `burst_and_enter` (a transfer's `JoinPlayerFailNotify` or `JoinHomeWorldFailNotify`, then
  041's login entry or `begin_arrival`), `refuse_entry`; `LoginInput`, `TransferEntry`,
  `TransferEnter`, `EnterCall`, `LoginInfo`, `LoginKind` (`Transfer` too), `ClientToken`,
  `Grants` (the locator's permissions, written at attach); both
  insert the session's `ProtocolVersion` from `TunnelSessionOpen.protocol_version`;
  `PlayerLoginRsp` carries `is_transfer` and the target for a transfer.
- `hotfix.rs`: `with_versions`, `PlayerLoginRsp`'s version and resource fields from the session's
  `[[dispatch.hotfix]]` entry, on a successful login only.
- `language.rs`: `ClientLanguage`, `PlayerCreatedAt`, the `PlayerSetLanguageReq` handler,
  `text_map` (a `LanguageType` to its pack `Lang`).
- `load.rs`: `load`, `LoadedBlock`: the save-wait entry and its blocks (over dbgate's block pages
  only when it holds just the unacknowledged ones, the player from dbgate when it holds none),
  else dbgate's `player.load` and every block page, opened with `open_player` and `open_block`; a
  new player keeps only the versions of rows left without a player row, marked dirty to overwrite.
- `mod.rs`: `LoginService` (with the `[[dispatch.hotfix]]` entries, `set_permissions`, which
  also reaches logins still entering, and `accounts`, each one's oldest stamp held), `LoginEpoch`,
  `PlayerLocator` (indexed by account: `uids_of`, `oldest_stamps`, `set_permissions`),
  `OnlineEntry` (with the account's permissions and the `operator` key from the session's combo),
  `on_session_open` (picks the session's hotfix entry by the
  ticket's client version, takes a transfer target), `PendingTransfer` with `begin_transfer`
  (closes `TransferFailed` past `transfer_timeout_ms`) and `take_transfer`, `on_frame`, `on_session_closed`, the reconnect hold timer (none
  armed once stopping), the game's own `plugin` (calls GM talk's `register`: `GmTalkReq`, the `quests` event's tick
  system and its Login hook).
- `nickname.rs`: Each player's nickname to node's `player.nickname` at login and on every rename
  (registered by the seam), and `nicknames`, a world's players for a re-announce.
- `node.rs`: Presence with node, the `player.kick`, `push.offline_op` and `account.changed`
  subscriptions, a resend on `node.resync` for the uids it names, an account recheck on
  `node.sdk.back`, a broker reconnect or a lost account change, player status publishes,
  `went_offline` (the pending transfer's `SessionTransfer` once the player is offline),
  re-announce on a node restart or node's ask for some partitions (every home claim held here as
  an `AnnouncedHomeBody`, `conflicting_homes` handed to co-op, the partitions node left
  unanswered sent again after 1 s, doubling up to 30 s, then each world's nicknames in its own
  `NicknameChangedNotify`), the save event consumer (a `Written` ack carrying `TrimOfflineOps`
  trims the queue, home events go to co-op).
- `ping.rs`: `PingReq` handler, `ping_timed_out` (on the `LastPing` login and dispatch stamps), the `PingChecks` resource, the
  total tick time tracked on every ping (player-core's saved `TickPivot`, which keeps the highest
  total the login sends back) and checked only with `ping_checks` on, and the timescale check on
  the gate's `sent_ms` (`PingClock`, `TIMESCALE_LIMIT`), both counted in
  `open_shen_game_ping_check_failures_total`.
- `resend.rs`: `SentToNode`, the status, abort and home release notifies of the last 60 s;
  `Uids`, every uid or those in some partitions; `resend`, which sends again those of the uids
  `node.resync` names (each player's newest status only).
- `segment_crc.rs`: Official 3.4's segment CRC check: `SegmentTree` (official tree file parse,
  refusing a tree that is not full, whose children do not halve their parent or that repeats a
  segment), `SegmentTrees` (`load`, one `<module>.json` per module, refusing a folder with none),
  `start` (every root in `CheckSegmentCRCNotify` at login), the `CheckSegmentCRCReq` handler (21
  requests per login, each mismatch logged and asked again by halves until the notify passes 99
  segments).
