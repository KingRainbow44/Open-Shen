# Index of `open-shen-cli/`

The operator CLI over a region's admin gRPC API, one request per run, for Compose deployments
and shells on the host.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/args.rs`: The clap tree (`account`, `player`, `server`, `run`), the `OPEN_SHEN_ADMIN_*`
  fallbacks, `ID:COUNT` items, the plain `http://` loopback-only rule and the `run` words quoted
  for the game's line grammar.
- `src/main.rs`: Connect (TLS with the system roots plus `--ca`), the bearer token, one call per
  command, the password read from stdin, exit codes.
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
- `src/output.rs`: `Reply`, text lines and JSON output, the exit code of each gRPC status.
