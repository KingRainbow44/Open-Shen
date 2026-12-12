# Changelog

Changes to the kept-stable surface of `open-shen`: config keys and their environment names,
`--config` and `--health`, metric names under `/metrics`, the server library shape, the game
builder, the plugin contract and broker subject names. Everything else the facade re-exports may
change in any commit. A plugin contract entry names the `PLUGIN_API` it applies to.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- The plugin contract (plugin API 1): `Plugin` with its `api` literal checked against
  `PLUGIN_API`; the `Registrar` methods `add`, `has`, `init_world`, `tick`, `react`,
  `on_notify`, `on_request`, `on_request_fallback`, `on_event`, `on_intent`, `on_player`,
  `login_notify` and `persist`; `HandlerCtx`, `Phase`, `PlayerPhase` and `LoginRank`.
- Persistence in the plugin contract (plugin API 1): `PersistEntry` with `SaveCx`, `DirtyCx` and
  `LoadCx`; `LoadCx::link` with its `LinkSlot`, the restore restart when a tag links an object no
  tag claimed, `SaveCx::unresolved` and `changed_on_entities`.
- The config file: `--config`, else `OPEN_SHEN_CONFIG`, else `./open-shen.toml`, with
  `OPEN_SHEN__SECTION__KEY` overrides whose values parse as TOML values.
- `[server]` (`region`, `id`, `shutdown_timeout_ms`), `[logging]` (`level`, `format` as `text`,
  `pretty` or `json`) and `[metrics]` (`enabled`, `listen`).
- `GET /metrics` in the Prometheus text format on every server, labelled `process`, `region` and
  `server_id`.
- `Registrar::finish`, which checks every handler is registered once, its `Registry` and
  `RegistryError` (plugin API 1).
- `[broker]`, `[crypto]`, `[resources]` and each server's own section: `[sdk]`, `[dispatch]`,
  `[gate]`, `[node]`, `[dbgate]` and `[game]` with its subsections.
- `--health`: exit 0 when the server answers its own `server.ping` within 2 s, else 1; sdk and
  dispatch have no ping, so theirs always exits 1 and `GET /healthz` is their check.
- `ping`, one `server.ping` request, and `ConfigDoc::set` and `ConfigDoc::remove`, the values a
  process forces or drops.
- The server library shape: `load_config(&ConfigDoc)` and `run(config, broker, shutdown)`.
- The `open-shen` binary: every server whose section is present, in one process on the in-process
  broker, sdk and dispatch on sdk's listener; each stage starts once the one before answers its
  pings, and a signal stops them from `Edge` to `Registry`; a file naming no server or
  `shutdown_timeout_ms = 0` exits 2, and so does `--health`.
- With a game planned, the all-in-one exits 2 on a `shutdown_timeout_ms` at or below the game's
  `save_drain_timeout_ms` plus 10 s; raise it above that.
- `[[dispatch.hotfix]]` is also read by the game, for `PlayerLoginRsp`'s version fields, and the
  game refuses to start on an unknown key or an empty or duplicate `version` there; a game
  deployed apart from dispatch needs the same entries in its own file.
- The game builder: `GameBuilder` with `new` (the core `world-scene` and `player-core` only),
  `stock` (plus `stock_plugins`), `add`, `without` and `build`, and `BuildError`
  (`CoreOmitted`, `OmittedButRequired`, `Command`, `Registry`); the game's own plugins and
  `game-seam` always register last.
- `GameBuilder::offline_op` and `BuildError::DuplicateOfflineOp`; the stock builder registers
  the `GrantItems` and `AuditResult` handlers, and an op whose kind has no handler is parked.
- The game's counters `open_shen_game_offline_ops_applied_total` and
  `open_shen_game_offline_ops_parked_total` (label `kind`) and
  `open_shen_game_offline_op_holds_total` (label `step`).
- `R.game.{id}.push.offline_op` with `OfflineOpNotify`, which the game answers by applying the
  player's queue.
- `[dbgate]` `max_blocks_per_save` (1000) and
  `max_node_hold_ms` (1000, capped at `[broker] request_timeout_ms`), each refused at 0.
