# Index of `console/`

Admin commands on the game server: command specs, the registry, argument parsing with pack
names, the shared line path, the executor, the admin subjects, the stdin, chat and GM talk
frontends.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `args.rs`: `tokenize` (quotes and `\"`), `ArgReader` (numbers, ranges, finite floats, flags,
  ids or pack names through `Names`, a sub quest id or a main quest title through `quest`),
  `ArgError`.
- `commands/combat.rs`: Custom `kill self` (each living field avatar to 0 HP through world-combat's
  `change_hp` with `KILL_BY_MONSTER`, the current avatar last, so the wipe is not revivable;
  official GM `KILL SELF` keeps HP), `kill <entity_id>` and `kill config <config_id>` (one monster or
  gadget, by runtime id or the nearest of a group config, through `killall`'s kill), `kill gadget
  <gadget_id>` (official GM `KILL GADGET`: one a call, the scene's living one of that id with
  the lowest entity id, refused without HP), `killall` (`KillScope`, `kill_monsters`: the monsters in the player's view,
  or in a dungeon, with `all` or a group id the scene's or that group's, partners spared, through
  world-combat's `kill`, under `SUB_KILL_SELF` past limbo with `force`, or world-gadget's
  `kill_monster` for one without HP), `energy` (field
  team full, special energy gauges included), `hp <percent>` (each living field avatar set to
  that percent of its max HP) and `serverbuff add|del <buff_id>` (player-core's
  `AddServerBuff` intent pushed for the current avatar, with the buff row's own time, or its
  `DelServerBuff`).
- `commands/mod.rs`: The stock specs (`help`, `target`, `give`, `tp`, `spawn`, `prop`, `unlockmap`,
  `lockpoint`, `godmode`, `quest`, `quest-report`, `questblock`, `talk`, `team`, `heal`, `killall`, `mpblock`, `energy`, `hp`, `serverbuff`,
  `lockpoint`, `godmode`, `quest`, `quest-report`, `questblock`, `talk`, `heal`, `killall`, `mpblock`, `energy`, `hp`, `kill`, `serverbuff`,
  `kick`, `list`, `announce`, `mail`, `recharge`, `time`, `clock`, `suite`, `dynamicgroup`, `group`, `worktop`,
  `leveltag`, `dungeon`, `dungeonteam`, `dailytask`, `daily`, `permission`,
  `openstate`, `relog`, `chatban`, `avatar`, `talent`, `weather`, `grouplink`, `widget`, `train`, `abysswar`, `gcg`,
  `home`, `actdungeon`, `activity`, `fungus`, `fungustrain`, `expedition`, `mpplay`, `sceneplay`, `gallery`, `hideandseek`, `rankedmatch`, `irodori`, `chess`, `gacha`, `rolecombat`) and their parsers into `AdminOp` or an `AccountCall`; `quest_report`, the live
  report that both `quest-report` and a uid 0 `QuestReport` op print; `lockpoint <scene_id>
  <point_id...>` is custom, player-core's `relock_points`, undoing `unlockmap` on those points
  and answering how many of the distinct points it found unlocked;
  `dailytask set <daily_task_id...>` is custom, official GM `DAILYTASK CLEAR` then `ADD` through
  player-quest's `daily::set_by_gm`, stamped as today's refresh, and `dailytask claim` its
  `daily::claim_by_gm`, Katheryne's score talk; `daily refresh` is custom,
  player-core's `daily::force_refresh`, past a saved reset on a later day; `openstate` runs as a
  custom command, `all` as one
  `OpenStateUpdateNotify` of every stored state, `reset` back to what a fresh login opens, client-opened states kept; `relog` (alias `reconnect`) is custom too and
  sends the target a `ClientReconnectNotify`; `chatban <seconds> | off` is custom, setting
  player-core's `ChatBlock` to now plus the seconds or clearing it; `questblock unlock|normal` is custom, official GM
  `QUEST BLOCK UNLOCK|NORMAL` through coop's `unlock_quest_block` and `normal_quest_block`;
  `talk finish <talk_id>` is custom, player-quest's `talk::on_talk` with no NPC entity; `team set <avatar_id...>`
  is custom, the seam's `set_up_current_team` with the owned avatars in order; `avatar add <id>` is custom, player-core's `obtain`
  with the add notify, taking an English name too, refusing an unknown or already owned avatar
  and a player still on the born screen; `avatar level <id> <level>` is custom, official GM `BREAK`
  then `LEVEL` through player-core's `set_level_by_gm` on an owned avatar; `talent unlock <avatar_id> <count>` is custom, official
  GM `TALENT UNLOCK` by count through player-core's `unlock_constellations`, refusing a count below
  the unlocked ones; `clock <hour>[:<minute>]` is custom, official GM `PLAYER CHANGE_GAME_TIME`
  through world-scene's `set_game_time_by_gm`, refused to a co-op guest;
  `weather <climate> [forecasts]|clear` is custom, official
  GM `WEATHER` through world-scene's `force_climate` on the weather area the target stands in
  and `force_forecast` on that many of its forecasts,
  then world-gadget's `on_weather_change` on the target's scene (official GM does not);
  `grouplink` (with feature-exploration) is custom, official GM `GROUP_LINK` over 069's
  `group_link`, only for a target in its own world; `areaexplore <area_id> <points>|<percent>%` (with
  feature-exploration) is custom, official GM `AREA_EXPLORE` through 069's `set_points_by_gm`; `widget clearcd` (with feature-widget) is custom, 072's `cooldown::clear` on the target, and `widget catch <monster_id>` settles world-ability's `AvatarCaptureRequested` through the seam from the current avatar at the nearest such monster in view, answering its refusal, and `widget net <monster_id>` hands the seam's `capture_by_console` the slotted net's `WidgetCaptureAnimalReq` at such a monster;
  `train call` is custom, emitting world-ability's `PlayerTrainCalled` for the target;
  `abysswar start <level|region> <id>` is custom, player-quest's `set_abyss_war_state` at state 3;
  `gcg week <guest_id...>` (with feature-gcg) is custom, 074's `tavern::week::pin_guests`, a test
  hook pinning this week's weekly guests;
  `gcg level <invokation_level>` (with feature-gcg) is official GM `GCG_GROWTH LEVEL`, 074's
  `progress::gm_set_level`;
  `gcg deck <char_id,char_id,char_id> [action_card_id...]` (with feature-gcg) is custom, 074's
  `deck::gm::set_deck`, a test hook writing and activating a filled deck;
  `gcg duel <level_type> <level_id> [config_id]` (with feature-gcg) is custom, 074's
  `duel::start_by_console`, the start request a cat or board would send;
  `gcg hp <char_id|card_guid> <hp>`, `gcg dice <element...>` and `gcg hand <card_id>` (with
  feature-gcg) are official multi GM `TOKEN`/`KILL`, `DICE` and `HAND`, `GcgGmReq` on `gcg.duel.gm` for the target's active duel
  through `multi::gcg::gm_duel`, a refusal only logged;
  `home unlock_module <module_id>` (with
  feature-home) is custom, official GM `HOME UNLOCK_MODULE` through 075's `unlock_module`,
  with no module row check, and `home level <trust_rank>` is official GM `HOME LEVEL` through the
  seam's `home::set_level_by_gm`; `actdungeon
  effigy|effigy2|slab|amusement|chess|irodori|fungus|fungusplot` (`irodori <level_id> [--hard]
  [card_id...]`), with
  feature-activity, is custom, feature-activity's start
  checks then the seam's `enter_activity_dungeon` with point 0; `fungus capture <fungus_id> | cultivate <cultivate_id> <step>`, with
  feature-activity, is custom, official GM `FUNGUS_FIGHTER` over feature-activity's
  `capture_by_gm` and `cultivate_by_gm`; `activity score <activity_id> <amount> | setscorelimit
  <activity_id> <limit>`, with feature-activity, is custom, feature-activity's `add_score_by_gm`
  and `set_score_limit_by_gm` (official GM `ACTIVITY SETSCORELIMIT`); `fungustrain select | backup | clear`, with world-play
  and feature-activity, is custom, the seam's fungus training select, backup and snapshot clear;
  `expedition start <path_id> <avatar_id...> | recall
  <path_id> | reward <path_id>`, with feature-activity, is custom, feature-activity's path
  `start`, `recall` and `take_reward`, which no 7.2 request reaches; `sceneplay open <play_id> |
  close <play_id> | battle <play_id> <1|2|3|4> [progress]`, with world-play, is custom, official
  GM `SCENEPLAY` (`open` its `CREATE`, `ACTIVATE` and `OPEN` together) over the seam's
  `open_by_gm`, `close_by_gm` and `battle_by_gm`; `gallery start|stop <gallery_id>`, with
  world-play, is custom, official GM `GALLERY` (`start` its `INIT` and `START` together) over
  world-play's `gallery::start` and `gallery::stop` in the target's scene; `hideandseek start <map_id>|endstage|end`, with world-play
  and feature-activity, is custom, official GM `HIDE_AND_SEEK` over the seam's
  `start_hide_and_seek` and `running_play`, `end` leaving a settling play alone, and `hideandseek
  match <map_id> <match_id>` (ours) the seam's matched start for the world's players; `irodori
  flowerfinish <theme_id>`, with feature-activity, is custom, official GM `IRODORI FLOWER_FINISH`
  over feature-activity's `finish_flower_theme_by_gm`; `gacha reload`, with feature-gacha, is
  local, the seam's gacha `reload` on this game; `rolecombat win | reset`, with
  feature-role-combat, is custom: `win` is the seam's `win_act_by_gm`, a test hook settling the
  Theater act the player stands in, `reset` feature-role-combat's `reset_run`.
- `commands/scene.rs`: Custom `suite <group_id> <suite_id>` (official GM `GROUP_SUITE ADD_EXTRA`, a
  group loaded in the target's scene), `dynamicgroup reg <group_id>` (official GM `DYNAMICGROUP
  REG`, world-group's `register_dynamic_group` on a `dynamic_load` group of the target's scene, the
  target as owner), `group event <group_id> <EVENT_NAME> [params] [source]` (a script event raised
  on such a group, no official twin), `group droptag <group_id> <config_id> <drop_tag> [level]` (no
  official twin, world-gadget's `set_chest_drop_tag` on a standing common chest of such a group),
  `group setvar <group_id> <name> <value>` (official GM `GROUP SETVAR`, world-group's
  `set_variable`), `group reload <group_id>` (official GM `GROUP UNLOAD` then `LOAD`: `unload_group`
  then `find_or_load_group`), `group suite <group_id> <suite_id>` (official GM `GROUP REFRESH`,
  world-group's `refresh` to that suite, script `RefreshGroup`'s path), `worktop
  <config_id|entity_id> <option_id>` (world-gadget's `select_by_gm`, every check of
  `SelectWorktopOptionReq`; a config id must be unique among the scene's worktops), `leveltag <id>`
  (official GM `LEVEL_TAG CHANGE`, no cooldown, the target's own world only), `dungeon <id>`
  (official GM `DUNGEON`, the seam's `enter_by_gm`), `dungeonteam <id>` (no official twin,
  world-dungeon's `enter::candidate::form_by_gm` on the host) and `randtask <id>` (official GM
  `RANDTASK TRYCREATE`, the seam's `create_rand_task_by_gm`).
- `commands/time.rs`: The `time set <RFC 3339> | time shift <+-duration> | time reset` parser into a
  `Clock` op, which the router writes as the region's `clock/<region>` sdk setting.
- `exec.rs`: `exec`, one `AdminOp` on a player entity (grant, transfer, monster and gadget
  spawn, prop, godmode, quest, heal, custom), `ExecError` and its `AdminError` mapping. The
  grant runs under `ItemLimitType::GM`, as official GM does, and its reply names what each line
  lost. A spawned vehicle gadget is world-gadget's `create_player_vehicle`, owned by the
  target. `prop` sets every prop:
  a currency by granting or paying the difference, a debt through `CurrencyDebt`, persist stamina
  through world-combat's `change_avatar_stamina` on the current avatar (`change_stamina` without
  one) and temporary stamina as given. `godmode` inserts or removes
  world-combat's `GmInvincible` on the player. `quest` is player-quest's `force_accept` (gate
  skipped with `--force`) or `force_finish`, refused for a step that is not running, or for
  `quest clear <main_id>` `clear_parent` (official GM `QUEST CLEAR FATHER`), or for
  `quest finish-parent <main_id>` `force_finish_parent` (official GM `QUEST FINISH FATHER`).
  `heal` revives and refills every field avatar of the player through world-combat's `revive` and
  `heal` under `AddGm`. `unlockmap` is
  player-core's `unlock_all` on every scene of the scene table, quest doors left out, each
  point and area event in its own deferred call so the settle guard never drops one, then
  `open_all` on the map areas.
  `recharge` is feature-shop's `grant_product` (feature `feature-shop`), its refusal the retcode;
  `recharge battle-pass` grants the paid battle pass track.
- `frontend/chat.rs`: The chat frontend (feature `feature-social`): `ContactMessage`'s executor, one
  ordered worker per player and login with its `TargetMemory` (a line or answer from an ended
  login is dropped, a `Login` hook ends the old worker), the player's own permissions and text map, `split_reply` (500-character
  messages, at most 10), `contact_profile`, `ChatFrontend`.
- `frontend/gm_talk.rs`: `GmTalkReq` from a client mod (login's plugin registers it): a plain
  console line as the player, or a JSON `hello`, `run`, `avatars`, `items` or `quests` request, in
  `GmTalkRsp`.
- `frontend/mod.rs`: `run_line` (line grammar, `@uid` for targeted commands only, remembered target,
  local then remote lookup, permission check with `.others`, parse, then a flag's own node; a
  `Local` spec's args checked, then it or an `Account` call comes back for the frontend to run),
  `required`, `render`, `LineInput`, `LineResult`; `help` ends with the other plans' nodes the
  caller holds (`testing.widget.ignore_cd` with feature-widget).
- `frontend/serve.rs`: `R.game.{id}.admin.command` (a `QuestReport` op answered here before any
  player lookup), `R.game.{id}.admin.run`, `R.game.server.announce` and the 30 s command table
  refresh; `announce_notify`.
- `frontend/stdin.rs`: `run_stdin` (lines read on a plain thread) and `serve_with_stdin`, which the
  game binary and the all-in-one run; SIGTTIN is ignored, so a background read ends the reader.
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
