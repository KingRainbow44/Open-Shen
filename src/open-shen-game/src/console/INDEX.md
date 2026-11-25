# Index of `console/`

Admin commands on the game server: command specs, the registry, argument parsing with pack
names, the shared line path, the executor, the admin subjects, the stdin and chat frontends.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `args.rs`: `tokenize` (quotes and `\"`), `ArgReader` (numbers, ranges, finite floats, flags,
  ids or pack names through `Names`, a sub quest id or a main quest title through `quest`),
  `ArgError`.
- `chat.rs`: The chat frontend (feature `feature-social`): `ContactMessage`'s executor, one
  ordered worker per player and login with its `TargetMemory` (a line or answer from an ended
  login is dropped, a `Login` hook ends the old worker), the player's own permissions and text map, `split_reply` (500-character
  messages, at most 10), `contact_profile`, `ChatFrontend`.
  - [x] **In-game:** send the server contact `target <your uid>`, then `give 202 1`; the first
    reply says the target is set and the second grants to you, in that order.
  - [x] **In-game:** with no permissions, send the server contact `give 202 1000`; the reply says
    no permission and Mora is unchanged.
  - [ ] **In-game:** with `[game.console] chat = false`, send the server contact `help`; the line
    shows as sent and no reply arrives.
  - [x] **In-game:** send the server contact `help`, drop the connection and reconnect before the
    hold ends, then send `help` again; the second line gets a reply too.
  - [x] **In-game:** with two accounts online and `command.give.others` granted to the first, the
    first sends the server contact `give 202 1 @<second uid>`; the second account's Mora rises by
    one.
  - [x] **In-game:** with `command.*` and `-command.give.others`, send the server contact
    `give 202 1 @<second uid>`; the reply says no permission, and `give 202 1` to yourself works.
- `combat.rs`: Custom `killall` (`KillScope`, `kill_monsters`: the monsters in the player's view,
  or in a dungeon, with `all` or a group id the scene's or that group's, partners spared, through
  world-combat's `kill`, or world-gadget's `kill_monster` for one without HP) and `energy` (field
  team full, special energy gauges included).
  - [ ] **In-game:** type `killall @<uid>` on stdin once to clear what is in sight, then
    `spawn monster 21010101 3 @<uid>`, then `killall @<uid>` again without moving; the reply says
    `killed 3 monsters` and the three hilichurls fall and fade out.
  - [x] **In-game:** type `tp 1564 255 -1636 3 @<uid>`, pick the worktop option on the seal of
    group 133001106, and type `killall 133001275 @<uid>` as each wave appears; every kill raises
    the seal's count, it reaches 10 of 10 and the seal opens.
  - [x] **In-game:** use every team member's burst so all four burst icons are empty, then type
    `energy @<uid>`; the reply says `filled the energy of 4 avatars` and every burst icon is
    full, the current avatar's burst castable at once.
  - [x] **In-game:** with Skirk and Mavuika on the field team and both gauges empty, type
    `energy @<uid>`; Skirk's Serpent's Subtlety shows 100 and Mavuika's Fighting Spirit 200, and
    the current one's burst is castable at once.
