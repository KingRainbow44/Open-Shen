# Index of `login/`

Player login: the per-session driver from tunnel open to `PlayerLoginRsp`, the online directory,
node bookkeeping, kicks, ping and the client language.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `burst.rs`: `RANK_*` login burst ranks, 100 times the official player component index.
- `driver.rs`: `drive`, one task per login attempt: `PlayerLoginReq`, the node commit, the load,
  the world call; `LoginError` and its retcodes, the failure response and node abort or status.
  - [ ] **In-game:** log in on an existing account; the loading screen clears, the avatar spawns at
    the saved position, and the inventory and party match the last session.
- `enter.rs`: `enter_world` (restore, silent stage, burst, `PlayerLoginRsp` last) and `rebind`,
  both on the world task; `LoginInput`, `LoginInfo`, `LoginKind`, `ClientToken`.
  - [ ] **In-game:** log in on the same account from a second client; the first client shows the
    relogin prompt and the second spawns where the first stood.
- `language.rs`: `ClientLanguage`, `PlayerCreatedAt`, the `PlayerSetLanguageReq` handler.
- `load.rs`: `load`: the save-wait entry, else dbgate's `player.load` opened with `open_player`.
- `mod.rs`: `LoginService`, `LoginEpoch`, `PlayerLocator`, `OnlineEntry`, `on_session_open`,
  `on_frame`, `on_session_closed`, the reconnect hold timer, the game's own `plugin`.
- `node.rs`: Presence with node, the `player.kick` subscription, player status publishes,
  re-announce on a node restart, the save event consumer.
  - [ ] **In-game:** kick the player through the admin CLI; the client shows the kick prompt; log
    in again; progress from just before the kick is there.
- `ping.rs`: `PingReq` handler, `LastPing`, `ping_timed_out`.
  - [ ] **In-game:** stay logged in and idle for five minutes; the session stays open and the ping
    display keeps updating.
