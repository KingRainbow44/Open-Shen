# Index of `open-shen-game/`

The game server: world tasks, login and save, offline operations.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.game` with `InternalBuild`.
- `proto/save.proto`: Save envelopes `PlayerData`, `PartData`, `GroupData`, `BlockData`,
  `HomeData`, and the game's own part `OfflineOpCursorBin`; pinned by `proto/schema.lock`.
  - [ ] **In-game:** open a chest, log out, restart every server, log in; the chest is still opened
    and the Mora from it is still in the bag.
  - [ ] **In-game:** as a guest, join another player's world, leave, return to your own world; a
    chest you opened in your world before joining is still opened.
- `src/builder.rs`: `GameBuilder` (`new`, `stock`, `add`, `without`, `command`, `offline_op`,
  `activity_kind`, `build`), `stock_plugins`, the core pair, `BuildError`; the game's own plugins and `game-seam`
  register last, the stock offline op handlers are `GrantItems`, `AuditResult` and
  `ChargeBack` (with `feature-gcg`, `GcgSettle` too), and the stock commands come before the
  builder's own; `game-coop` registers between login and the seam.
- `src/config.rs`: `GameConfig` (`[game]` as `GameSections` plus `[resources]`, the presence
  heartbeat and the shared file's `[[dispatch.hotfix]]` entries), the `[game.*]` section structs
  with their owners' defaults, `LoginSaveConfig` (with `transfer_timeout_ms` and
  `home_save_interval_ms`), `load_config` (which also refuses a zero `home_save_interval_ms`, a zero
  `[game.lua]` limit, a `[game.audit]` url that is not http or https, a zero `timeout_ms`, a
  `[game.combat] max_hit_damage` that is not a positive number, a `[game.mail]` reason that is
  no `ActionReasonType` name, mail text over multi's byte limits or a first-login mail without
  exactly one of text and template or with more than 50 items, a `[game.player.teams]` with a
  `default_teams` other than 4 or a `max_teams` below it, an empty or duplicate hotfix
  `version`, and a `[game.shop] rotate_anchor` that is not RFC 3339 or is before 1970),
  `ConsoleConfig` (`[game.console]`, which refuses an unknown `language` and a zero
  `reply_timeout_ms`), `DebugSection` (`[game.debug] auto_born`), `DailySection` (`[game.daily]
  timezone`, the host's zone when unset), `ShopSection` (`[game.shop] rotate_anchor` and
  `free_recharge`, on by default).
  - [ ] **In-game:** with no `[game.daily] timezone` on a host whose clock is not UTC, open
    Mondstadt's general goods shop; its refresh countdown ends at the next 4 am on the host's
    clock.
- `src/console/`: Admin commands: specs, registry, argument parsing, the region's command table,
  the executor, the admin subjects, the stdin and chat consoles, indexed in
  `src/console/INDEX.md`.
- `src/coop/`: Co-op apply, admission of transfer logins, leave, kick and dissolve, home entry,
  claims and saves, the player search, indexed in `src/coop/INDEX.md`.
- `src/lib.rs`: `GameServer` (`run`: pack, vision table, scene layout and group script load, the
  idle group script eviction timer, the world preset, saver, the region clock follower, the co-op
  service, multi's push subscriptions, tunnel listener, presence, accept loop, then the shutdown
  order: logins, worlds, save flush with the audit `POST`s in flight up to the same deadline,
  readers), `GameError`, `GameServer::commands`, `GameServer::console`; the console's admin
  subjects, the co-op service and multi's push subscriptions stop before the logins do; after the
  pack load it logs one `quest gate` line with the main, startable and recovered counts. With
  `[game.world] world_spawns` on, the pack load also reads `Area::WorldSpawns` and builds
  world-gadget's `overlay_groups` into `GroupScripts::overlays`.
  - [x] **In-game:** start the debug all-in-one on the 7.2.0 pack; it reports ready without
    `game did not answer its ping within 60s`, and a fresh login reaches the world.
- `src/login/`: Player login, online directory, node bookkeeping, ping, indexed in
  `src/login/INDEX.md`.
- `src/main.rs`: The stock binary through the bootstrap's `main`, `/metrics` included, on
  `GameBuilder::stock`, with the stdin console through `serve_with_stdin`; a first argument
  `quest-report` or `watcher-report` runs that subcommand instead.
- `src/multi/`: The game's side of multi: `ServerCalls`, each world's multi calls with the
  partition lookup and the region partition (`mod.rs`), with feature-home 075's `BlueprintCall`
  on the region's `blueprint.*` subjects (`blueprint.rs`), with feature-activity, feature-gacha or
  feature-shop the region calendar (`calendar.rs`: `activity.global.get` split by kind, the
  `Activity` entries applied through `apply_calendar`, the `GachaBanner` entries
  applied through `apply_banner_windows` and the `BattlePassSeason` entries through
  `apply_battle_pass_windows` in each new world and on each spawn, retried with backoff until it
  lands, and, on `activity.changed` and once at start, fetched once and applied in each world of
  a player here; `LatestCalendar`, the newest calendar any fetch here read, which a world applies
  at once when its own is older, so a new world's login burst already sees the running season),
  the co-op directory publish (`mp.rs`:
  each owner's `MpListingBin` at login, on change and every 60 s while official
  `checkMpSceneEnterable` passes as built (1248 for a single player scene first), held
  unrefreshed on `NO_ENTER` whatever fails after,
  unlisted on any other failure (1210 while held for reconnect with no session, 1215 only when
  bound for another owner's world, 1235 while a draft invite is out, and with world-play 1240 for
  a hide and seek or char amusement play in its scene, 1233 while a gallery runs in the world),
  each world's
  publishes in order, every update and removal stamped `MpStatusVersion` (the login epoch, then
  `StatusVersion`'s count from `begin_session`), removed by any leave), the mail
  executors, durable
  append and offline op relay
  (`mail.rs`), the mailbox executors (`mailbox.rs`, mailed equipment shown at the levels its
  grant gives), with feature-match registered the match
  intent executors on the region partition (with `feature-gcg` a card game start runs 074's
  `check_can_match` and carries its seat, a refused or timed out card game match is punished and
  a formed team's duel handed to `on_match_formed`; without it a card game start fails),
  `match.result` into `on_match_event` in push order through one forwarding task, `wants_host`
  from the world's mode and pre-enter slots, blacklists refilled on each sync, and the member and
  candidate team routes (`matching.rs`),
  the `push.mail`, `mail.global`, `push.social`, `activity.changed` and `match.result`
  subscriptions (`push.rs`), and with `feature-social` the
  `SocialCall` executor,
  the brief publish (once per react pass, each stamped past the last, carrying
  `mp_mode_available` as `mp_available` and the showcase's `ShowAvatarInfo` list, again when the
  stored `IsMpModeAvailable` prop flips), another player's show avatar details from
  `social.brief.avatars`
  and the social push shapes (`social.rs`), and with `feature-gcg` the card game glue
  (`gcg.rs`: feature-gcg's duel intents on `gcg.duel.*`, create on the player's partition and
  the rest on the duel's, init and operation publishes in order, ask, back and give-up replies
  acting only on the duel still played, the `push.gcg` subscription queued to one forwarding
  task that runs each push in its world before the next, the `GcgSettle` offline op, the
  `LeaveDungeon` quit, the random match seat and formed duel, and 071's `CardGameCheck` so a
  refused card game start is answered with its punishment end).
  - [x] **In-game:** with a battle pass season open and daily mission 72001 done, log out, run
    `time shift` past the next daily reset and log back in (the world unloaded); the login's
    `BattlePassAllDataNotify` already lists 72001 at 1/1 for the new day, no update right after.
  - [ ] **In-game:** once `GCGStartChallengeByCheckRewardReq` maps to its 7.2 id (834) and
    `GCGGameBriefData` has its 7.2 fields, start a world NPC duel; the table loads with both
    players and the opening hand, and confirming the hand moves on to the dice roll.
  - [ ] **In-game:** fill the weapon bag, then grant one more weapon with an admin command; a bag
    overflow mail arrives carrying the weapon.
  - [x] **In-game:** two clients, both AR 25, at domain 5008 (`tp 1699 257 -666 3`): both press
    Match on Dance of Steel I; the first shows the matching banner, the second the match found
    prompt and confirms; it loads into the first's world, the host opens the domain team at the
    entrance, both ready, and both load into scene 40508 together.
  - [ ] **In-game:** stop multi, fill the weapon bag and grant one more weapon, start multi again;
    within a minute the overflow mail arrives once, carrying the weapon.
  - [ ] **In-game:** claim a mail with items, then relog; the items are in the bag once and the
    mail still shows claimed.
  - [x] **In-game:** mail a weapon by console (`mail` with item 11101); the mail attachment and
    the Obtained screen on claim show Lv. 1, and the bag holds it at level 1. Mail an artifact
    the same way; it shows +0 and level 1 in the bag.
  - [x] **In-game:** waits on 035's mail command. With the mailbox closed, send a mail to the
    online player; a `MailChangeNotify` carrying it arrives before the refetch's `GetAllMailRsp`,
    the badge shows without a relog and the mailbox lists it.
  - [ ] **In-game:** with two players online, on two game servers if the region has them, send
    a global mail through admin; both mailboxes list it without a relog.
  - [ ] **In-game:** A and B enter freely; B joins A's world; client C's co-op list shows A with
    two players and never B, and a uid search for B answers that the player is not online.
  - [ ] **In-game:** A logs in with "no entry" set; B's co-op list and a uid search for A find
    nothing; once A switches to "enter freely", B's next refresh shows A.
  - [ ] **In-game:** A, listed and entering freely, takes three guests; client E's co-op list no
    longer shows A, and shows it again after one guest leaves.
  - [ ] **In-game:** A, listed and entering freely, closes its client; B's next co-op list refresh
    no longer shows A, and a uid search for A answers not online; A logs in again within two
    minutes and B's next refresh shows A again.
  - [ ] **In-game:** B, alone and listed, runs `tp 3.583 0 4.232 1068` (the single player
    bartender room); within a minute A's uid search for B shows the not-found message. B runs
    `tp 2683 200 -1642 3`; A's next search finds B again.
  - [ ] **In-game:** B, alone and listed, starts a world gallery challenge; while it runs A's uid
    search for B shows the not-found message, and after it ends A's next search finds B again.
  - [ ] **In-game:** logged in with no wish banner open (the wish menu gives the wish-unavailable
    result), set an operator `GachaBanner` calendar entry for a seeded banner through admin, then
    reopen the wish menu;
    the banner shows with the entry's end date, without a relog.
  - [ ] **In-game:** with an operator `GachaBanner` entry set, restart the game server and log in
    fresh; the first open of the wish menu shows the banner.
- `src/preset.rs`: `WorldPreset` (`[game.world]` with its gather, drop and interact log sections,
  `[game.groups]`, `[game.ability]`, `[game.audit]`, `[game.daily]`, `[game.combat]`,
  `[game.dungeon]` as world-dungeon's `DungeonConfig`, with `feature-shop` `[game.shop]` as
  feature-shop's `ShopRules`,
  `[game.mail]` as feature-mail's `MailSettings`, `[game] region_id`, `[game.player.bag]` (the
  store overrides as `BagOverrides`, `legendary_key_limit`), `[game.player.teams]` as
  player-core's `TeamLimits`, with `feature-gacha` `[game.gacha]` as feature-gacha's
  `GachaRules`, with `feature-activity` `[game.activity]` as feature-activity's
  `ActivityRules`, with `feature-gcg` `[game.gcg]` as feature-gcg's `MatchRules`,
  and, with `feature-social`, the
  `[game.console]` contact profile and chat switch as world resources, `CoopTimes` from
  `[game.coop]`, login's `AutoBorn` from `[game.debug]`, `SceneLayouts`, `VisionTable`,
  `GroupScripts` (with every scene's `SceneDummyPoints`, a broken dummy point file refusing the
  start, and world-group's `OverlayGroups` when built), world-group's `RefreshZone` from
  `[game.daily] timezone`, the process's one `QuestExecFailures` and, with
  `feature-activity`, the builder's one `ActivityKinds` cloned into every world, and with
  `feature-exploration` the `DeathZoneConfigs` matched once from the polygons and the death field
  groups when the pack has no death zone overlay), `pack_areas` (`Area::ALL`, plus `Area::WorldSpawns` with `world_spawns` on),
  `vision_table` from the pack's vision overlay (the seed rows, with a warning, when it is
  missing), `scene_layouts` from the pack's scene meta scripts (any broken one refuses the start),
  `require_main_scene` (no scene 3 layout refuses it too), `member_levels` and `group_scripts`
  (the startup `Vm` with the group and gadget constant tables, and scene 3's monster pools).
  - [ ] **In-game:** log in fresh and walk from the Mondstadt city gate toward a chest or an
    anemoculus in a group without monsters; the gadget appears as you approach (the group
    scripts and world-gadget are preset), and the server log has no `no ScriptInputs were
    preset` warning.
  - [ ] **In-game:** walk toward a hilichurl camp whose monsters stand far from its group `pos`;
    the camp loads as you reach the monsters, not only at its `pos` (`member_levels` fills the
    monster rows).
  - [ ] **In-game:** log in, change a gadget near the spawn (open a chest once 032's interact
    handler exists, or trigger a puzzle), log out, wait for the save, log in again; login
    completes and the gadget keeps its saved state (group and gadget save parts round trip).
  - [ ] **In-game:** log in and walk from Mondstadt city gate toward Windrise; trees, chests and
    monsters ahead appear as they come in range (the vision table is preset).
  - [ ] **In-game:** start the server on a pack with `Server/VisionLevel.json` removed; it starts
    with the seed vision warning in the log, and walking from Mondstadt city gate toward Windrise
    still shows trees, chests and monsters as they come in range.
  - [ ] **In-game:** set `[game.shop] rotate_anchor = "2020-09-01T04:00:01+08:00"`, restart, open
    Paimon's Bargains; the monthly characters on sale are the pair the default rotation shows next
    month.
  - [ ] **In-game:** with quest 390 at the Stormterror's Lair seals (after 39004), go to group
    133007229's seal (scene 3, near x 2858, z 291) and touch light point 971 (near x 2974,
    z 352), 2 to 3 cells of 40 m from the seal; the seal stays in sight and the orb gadget
    70950005 spawns and floats around the avatar. Seed `LittleRemote` (range 160, width 40) is
    an agent pick, the official value unrecovered.
  - [ ] **In-game:** swim out from the coast toward the edge of the map until the client stops
    the avatar; it never ends up outside the map, and the server log shows no out-of-bounds drag
    back while it swims inside.
  - [ ] **In-game:** set `[game.player.bag] weapons = { soft = 10, hard = 20 }`, restart, log in
    and open the weapon tab of the bag; it counts against a limit of 10, not 2000.
  - [ ] **In-game:** set `[game.player.teams] max_teams = 10`, restart, log in and add custom
    teams from the team screen; the sixth custom team (team 10) is accepted and the seventh is
    refused.
- `src/proto.rs`: Generated `open_shen.game` messages, the lock test and the envelope golden tests.
- `src/quest_report.rs`: The offline `quest-report --pack <dir> [--json] [--main <id>]`
  subcommand: loads only the quest area, reports the gate against the stock plugins, or one main
  quest's reasons, as text or JSON; fails on bad arguments, an unknown main or a pack load error.
- `src/runtime/`: World tasks, session routing, dispatch and flush, indexed in
  `src/runtime/INDEX.md`.
- `src/save/`: Leaving, saving, the saver, the save-wait cache, the envelope and offline ops,
  indexed in `src/save/INDEX.md`.
- `src/seam/`: The `game-seam` plugin: event routes, intent executors and the audit callout,
  indexed in `src/seam/INDEX.md`.
- `src/watcher_report.rs`: The offline `watcher-report --pack <dir> [--json]` subcommand: loads
  only the watcher area and prints each global watcher trigger type with its row count and
  whether this build moves it, as text or JSON; fails on bad arguments or a pack load error.
- `tests/groups.rs`: Groups on the real scene, group, gadget and script plugins with a
  hand-written pack: a camp's chest unlocking after its monsters die, a group keeping its
  state through a block save, the block codec and a fresh world, a room group keeping its
  opened chest after the room despawns, and `killall`'s kill unlocking the camp chest.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the prologue group
  133003901's Paimon region finishing quest 35100 through the seam, every global constant
  table the pack scripts read being installed in the group VM, 35503's tear request spawning the
  tear that finishes 35504 when picked, its destroy, an unlisted item refused, the quest NPC
  destroy (Paimon with none created answers `FAIL`), `SceneEntityDrownReq` killing a
  hilichurl but not a `MONSTER_BOSS` through the seam's `KillHooks::monster_is_boss`, 35404's
  quest start creating gadget 3834 of group 133003439 after its `born` timer (the notify
  loading the group), and quest suite refreshes of 133003435 (unloaded) and 133003136 (loaded).
- `tests/seam.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the seam's equip, item use
  and gadget interact handlers on world state, with fixture drop rows: a weapon swap between two avatars,
  a refused item use, costed chests refused (a failed roll, a full store) before paying, and a
  Shrine of Depths whose key `Start` checks and `Finish` spends.
