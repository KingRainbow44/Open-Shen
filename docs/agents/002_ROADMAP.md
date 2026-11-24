# Human - Roadmap

World first (Recommended)

This also means that writing `open-shen-client` is the first priority, so all future code can be integration tested with it.

Full split, deep plans

---

# Agent - Roadmap

The order in which the plans in this folder get built. `001_ARCHITECTURE.md` says what the pieces
are; this file says when. A milestone is finished when every plan task it lists is ticked, the Rust
gate passes, and every `**In-game:**` check the milestone names has been run against the patched
7.2 client and ticked in the `INDEX.md` of the folder holding the code.

## Rules for every milestone

- A plan is usually built in slices across several milestones. Each plan's Tasks section marks its
  tasks by stage; build only the stage the current milestone asks for.
- Work test-first, as `.claude/rules/testing.md` describes. The plan is the design step.
- One agent per plan at a time. Plans in the same milestone row with no dependency between them can
  be built in parallel; the "Depends on" section of each plan is the authority.
- The standing principles in `001_ARCHITECTURE.md` section 1 apply to every slice.
- A feature whose data is missing from the resource pack is blocked, not approximated. Record the
  block in the plan and move on. A single unknown value is not missing data: recover it from the
  7.2 client, else ship its configurable fallback and record the in-game check.
- A check stricter than the official server lands in the same milestone as the code it guards,
  behind a switch that is off by default.
- An in-game check needs the patched client from M0. A change verified only by unit tests is
  reported as not verified.

## M0: the client can reach us

The patched client is the test rig for everything after it, so it comes first.

| Plan | Slice |
|---|---|
| `077_CLIENT` | Committed key set, the patch built to order, deploy steps |
| `003_TYPES` | Whatever `077` needs |
| `004_CRYPTO` | Key loading and formats, so the committed keys are proven to match |

Exit: the 7.2 client starts with the patch, trusts the committed keys, and its HTTP requests arrive
at a local listener. Until `sdk` exists that listener can be anything that logs requests.

## M1: login, loading screen, walking

The whole distributed spine with an empty world. The largest milestone; most of it parallelises.

