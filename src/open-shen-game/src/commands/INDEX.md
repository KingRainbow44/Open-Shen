# Index of `commands/`

Admin commands on the game server: the typed commands on the tree, the specs not yet on it as
legacy commands, the registry holding both, argument parsing with pack names, the dispatcher
every frontend awaits (`Console`).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `args.rs`: `tokenize` (quotes and `\"`), `ArgReader` (numbers, ranges, flags, ids or pack
  names through `Names`, the caller's language, else English), `ArgError`: the parsers of the
  specs not yet on the tree.
- `combat.rs`: Custom `kill self` (each living field avatar to 0 HP through world-combat's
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
- `give.rs`: `give <player> <item> [count]`, `mail <player> <title> <body> [<item_id>:<count>...]`
  with the named `limit`, `recharge <player> mcoin|card <product> | battle-pass`: their op builders.
- `handle.rs`: `ConsoleHandle` (also `RuntimeEnv.console`, so a world reaches it; a stdin line
  reads names in `[game.console] language`; the operator's `suggest` and `players` for the console
  editor), `not_serving` and `Console`, the game's `Dispatcher` every frontend awaits, refreshed
  from node's table, with `suggest` and a caller's `lang_of`; `TargetMemory`, a frontend's
  remembered target, and `TargetMemories`, the console's per uid; `NoPlayers`.
- `handler.rs`: `Handler` (`Op`, `Account` and `World` for typed commands, a spec by index, or
  another game's command), `OpBuilder`, `AccountBuilder`, the specs as `legacy` trees beside the
  typed commands, `prepare` (a built op or account call, a world command's canonical words as a
  `CustomOp` with its tree hash, a spec's raw words routed or checked for a `LocalRun`).
- `hooks.rs`: `GameHooks`, the dispatcher's hooks: `prepare` through `handler.rs`, `PackLookup` in
  the line's language, local runs off the async threads, the audit tracker with the reply
  deadline, each call of a fan-out on its own.
- `lookup/choices.rs`: `Choice` argument types for `PlayerProp`, `ClimateType`, `EventType`,
  `GCGLevelType`, `GCGDiceSideType` (`omni` too) and `ItemLimitType`, no `NONE` or `INVALID`, with
  their `*_of` read-backs.
- `lookup/mod.rs`: `PackLookup`, the `open_shen_commands::Lookup` over the pack's `NameIndex` in the
  caller's language then English: checked decimal ids, `Many` with a detail, closest names,
  completion of names by prefix, and of ids by decimal prefix for keys without names; a quest
  title resolves to its first sub quest, a running quest's title to each of its sub quests.
- `lookup/tables.rs`: The `NameKind`, table check (`SCENE_ARG` for points, `LEVEL_TYPE_ARG` for
  card game levels), completed ids and detail (rarity, code name, type) of each `LookupKey`.
- `mod.rs`: The stock specs (`help`, `target`,
  `lockpoint`, `quest-report`, `questblock`, `talk`, `team`, `killall`, `mpblock`, `energy`, `hp`, `kill`, `serverbuff`,
  `clock`, `suite`, `dynamicgroup`, `group`, `worktop`,
  `leveltag`, `dungeon`, `dungeonteam`, `dailytask`, `daily`,
  `openstate`, `relog`, `chatban`, `avatar`, `talent`, `weather`, `grouplink`, `widget`, `train`, `abysswar`, `gcg`,
  `home`, `actdungeon`, `activity`, `fungus`, `fungustrain`, `expedition`, `mpplay`, `sceneplay`, `gallery`, `hideandseek`, `rankedmatch`, `irodori`, `chess`, `gacha`, `rolecombat`) and their parsers; `stock_commands`, the typed commands in name order; `quest_report`, the live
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
  with the add notify, taking a name in the caller's language or English too, refusing an unknown or already owned avatar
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
  close <play_id> | battle <play_id> 1|2|3 | battle <play_id> 4 <progress>`, with world-play, is custom, official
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
  The spec types: `CommandSpec`, `TargetRule`, `SpecKind` (`Custom`, `Local`, `Builtin`),
  `CustomExec`, `LocalCheck`, `LocalExec`, `Builtin`, the `Commands` world resource, `CallerLang`
  (the language of the op a world runs, which `avatar` and `talent` read names in); `AccountCall`, `Executed` and `TargetChange` re-exported
  from the dispatcher.
- `permission.rs`: `permission set <account> <set> | replace <from> <to>`, account calls.
- `player_ops.rs`: `tp <player> <x> <y> <z> [scene]`, `prop <player> <prop> <value>`,
  `unlockmap <player>`, `godmode <player> on|off`, `heal <player>`, `kick <player>`.
- `quest.rs`: `quest accept <player> <quest> [force]`, `quest finish <player> <quest>`,
  `quest clear|finish-parent <player> <main_quest>`.
- `registry.rs`: `CommandRegistry` (the specs by name or alias in any case, `custom`, `visible_to`;
  every command as a tree, `typed`, `world_command`, `tree_hash`) and the build checks,
  `CommandError`.
- `remote.rs`: `command_info`, `reported` (every spec, and every typed command with its tree, for
  node), the `TargetRule` to `CommandTargetRule` conversion.
- `scene.rs`: Custom `suite <group_id> <suite_id>` (official GM `GROUP_SUITE ADD_EXTRA`, a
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
- `server.rs`: `list` and `announce <seconds> <text...>`, server-wide.
- `spawn.rs`: `spawn monster <player> <monster> [affix...]` with `x`, `lv` and `ah`, `spawn gadget
  <player> <gadget>` with `x` and `ah`, and the bounds the executor checks again.
- `testing.rs`: Test-only: a stub lookup, two players, a line run through one command, the check
  that a batch's subcommand nodes match `SPLIT_COMMANDS`, and the check that canonical lines parse
  back to the same arguments.
- `time.rs`: `time set <RFC 3339> | shift <+-duration> | reset` into a `Clock` op, which the router
  writes as the region's `clock/<region>` sdk setting.
- `world.rs`: A plugin's world command routed here: its canonical words parsed again with the
  target supplied (`canonical`, which the grant re-check shares), a tree hash from another build or
  none refused, then its `WorldExec` run.
