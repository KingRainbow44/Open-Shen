# Index of `crates/`

The server's internal libraries, one `open-shen-<name>` crate per folder; user-exposed code lives
in `src/`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `open-shen-admin-api/`: The admin server's gRPC schema, `open_shen.admin.v1`, with its prost
  and tonic code; shared by the admin server and the CLI only.
- `open-shen-bootstrap/`: Process plumbing every server binary shares: TOML config with
  environment overlay, logging, metrics, signal shutdown, HTTP serving.
- `open-shen-command-dispatch/`: Runs parsed command lines for every frontend: the target, the
  router or a local run, the audit rows the router never writes, other games' commands; generic
  over the game's handler through its hooks.
- `open-shen-commands/`: The pure command tree: builder, parser, permissions, suggestions, usage,
  help, styled replies and the flat wire form; no game types.
- `open-shen-common/`: The `open_shen.common` internal protobuf package and its conversions to
  `open-shen-types`.
- `open-shen-crypto/`: Region and session XOR pads, Ec2b, RSA key loading and signing, Argon2id.
- `open-shen-data/`: Storage for sdk and dbgate: SQLite, Postgres and MySQL on sqlx, MongoDB,
  schema migrations, row models, the sealed blob frame.
- `open-shen-ecs/`: The `bevy_ecs` foundation: allowed subset, ids, outbox, signals, clocks,
  timers, RNG, seam components, plugin contract, persistence and player moves.
- `open-shen-feature-achievement/`: Achievements and the Archive: a watcher per achievement,
  achievement and goal rewards, codex unlocks, kill counts and viewed marks.
- `open-shen-feature-activity/`: Limited-time activities: records opened by operator calendar
  entries, open and activity conds, activity watchers, score rewards, exhibition values, kind
  hooks and stubs.
- `open-shen-feature-craft/`: Crafting: cooking, the cooking pot's compound queues, forging with
  forge points, combine and conversion.
- `open-shen-feature-exploration/`: Open-world exploration, player side: area explore points,
  city reputation levels and claims, the Adventurer's Handbook chapters, targets and enemies.
- `open-shen-feature-gacha/`: Wishes: banners run by operator calendar entries, pity and the roll,
  Capturing Radiance, the wish request, Epitomized Path, wish records and the history authkey.
- `open-shen-feature-gcg/`: The card game, player side: owned cards, decks and their packets, cards
  from items, Invokation level and exp, level challenges and the settle, the duel link to multi.
- `open-shen-feature-home/`: The Serenitea Pot, player side: realms, formulas, suites and music,
  trust rank rewards, realm currency and companionship exp, furniture crafting, companions, wood.
- `open-shen-feature-mail/`: Mail: the cached mailbox, the client's mail requests and badge,
  first-login and bag overflow mails.
- `open-shen-feature-match/`: Matchmaking, player side: the match state and its packets, calls to
  multi, general match bans, drafts, the mp play and scene play records.
- `open-shen-feature-reunion/`: Stellar Reunion, player side: eligibility and activation, the
  daily sign-in, the mission watchers and breakpoints, and the resin privilege (plan 084).
- `open-shen-feature-role-combat/`: The Imaginarium Theater, player side: the current season, the
  cast pick starting a run, the run's save part and `RoleCombatDataNotify`.
- `open-shen-feature-shop/`: Shops and goods limits, the battle pass run by operator calendar
  entries, and recharge products granted only by admin.
- `open-shen-feature-social/`: Social: friends, requests, the blacklist, profiles, the
  showcase and private chat through multi, and the server contact in every friend list.
- `open-shen-feature-tower/`: The Spiral Abyss, player side: schedules, floor records and stars,
  the monthly rollover, team select, floor star chests, the record handbook.
- `open-shen-feature-ugc/`: UGC stubs: music game beatmap and UGC dungeon editor requests
  answered "not found" or "not open", `UgcNotify` at login.
- `open-shen-feature-widget/`: Gadgets in the bag, player side: quick-use and attach-avatar
  slots, the 7.2 quick slot list, cooldown groups, use plans, anchor points, detectors, fireworks.
- `open-shen-gcg-engine/`: The card duel (Genius Invokation) as a pure, deterministic state
  machine: dice and costs, phases, operations, damage and reactions, the message log.
- `open-shen-i18n/`: Player and operator text from the Fluent files under the repository's
  `locales/`: `Locale`, its BCP 47 tags, lookups with arguments and the en-US fallback.
- `open-shen-kcp/`: The client's KCP variant as a sans-IO server library the gate drives.
- `open-shen-lua/`: The `mlua` wrapper for scene, block, group, gadget and quest scripts: sandbox,
  script cache, one `Vm` per world task.
- `open-shen-player-core/`: The player side's core logic: profile, props, audits, open states,
  the daily reset, `PlayerEvent` and the shared player intents.
