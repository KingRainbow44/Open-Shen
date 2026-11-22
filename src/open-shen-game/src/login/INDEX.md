# Index of `login/`

Player login: the per-session driver from tunnel open to `PlayerLoginRsp`, the online directory,
node bookkeeping, kicks, ping and the client language.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `account.rs`: sdk's `account.get` ban and delete check at login (a ban refused `BLACK_UID`, a
  delete `ACCOUNT_VEIRFY_ERROR`, an unreached sdk logs in unchecked) that also reads the
  account's permission set; `kick_account`, the `AccountChangedNotify` ban and delete kicks and
  the permissions refresh.
  - [ ] **In-game:** ban the account through the admin CLI while in the world; the client is
    disconnected, and the next attempt passes the account login but stops at the gate's
    black-uid prompt with the ban's end date and reason.
  - [ ] **In-game:** ban the account through the admin CLI while its client shows the loading
    screen after pressing enter; the client is disconnected and never enters the world.
- `born.rs`: `AwaitingBornData` and the `SetPlayerBornDataReq` handler: 054's checks, the
  deferred born nickname audit, `set_born_data`, then the burst and the scene entry before the
  response, then the offline ops the born screen held; `AutoBorn` (`[game.debug] auto_born`) and
  `auto_born`, the same born as Aether named `AUTO_BORN_NICKNAME` inside the login, no audit.
  - [x] **In-game:** with `[game.debug] auto_born = true`, log in on a new account; no character
    choice screen appears, the client goes from the login door straight into the world as Aether
    named Traveler, and the party shows him with his starting sword.
  - [x] **In-game:** log in on a new account; the character choice screen appears; pick a
    traveler and a name; the intro plays to its end and the avatar spawns in the world with that
    name, without a reconnect and without the intro being cut short.
  - [ ] **In-game:** on the born screen enter a name with a control character; the client shows
    the name as refused and the screen stays open; a valid name then goes through.
  - [ ] **In-game:** close the client on the born screen, log in again; the born screen shows
    again and finishing it enters the world.
  - [ ] **In-game:** log in on a new account and stay on the character choice screen; grant 100
    Mora through the admin CLI (a push); pick a traveler and a name; the intro plays to its end,
    the avatar spawns, and the Mora counter shows 100 with no client error or reconnect.
- `burst.rs`: `RANK_*` login burst ranks, 100 times the official player component index.
- `driver.rs`: `drive`, one task per login attempt: `PlayerLoginReq`, sdk account check, node
  commit, load, offline op list from the saved cursor, a fresh world for a load from dbgate,
  world call (a transfer login enters the world `coop::admit` picks); `LoginError`, its retcodes,
  failure response, node abort or status.
  - [x] **In-game:** log in on an existing account; the loading screen clears, the avatar spawns at
    the saved position, and the inventory and party match the last session.
  - [ ] **In-game:** pick an apple, log out from the menu and log back in within 30 seconds; the
    avatar spawns, the apple is still gone, the nearby gadgets appear once with no duplicates,
    and the server log shows the old world stopping before the load.