| Track | Plans |
|---|---|
| Protocol | `006_PROTOBUF_RUNTIME` (with the JSON inspector), `007_PROTOBUF_COMPILER` (per-version codec crates, live field remapping, runtime `.proto` loading), `008_PROTO_REPO` (stable cmd ids, each version's entity id shift), `009_PROTO_V72`, `010_INTERNAL_MESSAGES` (lock file, shared internal package) |
| Transport | `011_TRANSPORT_BROKER`, `012_TRANSPORT_BACKENDS` (in-process and socket hub with its shared-secret handshake; NATS may land in M6), `013_TRANSPORT_TUNNEL` (TLS streams) |
| Storage and data | `014_DATA_STORAGE`, `015_SAVE_FORMAT`, `016_RESOURCES_READER`, `017_RESOURCES_TABLES` (M1 tables), `018_RESOURCE_PACK` (first pack build) |
| Network edge | `005_KCP`, `026_GATE_SESSION`, `027_GATE_ROUTING` |
| HTTP edge | `023_SDK_ACCOUNTS` (failed-login limiter, Turnstile on registration), `024_SDK_ENDPOINTS`, `025_DISPATCH` (signed ticket, region Ec2b, the maintenance setting read from `sdk`'s settings table) |
| Region services | `028_NODE`, `029_DBGATE` |
| Game core | `020_ECS_CORE`, `021_ECS_PERSIST_MOVE`, `030_GAME_RUNTIME`, `031_GAME_LOGIN_SAVE`, `032_GAME_SEAM` (routing skeleton) |
| First logic | `039_WORLD_SCENE_CORE`, `040_WORLD_SCENE_AOI`, `041_WORLD_SCENE_ENTER`, `054_PLAYER_BASIC`, `056_PLAYER_AVATAR` (roster only), `057_PLAYER_TEAM_PROGRESS` (active team only) |
| Hosting | `022_SERVER_FACADE` (bootstrap with Prometheus `/metrics` on every server, all-in-one binary with a SQLite file per role, versioned plugin interface), `038_COMPOSE_DEPLOY` (dev compose, images published to GitHub Container Registry by a CI job on tags) |

Order inside M1: protocol and transport first, since everything links them; then the edges and
region services in parallel; then game core; then first logic.

Exit: a fresh account logs in, creates a character, reaches the open world, walks, logs out, logs
back in at the saved position. A second client sees nothing of the first yet. Every server answers
`/metrics`.

## M2: a world with things in it

| Plan | Slice |
|---|---|
| `018_RESOURCE_PACK` | The `ConfigEnvironmentZone` lookup (zone type 8) that 053's `CreateMonsterFaceAvatar` reads |
| `019_LUA` | All of it |
| `046_WORLD_GROUP` | Blocks, groups, suites, triggers, variables, persistence, and `persistent_extra` (members created outside suites, for 053's persistent `CreateMonster`) |
| `047_WORLD_GROUP_CHALLENGE` | What the catalogue's M2 challenge functions need: `DungeonChallengeRow`, `kind.rs` (`compose`), the challenge lifecycle in `mod.rs` and `timer.rs`, father and child challenges, the notifies, records, the trigger hook and 049's monster deaths, and the conditions whose inputs exist in M2 (`InTime`, `AllTime`, `KillCount`, `KillMonster`, `KillFast`, `TimeInc`, `TimeDec`, `Trigger`, `ChildSucc`, `ChildFail`, `Lua`; official never composes `UnnaturalCount`) |
| `048_WORLD_GADGET` | Chests, gather points, worktops, drop gadgets, platforms (`PlatformComp`, routes, point arrays and the route position the platform calls read), route simulation with `EVENT_PLATFORM_REACH_POINT`, `GearComp` start and stop values, `TalkState` and its notify, the gadget state begin time, and the gadget side of the context-gadget calls |
| `049_WORLD_MONSTER_NPC` | Spawning, NPCs, death pipeline without combat maths, a born type input on the group monster builder and monster routes (053's `CreateMonsterByConfigIdByPosByBornType` and `SetPlatformPointArray` on a monster); the `WorldSpawns` overlay behind its switch (off) is descoped from M2 into its own task |
| `053_SCRIPT_LIB` | Stage 1 functions, every catalogue row tagged M2 among them: the platform functions, the context-gadget calls with the gadget controller calls (053 `gadget.rs`) that give them a context gadget, and the challenge class |
| `055_PLAYER_ITEM` | Grant, pay, the bag notifies |
| `034_GAME_COMMANDS` | Registry, stdin and chat frontends, the starter commands, the pack's name index, routing to the game servers that registered a command |
| `035_ADMIN` | The `admin.proto` op subset (grant, teleport, spawn, set prop, custom), `Caller`, `AdminRouter::run` and its audit row, `R.game.{id}.admin.command`, `R.game.{id}.admin.run`, `R.game.server.announce` |
| `066_FEATURE_SOCIAL` | The server contact only: its friend list row, private chat to it and its pulled history (human, 2026-11-19) |

Exit: monsters and gadgets appear and disappear with distance, a chest opens and its items reach
the bag, gathered plants respawn, a trigger script fires.

## M3: combat

`042_WORLD_COMBAT_PROPS`, `043_WORLD_COMBAT_DAMAGE` (the extra sender check and hit damage cap
built, off), `044_WORLD_ABILITY_RUNTIME`, `045_WORLD_ABILITY_ACTIONS` (stage 1, and the S4
recompute built alongside combat behind a switch that is off by default),
`047_WORLD_GROUP_CHALLENGE` (the rest after M2: the conditions fed by 042, 043 and 044, which are
`Survive`, `DownLess`, `BeatenLess`, `DieLess`, `FrozenLess`, `GuardHp` and the damage, reaction
and shield counters, the subscription to 043's events, and `teamAbilityGroupList`), plus monster drops and engaged player tracking in `049`, which credits
every alerted player, each player whose last death it caused and the killer (`067` reads it later).

Exit: monsters take damage and die, skills and bursts work with energy, avatars die and revive,
drops land, an open-world challenge can be won and lost.

## M4: progression

`055_PLAYER_ITEM` (upgrades, use, expiring materials), `056_PLAYER_AVATAR` (levels, talents,
constellations, equip, the Masterless Stella Fortuna grant for a duplicate at constellation six,
and the 7.2-only avatar features: weapon skins, trace effects and levels 95 to 100, whose
messages enter the base schema with this milestone), `057_PLAYER_TEAM_PROGRESS` (presets, the 7.2
custom teams as backup teams under their 7.2 messages, waypoints, map),
`068_FEATURE_CRAFT` (with forge points and the 7.2 take-all forge request).

Exit: levelling, ascending and equipping change the numbers the client shows and the damage dealt;
waypoints unlock and teleport works; food heals and revives.

## M5: quests

`058_QUEST_CORE`, `059_QUEST_HANDLERS` (stage 1), `060_QUEST_TALK_TASKS`, `061_WATCHER`,
`053_SCRIPT_LIB` (quest-facing functions), and the mirror avatars designed in `056`, which quests
are the first to lend. Post-3.4 condition, exec and watcher trigger types are recovered from the
7.2 client and data as each one is reached, and marked as recovered.

Exit: the opening story chain is playable for as far as the pack has step data; the validation
command lists the quests it does not, and which unrecoverable type gates each one.

## M6: other players

`033_GAME_COOP_TRANSFER`, `036_MULTI_SERVICES` (partitioned by uid), `037_MULTI_MATCH_MP`,
`065_FEATURE_MAIL`, `066_FEATURE_SOCIAL`, `071_FEATURE_MATCH`, `035_ADMIN` (beyond M2's op
subset: TLS, the audit table, the maintenance command, dead-letter replay of offline operations),
`012_TRANSPORT_BACKENDS` (NATS), `038_COMPOSE_DEPLOY` (deploy and region compose), and the co-op
monster rescale on join in `049`.

Exit: two clients on two game servers behind NATS join one world, see and hit the same monsters,
chat, send mail, and the guest returns home when the host logs out.

## M7: instances

`050_WORLD_DUNGEON` (the official candidate-team flow for matched entry), `070_FEATURE_TOWER`.

Exit: a domain can be entered alone and matched, cleared, and its reward claimed for resin; an
abyss floor can be played and its stars recorded.

## M8 and later: leaves, in parallel

Any order, one agent each: `063_FEATURE_GACHA` (operator banner entries, the newer rules
recovered from the client), `064_FEATURE_SHOP` (battle pass seasons from an operator calendar
entry in `multi`), `067_FEATURE_ACHIEVEMENT`, `069_FEATURE_EXPLORATION`, `072_FEATURE_WIDGET`,
`074_FEATURE_GCG` with `076_GCG_ENGINE` and card game player-vs-player matching in `037` (arena
and activity match kinds answer with a stub), and the later stages of `045`, `053`, `059` and
`061`.

Last, because they lean on everything else: `062_FEATURE_ACTIVITY` (operator schedule entries,
the registration hook on the game builder), `051_WORLD_PLAY`,
`052_WORLD_HOME` with `075_FEATURE_HOME`, and the stub plan `073_FEATURE_UGC`.

## Final: the message catalogue

After every milestone above, one last multi-agent step: a systematic, component-by-component
analysis of which messages the server uses, built into one master artifact that later agents read
to recover any message from the client. Split the workspace by component (each server binary,
crate and feature), one agent per component, each listing every message its code sends, handles
or forwards: name, direction, the 7.2 cmd id and the fields it reads or writes, whether each is
mapped in `crates/open-shen-proto/v72`, and how it was recovered (or what blocks it). Two
adversarial reviewers check each component's list against the code, then a separate agent merges
the lists into the artifact and a final reviewer checks it against the protocol crate for gaps.
The artifact also names the recovery method per message (cmd id getter, writer tags, sender
match against an older client, logged packets) so the next recovery is mechanical.

## After the roadmap

Features newer than official 3.4, taken up only once every milestone above is closed. Each needs
its rules recovered from the 7.2 client (static and runtime analysis) and its server-only values
listed in `079_SERVER_DATA` before a plan is written:

- Imaginarium Theater: the season's rules, the cast and support characters, the acts and the
  `RoleCombatCoin` prop (sent as 0 today).
- Stygian Onslaught: its stages, difficulties, scoring and rewards.
- Stellar Reunion as 7.2 has it (reworked since 3.4): eligibility, sign-in, missions and their
  watchers, privileges such as the resin discount, built from the 7.2 messages and client.

## Progress

Agents append dated progress lines here, newest last, in the format `docs/agents/README.md` gives.

- [11-18-2026] (16:50:27) M1 exit seen in-game on the all-in-one with the patched 7.2 client: a
  fresh account logs in by password, finishes the born screen, walks the open world, logs out, and
  after a full server restart logs back in where it stood. `/metrics` answers with the game's
  player gauge at 1. Needed an all-zero `[[dispatch.hotfix]]` entry, see 025.
- [11-19-2026] (01:13:38) Human answer, "Catalogue wins": M2 now holds what the 053 catalogue tags
  M2. 048's M2 slice gains platforms and the gadget side of the context-gadget calls, 053's names
  the platform functions, the context-gadget calls with the `GadgetLuaCall` executor and the
  challenge class, and 047's catalogue-M2 slice (lifecycle, father and child challenges,
  notifies, records and the conditions with M2 inputs) moves from M3 into M2. The combat-fed
  conditions of 047 stay M3.
- [11-19-2026] (01:36:40) Review fix, "Catalogue wins" applied to every catalogue-M2 row of 053's
  "Unbuilt names by milestone": M2 also names 018's `ConfigEnvironmentZone` lookup, 046's
  `persistent_extra`, 048's route simulation, `GearComp` start and stop values, `TalkState` notify
  and state begin time, and 049's born type input and monster routes.
- [11-19-2026] (14:42:07) 053's `CloseClimateArea` and `ModifyClimatePolygonParamTable` move
  from M2 to M5 in the catalogue: they need 039's climate areas and meters, which come no earlier
  than M5 (053's "Unbuilt names by milestone").
- [11-19-2026] (23:11:12) Human request: a final step after M8, the message catalogue (above), a
  component-by-component multi-agent analysis of the messages the server uses, merged into one
  master artifact for recovering messages from the client.
- [11-22-2026] (11:33:43) M0 exit seen in-game on the all-in-one with the patched 7.2 client: the
  patch log names the fetched keys with 9 hooks patched, the server log shows the patch config,
  region list, SDK login and current region requests, and the door screen shows.
- [11-22-2026] (11:33:43) M1 regression run seen in-game on uid 100000005: teleported, walked,
  closed the client and logged back in on the same spot. `/metrics` shows 1 online player and a
  rising input counter. Fresh-account creation was not re-run (seen 11-18).
- [11-22-2026] (11:33:43) M2 exit seen in-game: camp 133001073 unloads out of range and loads
  once on return, `killall` on it makes chest 1761 openable and its loot reaches the bag, and a
  picked Mint respawns after `respawn_after_ms`. The locked chest was not captured before the
  kills, so the unlock was seen only from the prompt and the state notify.
- [11-22-2026] (11:33:43) M3 exit seen in-game: hilichurls take damage and die, Amber's skill and
  burst work with particles, camp drops land and pick into the bag, the team dies and revives at
  a waypoint with a third of its HP, and challenge 180 is won and lost. The fail banner was not on
  screen (the client was loading); the fail was seen in the log and the worktop returning.
- [11-22-2026] (12:00:05) M4 exit seen in-game on uid 100000005 with Amber: Hero's Wit to 20/20
  and the ascension to 20/40 raise HP, ATK and DEF on the attributes page; the Recurve Bow and
  two Gladiator pieces take ATK from 85 to 185 with the 2-piece bonus active; normal attacks go
  from 7 to 32 or more; waypoints 59 and 60 unlock with the toast, the map teleports between
  them and waypoint 6, and 60 stays unlocked after a relog; Sweet Madame heals exactly 22% plus
  1200. The equip button first refused with "Cannot equip during combat": the open menu pauses
  the client's combat checks. Teyvat Fried Egg revives to 101 HP instead of 100, a bug.
- [11-22-2026] (21:31:47) M5 exit, human-approved ("mark M5 off for now", full story run later):
  the prologue chain was played on uid 100000005 from 351 through 396, the end of Act III, with
  every parent finishing and the domains 1001, 1, 1003, 10, 2001 and 2002 settling. `quest-report
  --live` lists the 104 startable mains and names the missing data or unrecoverable type that gates
  each other one. Steps still forced from the console, each with a fix in flight: 39805 and 39806
  (an `ADD_QUEST_PROGRESS` made before its consumer is accepted is lost), 39808 (no chair lock
  handler), 38101 (dungeon quit order) and 46904 (469 has no accept data). The Holy Lyre repair
  page in 37903 and 38303 sticks client-side and needs a relog.
- [11-23-2026] (05:22:13) M6 exit run with two 7.2 clients on the multi-process stack behind NATS (node,
  dbgate, multi, sdk, dispatch, two games, gate, admin): clauses 1, 2, 4, 5 and 6 pass, 3 and 7
  fail. 1: node grants 100000005 on game 1 and 100000006 on game 2, NATS shows 9 connections.
  2: the friend request, accept and private chat cross servers and show once on each side; the
  offline line shows after B's relog, its unread badge was not captured. 3 fails: the mail
  crosses servers (`MailChangeNotify` and `ClientNewMailNotify` reach B without a relog) but
  no badge shows and the mailbox hangs on "Receiving Mail", because the 7.2 client opens it with
  cmd 8992, which the gate cannot decode. 4: A's apply, B's accept, A's transfer to game 2 and
  `WorldPlayerInfoNotify` all pass. 5: a camp hilichurl B had damaged kept its HP share on A's
  arrival with the maximum rescaled 736 to 1104, and a spawned hilichurl hit by both died on
  both. 6: the co-op line shows once on both. 7 fails its path: the 7.2 "exit to login" closes
  KCP with no logout request, so the server holds B for the two-minute reconnect window, then
  sends A `KICK_BY_HOST_LOGOUT` and node grants A on game 1, at its old spot. Setup: the
  compose Caddyfile's Caddy drops the `x-rpc-device_id` request header (underscores), so the
  password login fails with -3001 behind it; this run used a proxy that passes underscores.
- [11-23-2026] (05:22:13) M7 matched domain entry seen in-game with two clients on the all-in-one: A starts
  co-op matching at point 42 and becomes host, B's match finds A, B confirms and loads into A's
  world, A's team invite reaches B, B accepts, swaps an avatar, readies, and A's start puts both
  into dungeon 5008. Both see the Lv. 47 wave, `killall` settles it on both, and each claims the
  tree for 20 original resin; on return the tree lists both uids and offers neither a claim. The
  first start was refused with 170 (in transfer): when A became host its client was holding the
  domain panel open and deferred the in-place jump until that panel closed, and the server refuses
  every entry while that jump is unanswered. B's panel swap did not carry into the second
  team, which fielded B's co-op pair. The ley line blossom claim was not run.
- [11-23-2026] (08:36:38) M6 exit rerun of clauses 3 and 7 on the multi-process stack behind NATS,
  A on game 1 and B on game 2: both pass. 3: A's mail from Server chat reaches B without a relog
  (`MailChangeNotify`, `ClientNewMailNotify`), the red dot shows on B's mail icon, the mailbox
  opens on `GetAllMailNotify` 8992 answered by `GetAllMailResultNotify` page 1 of 1 and lists it,
  Claim All sends `GetMailItemReq` and adds 100 Mora, and Delete Read sends `DelMailReq` and
  empties the mailbox. 7: with A in B's world, B's "Exit to Login Interface" sends
  `PlayerForceExitReq`; game 2 logs A's transfer and "player 100000006 left: Logout" in the same
  input, A gets `KICK_BY_HOST_LOGOUT` at once and node grants A on game 1, at its old spot, with
  no two-minute hold. B logs in again alone on game 2.
- [11-23-2026] (08:36:38) M7 matched entry first-attempt rerun on the all-in-one: passes, twice. A
  becomes match host with its domain panel open, so its in-place jump stays unanswered; B
  matches, confirms, joins, accepts A's team invite, swaps Lisa for Bennett and readies; A's
  first Start replaces the unanswered entry and puts both into dungeon 5008 with retcode 0 and
  no `Retcode(170)`. B fields Bennett and Amber inside. After leaving the domain, B's co-op party
  in A's world was not the one it had before the domain.
- [11-23-2026] (11:22:41) M7 alone domain leg on the all-in-one (f06b7a695), one client at
  adventure rank 25 or above: PASS. Alone at point 42 the player enters 5008, touches the key
  (`DungeonChallengeBeginNotify`), clears it (`killall`, `DungeonChallengeFinishNotify` and
  `DungeonSettleNotify` success), sees the "Challenge Completed" banner and the 999 s leave
  countdown, and when that countdown runs out stands at the domain door. At the tree one
  condensed resin is spent (`GadgetInteractReq` CONDENSE) and the reward list pays twice the
  single claim. Quitting from the pause menu waits out the 30 s quit countdown, then returns
  the player to the door; a logout inside logs back in at the door. A timed run left to run out
  fails the challenge but neither settles nor moves the player, and the die prompt's "Abandon
  Challenge" leaves at once (`is_quit_immediately`).
- [11-23-2026] (11:22:41) M7 abyss leg on the all-in-one (f06b7a695, then 2feed1376), a second
  account with no stars: PASS. Floor 1 chamber 1 is entered with a chosen team at full HP and
  energy, the three star conditions show, a blessing lands on both avatars, the clear records
  three stars (`TowerFloorRecordChangeNotify`, the floor at 3/9), lists the chamber reward and
  moves 82051 to 3 of 72, also after a relog. Continue loads chamber 2; Leave for Now returns
  to the spire with the blessing gone and the overworld HP and energy back. The 210 s star
  greys at 90 s, a surrender ends the run and the menu shows none, and a failed chamber offers
  its blessing choice again without the old pick.
- [11-23-2026] (11:22:41) With the matched entry (05:22:13, 08:36:38) and both legs above, every
  M7 exit clause is now PASS in-game.
- [11-23-2026] (11:41:46) Final step: the message catalogue exists as plan 081, 1182 rows over
  1115 messages (906 mapped, 55 partial, 154 missing for 7.2) with recovery methods and gaps,
  checked by two reviewers per component and a final review against the protocol crate.
