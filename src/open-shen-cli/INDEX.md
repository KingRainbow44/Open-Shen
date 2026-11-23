# Index of `open-shen-cli/`

The operator CLI over a region's admin gRPC API, one request per run, for Compose deployments
and shells on the host.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/args.rs`: The clap tree (`account`, `player`, `server`, `mail global`, `activity
  calendar` with its `disable-banner` and `enable-banner` shorthands, `offline-op dead`, `proto`, `maintenance`, `audit`, `run`), the `OPEN_SHEN_ADMIN_*`
  fallbacks, `ID:COUNT` items, RFC 3339 times, `KIND:P,...` calendar conditions,
  `<Message>.<field>=<number>` remaps, the plain `http://` loopback-only rule and the `run` words
  quoted for the game's line grammar.
- `src/main.rs`: Connect (TLS with the system roots plus `--ca`), the bearer token, one call per
  command, the password read from stdin, export files written and read as `PlayerExport`, a
  banner payload file, exit codes.
  - [ ] **In-game:** `printf '%s\n' "$PW" | open-shen-cli account create tester`; log in with
    tester and that password from the 7.2 client; the account reaches the world.
  - [ ] **In-game:** with the player in the world, `open-shen-cli player give <uid> 202 1000`;
    the CLI prints the game's line and Mora rises by 1000 in the open bag.
  - [ ] **In-game:** with the player logged out, `open-shen-cli player give <uid> 202 1000`
    prints "queued for next login"; after logging in, Mora is 1000 higher.
  - [ ] **In-game:** on an account at the end of main quest 353, `open-shen-cli player quest
    <uid> accept 35501`, then `player quest <uid> finish <its running step>`, then let a team
    member fall and run `player heal <uid>`; each prints the console's line (`accepted quest`,
    `finished quest`, `healed <n> avatars`) and the quest log and HP bars change as they do for
    the console's `quest` and `heal`.
  - [ ] **In-game:** pick a quest whose main quest 058's startability gate blocks. With a
    token holding `command.quest` and `command.quest.others` but not `command.quest.force`,
    `open-shen-cli player quest <uid> accept <id> --force` answers permission denied naming
    `command.quest.force`; with `command.quest.force` added it prints `accepted quest <id>` and
    the quest shows in the log.
  - [ ] **In-game:** `open-shen-cli player kick <uid>` while the player is in the world; the
    client shows the disconnect prompt.
  - [ ] **In-game:** `open-shen-cli server announce 60 "Maintenance soon"`; every logged-in
    client shows the banner.
  - [ ] **In-game:** `open-shen-cli player mail <uid> Hi Welcome --item 202:1000`; the mail
    shows in the in-game mailbox and claiming it adds 1000 Mora.
  - [ ] **In-game:** `open-shen-cli account permissions <id> command.*` while the player is
    online; a chat command to the Server contact now runs.
  - [ ] **In-game:** with a token that holds only `admin.account.permissions` and
    `command.give`, `account permissions <id> command.*` answers permission denied naming
    `command.*`, and a chat command other than give still does not run.
  - [ ] **In-game:** `open-shen-cli run --uid <uid> -- give 202 10` with the player online; the
    CLI prints the game's line and Mora rises by 10.
  - [ ] **In-game:** `open-shen-cli run --uid <uid> -- give "Mystic Enhancement Ore" 10` with
    the player online; the quoted name reaches the game as one word and 10 ores arrive.
  - [ ] **In-game:** export a logged-out player with `open-shen-cli player export <uid> save.bin`,
    log in and walk far away, log out, `player import <uid> save.bin --expected-version <v>`
    with the current version; log in; the avatar stands where it stood at export.
  - [ ] **In-game:** export a logged-out player, log in and play until the region database holds
    more `block` rows for the uid than the export has blocks, log out, import the export; the
    row count matches the export again, and the next login reaches the world in the exported
    state.
  - [ ] **In-game:** `open-shen-cli account ban <id> --reason test` while the player is in the
    world; the client shows the disconnect prompt, and logging in again passes the account login
    but stops at the black-uid prompt with the ban's end date and reason. `account unban <id>`;
    login works again.
  - [ ] **In-game:** `open-shen-cli player ban <uid> --reason test` while the player is in the
    world; the client is kicked, and logging in again stops at the black-uid prompt after the
    account login, which shows the ban's end date and reason.
  - [ ] **In-game:** after `open-shen-cli player ban <uid>`, `player unban <uid>`; logging in
    again passes the black-uid check and reaches the world.
  - [ ] **In-game:** `open-shen-cli player delete <uid>`; after the account login, the login is
    refused as an unknown player; `player reactivate <uid>` inside the grace; the same login
    reaches the world with its save.
  - [ ] **In-game:** `open-shen-cli account delete <id>`; the login is refused as an unknown
    account; `account reactivate <id>` inside the grace; the same login reaches the world with its
    save.
  - [ ] **In-game:** `open-shen-cli account permissions-replace command.give command.*` while an
    account holding exactly `command.give` is online; a chat command other than give now runs.
  - [ ] **In-game:** `open-shen-cli maintenance set <region> --begin <now> --end <in an hour>
    --message test`; a new login shows the maintenance dialog with the message;
    `maintenance clear <region>`; login works again; `audit list` shows both operations with the
    token's name.
  - [ ] **In-game:** change the nickname in the client while `[game.audit] url` points at a stub
    service, then `open-shen-cli player audit-result <uid> nickname <name> pass`; the profile
    shows the new name (online at once, or after the next login when logged out).
  - [ ] **In-game:** `open-shen-cli player charge-back <uid> 201 100` with the player online;
    Primogems drop by 100 (to 0 and into debt when fewer were held).
  - [ ] **In-game:** `open-shen-cli activity calendar set activity <schedule_id> <activity_id>
    <now> <in a week>` while a player is in the world; the event appears in the events menu
    without a restart, and `activity calendar remove activity <schedule_id>` closes it. With
    `--cond` naming a player level above the player's, it stays closed.
  - [ ] **In-game:** `open-shen-cli activity calendar set banner <schedule_id> <banner_id> <now>
    <in a week>`; the wish menu shows the banner without a restart.
  - [ ] **In-game:** `open-shen-cli activity calendar disable-banner 893 22` with a player in the
    world; the wish menu no longer shows Wanderlust Invocation, without a restart.
    `open-shen-cli activity calendar enable-banner 893 22`; it is back.
  - [ ] **In-game:** `open-shen-cli mail global send Patch Sorry --item 201:300 --end <in a week>`
    while a player is in the world; the mail shows in the mailbox; an account created after the
    send never gets it; `mail global revoke <id>` removes it from mailboxes that had not read it.
  - [ ] **In-game:** make an offline op fail to apply, then `open-shen-cli offline-op dead list`,
    `offline-op dead show <uid> <seq>`, and `offline-op dead replay <uid> <seq>` after fixing the
    cause; the next login applies it and the list no longer shows it.
  - [ ] **In-game:** `open-shen-cli server quest-report` prints the live report of the lowest
    game, and `--json --main 353` prints only main quest 353 as JSON, after 034's executor.
  - [ ] **In-game:** `open-shen-cli player unlockmap <uid>` on a fresh account in the world; the
    map shows every waypoint unlocked and every area open, after 034's executor.
  - [ ] **In-game:** `open-shen-cli player recharge <uid> card 101` with the player in the world;
    the CLI prints `granted product 101 to <uid>` and the Welkin card's first 90 Primogems arrive.
  - [x] **In-game:** with a `battle-pass` calendar entry set, `open-shen-cli player recharge <uid>
    battle-pass` with the player in the world; the CLI prints `granted the paid battle pass to
    <uid>` and the Battle Pass shows the paid track unlocked without a relog.
- `src/output.rs`: `Reply`, text lines and JSON output (an export without its blobs, a full
  dead-op page ending with the next cursor), the exit code of each gRPC status.