- `enter.rs`: `enter_world` (the loaded blocks into the block store, restore, silent stage with the listed offline ops, attach and an
  offline op catch-up list, then the born notify for a player without an avatar (or with
  `AutoBorn` the born itself), else the burst
  and 041's `begin_login_enter`, `PlayerLoginRsp` last with the saved total tick time) and
  `rebind` (a guest's relogin enters through `coop::rejoin`), both on the world task; `burst_and_enter` (a transfer's `JoinPlayerFailNotify` or `JoinHomeWorldFailNotify`, then
  041's login entry or `begin_arrival`), `refuse_entry`; `LoginInput`, `TransferEntry`,
  `TransferEnter`, `EnterCall`, `LoginInfo`, `LoginKind` (`Transfer` too), `ClientToken`; both
  insert the session's `ProtocolVersion` from `TunnelSessionOpen.protocol_version`;
  `PlayerLoginRsp` carries `is_transfer` and the target for a transfer.
  - [x] **In-game:** after the born screen, walk some distance, log out, wait for the save, log
    in again; the loading screen clears and the avatar stands where it logged out.
  - [x] **In-game:** log in on the same account from a second client; the first client shows the
    relogin prompt and the second spawns where the first stood.
- `hotfix.rs`: `with_versions`, `PlayerLoginRsp`'s version and resource fields from the session's
  `[[dispatch.hotfix]]` entry, on a successful login only.
  - [x] **In-game:** with a `[[dispatch.hotfix]]` entry for the 7.2 client's version (its
    `client_data_version` and `res_version_config` taken from what dispatch serves) and debug
    logging, log in; the gate logs `version V72 detected by Ticket`, the game logs the client
    version with `has a hotfix entry: true`, and the login enters the world and the avatar
    spawns.
- `language.rs`: `ClientLanguage`, `PlayerCreatedAt`, the `PlayerSetLanguageReq` handler.
- `load.rs`: `load`, `LoadedBlock`: the save-wait entry and its blocks (over dbgate's block pages
  only when it holds just the unacknowledged ones, the player from dbgate when it holds none),
  else dbgate's `player.load` and every block page, opened with `open_player` and `open_block`; a
  new player keeps only the versions of rows left without a player row, marked dirty to overwrite.
- `mod.rs`: `LoginService` (with the `[[dispatch.hotfix]]` entries and `set_permissions`, which
  also reaches logins still entering), `LoginEpoch`,
  `PlayerLocator` (`set_permissions`), `OnlineEntry` (with the account's permissions),
  `on_session_open` (picks the session's hotfix entry by the
  ticket's client version, takes a transfer target), `PendingTransfer` with `begin_transfer`
  (closes `TransferFailed` past `transfer_timeout_ms`) and `take_transfer`, `on_frame`, `on_session_closed`, the reconnect hold timer (none
  armed once stopping), the game's own `plugin`.
- `node.rs`: Presence with node, the `player.kick`, `push.offline_op` and `account.changed`
  subscriptions, player status publishes, `went_offline` (the pending transfer's `SessionTransfer` once the
  player is offline), re-announce on a node restart (every home claim held here as an
  `AnnouncedHomeBody`, `conflicting_homes` handed to co-op), the save event consumer (a
  `Written` ack carrying `TrimOfflineOps` trims the queue, home events go to co-op).
  - [ ] **In-game:** kick the player through the admin CLI; the client shows the kick prompt; log
    in again; progress from just before the kick is there.
- `ping.rs`: `PingReq` handler, `LastPing`, `ping_timed_out`, the `PingChecks` resource, the
  total tick time tracked on every ping (player-core's saved `TickPivot`, which keeps the highest
  total the login sends back) and checked only with `ping_checks` on, and the timescale check on
  the gate's `sent_ms` (`PingClock`, `TIMESCALE_LIMIT`), both counted in
  `open_shen_game_ping_check_failures_total`.
  - [x] **In-game:** stay logged in and idle for five minutes; the session stays open and the ping
    display keeps updating.
  - [ ] **In-game:** with `[game.login_save] ping_checks = true`, walk, glide and idle for five
    minutes; the session stays open and the log shows no `total_tick_time` failure.
  - [ ] **In-game:** with `[game.login_save] ping_checks = true`, walk, glide, fight and idle for
    five minutes; the log shows no `failed the timescale check` line.
  - [ ] **In-game:** with `[game.login_save] ping_checks = true`, play a minute, log out, wait for
    the save, close and restart the client, log in and play a minute; the log shows no
    `total_tick_time` or timescale failure after the second login.
  - [ ] **In-game:** with `[game.login_save] ping_checks = true`, play a minute, kill the client,
    restart it and log in before the hold ends, play a minute; the log shows no `total_tick_time`
    failure after the second login.
  - [ ] **In-game:** with `ping_checks` left off, play a minute and log out; set
    `[game.login_save] ping_checks = true`, restart the game server, log in and play a minute; the
    log shows no `total_tick_time` failure.
