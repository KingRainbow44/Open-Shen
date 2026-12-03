# Open Shen

## Resources

Reference the `Local Path Index` if available for local clones of:

- Dimbreath/animegamedata2 (GitLab)
- Grasscutters/Grasscutter
- Havesten/hk4e-sources
- KitsukiDev/hk4e-patch-universal
- Magix-Archive/Starlight
- MeChen618/AstaPS
- MeChen618/AstaPS-Resource
- RinoPaw/Genshin-Reverse
- kitkat-multiverse/Starlight (newer than the Magix-Archive copy, and it has game logic)
- kitkat-multiverse/Starlight-Patch
- kitkat-multiverse/Starlight-Protocol (GitLab)
- wkavenger/hk4e-api

You are also granted more private local resources. See local instructions for details.

## How to use these plans

1. Read `001_ARCHITECTURE.md` in full. It is the contract every plan follows, and its standing
   principles (section 1) settle any detail a plan does not spell out.
2. Read `002_ROADMAP.md` to find the current milestone and which slice of which plan it needs.
3. Read the plan for your crate, and every plan its "Depends on" section names.
4. Build test-first from the plan's Tasks list, ticking tasks and appending dated progress lines.

A plan's "Open questions" are for the human. Do not answer them by guessing; ask.

## Plans