- `open-shen-player-quest/`: Player quests: sub and parent quests, chapters, quest and global
  vars, the op queue, the startability gate, quest notifies and the quest save part.
- `open-shen-player-watcher/`: Player watchers: the progress engine behind every "do X, N times"
  goal, global watchers with their predicates, push tips and the watcher save part.
- `open-shen-plugin-host/`: The WebAssembly plugin host: engine, compile cache, manifests,
  capabilities, locked-down WASI, instances, the fault breaker and the host imports.
- `open-shen-plugin-proto/`: The base-schema messages for guest plugins, re-exported from the
  generated `open-shen-proto-base`; builds for `wasm32-wasip2`.
- `open-shen-proto/`: The client protocol submodule: facade, base crate and one crate per client
  version.
- `open-shen-protobuf-compiler/`: Build-script code generator over protox: base, version, facade
  and internal crates; runtime schema loading behind its `runtime` feature.
- `open-shen-protobuf-fixtures/`: Test-only crates that run the compiler over synthetic schemas.
- `open-shen-protobuf/`: Wire runtime generated messages call into: `Reader`, encode, `Message`,
  `DecodeError`, unknown fields with their version origin and base `CARRIER_FIELD`, masks,
  reflection, JSON.
- `open-shen-resources/`: Resource pack reader and typed tables: `pack.toml` pin, `Table`,
  `ResourcePack`.
- `open-shen-script-feature-activity/`: The feature-activity binding crate: the schedule read,
  activity push tips, treasure seelie day and exhibition `ScriptLib` functions.
- `open-shen-script-feature-exploration/`: The feature-exploration binding crate: the blossom,
  city and offering level and Aranara `ScriptLib` functions on the scene owner's records, and
  `StopFishing`.
- `open-shen-script-feature-ugc/`: The feature-ugc binding crate: the five custom dungeon
  `ScriptLib` reads, answering official with no current custom dungeon.
- `open-shen-script-feature-widget/`: The feature-widget binding crate: the widget slot, detector
  cooldown and capture tag `ScriptLib` functions.
- `open-shen-script-player-quest/`: The player-quest binding crate: the quest state read and
  quest progress `ScriptLib` functions.
- `open-shen-script-world-ability/`: The world-ability binding crate: the skill lock, server
  global value, ability value and global value update `ScriptLib` functions.
- `open-shen-script-world-dungeon/`: The world-dungeon binding crate: the scripted dungeon
  success and fail, and `GetDungeonId`.
- `open-shen-script-world-gadget/`: The world-gadget binding crate: gadget state, create,
  interact and worktop `ScriptLib` functions.
- `open-shen-script-world-home/`: The world-home binding crate: `UpdateStakeHomePlayRecord`,
  -1 until a home group record can exist.
- `open-shen-script-world-play/`: The world-play binding crate: the gallery, seal battle,
  multistage and tower defense `ScriptLib` functions.
- `open-shen-script/`: The core script crate: the `ScriptLib` table, the binding API, the
  function catalogue, stubs and the nested `ExecuteGroupLua`.
- `open-shen-transport/`: The message broker: server identities, subjects, envelope header, typed
  routes, `Broker` with hub and in-process backends.
- `open-shen-types/`: Ids, values and enums every crate shares: id newtypes, entity id, math,
  retcodes, session values, permission sets.
- `open-shen-world-ability/`: Abilities: instances and embryos, modifiers and states, global and
  override values, the ability invoke stream, client init, ability sync for late joiners.
- `open-shen-world-combat/`: Creature combat state: fight props from `PropSources`, HP and its
  guards, life state, energy, in-scene stamina, the combat save parts.
- `open-shen-world-dungeon/`: Dungeons: definitions and pass rules, one instance per dungeon
  scene, entering, quitting and restarting, revives and way points, settle and its countdown.
- `open-shen-world-gadget/`: Gadgets: spawning from group members, states, interact checks,
  chests, world drops and pickup, gather points with respawn, worktops, the gadget save part.
- `open-shen-world-group/`: Groups: block save units, load and unload around anchors, suites,
  triggers on the world `Vm`, variables, timers, tides, regions, group saves.
- `open-shen-world-home/`: The home world: arrangements and their validation, comfort, trust rank,
  modules, edit mode, visitors, companion and animal spawns, plant fields, picture frames and the
  weekend merchant, the home save parts.
- `open-shen-world-play/`: Scene minigames: galleries (start, prepare, stop, progress, the kind
  table, the luminance stone kind, the interrupt and info requests), seal battles and multistage
  plays (char amusement, mechanicus).
- `open-shen-world-scene/`: World state and scenes: entity ids, spawn and despawn, sight and
  views, scene entry and the scene team, peers and authority, combat invocation routing, movement,
  game time, scene save parts.