- Game commands from plugins (plugin API 1): `Registrar::command`, taking a `WorldCommand` (an
  `open-shen-commands` tree whose runs are `WorldExec`) that runs on its target's world and exists
  only while its plugin does, with `target_uid` for its reply; `Registrar::permission`, taking a
  `&'static str` node the plugin checks outside any command and recording it as a
  `DeclaredNode` (with the plugin's name) for `help` to list.
  `BuildError::Command` holds a `CommandError`: `Tree` for a duplicate name or alias or a bad
  tree, `WorldNeedsTarget` for a plugin command with no target, and `UnparsedDeclaredNode` or
  `BadDeclaredNode` for a bad declared node.
- These commands are in every registry, so a plugin command can't reuse their names or
  aliases: the builtins `help` (`?`) and `target` (`t`), whose usage text comes from their
  command trees; the stock `announce`, `give` (`g`), `godmode` (`god`), `heal` (`h`), `kick`,
  `list` (`online`), `mail`, `mpblock`, `permission` (`perm`), `prop` (`setprop`), `quest`
  (`q`), `quest-report`, `questblock`, `recharge`, `spawn`, `team`, `time`, `tp` (`teleport`)
  and `unlockmap`; the core `player-core` plugin's `avatar`, `chatban`, `daily`, `lockpoint`,
  `openstate`, `relog` and `talent`, and `world-scene`'s `clock`; and `game-seam`'s `leveltag`.
- `GameServer::console`, `ConsoleHandle`, `run_stdin` (which takes the `ConsoleColor`) and
  `serve_with_stdin`: the game binary and the all-in-one read operator commands from stdin unless
  `[game.console] stdin = false`. SIGTTIN is ignored, so a server that is or later goes to a
  shell's background stops reading instead of stopping.
- `[game.console]`: `chat`, `stdin`, `contact_name`, `contact_avatar_id`, `contact_name_card_id`,
  `reply_timeout_ms`, `language` (a text map suffix such as `EN`; an unknown one exits 2) and
  `color` (`auto` or `never`, the terminal console's colors; `NO_COLOR` also turns them off).
- Broker subjects `R.game.{id}.admin.command`, `R.game.{id}.admin.run` and
  `R.game.server.announce`, and `CommandServersReq.names_only` on `R.node.command.servers`.
- The `feature-social` Cargo feature (in `full` through the new `all-logic`) and plugin, and
  `open_shen::feature::social`: the server contact (uid 99) first in every friend list; with
  `[game.console] chat`, lines sent to it run as console commands under the player's own
  permissions and are answered as chat lines from it.
- The `multi` Cargo feature (in `all-servers`) and `open_shen::servers::multi`. `[multi]` with
  `services`, `partitions`, `serve`, `cache_idle_ms` and `max_inflight`, the three numbers refused
  at 0, and broker subjects
  `R.multi.p<n>.<service>.alive`, `R.dbgate.multi.load`, `R.dbgate.multi.save` and
  `R.dbgate.multi.delete`.
- The broker subject `R.dbgate.multi.create`, a save that only inserts, so two multis never hand
  out the same blueprint share code. Update dbgate before multi: an older dbgate does not serve it.
- The `feature-mail` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::mail`. `[game.mail]` with `overflow_expire_days` (30), `overflow` (the
  bag overflow mail's `title`, `content` and `sender`), `overflow_by_reason` (`ActionReasonType`
  name to `MailExcelConfigData` id; an unknown name exits 2) and `[[game.mail.first_login]]`
  (`text` or `template`, `items`, `expire_days`; none by default, more than 50 items exits 2); a
  mail `title` over 300 bytes, `content` over 3000 or `sender` over 60 exits 2. The mailbox is
  read, starred, deleted and claimed through multi's `mail.list`, `mail.update` and `mail.claim`.
- The `SendMail` offline op (kind 4): the game relays it to multi's `mail.send` and counts it in
  `open_shen_game_offline_ops_applied_total`; a failed relay holds under the `step` label `relay`.
- The `feature-tower` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::tower`: the Spiral Abyss schedule, floor records, team select, floor star
  chests and the record handbook.
- The `feature-widget` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::widget`: widget slots, the quick slot list, cooldown groups, the lunch
  box, widget reports and background toggles, with `AllWidgetDataNotify` and the fireworks
  notifies in the login burst.
- The `feature-ugc` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::ugc`: stub answers for the UGC beatmap and UGC dungeon requests the
  protocol can route, with `UgcNotify` (publishing and share links closed) in the login burst.
- The `feature-role-combat` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::role_combat`: the Imaginarium Theater's current season, the cast pick
  starting a run and `RoleCombatDataNotify` in the login burst.
- The `admin` Cargo feature (in `all-servers`) and `open_shen::servers::admin`. `[admin]` with
  `listen` (`127.0.0.1:22400`), `max_message_bytes` (64 MiB, refused at 0) and
  `[[admin.tokens]]` (`name`, `token` or `token_env`, `permissions`); `[admin.tls]` with `dir`
  and `names`, required unless `listen` is a loopback address.
- The `open-shen` binary starts multi in its `Services` stage, after dbgate and before the game,
  when `[multi]` is present; a `[multi]` listing no `services` exits 2. The example file lists
  every multi service.
- The `open-shen` binary starts admin in its `Services` stage when `[admin]` is present. A
  non-loopback `[admin] listen` without `[admin.tls]` now exits 2 at config load, in the
  all-in-one and the lone admin alike, instead of 1 once started. In the all-in-one, so do
  tokens admin would refuse. The example file holds a
  commented `[admin]` on loopback with one `token_env` token.
- `[game.debug]` with `auto_born` (false): a login with no avatar is born as Aether named
  `Traveler`, skipping the born screen.
- Broker subject `R.dbgate.player.exists`.
- Multi reads `[resources]` and takes its mail cap and its friend, ask and blacklist caps from the
  pack's const table; `[multi.social]` `max_friends`, `max_asks` and `max_blacklist` (a count or
  `"unlimited"`) override the pack, 0 refused.
- The `feature-gacha` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::gacha`: wishes on banners opened by operator calendar entries, with the
  game storing wish records through dbgate's `gacha.append` and asking sdk's `authkey.issue` for
  the history page. `[sdk] gacha_history_days` (180, 0 lists everything) bounds sdk's
  `GET /gacha/record`, and a `gacha_record.html` in `static_dir` replaces its page.
- `open_shen::feature::achievement` behind the `feature-achievement` Cargo feature (in `full`
  through `all-logic`): achievements and the codex, with their rewards and login notifies.
- `open_shen::world::play` behind the `world-play` Cargo feature (in `full` through `all-logic`):
  scene galleries with their kinds and progress, and seal battles.
- The `feature-exploration` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::exploration`: area explore points, city reputation levels and claims, and
  the Adventurer's Handbook chapters, targets and enemy list, with the handbook and reputation
  notifies in the login burst.
- The `feature-shop` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::shop`: shops with goods limits, refresh cycles and rotating goods, the
  mall's recommend, package and crystal tabs, the battle pass on seasons opened by operator
  calendar entries, and recharge products whose client purchases are refused.
- `[sdk] pack_path` (`OPEN_SHEN__SDK__PACK_PATH`, a pack directory or `.zip`; the all-in-one
  defaults it to `[resources] path`): sdk lists the mcoin and card products' price tiers in USD
  from it, and a pack that fails to load stops sdk. A `price_tier.json` in `static_dir` must keep
  the `{{price_tiers}}` placeholder.
- The `feature-activity` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::activity`: activities opened by operator `activity` calendar entries, their
  conds, watchers and score rewards; `ActivityKind` (plugin API 1), `GameBuilder::activity_kind`
  and `BuildError::DuplicateActivityKind`.
- The `feature-gcg` Cargo feature (in `full` through `all-logic`) and plugin, and
  `open_shen::feature::gcg`: the card game's cards, decks, Invokation level and challenges, and
  duels hosted by multi over `R.multi.p<n>.gcg.duel.*` and `R.game.{id}.push.gcg`, with the
  `GcgSettle` offline op (kind 2) applied by the game.
- `[sdk] max_requests_in_flight` (`OPEN_SHEN__SDK__MAX_REQUESTS_IN_FLIGHT`, 32, refused at 0):
  how many `G.sdk.*` rpcs sdk answers at once, for `token.verify` and for every other rpc.
- The `plugins` Cargo feature (in `full`) and `GameBuilder::plugins`: the game loads the
  WebAssembly server plugins `[plugins] enabled` lists, calls them on its events, routes their
  GM commands under `plugin.<id>.<command>`, and counts events a full deferred queue dropped in
  `open_shen_plugin_deferred_dropped_total`. Without the feature, an `enabled` list is only
  warned about.

### Removed

- `GameServer::new` is no longer public: the stock server is built only through `GameBuilder`,
  and `open_shen_game::stock_registry` is gone.
- `[multi.social]` `chat_text_max_bytes`: a config setting it no longer loads; chat length is the
  official 80 characters.
- `[dbgate]` `max_blocks_per_delete`: a config setting it still loads, with a warning that the key
  is ignored, since the import no longer deletes blocks in batches.