| File | Builds | Covers |
|---|---|---|
| `001_ARCHITECTURE.md` | every crate and server | The contract: decisions, crate graph, topology, ECS subset, seam mechanisms, plan sections |
| `002_ROADMAP.md` | all | Milestones M0 to M8 and which plan slices each one builds |
| `003_TYPES.md` | `open-shen-types` | ID newtypes, version-neutral entity ids, math, shared enums, retcodes, permission sets with negation |
| `004_CRYPTO.md` | `open-shen-crypto` | Ec2b derived per region, RSA, MT19937-64 session pads, XOR stream, password hashing |
| `005_KCP.md` | `open-shen-kcp` | The client's KCP variant and its handshake |
| `006_PROTOBUF_RUNTIME.md` | `open-shen-protobuf` | Wire codec, message trait, unknown fields, field masks, JSON inspector |
| `007_PROTOBUF_COMPILER.md` | `open-shen-protobuf-compiler` | Schema parsing, base to version correlation, generated code shape, per-version codec crates, live remapping, runtime `.proto` loading |
| `008_PROTO_REPO.md` | `open-shen-proto` | The protocol repository and submodule crate: layout, manifest, port, version detection, stable cmd ids, per-version entity id shift |
| `009_PROTO_V72.md` | `open-shen-proto` | Producing the 7.2 schema |
| `010_INTERNAL_MESSAGES.md` | `open-shen-common`, every crate with a `proto/` folder | Internal schema rules: packages, naming, evolution, save blobs, lock file, shared internal package |
| `011_TRANSPORT_BROKER.md` | `open-shen-transport` | Broker API, subjects, envelope, request and reply, the subject catalogue |
| `012_TRANSPORT_BACKENDS.md` | `open-shen-transport` | NATS, socket hub and in-process transports |
| `013_TRANSPORT_TUNNEL.md` | `open-shen-transport` | The gate to game tunnel over TLS |
| `014_DATA_STORAGE.md` | `open-shen-data` | Storage interface, SQLite and Postgres backends, tables, migrations |
| `015_SAVE_FORMAT.md` | `open-shen-data`, `open-shen-game` | Player, block and home blobs, versioning, offline operations |
| `016_RESOURCES_READER.md` | `open-shen-resources` | Resource pack reader and loading strategy |
| `017_RESOURCES_TABLES.md` | `open-shen-resources` | Typed tables, lookup API, pure formulas |
| `018_RESOURCE_PACK.md` | the resource pack repository | Pack format, build tool, name maps, server overlay |
| `019_LUA.md` | `open-shen-lua` | VM wrapper, sandbox, script cache, group script extraction |
| `020_ECS_CORE.md` | `open-shen-ecs` | ECS subset, ids, outbox, events and intents, timers, shared components, plugin contract |
| `021_ECS_PERSIST_MOVE.md` | `open-shen-ecs` | Persistence registry, dirty tracking, moving a player between worlds |
| `022_SERVER_FACADE.md` | `open-shen`, `open-shen-bootstrap` | Config, logging, shutdown, server shape, builder, all-in-one binary |
| `023_SDK_ACCOUNTS.md` | `open-shen-sdk` | Accounts, permissions, tokens, creation paths, bans |
| `024_SDK_ENDPOINTS.md` | `open-shen-sdk` | HTTP endpoint groups the client calls |
| `025_DISPATCH.md` | `open-shen-dispatch` | Region list, current region, gate selection, signed gate ticket, maintenance setting |
| `026_GATE_SESSION.md` | `open-shen-gate` | KCP sessions, framing, keys, version detection, decode and encode |
| `027_GATE_ROUTING.md` | `open-shen-gate` | Token and login flow, tunnel use, kick, transfer re-pointing |
| `028_NODE.md` | `open-shen-node` | Registry, online map, login arbitration, game server choice |
| `029_DBGATE.md` | `open-shen-dbgate` | Load and save operations over the broker |
| `030_GAME_RUNTIME.md` | `open-shen-game` | World tasks, handler dispatch, settle loop, outbox flush, tick |
| `031_GAME_LOGIN_SAVE.md` | `open-shen-game` | Login sequence, save queue, logout, offline operations |
| `032_GAME_SEAM.md` | `open-shen-game` | Event and intent routing, bridges, transactions, cached facts |
| `033_GAME_COOP_TRANSFER.md` | `open-shen-game` | Co-op, player transfer, home visits |
| `034_GAME_COMMANDS.md` | `open-shen-game` | Chat and terminal commands |
| `035_ADMIN.md` | `open-shen-admin`, `open-shen-admin-api`, `open-shen-cli` | gRPC admin API, its CLI, the admin operation catalogue |
| `036_MULTI_SERVICES.md` | `open-shen-multi` | Mail, social, offline messages, global activity state |
| `037_MULTI_MATCH_MP.md` | `open-shen-multi` | Co-op directory, matching, card game rooms |
| `038_COMPOSE_DEPLOY.md` | `resources/`, `docs/wiki/` | Docker images, compose files, wiki outlines |
| `039_WORLD_SCENE_CORE.md` | `open-shen-world-scene` | World and scene state, entities, authority, time, weather, tags |
| `040_WORLD_SCENE_AOI.md` | `open-shen-world-scene` | Visibility grid and view diffing |
| `041_WORLD_SCENE_ENTER.md` | `open-shen-world-scene` | Enter-scene handshake, transfer, scene team |
| `042_WORLD_COMBAT_PROPS.md` | `open-shen-world-combat` | Fight properties, HP, energy, life state |
| `043_WORLD_COMBAT_DAMAGE.md` | `open-shen-world-combat` | Hit intake and validation, kills, buffs, reactions |
| `044_WORLD_ABILITY_RUNTIME.md` | `open-shen-world-ability` | Abilities, modifiers, invoke stream |
| `045_WORLD_ABILITY_ACTIONS.md` | `open-shen-world-ability` | Action, mixin and predicate families |
| `046_WORLD_GROUP.md` | `open-shen-world-group` | Blocks, groups, suites, triggers, variables, group persistence |
| `047_WORLD_GROUP_CHALLENGE.md` | `open-shen-world-group` | Challenges and group-level dungeon conditions |
| `048_WORLD_GADGET.md` | `open-shen-world-gadget` | Gadget kinds, interaction, chests, gathering |
| `049_WORLD_MONSTER_NPC.md` | `open-shen-world-gadget` | Monsters, NPCs, animals, spawn tables |
| `050_WORLD_DUNGEON.md` | `open-shen-world-dungeon` | Dungeon scenes, settle, tower floor runtime |
| `051_WORLD_PLAY.md` | `open-shen-world-play` | Galleries and multistage plays |
| `052_WORLD_HOME.md` | `open-shen-world-home` | The home world |
| `053_SCRIPT_LIB.md` | `open-shen-script`, `open-shen-script-<provider>` | `ScriptLib` core and per-provider bindings, their staging |
| `054_PLAYER_BASIC.md` | `open-shen-player-core` | Player entity, profile, properties, open states, daily reset |
| `055_PLAYER_ITEM.md` | `open-shen-player-core` | Items, equipment entities, grant and pay, item use |
| `056_PLAYER_AVATAR.md` | `open-shen-player-core` | Avatar roster and upgrades, equip relations |
| `057_PLAYER_TEAM_PROGRESS.md` | `open-shen-player-core` | Teams, scene progression records, dungeon records |
| `058_QUEST_CORE.md` | `open-shen-player-quest` | Quest state model and engine |
| `059_QUEST_HANDLERS.md` | `open-shen-player-quest` | Cond, content and exec handler families |
| `060_QUEST_TALK_TASKS.md` | `open-shen-player-quest` | Talk, giving, daily and random tasks, story co-op |
| `061_WATCHER.md` | `open-shen-player-watcher` | Watcher progress engine and push tips |
| `062_FEATURE_ACTIVITY.md` | `open-shen-feature-activity` | Activity framework and schedule; individual activities stubbed |
| `063_FEATURE_GACHA.md` | `open-shen-feature-gacha` | Banners, pity, rolls, history |
| `064_FEATURE_SHOP.md` | `open-shen-feature-shop` | Shops, battle pass; recharge stubbed |
| `065_FEATURE_MAIL.md` | `open-shen-feature-mail` | Player mailbox |
| `066_FEATURE_SOCIAL.md` | `open-shen-feature-social` | Friends, profiles, chat |
| `067_FEATURE_ACHIEVEMENT.md` | `open-shen-feature-achievement` | Achievements and codex |
| `068_FEATURE_CRAFT.md` | `open-shen-feature-craft` | Cooking, forging, combine, compound |
| `069_FEATURE_EXPLORATION.md` | `open-shen-feature-exploration` | Blossoms, offerings, reputation and other exploration records |
| `070_FEATURE_TOWER.md` | `open-shen-feature-tower` | Spiral abyss progress |
| `071_FEATURE_MATCH.md` | `open-shen-feature-match` | The player's matching state |
| `072_FEATURE_WIDGET.md` | `open-shen-feature-widget` | Widgets |
| `073_FEATURE_UGC.md` | `open-shen-feature-ugc` | Stub: custom dungeons and shared content |
| `074_FEATURE_GCG.md` | `open-shen-feature-gcg` | Card game decks and progression |
| `075_FEATURE_HOME.md` | `open-shen-feature-home` | The player's side of the home |
| `076_GCG_ENGINE.md` | `open-shen-gcg-engine` | Card duel simulation and AI |
| `077_CLIENT.md` | `src/open-shen-client`, `resources/keys/` | The client patch DLL and the committed key set |
| `078_SHELVED_ITEMS.md` | nothing | Designs the human set aside, with what would bring each back |
| `079_SERVER_DATA.md` | nothing | Hub for server-side-only data gaps and the packets that would rebuild them |
| `080_QUEST_ACCEPT_AUDIT.md` | `open-shen-player-quest`, the resource pack overlay | Wrong-shape accept chains: measurements, offline rules, `Curated` rows, recording moments, the shape check |
| `081_MESSAGE_CATALOGUE.md` | nothing | Every client message the server uses, per component: 7.2 id, fields, state, recovery method, gaps |
| `082_FEATURE_ROLE_COMBAT.md` | `open-shen-feature-role-combat` (not built) | Imaginarium Theater: the 7.2 messages, client tables and run state recovered, the design |
| `083_FEATURE_LEY_LINE.md` | `open-shen-feature-activity` (not built) | Stygian Onslaught: the 7.2 messages, client tables and settle recovered, the design |
| `084_FEATURE_REUNION.md` | `open-shen-feature-reunion` | Stellar Reunion: official 3.4's server side over the 3.4 tables 7.2 ships, the 7.2 shapes recovered, the V2 gaps |