- `commands.rs`: The stock specs (`help`, `target`, `give`, `tp`, `spawn`, `prop`, `unlockmap`,
  `lockpoint`, `godmode`, `quest`, `quest-report`, `heal`, `killall`, `energy`, `kick`, `list`,
  `announce`, `mail`, `recharge`, `time`, `suite`, `group`, `leveltag`, `dungeon`, `permission`,
  `openstate`, `relog`, `avatar`, `weather`, `grouplink`, `widget`,
  `home`, `actdungeon`, `fungus`, `hideandseek`) and their parsers into `AdminOp` or an `AccountCall`; `quest_report`, the live
  report that both `quest-report` and a uid 0 `QuestReport` op print; `lockpoint <scene_id>
  <point_id...>` is custom, player-core's `relock_points`, undoing `unlockmap` on those points
  and answering how many of the distinct points it found unlocked;
  `openstate` runs as a
  custom command, `all` as one
  `OpenStateUpdateNotify` of every stored state; `relog` (alias `reconnect`) is custom too and
  sends the target a `ClientReconnectNotify`; `avatar add <id>` is custom, player-core's `obtain`
  with the add notify, taking an English name too, refusing an unknown or already owned avatar
  and a player still on the born screen; `weather <climate>|clear` is custom, official GM
  `WEATHER` through world-scene's `force_climate` on the weather area the target stands in;
  `grouplink` (with feature-exploration) is custom, official GM `GROUP_LINK` over 069's
  `group_link`, only for a target in its own world; `widget clearcd` (with feature-widget) is custom, 072's `cooldown::clear` on the target;
  `home unlock_module <module_id>` (with
  feature-home) is custom, official GM `HOME UNLOCK_MODULE` through 075's `unlock_module`,
  with no module row check; `actdungeon
  effigy|effigy2|slab|amusement|fungus|fungusplot`, with
  feature-activity, is custom, feature-activity's start
  checks then the seam's `enter_activity_dungeon` with point 0 (its in-game checks are on
  script-feature-activity's index, `amusement`'s on world-play's); `fungus capture|cultivate <fungus_id>`, with
  feature-activity, is custom, official GM `FUNGUS_FIGHTER` over feature-activity's
  `capture_by_gm` and `cultivate_by_gm` (its checks are on feature-activity's and
  script-feature-activity's indexes); `hideandseek start <map_id>|endstage|end`, with world-play
  and feature-activity, is custom, official GM `HIDE_AND_SEEK` over the seam's
  `start_hide_and_seek` and `running_play`, `end` leaving a settling play alone (its checks are
  on world-play's index).
  - [ ] **In-game:** on the account that `unlockmap` gave Eula's door, run `lockpoint 3 262 1862
    113 @<uid>` (leave out 113 when quest 37706 is finished and 2010151 is not) and `relog
    @<uid>`, then `tp 1762 238 -962 3 @<uid>`; the reply said `locked 3 of 3 points of scene 3`
    (`2 of 2` without 113), and the Fatui hideout door no longer offers Eula's domain, dungeon
    1302 or, when 113 was locked, Chasing Shadows.
  - [ ] **In-game:** with two clients logged in, type `announce 30 Restart in five minutes` on
    the game server's stdin; both clients show the text as a banner.
  - [ ] **In-game:** type `mail Hello "Welcome back" 202:100 @<uid>` on stdin; the mail arrives
    in the client's mailbox, and claiming it raises the Mora count by 100.
  - [ ] **In-game:** type `kick @<uid>` on stdin; the client drops to the login screen, and `list`
    then prints 0 online.
  - [ ] **In-game:** type `permission set <account_id> command.give` on stdin; that account's
    `give 202 1` to the Server contact then works without a relog. From a player holding only
    `admin.account.permissions` and `command.give`, `permission set <id> command.*` replies no
    permission.
  - [x] **In-game:** on a freshly started gate and an account still in the opening quests, run
    `openstate all`; the session stays open, gate logs no `over the rate limit` line and its
    inbound log no burst of cmd id 6949, and the Paimon menu, chat and the menu's other buttons
    show at once and stay after a relog.
  - [x] **In-game:** type `relog @<uid>` on stdin; the reply says `sent <uid> back to log in`,
    the client returns to the login screen, reconnects by itself and enters the world again.
  - [x] **In-game:** type `avatar add 10000025 @<uid>` on stdin, then open Party Setup without
    a relog; Xingqiu is listed and can be put in the team. `avatar add 10000025 @<uid>` again;
    the reply says he is already owned and no constellation item arrives.
  - [ ] **In-game:** `tp -358 202 -695 3 @<uid>` (sunny weather area 2000), then
    `weather rain @<uid>`; the reply says `forced weather area 2000 to CLIMATE_RAIN` and rain
    starts falling. `weather clear @<uid>`; the reply says `cleared weather area 2000` and the sky
    clears again.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and relog, then `grouplink register 20160112 2016
    @<uid>`; the reply says `registered bundle 20160112`, and after `tp 2031 230 -686 3 @<uid>`
    the map marks the camp (scene 3, group 133001184). `grouplink unregister 20160112 force
    @<uid>`; the mark goes away.
  - [x] **In-game:** quick-use a widget so its cooldown ring runs, then type `widget clearcd
    @<uid>`; the reply says `cleared 1 widget cooldown groups` and the widget can be used again
    at once.
  - [ ] **In-game:** on an account with no realm, type `openstate 1500 @<uid>`, `openstate 1502
    @<uid>` and `home unlock_module 1 @<uid>` on stdin; the reply says `unlocked home module 1`,
    and using the Serenitea Pot gadget enters the home instead of showing the realm locked.
  - [x] **In-game:** with `command.*` granted, send the server contact `help`; the reply lists
    every stock command, split over several messages if long.
  - [x] **In-game:** send the server contact `give "Mystic Enhancement Ore" 10`; the ore count
    rises by ten. Send `give Mystic 1`; the reply lists the candidates and nothing is granted.
- `exec.rs`: `exec`, one `AdminOp` on a player entity (grant, transfer, monster and gadget
  spawn, prop, godmode, quest, heal, custom), `ExecError` and its `AdminError` mapping. `prop` sets every prop:
  a currency by granting or paying the difference, a debt through `CurrencyDebt`, persist stamina
  through world-combat's `change_avatar_stamina` on the current avatar (`change_stamina` without
  one) and temporary stamina as given. `godmode` inserts or removes
  world-combat's `GmInvincible` on the player. `quest` is player-quest's `force_accept` (gate
  skipped with `--force`) or `force_finish`, refused for a step that is not running, or for
  `quest clear <main_id>` `clear_parent` (official GM `QUEST CLEAR FATHER`). `heal` revives and refills every field avatar of
  the player through world-combat's `revive` and `heal` under `AddGm`. `unlockmap` is
  player-core's `unlock_all` on every scene of the scene table, quest doors left out, each
  point and area event in its own deferred call so the settle guard never drops one, then
  `open_all` on the map areas.
  `recharge` is feature-shop's `grant_product` (feature `feature-shop`), its refusal the retcode;
  `recharge battle-pass` grants the paid battle pass track.
  - [x] **In-game:** type `recharge card 101 @<uid>` on stdin; the reply says
    `granted product 101 to <uid>` and the Welkin card's first 90 Primogems arrive.
  - [x] **In-game:** with a `battle-pass` calendar entry set, type `recharge battle-pass @<uid>`
    on stdin; the reply says `granted the paid battle pass to <uid>` and the Battle Pass shows the
    paid track unlocked without a relog.
  - [ ] **In-game:** on a fresh account, type `unlockmap @<uid>` on stdin; the map shows every
    waypoint unlocked and no fog, and teleporting to a far waypoint works.
  - [ ] **In-game:** on a fresh account with the Achievements menu opened once, type
    `unlockmap @<uid>` on stdin; "Brush of a Thousand Winds" (80031) pops up finished at 23/23
    without a relog, and the server log shows no `settle guard tripped` line.
  - [x] **In-game:** take damage from a hilichurl, then type `heal @<uid>` on stdin; the reply
    says `healed <n> avatars` and every team member's HP bar is full again.
  - [x] **In-game:** let one team member fall, switch away, type `heal @<uid>` on stdin; its
    portrait is no longer greyed out and switching to it shows a full HP bar.
  - [x] **In-game:** on an account at the end of main quest 353, type `quest accept 35501 @<uid>`
    on stdin; the reply says `accepted quest 35501` and the quest log shows 355 started.
  - [x] **In-game:** with a sub quest running, type `quest finish <its id> @<uid>` on stdin; the
    reply says it finished and the quest log moves on to the next step.
  - [ ] **In-game:** with Act I's 357 stuck (35721 finished, 35722 gone, 357 missing from the
    quest log), type `quest clear 357 @<uid>` on stdin; the reply says `cleared main quest 357`,
    357 is back in the quest log and the domain entry at the Mondstadt fountain shows.
  - [x] **In-game:** type `godmode on @<uid>` on stdin and stand in a hilichurl camp; the HP bar
    does not drop. `godmode off @<uid>`; the next hit lowers it.
  - [x] **In-game:** type `prop player_level 60 @<uid>` on stdin; the Adventure Rank shows 60.
    With 61 the reply names the bound and the rank is unchanged.
  - [x] **In-game:** type `prop player_scoin 5000 @<uid>` on stdin; the Mora counter in the open
    bag shows 5000, then `prop player_scoin 100 @<uid>` lowers it to 100.
  - [ ] **In-game:** type `prop cur_persist_stamina 2000 @<uid>` on stdin; the stamina wheel
    drops to a fifth of a full 10000 bar and refills from there.
  - [x] **In-game:** log in, type `give 202 1000 @<uid>` on the game's stdin; the reply says
    `gave 1000 x 202` and the Mora count in the open bag rises by 1000 without a relog.
  - [x] **In-game:** type `tp 2000 250 -1000 3 @<uid>` on stdin; the loading screen runs and
    the avatar stands at that spot in Teyvat.
  - [x] **In-game:** type `spawn monster 21010101 3 @<uid>` on stdin; three hilichurls appear
    at the avatar.
- `frontend.rs`: `run_line` (line grammar, `@uid` for targeted commands only, remembered target,
  local then remote lookup, permission check with `.others`, parse, then a flag's own node; a
  `Local` spec's args checked, then it or an `Account` call comes back for the frontend to run),
  `required`, `render`, `LineInput`, `LineResult`; `help` ends with the other plans' nodes the
  caller holds (`testing.widget.ignore_cd` with feature-widget).
- `handle.rs`: `ConsoleHandle` (also `RuntimeEnv.console`, so a world reaches it), `LineCall`,
  `Executed`, `TargetChange`, and `Console`, the one path every frontend awaits (refusal audit
  rows, the node table refresh, at most every 5 s for unknown names, ops routed on `RuntimeEnv.audits`, so shutdown drains one past
  the reply deadline; `Local` specs run off the async threads with their own audit row, `Account`
  calls go to the router with the caller's set as `held`).
- `mod.rs`: `CommandSpec`, `TargetRule`, `SpecKind` (`Op`, `Custom`, `Local`, `Builtin`,
  `Account`), `OpParser`, `CustomExec`, `LocalCheck`, `LocalExec`, `AccountParser`, `AccountCall`,
  `Builtin`, the `Commands` world resource.
- `registry.rs`: `CommandRegistry` (lookup by name or alias in any case, `custom`, `visible_to`)
  and the build checks, `CommandError`.
- `remote.rs`: `RemoteCommands` from node's `ListCommandsRsp`, `command_info`, `reported`, the
  `TargetRule` and `CommandTargetRule` conversions.
- `scene.rs`: Custom `suite <group_id> <suite_id>` (official GM `GROUP_SUITE ADD_EXTRA`, a group
  loaded in the target's scene), `group event <group_id> <EVENT_NAME> [params] [source]` (a
  script event raised on such a group, no official twin), `leveltag <id>` (official GM `LEVEL_TAG CHANGE`, no cooldown, the
  target's own world only) and `dungeon <id>` (official GM `DUNGEON`, the seam's `enter_by_gm`).
  - [ ] **In-game:** at group 133004441 (scene 3, near x 2566, z -265), type
    `suite 133004441 1 @<uid>`; the reply says `added suite 1 to group 133004441` and worktop
    441004 appears with its option.
  - [x] **In-game:** with quest 7221003 accepted (`quest accept 7221003 --force @<uid>`) and
    `suite 133217160 2 @<uid>` run, stand near group 133217160 (scene 3, near x -4730, z -3660)
    and type `group event 133217160 EVENT_QUEST_START 7221003 0 0 7221003 @<uid>`; the reply says
    `raised EVENT_QUEST_START on group 133217160` and gallery 9001 starts.
  - [ ] **In-game:** in your own world, type `leveltag 2 @<uid>`; the scene 5 level tag switches
    from day to night. As a guest in another world it answers `<uid> is not in their own world`.
  - [ ] **In-game:** type `dungeon 2110 @<uid>`; the loading screen runs and the player stands in
    dungeon 2110; leaving it returns the player where they typed it.
- `serve.rs`: `R.game.{id}.admin.command` (a `QuestReport` op answered here before any player
  lookup), `R.game.{id}.admin.run`, `R.game.server.announce` and the 30 s command table refresh;
  `announce_notify`.
- `stdin.rs`: `run_stdin` (lines read on a plain thread) and `serve_with_stdin`, which the game
  binary and the all-in-one run; SIGTTIN is ignored, so a background read ends the reader.
- `time.rs`: The `time set <RFC 3339> | time shift <+-duration> | time reset` parser into a
  `Clock` op, which the router writes as the region's `clock/<region>` sdk setting.
  - [ ] **In-game:** with Original Resin below its cap, type `time shift +16m` on stdin; the reply
    names the new time and, without a relog, the resin count rises by two.
  - [ ] **In-game:** type `time set` with one minute past the coming Monday's reset (`[game.daily]`
    `reset_hour` in its `timezone`, as RFC 3339), log out from the in-game menu and log in; the
    weekly boss reward count is full again. Then `time reset`; the reply warns that times saved
    at the later clock can wait longer and that connected clients keep forward-dated state until
    restarted, and after a relog the clock reads real time again.
