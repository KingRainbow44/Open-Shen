# Index of `commands/`

Admin commands on the game server: the commands on the tree, the registry holding them, the pack
lookup their arguments resolve through, the dispatcher every frontend awaits (`Console`).

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `activity.rs`: With feature-activity, `actdungeon effigy|effigy2|slab|amusement|chess|irodori|fungus|fungusplot
  <player> ...` (`irodori <player> <level> [hard] [card...]`), a world command: feature-activity's
  start checks, then the seam's `enter_activity_dungeon` with point 0; the seam registers it with
  feature-activity's plugin.
- `activity_play.rs`: With world-play and feature-activity, world commands over the seam:
  `fungustrain select <player> <fungus,...> [<backup,...>] | backup | clear` (fungus training's
  select, backup and snapshot clear), `hideandseek start|match|endstage|end <player> ...` (official
  GM `HIDE_AND_SEEK` over `start_hide_and_seek` and `running_play`, `end` leaving a settling play
  alone, `match` the matched start for the world's players), `vintage booth <player> <entity>
  [<parent>:<config>:<slot>...] | hunt <player> <stage>` and `wintercamp snowman <player> <entity>
  [<parent>:<config>:<slot>...]` (the requests no 7.2 client sends); a pick or backup the training
  would skip without a word is refused first. The seam registers them with world-play's and
  feature-activity's plugins.
- `fishing.rs`: With feature-exploration, `fishing cast <player> <bait> [fish_entity_id]`
  (official GM `FISHING CAST`): world-gadget's `cast_by_gm` with the bag's bait; the seam
  registers it with feature-exploration's and world-gadget's plugins.
- `gcg.rs`: With feature-gcg, `gcg week|level|deck|duel|hp|dice|hand <player> ...`: 074's
  `pin_guests`, `gm_set_level` (official GM `GCG_GROWTH LEVEL`), `deck::gm::set_deck`,
  `start_by_console`, and `hp <player> char <id> <hp> [opponent]|card <guid> <hp>` (the
  character of the id on the target's side, the opponent's when it fields none, or with `opponent`
  the opponent's only), `dice` and `hand` as
  the multi GM `GcgGmReq` for the active duel through `multi::gcg::gm_duel`; the seam registers it
  with feature-gcg's plugin.
- `home.rs`: With feature-home, `home unlock_module <player> <module>` (official GM `HOME
  UNLOCK_MODULE`, no module row check) and `home level <player> <trust_rank>` (the seam's
  `home::set_level_by_gm`); the seam registers it with world-home's and feature-home's plugins.
- `line/handler.rs`: `Handler` (`Op`, `Account`, `Proto`, `Local` and `World` for this game's
  commands, `Plugin` for a server plugin's with feature `plugins`, or another game's command),
  `OpBuilder`, `AccountBuilder`, `ProtoBuilder`, `LocalBuilder`, `LocalRun` (a local command's args,
  or an untargeted plugin command for its service instance), `prepare` (a built op, account call or
  gate change, a world command's typed and canonical words as a `CustomOp` with its tree hash,
  another game's with the hash that game sent; for a tree-less peer's command, `Remote(None)`, its
  raw words, kept for one release).
- `line/hooks.rs`: `GameHooks`, the dispatcher's hooks: `prepare` through `handler.rs`, `PackLookup`
  in the line's language with the pack's `GroupIndex`, `locale` from the line's language through
  `Lang`, local runs off the async threads, the audit tracker with the reply deadline, each call of
  a fan-out on its own, `origin` read from the player's world, `same_world` through the login
  locator.
- `line/mod.rs`: `ConsoleHandle` (also `RuntimeEnv.console`, so a world reaches it; a stdin line
  reads names in `[game.console] language`; the operator's `suggest` and `players` for the console
  editor), `not_serving` and `Console`, the game's `Dispatcher` every frontend awaits, refreshed
  from node's table, with `suggest` and `lang_of`, a line naming no language sent in the console's;
  `TargetMemory`, a frontend's remembered target, and `TargetMemories`, the console's per uid;
  `NoPlayers`.
- `line/registry.rs`: `CommandRegistry` (every command as a tree, `world_command` with a targeted
  plugin command among them, `tree_hash` hashed once at build; `declare` for the plugins' nodes
  checked outside any command), `CommandError` (a world command with no target, a position under a
  world or remote handler or in a command with no target), `LiveCommands` (the registry a plugin
  reload rebuilds from the base commands, with a counter node's presence follows).
- `line/remote.rs`: `reported`, what node gets: the builtins without a tree, every command with its
  tree.
- `line/world.rs`: A plugin's world command routed here, a server plugin's answered by its world
  instance: parsed again with the target supplied (`parse`, which the grant re-check shares), from
  the sender's canonical words when its tree hash is ours, else from its typed words (quoted here
  when a tree-less peer sent them plain, kept for one release) in the caller's language, a line that
  doesn't parse answered by its error, naming the game when another build sent it, then its
  `WorldExec` run; `uid_of`, the uid a world command's reply names.
- `lookup/choices.rs`: `Choice` argument types for `PlayerProp`, `EventType`,
  `GCGLevelType`, `GCGDiceSideType` (`omni` too) and `ItemLimitType`, no `NONE` or `INVALID`, with
  their `*_of` read-backs.
- `lookup/groups.rs`: `GroupIndex`, each listed scene group's `GroupFacts` (suites, monster and
  gadget configs, variables) read at pack load, so `group` completes (any decimal id resolves, rand
  task and world spawn groups being unlisted) and `suite`, `group_config` and `group_var` check and
  complete against the line's `GROUP_ARG` when the index lists it.
- `lookup/mod.rs`: `PackLookup`, the `open_shen_commands::Lookup` over the pack's `NameIndex` in the
  caller's language then English: checked decimal ids, `Many` with a detail, closest names,
  completion of names by prefix (only the rows a narrowed key offers, in the caller's language
  when it has any of those, else English), and of ids by decimal prefix for keys without names; a
  quest title resolves to its first sub quest, a running quest's title to each of its sub quests.
- `lookup/tables.rs`: The `NameKind`, table check (`SCENE_ARG` for points, `LEVEL_TYPE_ARG` for
  card game levels), completed ids and detail (rarity, code name, type) of each `LookupKey`, and
  `offers`, the rows a narrowed key suggests and offers as closest names, while a typed id or name
  still resolves any row of its table: playable avatars, catchable monsters, fish baits (any item
  when the pack has none), fungus training dungeons, fungus plot dungeons, ranked match galleries,
  and gadgets but bullets and carried equipment for `spawn`.
- `mod.rs`: `stock_commands`, the commands no plugin gates, in name order; the `Commands` world
  resource; `AccountCall`, `Executed` and `TargetChange` re-exported from the dispatcher.
- `player/coop.rs`: `questblock <player> unlock|normal` (coop's `unlock_quest_block` and
  `normal_quest_block`) and `mpblock <player> <seconds>` (coop's `mp_block`, 0 lifting it), world
  commands of the game's own.
- `player/give.rs`: `give <player> <item> [count]` with the named `lv`, `asc` and `r` of a weapon
  (a `GrantWeaponOp`), `mail <player> <title> <body>
  [<item_id>:<count>...]` with the named `limit`, `recharge <player> mcoin|card <product> |
  battle-pass`: their op builders.
- `player/ops.rs`: `tp <player> <player|x y z [scene]>`, `tp <player> scene <scene>` (the scene's
  born point), `prop <player> <prop> <value>`, `unlockmap <player>
  [waypoints|statues|regions|domains|world]`, `godmode <player> on|off`, `heal <player>`, `kick
  <player>`.
- `player/team.rs`: `team set <player> <avatar...>`, the seam's `set_up_current_team` with the owned
  avatars in order, a world command of the game's own.
- `quest.rs`: `quest accept <player> <quest> [force]`, `quest finish|fail <player> <quest>`,
  `quest clear|finish-parent|rollback <player> <main_quest>`, `quest state <player> <quest>
  <unstarted|running|finished|failed>`, `quest content <player> <quest> <finish|fail> <index>
  <progress>`, `quest var <player> <main_quest> <index> <value>`, `quest global <player>
  <global_var> <value>`.
- `quest_report.rs`: `quest-report live [json]` with the named `main`, a local command, and
  `live_report`, the report it and a uid 0 `QuestReport` op both print.
- `role_combat.rs`: With feature-role-combat, `rolecombat win|reset <player>`, a world command:
  `win` the seam's `win_act_by_gm`, a test hook settling the Theater act the player stands in,
  `reset` feature-role-combat's `reset_run`; the seam registers it with feature-role-combat's
  plugin.
- `scene/combat.rs`: World commands on the tree. `kill <player> self` (each living field avatar to 0
  HP through world-combat's `change_hp` with `KILL_BY_MONSTER`, the current avatar last, so the wipe
  is not revivable), `kill <player> <entity_id>` and `kill <player> config <config_id>` (one monster
  or gadget, by runtime id or the one living member of a group config, through `killall`'s kill),
  `kill <player> gadget <gadget_id>` (one a call, the scene's living one of that id with the lowest
  entity id, refused without HP), `killall <player> [all | <group>] [force]` (`KillScope`,
  `kill_monsters`: the monsters in the player's view, or in a dungeon, with `all` or a group the
  scene's or that group's, partners spared, through world-combat's `kill`, under `SUB_KILL_SELF`
  past limbo with `force`, or world-gadget's `kill_monster` for one without HP), `energy <player>`
  (field team full, special energy gauges included), `hp <player> <percent>` (each living field
  avatar set to that percent of its max HP) and `serverbuff add|del <player> <buff>` (player-core's
  `AddServerBuff` intent pushed for the current avatar, with the buff row's own time, or its
  `DelServerBuff`). The seam registers `energy`, `hp` and `serverbuff` with world-combat's plugin,
  `kill` and `killall` with world-gadget's.
- `scene/mod.rs`: World commands on the tree. `suite <player> <group> <suite>` (an extra suite on a
  group loaded in the target's scene), `dynamicgroup reg <player> <group>` (world-group's
  `register_dynamic_group` on a `dynamic_load` group of the target's scene, the target as owner),
  `group event <player> <group> <event> [param1 [param2 [param3 [source]]]]` (a script event raised
  on such a group), `group droptag <player> <group> <config_id> <drop_tag> [level]` (world-gadget's
  `set_chest_drop_tag` on a standing common chest of such a group), `group setvar <player> <group>
  <variable> <value>` (world-group's `set_variable`), `group reload <player> <group>`
  (`unload_group` then `find_or_load_group`), `group suite <player> <group> <suite>` (world-group's
  `refresh` to that suite, script `RefreshGroup`'s path), `worktop <player> <config_id|entity_id>
  <option>` (`WorktopRef`, world-gadget's `select_by_gm`, every check of `SelectWorktopOptionReq`; a
  config id must be unique among the scene's worktops), `leveltag <player> <level_tag>` (no
  cooldown, the target's own world only), `dungeon <player> <dungeon>` (the seam's `enter_by_gm`),
  `dungeonteam <player> <dungeon>` (world-dungeon's `enter::candidate::form_by_gm` on the host) and
  `randtask <player> <rand_task>` (the seam's `create_rand_task_by_gm`); `presence` and
  `NOT_IN_A_SCENE`, shared with `scene/combat.rs`. The seam registers `leveltag` always, `suite`,
  `dynamicgroup` and `group` with world-group's plugin, `randtask` with world-group's and
  player-quest's, `worktop` with world-gadget's and `dungeon` and `dungeonteam` with
  world-dungeon's.
- `scene/play.rs`: With world-play, `sceneplay open|close <player> <play>` and `sceneplay battle
  <player> <play> <1|2|3> | 4 <progress>` (official GM `SCENEPLAY`, the seam's `open_by_gm`,
  `close_by_gm`, `battle_by_gm`) and `mpplay open|close|match <player> <play> | clear <player>`
  (official GM `MPPLAY`, the seam's mp plays and feature-match's `force_match_by_gm`); the seam
  registers both with world-play's, feature-match's and world-group's plugins, as feature-match
  holds and saves the play records, so a build with world-play but no feature-match has neither
  command.
- `scene/spawn.rs`: `spawn monster <player> <monster> [affix...]` with `x`, `lv` and `ah`, `spawn
  gadget <player> <gadget>` with `x` and `ah`, and the bounds the executor checks again.
- `server/gacha.rs`: `gacha reload`, with feature-gacha, a local command running the seam's
  `reload_region` on every game of the region, refused unless every game reloaded;
  `GameBuilder::assemble` adds it when feature-gacha's plugin is registered.
  Its summary and replies are Fluent messages in `command-gacha.ftl`, in the caller's locale.
- `server/mod.rs`: `list` and `announce <seconds> <text...>`, server-wide.
- `server/permission.rs`: `permission set <account> <set> | replace <from> <to>`, account calls.
- `server/plugin.rs`: With feature `plugins`, `plugin list | enable|disable|reload <id>` (node
  `command.plugin`), local commands running the plugin host's `run_console` on the plugins of this
  process, every role's.
- `server/proto.rs`: `proto remap <version> <Message>.<field>=<number>... | clear <version> | load
  <version> <dir>`, gate changes through the router's `proto_op`, each subcommand needing only the
  admin API's node of its request.
- `server/time.rs`: `time set <RFC 3339> | shift <+-duration> | reset` into a `Clock` op, which the
  router writes as the region's `clock/<region>` sdk setting; a shift is an optional sign, then the
  duration argument's own form (`90`, `1h30m`), in milliseconds.
- `testing.rs`: Test-only: a stub lookup, two players, a line run through one command (a world
  command's args, or run on a world), the args (and with `parsed_with_handler` the handler) a line
  parses to, a line's canonical form with its target, `run_world` on a world for a world command
  (`run_world_styled` for its styled lines), the check that a batch's subcommand nodes match
  `SPLIT_COMMANDS` (for a built tree too), the check that canonical lines parse back to the same
  arguments, what completion offers at a line's end (`suggested`), the nodes a line needs
  (`line_required`) and the check that they are the ones its op needs for every op a command
  builds, and the avatar fixture pack with its unborn and born worlds.
- `widget.rs`: With feature-widget, `widget clearcd <player>` (072's `cooldown::clear`), `widget
  catch <player> <monster>` (world-ability's `AvatarCaptureRequested` settled through the seam from
  the current avatar at the nearest such monster in view) and `widget net <player> <monster>` (the
  slotted net's `WidgetCaptureAnimalReq` through the seam's `capture_by_console`); the seam
  registers it with feature-widget's and world-gadget's plugins.
