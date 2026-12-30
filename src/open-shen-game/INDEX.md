# Index of `open-shen-game/`

The game server: world tasks, login and save, offline operations.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.game` with `InternalBuild`.
- `proto/save.proto`: Save envelopes `PlayerData`, `PartData`, `GroupData`, `BlockData`,
  `HomeData`, and the game's own parts `OfflineOpCursorBin` and `MpBlockBin`; pinned by
  `proto/schema.lock`.
- `src/admin/exec.rs`: `exec`, one `AdminOp` on a player entity (grant, transfer, monster and gadget
  spawn, prop, godmode, quest, heal, custom: a plugin's world command, in the caller's language,
  the world's members for `@w`), `ExecError` and `into_admin`, its `AdminError` in the caller's
  locale (replies and refusals are `locales/en-US/admin.ftl` messages), `origin`, a player's
  scene and position, or `Unplaced`, why it can't be read (away, loading, or a spot that isn't
  finite). The
  grant runs under `ItemLimitType::GM`, as official GM does, and its reply names what each line
  lost. A spawned vehicle gadget is world-gadget's `create_player_vehicle`, owned by the
  target. `prop` sets every prop:
  a currency by granting or paying the difference, a debt through `CurrencyDebt`, persist stamina
  through world-combat's `change_avatar_stamina` on the current avatar (`change_stamina` without
  one) and temporary stamina as given. `godmode` inserts or removes
  world-combat's `GmInvincible` on the player. `quest` is player-quest's `force_accept` (gate
  skipped with `force`) or `force_finish`, refused for a step that is not running, or for
  `quest clear <player> <main_id>` `clear_parent` (official GM `QUEST CLEAR FATHER`), or for
  `quest finish-parent <main_id>` `force_finish_parent` (official GM `QUEST FINISH FATHER`);
  `quest fail` `force_fail` (a running step only), `quest rollback` `restart_parent` (an ended
  main refused), `quest var` and `quest global` through `write_quest_vars` and `set_global_var`.
  `heal` revives and refills every field avatar of the player through world-combat's `revive` and
  `heal` under `AddGm`. `unlockmap` is
  player-core's `unlock_all` on every scene of the scene table for the op's `MapCategory`, quest
  doors left out, each point and area event in its own deferred call so the settle guard never
  drops one, then `open_all` on the map areas when the category opens areas.
  `recharge` is feature-shop's `grant_product` (feature `feature-shop`), its refusal the retcode;
  `recharge battle-pass` grants the paid battle pass track.
- `src/admin/mod.rs`: `styled` and `said`, an `admin.ftl` message in a locale, each argument
  keeping the style `text!` gives it.
- `src/admin/recheck.rs`: `recheck`, a routed op's nodes against the grants its caller sent:
  `required_nodes` for a stock op, a world command's line parsed again as the world parses it
  (`tree.required` plus `.others`; none for a line from another build, or from a tree-less peer
  as kept for one release, that doesn't parse here); no grants sent runs it with a throttled
  warning.
- `src/admin/serve.rs`: `R.game.{id}.admin.command` (in the caller's language, else the
  console's; `recheck` first, a `QuestReport` op answered here before any player lookup, a
  teleport to a player read from where they stand on this process),
  `R.game.{id}.admin.run` (`target_uid` the remembered target, a `target` line refused), both
  with the reply's status, its plain `output` and its styled lines when any span is styled;
  `R.game.{id}.admin.suggest`, `R.game.server.announce` and the 30 s command table refresh;
  `announce_notify`; `origin_of`, where a player on this process stands, or why it can't be read.
- `src/builder.rs`: `GameBuilder` (`new`, `stock`, `add`, `without`, `offline_op`, `activity_kind`,
  `plugins`, `build`; `plugins` loads the server plugins and adds `plugin-bridge` after `game-seam`
  and their commands after the stock ones), `stock_plugins`, the core pair, `BuildError`; the game's
  own plugins and `game-seam` register last, the stock offline op handlers are `GrantItems`,
  `AuditResult`, `ChargeBack`, `AvatarRenameAuditResult` and `ResetAvatarRename` (with
  `feature-gcg`, `GcgSettle` too; with `feature-activity`, `ExpeditionAssist`), the stock commands
  before the plugins' world commands, then `gacha` when its plugin is registered; `game-coop`
  registers between login and the seam; the test that a left-out plugin takes exactly its commands
  with it; the test that keeps `docs/wiki/COMMANDS.md` current, which runs only with the root
  crate's `full` features (`OPEN_SHEN_BLESS_COMMANDS=1 cargo test -p open-shen -p open-shen-game
  command_reference` rewrites it).
- `src/commands/`: Admin commands: the commands on the tree, the registry, the pack lookup, the
  dispatcher's hooks and `Console`, which every frontend awaits,
  a routed world command's run, indexed in `src/commands/INDEX.md`.
- `src/config.rs`: `GameConfig` (`[game]` as `GameSections` plus `[resources]`, the presence
  heartbeat, the shared file's `[[dispatch.hotfix]]` entries and `[plugins]`), the `[game.*]`
  section structs with their owners' defaults, `LoginSaveConfig` (with `transfer_timeout_ms` and
  `home_save_interval_ms`), `load_config` (which also refuses a zero `home_save_interval_ms`, a zero
  `[game.lua]` limit, a `[game.audit]` url that is not http or https, a zero `timeout_ms`, a
  `[game.combat] max_hit_damage` that is not a positive number, a `[game.mail]` reason that is no
  `ActionReasonType` name, mail text over multi's byte limits or a first-login mail without exactly
  one of text and template or with more than 50 items, a `[game.player.teams]` with a
  `default_teams` other than 4 or a `max_teams` below it, an empty or duplicate hotfix `version`,
  and a `[game.shop] rotate_anchor` that is not RFC 3339 or is before 1970), `ConsoleConfig`
  (`[game.console]`, which refuses an unknown `language` and a zero `reply_timeout_ms`;
  `ConsoleColor` turns the terminal console's colors off with `never`), `SegmentCrcSection`
  (`[game.segment_crc] dir`, unset is off), `DebugSection` (`[game.debug] auto_born`),
  `DailySection` (`[game.daily] timezone`, the host's zone when unset), `ShopSection` (`[game.shop]
  rotate_anchor`, `free_recharge` and `automatic_battle_pass`, both on by default), `[game] echo` (the stub in `src/echo.rs`).
- `src/coop/`: Co-op apply, admission of transfer logins, leave, kick and dissolve, home entry,
  claims and saves, the player search, indexed in `src/coop/INDEX.md`.
- `src/echo.rs`: `[game] echo`, the gate-only stub `run` serves instead: node presence, ping and
  tunnels, each login committed at node then answered with a fixed scene entry, the scene entry
  steps and `PingReq` answered (`answer`), every other client packet sent back as it came, a
  closed session's player reported offline.
- `src/frontend/chat.rs`: The chat frontend (feature `feature-social`): `ContactMessage`'s executor,
  one ordered worker per player and login with its `TargetMemory` (a line or answer from an ended
  login is dropped, a `Login` hook ends the old worker), the player's own permissions and text map,
  answers sent as Unity rich-text messages (`render::unity_rich`), a line that left its target out
  ending on the remembered one, `contact_profile`, `ChatFrontend`.
- `src/frontend/console.rs`: `run_stdin` (lines read on a plain thread) and `serve_with_stdin`,
  which the game binary and the all-in-one run; SIGTTIN is ignored, so a background read ends the
  reader. A foreground Unix terminal or a Windows console gets the line editor instead: ANSI-colored
  replies and hints unless `[game.console] color = "never"` or `NO_COLOR`, in-memory history, Tab
  completion and grey hints through the dispatcher's `suggest` over players refreshed in the
  background, log lines queued to a thread that prints them above the prompt, the remembered target
  in the prompt, Ctrl-C clearing a typed line or else starting the shutdown (through
  `request_shutdown` on Windows), the input mode restored on shutdown, and on Unix only Ctrl-Z
  stopping the job (`bg` turns the editor off) and the terminal mode restored at exit and on a panic
  on `main`. A Windows console that cannot turn on VT processing gets no colors.
- `src/frontend/gm_talk/book.rs`: The `quest_book` and `quest_main` replies: every pack and held
  random main with its gate verdict and chapter, one main's steps merged with recorded ones, its end
  execs.
- `src/frontend/gm_talk/chain.rs`: The `quest_chain` reply over `Links::reach` and `expand`: the
  caps and `truncated`, stubs, talks, and `stalls`; `PackChains` keeps the pack's `Links`,
  player-quest's `ChainCheck` and each main's stall verdict once per pack.
- `src/frontend/gm_talk/links.rs`: `Node`, `Edge`, `Links`: every pack edge between steps, talks,
  quest and global vars and chapters, `reach`, the breadth-first walk over mains, and `expand`,
  which lists the walk's stubs a request names.
- `src/frontend/gm_talk/mod.rs`: `GmTalkReq` from a client mod (login's plugin calls its
  `register`): a plain console line as the player, or a JSON `hello` (with each command's tree,
  summaries in the player's client language), `run` (with styled lines), `avatars`, `items`,
  `quests`, `names`, `quest_book`, `quest_main`, `subscribe` (refused once the request's login
  ended) or `quest_chain` request, in `GmTalkRsp`; console lines share one remembered target per uid
  until logout, and a `target` line without console is refused. Each `names` row carries `unique`:
  the name, inserted as completion inserts it (quoted where needed), resolves to this row alone;
  player rows follow the same rule against node's online table (`Candidate::reads_back`,
  `OnlinePlayer::reads_back`).
- `src/frontend/gm_talk/watch.rs`: The `quests` event: `QuestWatch`, ended by a `Login` hook or
  `Grants` left with no quest node (`holds_quest`), and the tick system that pushes a subscriber one
  event naming each changed main and global var.
- `src/frontend/mod.rs`: Frontend module list: the chat (feature `feature-social`), stdin
  console and GM talk ways into `Console`.
- `src/lib.rs`: `GameServer` (`run`: pack, vision table, scene layout and group script load, the
  idle group script eviction timer, the world preset, saver, the region clock follower, with
  feature-gacha the `gacha.reload` subject (stopped with the console), the co-op service,
  multi's push subscriptions, tunnel listener, presence, accept loop, then the shutdown
  order: logins, worlds (up to the save drain timeout, a world still running past it logged and
  left), save flush with the audit `POST`s in flight up to the same deadline,
  readers), `GameError`, `GameServer::commands`, `GameServer::console`; the admin subjects
  (`src/admin/serve.rs`), the co-op service and multi's push subscriptions stop before the logins
  do; after the pack load it logs one `quest gate` line with the main, startable and recovered
  counts. With `[game.world] world_spawns` on, the pack load also reads `Area::WorldSpawns` and builds
  world-gadget's `overlay_groups` into `GroupScripts::overlays`. With `[game] echo`, `run` serves
  `echo::serve` instead of all of this.
- `src/login/`: Player login, online directory, node bookkeeping, ping, indexed in
  `src/login/INDEX.md`.
- `src/main.rs`: The stock binary through the bootstrap's `main_with` (with feature `plugins`,
  asking about new plugins before the console), `/metrics` included, on
  `GameBuilder::stock` with the `[plugins]` it enables, with the stdin console through
  `serve_with_stdin`; a first argument `quest-report` or `watcher-report` runs that subcommand
  instead.
- `src/multi/`: The game's side of multi: `ServerCalls`, each world's multi calls with the partition
  lookup, the region partition and node topics (`mod.rs`), with feature-home 075's `BlueprintCall`
  on the region's `blueprint.*` subjects (`blueprint.rs`), with feature-activity, feature-gacha or
  feature-shop the region calendar (`calendar.rs`: `activity.global.get` split by kind, the
  `Activity` entries, joined by feature-activity's `season_entries`, applied through
  `apply_calendar`, the `GachaBanner` entries
  applied through `apply_banner_windows` and the `BattlePassSeason` entries through
  `apply_battle_pass_windows` in each new world and on each spawn, retried with backoff until it
  lands, and, on `activity.changed` and once at start, fetched once and applied in each world of
  a player here; `LatestCalendar`, the newest calendar any fetch here read, which a world applies
  at once when its own is older, so a new world's login burst already sees the running season),
  the co-op directory publish (`mp.rs`:
  each owner's `MpListingBin` at login, on change and every 60 s while official
  `checkMpSceneEnterable` passes as built (1248 for a single player scene first, then 1275 for
  one still closed to co-op, `in_closed_scene`), held
  unrefreshed on `NO_ENTER` whatever fails after,
  unlisted on any other failure (1210 while held for reconnect with no session, 1215 only when
  bound for another owner's world, 1235 while a draft invite is out, and with world-play 1227
  while the owner's direct scene play battle runs, 1240 for a hide and seek or char amusement
  play in its scene, 1233 while a gallery runs in the world),
  each world's
  publishes in order, every update and removal stamped `MpStatusVersion` (the login epoch, then
  `StatusVersion`'s count from `begin_session`), removed by any leave), the mail
  executors, durable
  append and offline op relay
  (`mail/mod.rs`), the mailbox executors (`mail/mailbox.rs`, mailed equipment shown at the levels
  its grant gives), with feature-match registered its
  `CoOpCheck` hook (`own_scene_open`) and the match
  intent executors on the partition of the unit's match id (its match state's target, else its
  last start's; with `feature-gcg` a card game start runs 074's
  `check_can_match` and carries its seat, a refused or timed out card game match is punished and
  a formed team's duel handed to `on_match_formed`; without it a card game start fails),
  `match.result` into `on_match_event` in push order through one forwarding task, `wants_host`
  from the world's mode and pre-enter slots, blacklists refilled on each sync, and the member and
  candidate team routes (`matching.rs`),
  the `push.mail`, `mail.global`, `push.social`, `activity.changed` and `match.result`
  subscriptions (`push.rs`), and with `feature-social` the
  `SocialCall` executor (with `feature-activity` also feature-activity's `FetchFriendBriefs`,
  friends' briefs only),
  the brief publish (once per react pass, stamped with the login epoch and `StatusVersion`'s
  count, carrying `mp_mode_available` as `mp_available`, the showcase's `ShowAvatarInfo` list and
  with `feature-home` the friend entry option as `home`, again when the stored
  `IsMpModeAvailable` prop flips or the friend entry option changes), another player's show
  avatar details from
  `social.brief.avatars`
  and the social push shapes (`social.rs`), and with `feature-gcg` the card game glue
  (`gcg.rs`: feature-gcg's duel intents on `gcg.duel.*`, create on the player's partition and
  the rest on the duel's, a single or invite create only once its give ups are answered, init and operation publishes in order, ask, back and give-up replies
  acting only on the duel still played, every back answered with `GCGBackToDuelRsp`, the
  `push.gcg` subscription queued to one forwarding task that runs each push in its world before
  the next, the `GcgSettle` offline op, the `LeaveDungeon` quit, the random match seat (a pick
  game's flagged) and formed duel or pick draft, a drafted opponent as the create's `ai_seat`, a
  two-player draft seat's calls on `gcg.pick.call` (each with the session's login epoch,
  `mp::login_epoch`) and the end and duel pushes of its linked
  draft only, the invite duel's two-seat `PVP` create (each seat hears the reply), and 071's
  `CardGameCheck` so a refused card game start is answered with its punishment end, and 074's
  `QueuedMatch`, naming the card game match a player's 071 state targets).
- `src/plugin/`: Server plugins (feature `plugins`): the event bridge, world instances, the `game`
  imports, world timers and plugin GM commands, indexed in `src/plugin/INDEX.md`.
- `src/preset.rs`: `WorldPreset` (`[game.world]` with its gather, drop and interact log sections,
  `[game.groups]`, `[game.ability]`, `[game.audit]`, `[game.daily]`, `[game.combat]`,
  `[game.dungeon]` as world-dungeon's `DungeonConfig`, `[game.quest]` as player-quest's
  `QuestConfig`, with `feature-shop` `[game.shop]` as
  feature-shop's `ShopRules`, with `feature-craft` `[game.craft]` as feature-craft's `CookRules`,
  `[game.mail]` as feature-mail's `MailSettings`, `[game] region_id`, `[game.player.bag]` (the
  store overrides as `BagOverrides`, `legendary_key_limit`), `[game.player.teams]` as
  player-core's `TeamLimits`, `[game.player] official_cooldown_restore` as its `CooldownRestore`, with `feature-gacha` `[game.gacha]` as feature-gacha's
  `GachaRules`, with `feature-activity` `[game.activity]` as feature-activity's
  `ActivityRules`, with `feature-gcg` `[game.gcg]` as feature-gcg's `MatchRules`, with
  `world-home` `[game.home] leave_room_at_main_house` as world-home's `HomeSceneConfig`,
  and, with `feature-social`, the
  `[game.console]` contact profile and chat switch as world resources, `CoopTimes` from
  `[game.coop]`, login's `AutoBorn` from `[game.debug]`, with `world-play` the seam's
  `MpPlayHeadGroups` from `[game.groups] mp_play_head_groups`, login's `SegmentTrees` read from
  `[game.segment_crc] dir` (a bad tree refusing the start), `SceneLayouts`, `VisionTable`,
  `GroupScripts` (with every scene's `SceneDummyPoints`, a broken dummy point file refusing the
  start, each scene's first `born_point_list` point as `SceneBornPoints`, with `feature-activity` the rogue diary's `PoolMonsters` from the monster pools, and world-group's `OverlayGroups` when built), world-group's `RefreshZone` from
  `[game.daily] timezone`, the process's one `QuestExecFailures` and, with
  `feature-activity`, the builder's one `ActivityKinds` cloned into every world, and with
  `feature-exploration` the `DeathZoneConfigs` matched once from the polygons and the death field
  groups when the pack has no death zone overlay), `pack_areas` (`Area::ALL`, plus `Area::WorldSpawns` with `world_spawns` on),
  `vision_table` from the pack's vision overlay (the seed rows, with a warning, when it is
  missing; an empty or bad one refuses the start as `VisionError`), `scene_layouts` from the pack's scene meta scripts (any broken one refuses the start),
  `require_main_scene` (no scene 3 layout refuses it too), `member_levels` and `group_scripts`
  (the startup `Vm` with the group and gadget constant tables, scene 3's monster pools and the
  quest share configs).
- `src/proto.rs`: Generated `open_shen.game` messages, the lock test and the envelope golden tests.
- `src/quest_scripts.rs`: The startup read of every `Quest/Share/Q<main>ShareConfig.lua` into
  player-quest's `QuestScripts`, points resolved against the scenes' dummy points; a broken file
  is skipped, unplaced points counted in one warning.
- `src/report/mod.rs`: Report module list: the offline `quest-report` and `watcher-report`
  subcommands.
- `src/report/quest.rs`: The offline `quest-report --pack <dir> [--json] [--main <id>]`
  subcommand: loads only the quest area, reports the gate against the stock plugins, or one main
  quest's reasons, as text or JSON; fails on bad arguments, an unknown main or a pack load error.
- `src/report/watcher.rs`: The offline `watcher-report --pack <dir> [--json]` subcommand: loads
  only the watcher area and prints each global watcher trigger type with its row count and
  whether this build moves it, as text or JSON; fails on bad arguments or a pack load error.
- `src/runtime/`: World tasks, session routing, dispatch and flush, indexed in
  `src/runtime/INDEX.md`.
- `src/save/`: Leaving, saving, the saver, the save-wait cache, the envelope and offline ops,
  indexed in `src/save/INDEX.md`.
- `src/seam/`: The `game-seam` plugin: event routes, intent executors and the audit callout,
  indexed in `src/seam/INDEX.md`.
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
  loading the group), quest suite refreshes of 133003435 (unloaded) and 133003136 (loaded), main
  7029's entry, transmit and running step each moving dungeon 1345's revive spot, and the
  shooter fielded with its gun's entity and abilities.
- `tests/seam.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the seam's equip, item use
  and gadget interact handlers on world state, with fixture drop rows: a weapon swap between two avatars,
  a refused item use, costed chests refused (a failed roll, a full store) before paying, a
  Shrine of Depths whose key `Start` checks and `Finish` spends, and a boss chest in Childe's
  domain under world-dungeon's own dungeon id hook (its appear's discount, its claim's serial).
