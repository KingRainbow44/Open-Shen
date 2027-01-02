# Human - Server Data

For the avatars, the **client recovery** is the best way for that.

*For other things, such as the upcoming features for future quests, Lua groups, etc.* **make
careful note of how to recover them** from __server-side data__.

"Note what packets we would have to record and how to record the data in each in order to create
the resources that we do not have, precisely because they are server-sided."

Some data (like Lua controller scripts) may never be recovered, as they are server-side-only. But,
if you record them, we are able to make guesses toward them in the future.

Put this in a centralized place so that way, it is easy for agents to build server-side packet
recovery tools in the future. We need a **central hub** that all agents from here on out (and you
should deploy a sub-agent to collect all the existing data) will write to when they encounter a
truely "server-side-only" resources problem.

---

# Agent - Server Data

The hub for resources the server needs that neither the supplied pack nor the 7.2 client holds,
because only the official server ever had them. Each entry says what is missing, who needs it, and
which packets official play would have to hold to rebuild it, field by field. A
future tool reads this file as its spec.

## What belongs here

- **Here:** data that lives only on the official server: server-side Lua (group, controller and
  quest scripts), server-only excel columns and tables, drop and reward tables the client never
  receives, server timers and schedules, and anything else no client file carries.
- **Not here:** data the 7.2 client holds in its binary or assets, even when the supplied pack
  lacks it. Recover that from the client and record the gap in the owning plan.
- **Not here:** pack rows that are merely empty or absent but could be filled by hand from known
  game data; `docs/data/` lists those.

Not sure which? Write the entry, mark `Recoverable` as `unknown`, and say what would settle it.

## Writing an entry

Every agent that meets a server-side-only gap adds an entry here in the same change, and links it
from the owning plan's text (`079#<anchor>`). Append to the end of `## Entries`; never edit
another agent's entry except to add a dated line under it. Keep it to what such a tool needs.

```md
### <Resource name>

- **Plans:** `NNN_NAME.md` (crate or file that reads it).
- **Missing:** the table, script or field, and what the server does without it today.
- **Why server-side:** why no client file carries it.
- **Packets:** each message that carries it, with direction, the 7.2 cmd id if known (or
  "unmapped"), and the in-game action that makes the server send it.
- **Derivation:** which fields of each packet map to which resource field, and how many
  packet sets it takes (one per group, per level, per day of a schedule).
- **Recoverable:** full | partial (say what stays a guess) | guess only | unknown.
- **Recorded:** `[MM-DD-YYYY]` and plan or task.
```

## Progress

- [11-19-2026] (22:18:37) Review fixes: the quest share config and team counter entries and the
  scene meta, subfield name, strongbox set and `autoEnterBag` parts moved out as client recovery,
  each noted in its owning plan (009, 018, 039, 041, 044, 048, 055 to 058); packet fields
  corrected; unsettled entries marked `unknown` with a settle step.
- [11-19-2026] (22:38:47) Second review fixes: the room position and interact distance entries
  removed (client data: 039's scene points, 048's open task) and the challenge exit-sight rule
  moved to 047 and 018; the lua key, gear, boss chest, gather, activity cond and auto-pick drop
  fields corrected (053 told of its lua key row); tower cmd ids and fields and social cmd ids
  recorded as client recovery in 070 and 066.
- [11-20-2026] (01:02:31) The Pyro, Hydro and Cryo traveler ability groups are server-side after
  all (no 7.2 client file holds them; the client gets avatar abilities from the server): entry
  added, and the "Not here" example that named them dropped.
- [11-20-2026] (21:50:02) The random tasks and encounter quests entry notes that world-group's pattern groups
  are built on fixtures and take recovered scripts through `PatternScripts`, keyed by pattern id.
- [11-21-2026] (04:27:22) The match punish daily recover entry counts force quits of a matched
  play, as official only bans those (071, `feat/feature-match`).
- [11-21-2026] (13:48:33) The home reward event conditions and wood exchange limit entries
  (075, `feat/feature-home`).
- [11-21-2026] (13:24:58) A dated line under the gadget controllers entry records the overlay in
  the 7.2.0-next pack, its elemental monument rows (all right) and the post-3.4 tablets it lacks.
- [11-21-2026] (15:10:12) A dated line under the challenge settle entry records the
  `isSuccessWhenNotSettled` best guess (047) and the packet set that would settle it.
- [11-21-2026] (23:12:36) The scene climate areas entry (017, 039 and 053,
  `feat/script-scene-tips-level-tags`).
- [11-22-2026] (00:09:02) The gadget play configs entry (051 and 053,
  `feat/script-gadget-play-bindings`).
- [11-22-2026] (00:20:00) The group link bundle server fields entry (017, 053 and 069,
  `feat/script-group-link-bindings`).
- [11-21-2026] (23:55:14) Batch 9 (effigy and channeller slab bindings, 053 and 062) met no
  server-only data: the effigy, V2 and slab tables, the monster pools and the dungeon level
  configs are all in the pack. The V2 overall table's scrambled highest difficulty and the 7.2
  slab loop difficulty rows (loop dungeons 5 to 7 only) are client data, noted in 017 and 062.
- [11-22-2026] (01:40:00) The expedition content duration and summer time float signal order
  entries (053 and 062, `feat/script-activity-world-event-bindings`).
- [11-22-2026] (03:10:00) The expedition content duration entry withdrawn: the 7.2 client holds
  the const, so it is client recovery (062).
- [11-22-2026] (03:06:21) The gallery and activity ability groups entry (044 and 051,
  `feat/script-gallery-ability-bindings`).
- [11-22-2026] (03:36:49) A dated line under the activity schedules entry: the Lantern Rite value
  is runtime state, and the vintage stage, bundle and region search execs the bundle play kinds
  stand in for (053, 062 and 069, `feat/script-activity-bundle-play-bindings`).
- [11-22-2026] (04:35:02) A dated line under the server group Lua entry: the init suite of NPC
  groups no block lists, guessed as 1 by 046 (`feat/game-quest-npc-spawn`).
- [11-22-2026] (04:50:12) The roguelike dungeon weights entry (053 and 062,
  `feat/script-roguelike-rogue-diary-bindings`).
- [11-22-2026] (05:24:10) The roguelike dungeon weights entry records the mapped
  `PlayerEnterSceneNotify` for the dungeon per stage level; `EnterRoguelikeDungeonNotify` waits
  on its 7.2 command id.
- [11-22-2026] (10:40:55) The death zone and regional play configs entry (053 and 069,
  `feat/script-death-zones-bindings`).
- [11-22-2026] (11:57:52) A dated line under the post-3.4 quest types entry: the packet set that
  would recover `LOCK_MIRROR_AVATAR_TEAM` (059, `feat/player-quest-mirror-avatar-team`).
- [11-22-2026] (12:08:41) The fleur fair dungeon params and section execs entry, and a dated
  line under the tower defense controller scripts entry for the Irodori chess modules (051, 053
  and 062, `feat/script-irodori-fleur-fair`).
- [11-22-2026] (17:00:36) The activity group loading execs entry (062,
  `feat/feature-activity-world-group-kinds`), and a dated line under the summer time float signal
  order entry.
- [11-22-2026] (18:19:34) A dated line under the post-3.4 quest types entry: the mirror team
  unlocks are unrecovered too (059, `fix/player-quest-mirror-team-review`).
- [11-22-2026] (20:13:52) A dated line under the common Lua module bodies entry: the modules
  every Stage A gallery waits on (051, `feat/world-play-stage-a-kinds`).
- [11-22-2026] (20:58:12) A dated line under the gacha banners entry: the Curated Grasscutter
  rows (063, `feat/feature-gacha-permanent-banners`).
- [11-22-2026] (21:11:33) A dated line under the vision level entry: quest 390's light seals need
  `LittleRemote` to reach 3 cells, which the seed does not (040,
  `fix/world-gadget-lightlock-bullets`).
- [11-22-2026] (21:30:20) A dated line under the quest accept data entry: the progress counters
  the seed accepts after their producers (058 and 059,
  `fix/player-quest-add-progress-before-accept`).
- [11-22-2026] (21:40:00) A second dated line under the vision level entry: the `LittleRemote`
  agent pick, range 160 and width 40 (040, `fix/world-gadget-lightlock-bullets`).
- [11-22-2026] (21:43:22) A dated line under the post-3.4 quest types entry: the 7.2 client does
  not run the mirror team execs, and the packet sets that tell their readings apart (059,
  `feat/player-quest-mirror-avatar-team-execs`).
- [11-22-2026] (21:47:45) A dated line under the quest accept data entry: the wrong-shape chain
  audit and its settling packets (080, `docs/quest-accept-chain-audit`).
- [11-22-2026] (22:47:23) The gacha banners entry follows the official 3.4 config model: prob
  rules per item type, guarantee rules, wish and newbie configs, flash card chances (063,
  `feat/feature-gacha-hk4e-parity`).
- [11-22-2026] (12:11:18) The custom dungeon tables and stages entry, and a dated line under the
  home furniture group configs entry for the stake record (053, 052 and 073,
  `feat/script-ugc-home-records`).
- [11-23-2026] (04:26:27) The battle pass reward plans entry (064,
  `fix/feature-shop-battle-pass-blank`).
- [11-23-2026] (05:00:48) The parent quest video keys entry, and a dated line under the group link
  bundle server fields entry for its overlay (059, 017 and 069, `feat/player-quest-video-keys`).
- [11-23-2026] (11:40:27) Dated lines under the home furniture group configs and fleur fair
  dungeon params entries for their overlays (017, 052 and 062,
  `feat/resources-home-group-and-fleur-fair-overlays`).
- [11-23-2026] (06:15:10) A dated line under the battle pass reward plans entry: which tiers a
  plan choice changes (064, `feat/proto-base-escoffier-and-reward-plan`).
- [11-23-2026] (06:59:56) A dated line under the parent quest video keys entry for the 7.2 key
  text, and the Escoffier cook drops entry (059 and 068,
  `feat/feature-craft-escoffier-and-video-key-text`).
- [11-23-2026] (07:40:11) Dated lines under the battle pass reward plans entry (the reply's two
  bools) and the parent quest video keys entry (the AES key string) (064 and 059,
  `fix/proto-v72-client-recovered-ids-3`).
- [11-23-2026] (07:04:18) Dated lines under the battle pass reward plans and the death zone and
  regional play configs entries for their overlays (064, 053, 069 and 017,
  `feat/resources-reward-plan-and-death-zone-overlays`).
- [11-23-2026] (07:50:00) The recent viewed tutorials limit entry (067,
  `fix/game-tester-archive-aranyaka-realm`).
- [11-23-2026] (08:54:38) A dated line under the battle pass reward plans entry: the notifies'
  plan after a choice (064, `fix/game-integration-n-review`).
- [11-23-2026] (11:24:23) The fish catch drops entry (069 and 048,
  `feat/feature-exploration-fishing`).
- [11-23-2026] (16:45:00) The dungeon strengthen points entry (050 and 070,
  `fix/world-home-batch7-follow-ups`).
- [11-23-2026] (17:26:15) Dated lines under the death zone and regional play configs entry (the
  zones matched from the client polygons, all closed) and the scene climate areas entry (039's
  climate meter) (069 and 039, `feat/world-scene-death-zones-and-climate`).
- [11-23-2026] (17:48:02) The encounter point amounts entry (060,
  `feat/feature-daily-encounter-points`).
- [11-23-2026] (18:24:03) The encounter point amounts entry now names the resin release and the
  `Server/DailyAttendanceConfig.json` defaults that stand in for the missing amounts.
- [11-23-2026] (22:52:33) Dated lines under the activity schedules and conditions entry (effigy V2
  level opening) and the quest accept data entry (fungus plot quest 4008206's begin exec) (062,
  `fix/game-ingame-r12-fails`).
- [11-24-2026] (02:51:23) The card game card count limits entry (074,
  `feat/proto-v72-m8-recovery-r2`).
- [11-24-2026] (04:26:22) The mist trial level execs entry (062,
  `feat/feature-activity-mist-trial-entry`).
- [11-24-2026] (11:27:34) The GCG tavern refresh interval entry (074,
  `feat/feature-gcg-tavern-scene`).
- [11-24-2026] (12:13:48) The mist trial exhibition server keys entry (062,
  `feat/m8-sweep-e-batch-2`).
- [11-24-2026] (17:38:18) The coop point ends and quest coop points entry (060,
  `feat/quest-coop-graph`).
- [11-25-2026] (13:51:04) The codex capture and fish counts entry (067,
  `feat/world-script-variable-bindings`).
- [11-25-2026] (16:36:09) A dated line under the home reward event conditions entry: the summon
  rows' check (052, `feat/world-home-companion-summon`).
- [11-25-2026] (19:31:07) The platform exclusive weapon affixes entry (056,
  `feat/combat-equip-affix-abilities`).
- [11-25-2026] (19:42:23) The vehicle const slot order entry (048,
  `feat/world-vehicle-team-effects`).
- [11-25-2026] (19:39:38) The expiring material delete rows entry (055,
  `feat/proto-v72-item-recoveries`).
- [11-25-2026] (22:32:30) The gallery transfer points and timeout entry (071,
  `feat/feature-match-matched-play-executors`).
- [11-26-2026] (00:31:02) The distance check const slot order entry (048,
  `feat/world-gadget-init-tags-and-distance-consts`).
- [11-26-2026] (06:26:30] The security channel decrypt tables entry (031, `fix/world-scene-m6-leftovers`).
- [11-26-2026] (06:20:55) The forge and combine unlock methods entry (068,
  `feat/feature-craft-unlocks-and-env-animal-codex`).
- [11-26-2026] (10:00:15) A dated line under the random tasks and encounter quests entry: the
  pattern id is the task id, and random quests share the pattern scripts and the reward cap (060).
- [11-26-2026] (23:26:46) The mp play and scene play invite countdown entry (071,
  `feat/feature-match-mp-play-owner-invite`).
- [11-26-2026] (23:45:55) A dated line under the exhibition keys, series and displays entry:
  series 10102 and the hide and seek V3 keys (062, 051,
  `fix/world-play-hide-and-seek-banner-and-gallery-score`).
- [11-27-2026] (00:58:54) The quest single-mode refresh flag entry (058,
  `fix/player-core-depot-change-skill-reset`).
- [11-27-2026] (13:17:55) The GCG PvE affix skills entry (074,
  `feat/feature-gcg-client-recovery`).
- [11-27-2026] (13:19:00) The home group follow members entry (052,
  `feat/world-home-client-recovery`): the 7.2 client holds no follow field, so it is server data.
- [11-27-2026] (13:24:00) The home blueprint cooldown slots entry (075,
  `feat/world-home-client-recovery`): the 7.2 client never reads the constant.
- [11-27-2026] (22:13:07) A dated line under the exhibition keys, series and displays entry: the
  exhibition score rows' display link (062, 051, `feat/feature-activity-hide-and-seek-score`).
- [11-28-2026] (07:50:38) A dated line under the post-3.4 quest, talk and watcher server types
  entry: the packet sets that decide `SET_IS_GAME_TIME_LOCKED_V2`, `SET_MAP_LAYER_UNLOCK_STATE`
  and `UNLOCK_AVATAR_TEAM_V2` (059, `feat/player-quest-post34-execs`).
- [11-28-2026] (09:05:32) A dated line under the post-3.4 quest, talk and watcher server types
  entry: `SET_MAP_LAYER_UNLOCK_STATE`'s scene is client data, so its packet set only confirms
  (059, `feat/proto-v72-map-layer-and-time-lock`).
- [11-28-2026] (10:39:35) A dated line under the post-3.4 quest, talk and watcher server types
  entry: the map layer group unlock and the relock of a default layer still to settle (059,
  `feat/proto-v72-map-layer-and-time-lock`).
- [11-28-2026] (16:53:41) The hide and seek reply command ids entry (051,
  `feat/feature-home-coop-client-recovery`): the 7.2 client handles all eight candidates alike.
- [11-28-2026] (16:45:00) The summon drop and elite flags entry (048,
  `feat/world-ability-client-recovery`): the 7.2 client never reads either flag.
- [11-28-2026] (15:58:49) The GCG pick draft rules entry (074,
  `feat/gcg-engine-pick-and-pve-recovery`).
- [11-28-2026] (17:47:10) The home blueprint save to slot entry (075, open question 1's answer
  to verify, `feat/feature-home-answered-decisions`).
- [11-28-2026] (19:32:36) A dated line under the challenge settle entry: the
  `isSuccessWhenNotSettled` row byte is settled on the 7.2 client, the server's use is not (047,
  `feat/world-group-challenge-flag-bytes`).
- [11-29-2026] (01:50:58) Dated lines under the Imaginarium Theater and Stygian Onslaught
  entries: the overlay shapes the pack carries, and the Theater's rewards moved to the client
  tables (082, 083, `feat/resources-theater-stygian-overlays`).
- [11-29-2026] (02:40:20) A dated line under the Stygian Onslaught entry: the open artifact
  domain list (5027) and the pick (083, `feat/feature-activity-ley-line-domain-pick`).
- [11-29-2026] (03:55:38) A dated line under the Stygian Onslaught entry: the artifact claim
  (22026, 9785) and its drop rows (083, `feat/feature-activity-ley-line-domain-pick`).
- [11-29-2026] (04:42:11) A dated line under the Stygian Onslaught entry: the claim's statue drop
  fallback is not server data (083, `feat/feature-activity-ley-line-claim-fallback`).
- [11-29-2026] (05:13:37) A dated line under the drop trees entry: the statue drops the pack lacks
  for `LeyLineReliquary` ids 12 to 22; the fallback line now points there (083,
  `feat/feature-activity-ley-line-claim-fallback`).
- [11-29-2026] (08:10:49) A dated line under the Stygian Onslaught entry: when the detail's
  artifact claim switch is on (083, `fix/feature-activity-ley-line-relic-group`).
- [11-29-2026] (14:41:52) A dated line under the Stygian Onslaught entry: which records the
  detail carries (083, `feat/feature-activity-stygian-records`).
- [11-29-2026] (13:29:07) Three dated lines under the GCG pick draft rules entry: the overlay
  shape the pick draft reads, the wiki draft until a packet set lands, and the load checks and
  journey stage lists (074, `feat/feature-gcg-pick-draft`).
- [11-29-2026] (16:40:00) The GCG Heated Battle Mode rules entry also wants the festival match
  rows' AI fallback (074, `feat/feature-gcg-pick-draft`).
- [11-29-2026] (17:03:14) Dated lines under the common Lua module bodies, random tasks, dungeon
  strengthen points, GCG AI trees and activity group loading entries: what the live pack already
  carries, and what is still missing (`docs/blocked-sweep-20261129`).
- [11-29-2026] (16:40:31) A dated line under the Stygian Onslaught entry: the unlock value's
  season rule, built as an agent pick (083, `feat/feature-activity-stygian-unlock`).
- [11-29-2026] (16:59:41) The GCG Heated Battle Mode rules entry now lists Practice and
  Reinforcements as built from their cards' text, the hidden 510203 and 510302 unplaced (074,
  `feat/gcg-engine-heated-battle-cost-fast`).
- [11-29-2026] (19:20:09) The GCG Heated Battle Mode rules entry also wants what a revived
  Practice character holds (074, `feat/gcg-engine-heated-battle-cost-fast`).
- [11-29-2026] (22:21:54) The GCG AI trees and timing entry reworded: the official 3.4 trees and
  AI rows the pack carries are read, and the entry covers post-3.4 decks, cards and rules (076,
  `feat/gcg-engine-official-ai`).
- [11-29-2026] (20:11:37) Dated lines under the exhibition keys, series and displays entry and
  the mist trial exhibition server keys entry: the 3.4 rows are read, and what 3.4 still lacks
  (062, 053, `feat/feature-activity-exhibition-tables`).
- [11-29-2026] (21:02:30) A dated line under the death zone and regional play configs entry:
  official 3.4's two configs are in the live pack and read; the plays newer than 3.4 are still
  missing (069, `feat/feature-exploration-regional-play-config`).
- [11-29-2026] (22:13:28) Dated lines under the GCG Heated Battle Mode rules entry: the festival
  match ids the 7.2 table lacks read as id-only rows, and Sprinting Stratagems' 510401 is built
  from its card text (074, `feat/gcg-engine-sprinting-stratagems`).
- [11-30-2026] (02:19:26) Dated lines under the server group Lua, chest drop fields, quest accept,
  activity schedules, gacha, first pass reward, group link bundle, battle pass reward plan, parent
  quest video key, strengthen point and material delete entries: what the live pack now holds
  (`docs/pack-wave63-blocker-rewords`).
- [11-30-2026] (02:27:27) A dated line under the parent quest video keys entry: the overlay's
  optional `aesKey` carries the AES key string, sent at 3 and 773 (059,
  `fix/quest-video-aes-key-clean`).
- [11-30-2026] (03:29:56) Two dated lines under the quest accept data entry: the rows the next
  pack carries for it (080 C2) and the open list of what is still missing (080 C1),
  `feat/quest-accept-audit`.
- [11-30-2026] (03:00:16) A dated line under the fungus fighter opening execs entry: the
  cultivation execs run from the overlay (062, `feat/activity-kinds-a`).
- [11-30-2026] (04:31:44) A dated line under the activity schedules and conditions entry: the
  gear stage and common content close execs run, and the gear plays are unreachable from the 7.2
  client (062, `feat/activity-kinds-a`).
- [11-30-2026] (03:55:00) Dated lines under the traveler Pyro, Hydro and Cryo groups, gallery and
  activity groups and summon flags entries: what the next pack's server group file defines and
  the fallbacks CMB-98, CMB-99, ACC-150 and WLD-265 are built on (`feat/ability-runtime-gaps`).
- [11-30-2026] (05:31:21) A dated line under the home blueprint cooldown slots entry: the
  cooldowns are built on the smallest slot until the packet sets name each request's (075,
  `feat/home-gaps`).
- [11-30-2026] (05:34:56) A dated line under the home group follow members entry: the follow map
  is built on the candidate key `follow_entity` (052, `feat/home-gaps`).
- [11-30-2026] (09:22:15) Dated lines under the Lua key server messages, platform exclusive
  gliders and weapon affixes, GCG AI trees, GCG card preview, quest accept, hide and seek gallery
  index, trial loadout, first pass reward, mail by reason, server group Lua, common Lua module,
  chest drop fields, material delete, strengthen point and instable spray gacha entries: what the
  live pack now holds (`docs/wave66-unblocks`).
- [11-30-2026] (06:52:28) Dated lines under the fleur fair dungeon params and section execs entry (the
  execs come from the pack's official conds) and the activity group loading execs entry (the
  fleur fair galleries' groups are client data, loaded at the gallery's start) (051 and 062,
  `feat/activity-kinds-d`).
- [11-30-2026] (07:09:26) Dated lines under the summer time sprint boat race groups entry: the
  groups are client data and their Lua is in the pack, so the entry is closed (062,
  `feat/activity-kinds-d`).
- [11-30-2026] (07:22:20) Dated line under the group link bundle server fields entry: the Graven
  Innocence kind is built, its photo records still wait (062, `feat/activity-kinds-d`).
- [11-30-2026] (12:18:44) Dated lines under the vision level, chest drop fields, quest accept,
  first pass reward, strengthen point, material delete, fleur fair dungeon params and Irodori
  poetry inspiration entries: what the live pack now holds (`docs/wave68-unblocks`).
- [11-30-2026] (17:35:22) The world area ability groups entry narrowed to areas 60 and 61's
  `DynamicAbility_IceCreature_V7_2_Team`; the fleur fair ability group names, item output limit
  counts and crystal link difficulties reworded to what the pack carries; dated lines under the
  chest drop fields, quest accept, strengthen point, Imaginarium Theater and GCG skill config
  entries (`docs/wave69-unblocks`).
- [12-01-2026] Dated lines under the group link bundle server fields and bartender formula
  unlocks entries: official 3.4's photo variable name and the bar's room scene, for the next pack
  (062 "Stubbed kinds, part 7", `feat/feature-activity-stub-hooks`).
- [12-02-2026] Blocker rule (human, 12-02): a catalogue line on an entry still obtainable reads
  `waiting: server data`; only the entries no packet carries, or whose limited event never reruns,
  stay `blocked:` with that reason (dated lines under each), and the misfiled ones moved to client
  recovery, a pack build or no blocker; dated lines under the train and widget, Automatic Artistry,
  Theater and Pitch Pot gaps moved here from client recovery and prerequisites
  (`docs/blocker-rule-reword`).
- [12-02-2026] Dated lines under the eye point region ids, home wood exchange limit and summon drop
  and elite flags entries (settled), and under the trial avatar combat force, level tag series, boss
  and blossom chests, challenge settle and gameplay recommendation entries (partly settled, with
  what is still missing) (`docs/server-data-new-cases`).
- [12-02-2026] Dated lines under the server group Lua, pari search hint gadget, regional play,
  fish catch drop, Snezhnaya frigid and Stygian Onslaught entries: what the live pack now holds,
  and the pack rule for on-demand groups (`docs/wave78-unblocks`).
- [12-02-2026] Dated lines under the server group Lua, boss and blossom chest, level tag series,
  gadget play config, gameplay recommendation and Stygian Onslaught entries: what the live pack
  now holds (`docs/wave79-unblocks`).
- [12-02-2026] The hide and seek disappear punish entry (071, `feat/feature-match-matched-starts`):
  the 7.2 rows lack its three columns, the official 3.4 rows stand in.
- [12-02-2026] Dated lines under the server group Lua, boss and blossom chest, challenge settle,
  Natlan bounty and Stygian Onslaught entries: what the live pack now holds; the world boss chest
  life times reworded for Andrius (`docs/wave80-unblocks`).
- [12-02-2026] Drop landing and spread constants reworded for the split cap default of 30 and its
  7.2 source; the effigy V5 ability groups closed as a limited event's (`docs/wave81-cleanups`).
- [12-02-2026] The Snezhnaya train calls entry (045, `feat/world-gadget-snezhnaya-train`): the
  official call answer and a station train's start state.
- [12-02-2026] Snezhnaya train calls: the `start_time` clock struck, recovered from the 7.2
  client (`feat/proto-v72-batch-r95`).
- [12-02-2026] Human-dragon phlogiston ball pick entry (045, `feat/proto-v72-batch-r95`): which
  value a saurian's ball pick refills.
- [12-02-2026] Human-dragon phlogiston ball pick: the assumed answer built
  (`feat/world-gadget-phlogiston-ball`).
- [12-03-2026] (02:09:19) Data present in the live pack, on
  `docs/stale-plan-and-blocker-lines`: the parent quest video keys entry (the six mains'
  `aesKey`) and the vision level entry (`VISION_LEVEL_LITTLE_REMOTE`) get a closing dated line;
  the death zone and regional play configs entry and the two platform exclusive entries name only
  what the pack's `Server/ConfigRegionalPlay.json` and `Server/ExclusiveRule.json` still lack.
- [12-03-2026] Platform exclusive weapon affixes: the affix grant asks the rule (056,
  `feat/player-avatar-exclusive-weapon-affix`); the death zone entry's plans line names 069's
  built `death_zone.rs` and `regional_play.rs`.
- [12-03-2026] Filled from official 3.4 data, on `feat/player-avatar-duplicate-conversion`: the
  duplicate character conversion entry (the card change table) and the summer time float signal
  order entry (`relativeOrder`); the card game card count limits entry gets its equal fallback.
- [12-05-2026] A dated line under the GCG Heated Battle Mode rules entry: the AI seat's name and
  profile picture in a lone match's confirm prompt (074, `fix/gcg-heated-battle-solo-match`).

## Entries

### Server group, block and scene Lua

- **Plans:** `019_LUA.md`, `039_WORLD_SCENE_CORE.md`, `041_WORLD_SCENE_ENTER.md`,
  `046_WORLD_GROUP.md`, `050_WORLD_DUNGEON.md`, `052_WORLD_HOME.md`, `060_QUEST_TALK_TASKS.md`,
  `069_FEATURE_EXPLORATION.md` (`open-shen-world-group`, `open-shen-world-scene`, the pack's
  `Scripts/Scene/`).
- **Missing:** the 7.2 `Scripts/Scene/` tree. The pack carries the 7.1-era set from
  AstaPS-Resource: 1,341 of its 2,340 scene folders hold only `scene<id>.lua` with no blocks or
  groups, 1,467 block scripts its scene files list are absent (scene 1 lacks 44 of 47, scene 102
  all 30), 91 excel scenes have no folder at all (87 of them dungeon scenes, e.g. 1164, 2420,
  20155), and 54 dungeons point at one of those. Groups and scenes new in 7.2 do not exist, so
  their blocks load empty, talk group events have no handler (060: 18 of 41 groups shipped, none
  handles one), and the home scene set is unchecked. With `world_spawns` on, the fan-made
  `Server/WorldSpawns` fills spawns only: no suites, triggers, regions or variables. The scene
  meta file `scene<id>.lua` (bounds, born point, block list) is not here: older clients keep it
  as their own, so it is client recovery (039, 041).
- **Why server-side:** official loads these from the server's script folder
  (`loadAllSceneScript` in hk4e-sources); the client ships its own scene data but
  no group Lua.
- **Packets:**
  - `PlayerEnterSceneNotify` (down, 27748): every scene entry; scene id, entry `pos`.
  - `SceneEntityAppearNotify` (down, 4469) and `SceneEntityDisappearNotify` (down, 1530): walking
    a block's area, every suite change.
  - `GroupSuiteNotify` (down, 22857): a group loading or changing suite; `group_map` group to
    suite.
  - `GroupUnloadNotify` (down, 23385): leaving a group's range or a group being removed.
  - `GadgetStateNotify` (down, 4303), `WorktopOptionNotify` (down, 5287),
    `ServerGlobalValueChangeNotify` (down, 21972), `LifeStateChangeNotify` (down, 7450):
    interacting with the group's gadgets and killing its monsters.
  - `DungeonChallengeBeginNotify` (down, 5314), `ChallengeDataNotify` (down, 3386),
    `ShowTemplateReminderNotify` (down, 23631), `ServerMessageNotify` (down, 28577): a group
    starting a challenge or reminder.
  - `CombatInvocationsNotify` (up, 5791): the player's own position, to place region triggers.
- **Derivation:** each appearing entity gives a group member. A `SceneMonsterInfo` gives
  `monster_id`, `block_id`, `pose_id` and `born_type`; a `SceneGadgetInfo` gives `gadget_id`,
  `born_type`, `gadget_state` and `interact_id`, and its block comes from its group. Both give
  `group_id` and `config_id`, and the `SceneEntityInfo` around them gives `motion_info` pos and
  rot. Members carried together after one `GroupSuiteNotify` form that suite. A group's `region`
  shapes are only bounded by the player positions at which its entities appeared or its suite
  changed. One packet set per group per suite, so a group needs every path through its puzzle
  played once.
- **Recoverable:** partial. Members, suites, positions and states are full; triggers, conditions,
  actions, regions and variables are guess only, from the order in which the packets above follow
  each player action.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-22-2026]` 062 and 051: scenes 47608 and 47609 (char amusement dungeons 5312 and 5313)
  hold only `scene<id>.lua`, so their char amusement main group (`V3_2/CharAmuse_Main`, as group
  251008007 of 51008) is missing and no multistage play starts there
  (`feat/script-multistage-char-amusement-bindings`).
- [11-22-2026] NPC groups no block lists (75 in scene 3, 301001007 with Madame Ping among them)
  have client `SceneNpcBorn` members but no init suite; 046 notifies suite 1 as a guess. One
  `GroupSuiteNotify` (down, 22857) carried near each such group's NPCs settles its suite.
- [11-22-2026] The guess above runs only with `[game.groups] unlisted_npc_born = true` (046 Open
  questions 3).
- [11-26-2026] `[game.groups] unlisted_npc_born` is on by default (human answer 2026-11-26, 046
  Open questions 3), so the guess runs unless an operator switches it off.
- [12-14-2026] `[game.groups] unlisted_npc_born` is off by default (human answer 2026-12-14, 046
  Open questions 3), so the guess runs only where an operator switches it on.
- [11-23-2026] 071: a draft's `transferConfig` names group `points` (official `findDraftPos`); a
  group script without the point moves no one. `PlayerEnterSceneNotify` (down, 27748) with
  `enter_reason` 63 (draft transfer), after a lone owner's `DraftOwnerStartInviteRsp` or a
  `DraftInviteResultNotify` agreed, gives the point's `pos` for each player in turn.
- [11-28-2026] 059: main quest 4004's groups 133405030, 133405031 and 133401651 (scene 3) are in
  no block list and have no script, so 400427 to 400431's `NOTIFY_GROUP_LUA` and
  `UNREGISTER_DYNAMIC_GROUP` execs on them fail. A `GroupSuiteNotify` (down, 22857) and the
  `SceneEntityAppearNotify` (down, 4469) while 400421 to 400431 run give each group's suite and
  members.
- [11-28-2026] 059: official `rewriteQuestScriptData` resolves a placed transmit point
  (`[3_4745:x,y,z]`) through `findDummyPointScriptConfig` to the scene's numbered dummy point
  (`new_dummy_point_config_map`, from a server-side `scene<id>_dummy_points.lua`) and copies its
  `pos` and `rot`. The pack has no numbered points, so the 115 three-coordinate points of the 7.2
  share configs land at rotation (0, 0, 0). The own avatar's `SceneEntityAppearNotify` (down,
  4469) `motion_info.rot` after each such point's `QuestTransmitRsp` (down, 3380) gives the
  rotation.
- [11-28-2026] 080: main quest 70067's step 7006731 finishes on Lua key `Q7006700901` and
  `QUEST_CONTENT_QUEST_GLOBAL_VAR_EQUAL` on global var 7006702 = 1, and nothing in the pack or the
  7.2 client writes 7006702: no quest, talk, activity or offering exec names it (its sibling
  7006701 is set by 7006721's finish exec), official 3.4 holds neither the main nor the var (its
  only writers are quest and talk execs, the offline op and the GM command, no ScriptLib),
  and the 7.2 protocol has no up message that sets a global var. The 7.2 client's
  `QuestGlobalVarConfigData` lists group 610301006 (scene 103) against the var (field
  `HHPODGKCNCF`), a group whose script the pack lacks, so its Lua is the likely writer. The
  `QuestGlobalVarNotify` (down, 2810) carrying 7006702 while 7006730 to 7006731 run, with the
  `GroupSuiteNotify` (down, 22857) and `SceneEntityAppearNotify` (down, 4469) of group 610301006
  around it, gives the value and the player action that sets it; the `QuestListUpdateNotify`
  (down, 24303) finishing 7006731 shows whether it waits on both contents or one.
- [11-28-2026] 080: 30 global vars quest steps read have no exec writer, and the 7.2 client's
  `QuestGlobalVarConfigData` lists groups against each (key `HHPODGKCNCF`, read as `groups`):
  26 groups, 603402 to 603404 on 220343047 and 220343073, 7006702 on 610301006, 90700002 to
  90700010 on 251327002 to 251327019 among them. Their Lua is the writer, so the static chain
  check counts each var set once and lists it with its groups (the chain check page, "Global vars
  group Lua writes"). The pack holds a spawn-only script for 14 of the 26 (no trigger, no var
  write) and none for the other 12. Per var, the `QuestGlobalVarNotify` (down, 2810) carrying it
  while the step reading it runs, with the `GroupSuiteNotify` (down, 22857) and
  `SceneEntityAppearNotify` (down, 4469) of its group around it, gives the value and the player
  action that sets it.
- [11-28-2026] 080: the server reads those writes from `Server/GroupQuestVarWriter.json`, one row
  per write (`groupId`, `event`, `configId`, `param`, `varId`, `op`, `value`; 080 Design, "Group
  var writers"), so a row needs only the event and member the `QuestGlobalVarNotify` follows: a
  `GadgetStateNotify` (down, 4303) gives `gadget_state` with the gadget's config id and new state,
  a `LifeStateChangeNotify` (down, 7450) `monster_die` or `gadget_die`, a
  `SceneEntityAppearNotify` (down, 4469) `monster_live` or `gadget_create`, and a
  `GroupSuiteNotify` (down, 22857) with nothing else `group_load`; two notifies of one var
  carrying 1 and then 2 make it `add`. The row's group still needs its script to load.
- [11-30-2026] The pack adds 7,672 group and 130 block scripts the 7.1-era set lacked, and 1,376
  groups to 70 block files it had (`dynamic_load`, so they load on demand); 1,374 block scripts the
  scene files list are still absent. The new groups carry members and suites only: no triggers,
  regions or variables. Main 4004's groups 133405030, 133405031 and 133401651 now have such a
  script but are still in no block list, and group 610301006 sits in block 910301 of scene 103,
  members only. Of the 26 groups whose Lua writes a global var, 24 now have a script, none with a
  trigger; 133520096 and 133611645 still have none.
- [11-30-2026] PLT-164: against the official 3.4 server scripts, every 3.4 group the pack holds
  has all its triggers; 6 official groups are absent (scene 1019's 201019001 to 201019004, scene
  20136's 220136003 and 220136008), and none of the 1,374 listed but absent block scripts exists
  in 3.4. What PLT-164 still lacks is post-3.4 only: the packet sets above.
- [11-30-2026] PLT-164: the pack holds the official 3.4 groups 201019001 to 201019004, 220136003
  and 220136008, plus 265 more group and 45 more block scripts and 191 more on-demand groups in 51
  block files; the 265 carry members and suites only. Scene 1019's four are in no block list (its
  7.2 block lists only 201019005), so they never load.
- [11-30-2026] 062: the electrohercules battle level groups 133108223, 133108254 and 133108259
  to 133108262 (scene 3) are not in the pack, so a picked difficulty's gallery starts with no
  control group to hear `EVENT_SELECT_DIFFICULTY` (FEA-285, "Stubbed kinds, part 3").
- [12-02-2026] FEA-285's event groups (the Electrohercules battle and the Aster camps) belong to
  limited events that never rerun, so those lines stay `blocked:`; the rest wait. Also the event
  groups that start Pitch Pot galleries 61001 to 61005 (scene 3, in the 7.2 gallery table): no pack
  Lua starts one (CMB-83). Packets: `SceneEntityAppearNotify` (down, 4469) by a Pitch Pot and the
  `GalleryStartNotify` (down) that follows its start.
- [12-02-2026] The live pack places all but 441 of the group scripts no block listed in a block
  of their scene, at their members' centre. Among them are main 4004's 133405030 and 133405031
  (block 3405) and 133401651 (3401), so 400427 to 400431's group execs find them, and scene
  1019's official 3.4 groups 201019001 to 201019004 (block 1019). Pack rule: a placed group
  loads on demand (`dynamic_load`) only when pack data names it (quests, talks, activities,
  galleries, group links), else statically. A group placed in a block file its scene's block
  list lacks stays unloaded until the list names it. Still missing: 133403169, 133403174 and
  133603022, the 441, and the new groups' triggers, regions and variables
  (`docs/wave78-unblocks`).
- [12-02-2026] The live pack places more of those group scripts in a block of their scene, so
  417 group scripts have no block entry, down from 441. Still missing: 133403169, 133403174 and
  133603022, the 417, and the new groups' triggers, regions and variables
  (`docs/wave79-unblocks`).
- [12-02-2026] The live pack carries 133603022 (block 3603), NPC 1318's group in main 76052
  (QST-276), and 133520096 (block 3520), both on demand and members only, so 25 of the 26 groups
  whose Lua writes a global var have a script. Its new group scripts outnumber those it placed,
  so 419 have no block entry, up from 417. Still missing: 133403169, 133403174 and 133611645, the
  419, and the new groups' triggers, regions and variables
  (`docs/wave80-unblocks`).
- [12-03-2026] 070's half (DUN-117): the groups of schedule 125's floor 9 to 12 chambers (scenes
  33881 to 33886 and 33905 to 33910) have no triggers, so no challenge starts and no
  `TowerMirrorTeamSetUp` brings the second team; the corridor chambers' groups (floor 5, scene
  33401) do. Packets: as above, for one run through a spire chamber's two halves.
- [12-04-2026] DUN-117: pack wave99 gives scenes 33881 to 33886 and 33905 to 33916 chamber groups
  with their challenge, half and settle triggers; floors 1144 and 1145 share floors 1142 and
  1143's layout. Check pending.
- [12-03-2026] 062's treasure hunt V4 regions (FEA-377): the six region groups of activity 5174,
  133403713, 133401538, 133408623, 133408933, 133402378 and 133412190 (scene 3, each the only
  group of its bundle 51740101 to 51740106), have no script in the pack, so no region chest
  spawns and no region finishes. Packets: as above, walking each region under a running 5174
  schedule and opening its chests; the `SceneEntityAppearNotify` chest gadgets give the listed
  chests' members.
- [12-04-2026] The live pack still lacks 1,235 block scripts that 1,152 scene files list: 1,128 of
  those scenes have no block script at all (1,073 of them dungeons, 263 marked unused in the scene
  excel), and 24 lack some (scene 3 lacks 3010 to 3012, 3519, 3526, 3612, 3613 and 3701 to 3703).
  The startup load now logs them as one `WARN` with the count and first scenes, each block at
  debug, and one `WARN` when a player enters such a scene (`fix/world-scene-missing-block-log`).
- [12-04-2026] Pack wave100 adds 59 group scripts, members and suites only, 58 of them in a block
  of their scene (scene 1164, which has no block script, keeps 201164005 out). Among them are
  133611645, so all 26 groups whose Lua writes a global var have a script, and 133403169 (block
  3403, on demand); scene 20302 gains its listed block 20302. Still missing: 133403174 and the new
  groups' triggers, regions and variables.
- [12-23-2026] The 7.3 pack takes the scene files the scripts lack from the 7.3 client, which has
  one per scene: scene 3 now lists every block its groups sit in (3719, 3720, 3722, 3723 and 3746 of
  eastern Snezhnaya were left out, so 627 groups never loaded), and only scenes whose dungeons are
  nothing but a fight have none. Still missing: the block and group scripts themselves, as above.
- [12-23-2026] The chests of the newer groups are marked one-off and persistent, as official 3.4
  marks 97% of its own; their scripts had lost both.
- [12-23-2026] The newer groups' block entries and members get back, inferred, what they had lost:
  `refresh_id` on 4,877 groups (camps never came back), the base level of 14,500 monsters (the
  scripts held levels a world level had lifted), `explore` and `area_id` on 4,230 chests and oculi,
  and no `dynamic_load` on 892 groups that no quest or activity registers. Still missing: the area of
  a gadget near a border (the nearest map point's is taken), the refresh of bosses and puzzle props,
  and `vision_type`, `business` and `related_level_tag_series_list` of every newer entry.
- [12-30-2026] FEA-431: group 133607366 (scene 3, near 2099 200 9558) has no script. Step 7611703 of
  main 76117 plays in it and ends on its `Q7611703`. Packets: as above, through 7611703.

### Common Lua module bodies

- **Plans:** `019_LUA.md`, `046_WORLD_GROUP.md`, `050_WORLD_DUNGEON.md`, `051_WORLD_PLAY.md`,
  `053_SCRIPT_LIB.md` (`open-shen-lua`, the pack's `Scripts/Common/`).
- **Missing:** 189 of the pack's 395 `Scripts/Common/` modules are stubs (the pack's
  `report.json` `scriptStubs`). Groups that require one load with fewer triggers than the client
  expects, and the dungeons and plays built on one never pass by script.
- **Why server-side:** shared server Lua that group scripts `require`; no client file carries it.
- **Packets:** as for [Server group, block and scene Lua](#server-group-block-and-scene-lua),
  played through a group that requires the module. Add `DungeonSettleNotify` (down, 26907) for
  dungeons and `MultistagePlaySettleNotify` (down, 23332) for plays, sent when the run passes.
- **Derivation:** a module turns group variables and events into the same packets in every group
  that uses it, so diffing two groups that require the same module separates the module's part
  from the group's. One packet set per module, more for each branch it takes.
- **Recoverable:** guess only. The packets show what the module did, never the code.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-22-2026]` 051 (`feat/world-play-stage-a-kinds`): every Stage A gallery (balloon 1001,
  1003 to 1005; fall 2001 to 2004; catch flower 6002, 6004; broken floor 6003; bullet 6005)
  starts and scores only through `FleurFair_BalloonShoot`, `FleurFair_Parachute`, `WindFlora`,
  `WindFlora_Laser`, `WindFlora_RecordFloorBreakable` or `BulletGame`. Record a run of each:
  `GalleryStartNotify` (down, 21594), each score notify (`GalleryBalloonShootNotify`,
  `GalleryFallCatchNotify`, `GalleryFlowerCatchNotify`, `GalleryBulletHitNotify`,
  `GalleryBrokenFloorFallNotify`, 7.2 ids unmapped), and `GalleryStopNotify` (down, 20042). Each
  score notify is one `UpdatePlayerGalleryScore`; its added score names the balloon or ball.
- [11-29-2026] Sweep: the live pack fills 187 of the 189 stubs with official 3.4 bodies, so only
  `BlackBoxPlay/LightSquareV2.lua` and `V2_2/SelfLoopSeeli.lua` stay absent. The Stage A galleries' modules are in; their groups
  (133003788, 133001591) still wait on [Activity group loading execs](#activity-group-loading-execs).
- [11-30-2026] WLD-122, DUN-92: the two left are misspelt copies no script requires; the 356
  modules the pack's scripts require (`BlackBoxPlay/LightSquare_V2`, `V2_2/SelfLoopSeelie` among
  them) all have their official 3.4 body, so no module body is missing.
- [11-30-2026] The pack no longer carries the misspelt copies `BlackBoxPlay/LightSquareV2.lua` and
  `V2_2/SelfLoopSeeli.lua`.

### Scene environment zones

- **Plans:** `049_WORLD_MONSTER_NPC.md` (`open-shen-world-gadget`, the scene environment
  spawner), listed in `docs/data/scene-env-animals.md`.
- **Missing:** `Scripts/Scene/<N>/scene<N>_environment.json` zones (`zoneBitType`, area shapes,
  animal lists) for every scene but 3, 4 and 9, and the scene 3 level-1 areas added after the
  7.1-era set. Official spawns most crabs, lizards, frogs, butterflies and fireflies from these
  outside any group; here they appear only by script or the console `spawn` command.
- **Why server-side:** part of the server's script tree; the client never sees the zone, only
  the animals.
- **Packets:** `SceneEntityAppearNotify` (down, 4469) and `SceneEntityDisappearNotify` (down,
  1530) while walking or gliding over an area; `CombatInvocationsNotify` (up, 5791) for the
  player's own position.
- **Derivation:** env animals arrive as monsters or gadgets with `group_id` 0. Their `monster_id`
  or `gadget_id` per area gives the zone's animal list, and the spread of their spawn positions
  outlines the zone. Several passes per area at different times of day, since some animals are
  timed.
- **Recoverable:** partial: animal lists and rough outlines; zone bit types and exact shapes stay
  a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-20-2026]` 053 and 049: `CreateMonsterFaceAvatar` now reads the zones of scenes 3, 4 and 9
  through 017's `EnvironmentZones`, `zoneBitType` taken as the OR of `eventTypeList` (the 7.2
  client's zone enum has the same four bits). Elsewhere it finds no zone and answers -4.
- `[11-21-2026]` 049: the scene env animal spawner (`open-shen-world-gadget`) runs on the scene 3,
  4 and 9 zones. 42 of scene 3's animal zones name a level-1 area other than the 7.2 polygon
  around them (area 5 to 9 for 33 of them) and would never spawn; the load moves each animal zone
  to the 7.2 polygon around it. Elsewhere animals still appear only by script or console spawn.
- `[12-02-2026]` 049: official 7.2 spawns groupless crabs and lizards in scene 3 outside every
  zone of the 7.1-era set, so its later level-1 areas do have `ZONE_ANIMAL` zones; their
  polygons, `envType`, caps and refresh times are what is missing. An outline needs each groupless
  spawn's position together with the player's level-1 area: one animal id spans many zones across
  the map, so its bounding box settles no zone. Groupless fish are fish pool spawns (official
  `FishPoolComp`) and `CreateMonsterFaceAvatar` places group monsters, so neither outlines an
  animal or ambush zone. The loader reads any scene's `scene<N>_environment.json`, so recovered
  zones need no server change.
- `[12-02-2026]` 049: the pack holds `ZONE_ANIMAL` zones in scene 3's level-1 areas 33, 34, 35
  and 41, and one more in area 8. Its zones past the 7.1-era set (areas 8, 33, 34, 35 and 41) are
  fitted, not official, so their official polygons, caps and refresh times are still missing.
  Areas 10, 16, 21, 25 to 32, 36 to 40, 42 to 49, 51 to 61 and 70 to 77 hold no `ZONE_ANIMAL`
  zone (area 9 has only the moved zones), and every scene but 3, 4 and 9 still has no
  environment file.
- [12-04-2026] 049: pack `7.2.0-wave101` adds three fitted `ZONE_ANIMAL` zones: two mountain
  zones in area 6 and a crab zone in area 34. The areas without one and the other scenes stay as
  above.
- [12-04-2026] 049: pack `7.2.0-wave104` adds a fitted crab zone in area 31. The other areas
  without one and the other scenes stay as above.
- [12-04-2026] 049: pack `7.2.0-wave105` adds a fitted mountain zone in area 1. The other areas
  without one and the other scenes stay as above.
- [12-05-2026] 049: pack `7.2.0-wave107` adds a fitted bush zone in area 3 and a fitted mountain
  zone in area 17. The other areas without one and the other scenes stay as above.

### Gadget and monster controllers

- **Plans:** `017_RESOURCES_TABLES.md`, `018_RESOURCE_PACK.md`, `045_WORLD_ABILITY_ACTIONS.md`,
  `048_WORLD_GADGET.md`, `049_WORLD_MONSTER_NPC.md` (`open-shen-resources` `GadgetController`,
  `open-shen-script-world-gadget`, the pack's `Scripts/Gadget/`).
- **Missing:** the official `GadgetExcelConfig::server_script` column, which names each gadget's
  controller script, and every controller script new after the 7.1-era set (the pack has 117).
  The optional `Server/GadgetController.json` overlay is not in the 7.2.0 pack, so no gadget has
  a controller: `ExecuteGadgetLua` and `ServerLuaCall` ability actions find nothing and drop the
  event. Monster controller `OnDie` is skipped the same way; 11 monster rows set `serverScript`,
  and `Test_Mole_MoraDrop` and `SubFieldDrop_Mimik_Ice` are missing from the pack.
- **Why server-side:** the 7.2 `GadgetExcelConfigData` and `ConfigGadget` carry only client
  script hashes; official reads `server_script` from its own excel and the Lua from its own
  gadget folder.
- **Packets:**
  - `GadgetInteractReq` (up, 1891) and `GadgetInteractRsp` (down, 20297): interacting with the
    gadget.
  - `GadgetStateNotify` (down, 4303), `EntityPropNotify` (down, 27039),
    `ServerGlobalValueChangeNotify` (down, 21972), `SceneEntityAppearNotify` (down, 4469): the
    controller's reaction.
  - `CombatInvocationsNotify` (up, 5791) and `EvtBeingHitNotify` (up, 28582): hitting the gadget
    or monster, which raises `OnBeHurt`.
  - `LifeStateChangeNotify` (down, 7450) and `SceneEntityDisappearNotify` (down, 1530): its
    death, which raises `OnDie`.
- **Derivation:** gadgets whose reactions match one of the 117 known controllers get that
  controller's name in the overlay (`gadgetId` to `script`). A reaction no known controller
  explains needs a new script, written from the observed state, prop and spawn sequence per
  event. One packet set per gadget id, plus one per event the controller handles (`OnTimer` needs
  the gadget left alone long enough).
- **Recoverable:** partial: the mapping for gadgets that reuse a known controller; new
  controllers are guess only.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-21-2026]` 053 (`fix/script-world-gadget-element-monuments`): the 7.2.0-next pack carries
  the fan-made `Server/GadgetController.json` overlay (2,121 rows, AstaPS-Resource
  `Server/GadgetMapping.json`, which CustomGCResources matches but for two rows). Every elemental
  monument has the controller of its element there: Fire 70900007, 70900055, 70900061,
  70360035, 70330332, 70310301, 70330441; Electric 70900008, 70900056, 70330400, 70360036,
  70900402; Ice 70900009, 70900057, 70900060, 70900064, 70330401, 70360037, 70800006;
  `IceControllerActive` 70900065; Wind 70900039, 70900058, 70900062, 70330402, 70360038,
  70310300; Water 70900049, 70900052, 70330403, 70360032, 70900101; Grass 70900050, 70900053,
  70330404, 70360033; Rock 70900051, 70900054, 70900059, 70330405, 70360034;
  `RockController_CYJY` 70900102; `AllElemController` 70900063. Post-3.4 tablets have no row:
  70292148 to 70292150 and 70292156 (`*Tablet_FollowMove`) and 73176102 (`IceTablet_WithSnow`);
  only 70292149 is placed in 7.2 (group 133116048, which has no trigger).
- `[11-24-2026]` The pack carries `Server/MonsterController.json`, a server-only overlay table
  (source label `Extracted`, `{"monsterId", "serverController"}`, 11 rows) and the three
  `Scripts/Monster/` controllers it names, `Test_Mole_MoraDrop` and `SubFieldDrop_Mimik_Ice`
  among them. Official 3.4 runs only their `OnDie` (049's progress line); Open Shen does not read
  them yet.
- `[11-25-2026]` 049 (`feat/world-monster-alert-friendly-and-controller-die`): read now. A
  monster's controller is its 7.2 `MonsterExcelConfigData` `serverScript` (client data, the same
  11 rows the overlay lists, as official's own excel), run from `Scripts/Monster/<name>.lua`; the
  `Server/MonsterController.json` overlay stays unread. Only the scripts are server-side: a pack
  without `Scripts/Monster/` runs no `OnDie`. To see one, kill a monster whose row names a
  controller and read its death: `LifeStateChangeNotify` (down, 7450), then the drops'
  `SceneEntityAppearNotify` (down, 4469, born from the monster's position) and
  `DropHintNotify` (down, 24196); the drop on top of the excel `killDropId` and the script drop
  is the subfield `OnDie` drops, one of those the monster's `Server/EntityDropSubfield.json` row
  lists (`MoraDrop_Die`, `Dulins_Blood`, `LightBall`). One kill per controller; a script whose `OnDie`
  reads `element_type` needs one kill per element.
- `[12-05-2026]` 060 (`fix/player-quest-daily-task-vars`): the post-3.4 cooking pots 73076009
  (Nod-Krai), 73176094 (snow pot) and 74003011 (Natlan stove) have no row. Their abilities light
  them as the 3.4 pots do (state 0 `Fire_Off` hit by Pyro runs `ExecuteGadgetLua` 201, state 201
  `Fire_On`), and every 3.4 pot's row is `SetGadgetState`, so the lighting is dropped and an unlit
  one never lights. In official play a put-out pot cooks only once Pyro lights it, so pot 30001
  of group 133601030 (placed at state 0, The Chef's Tale) opens nothing (QST-286). To confirm
  each, hit the unlit pot with Pyro and read `GadgetStateNotify` (down, 4303) to 201: one hit per
  gadget id. The Fontaine stoves 70330521 and 70330585 have no lighting action and need no row.
- `[12-23-2026]` The 7.3 pack infers the controller of 62 newer gadgets from the values their
  abilities send: fire basins, bonfires and stoves (73176045, 73176095 to 73176098, 70331421), the
  gather crystals 70540087, 70540089 and 70590084, the sponge plants, Snezhnaya's snowball
  launchers, the undersea fish cannon and the relic ball receivers. Still missing, because the
  values say too little: the relic balls themselves (70801005, 70801008 to 70801010), the
  reposition triggers (70801038), the moon towers (`SceneObj_Pohjola_Property_Ani_Prop_MoonTowerPrefab_01`),
  the flytrap 73045189 and the battle golems (70292225, 70292303, 73019109, 73019120, 73019163).

### Vision level grid widths and ranges

- **Plans:** `017_RESOURCES_TABLES.md`, `030_GAME_RUNTIME.md`, `040_WORLD_SCENE_AOI.md`,
  `046_WORLD_GROUP.md` (`open-shen-world-scene`, `Server/VisionLevel.json`).
- **Missing:** the grid width and vision range of each vision level, and a level for
  `VISION_LEVEL_HALF_REMOTE` (64 gadget rows in 7.2). The pack's six rows are fan-made seed
  values; half remote takes `half_remote_level`, Normal by default.
- **Why server-side:** official reads them from `HK4EDesignConfig::findGridWidth` and
  `findVisionRange`; the client only knows the enum code.
- **Packets:** `SceneEntityAppearNotify` (down, 4469) and `SceneEntityDisappearNotify` (down,
  1530) with `VisionType` meet and miss, while walking straight towards and away from an entity;
  `CombatInvocationsNotify` (up, 5791) for the player's position at each.
- **Derivation:** the distance between the player and the entity when it appears or disappears,
  grouped by the entity's vision level (from its gadget or monster config), gives `range`; the
  jumps in that distance as the player crosses grid lines give `gridWidth`. A few dozen
  approaches per level, half remote gadgets included.
- **Recoverable:** full for `range` and the half remote level; `gridWidth` partial: the width is
  inferred from appear-distance jumps, so grid alignment stays a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-22-2026] The `LittleRemote` seed (range 16, width 40, so one cell) is too short for quest
  390's light seals. Seal logic gadget 70950007 is `VISION_LEVEL_LITTLE_REMOTE`, and its group
  Lua tells the client to create the light bullet with a transient `ChestTrap` (103) that only
  viewers receive (official `notifyViewingPlayers` too). Group 133007229's seal 975 sits 2 to 3
  cells of 40 m from its light points 970 to 972, so on the 7.2 client the seal had left sight
  (`SceneEntityDisappearNotify` MISS) before each pickup and no bullet was made. The group's
  design therefore needs at least 3 cells at width 40 (range 120 or more); every other non-nearby
  seed row is 4 cells (80/20, 1000/250, 4000/1000). A disappear of a 70950007 gadget carried
  while walking away from it gives the official value (`fix/world-gadget-lightlock-bullets`).
- [11-22-2026] Agent pick until that packet set: `LittleRemote` seeded at range 160, width 40 (4
  cells), in the game's seed and the pack overlay (040, `fix/world-gadget-lightlock-bullets`).
- `[11-30-2026]` 040 (`feat/world-gather-drops-misc`): `VISION_LEVEL_HALF_REMOTE` is
  inferred at range 400 and grid width 100. `VisionLevel::HalfRemote` takes
  that spec unless `Server/VisionLevel.json` names the level; the other six rows stay open.
- [11-30-2026] The pack's `Server/VisionLevel.json` carries the grid width and range of every
  level but `VISION_LEVEL_LITTLE_REMOTE`, which keeps its seed (range 160, width 40);
  `VISION_LEVEL_SUPER` is grid 400, range 4400. Still missing: little remote (WLD-62).
- [12-03-2026] Filled: the live pack's `Server/VisionLevel.json` holds every level, with
  `VISION_LEVEL_LITTLE_REMOTE` at range 160, width 40; nothing is missing (WLD-62).

### Drop trees

- **Plans:** `017_RESOURCES_TABLES.md`, `018_RESOURCE_PACK.md`, `032_GAME_SEAM.md`,
  `048_WORLD_GADGET.md`, `050_WORLD_DUNGEON.md`, `055_PLAYER_ITEM.md`, `056_PLAYER_AVATAR.md`
  (`open-shen-resources` `server/drop.rs`, `Server/DropTable.json`, `Server/DropSubTable.json`),
  listed in `docs/data/empty-drop-rows.md`.
- **Missing:** official `DropTreeData` and `DropLeafData`. The pack's 13,823 and 1,885 rows are
  fan-made seeds from AstaPS-Resource: 1,409 rows are empty (841 and 568), 625 boss tag rows name
  drop ids neither table has, the player level bounds `minLevel` and `maxLevel` are absent (read
  as 0, unbounded), and rows for content after the seed are absent. An empty row drops nothing;
  a missing id makes the interact answer `GADGET_INTERACT_COND_NOT_MEET`. Dungeon statue drops,
  expedition rewards and monster `killDropId` and `hpDrops` all roll here.
- **Why server-side:** the client excel only names drop ids (`killDropId`, `rewardDropId`,
  statue drops); the trees behind them live in the server's drop excel, and the client is shown
  only `RewardPreviewExcelConfigData`.
- **Packets:**
  - `GadgetInteractReq` (up, 1891) and `GadgetInteractRsp` (down, 20297): opening a chest or
    claiming a statue.
  - `SceneEntityAppearNotify` (down, 4469): each dropped item as a gadget with
    `trifle_gadget.item`, at its landing position.
  - `DropHintNotify` (down, 24196): `item_id_list` for items that went straight to the bag.
  - `ItemAddHintNotify` (down, 5662) and `StoreItemChangeNotify` (down, 7608) with `reason`;
    `GadgetAutoPickDropInfoNotify` (down, 6237, `item_list` only) for auto-picked drops.
  - `DungeonSettleNotify` (down, 26907): a dungeon pass, before the statue.
  - `AvatarExpeditionGetRewardRsp` (down, 23263): collecting an expedition.
  - `LifeStateChangeNotify` (down, 7450): a monster death, followed by its drops.
- **Derivation:** key each drop event by its source drop id (from the chest, statue, monster or
  expedition row) and the player's world level and adventure rank (`PlayerPropNotify`, down,
  22660, and `PlayerEnterSceneNotify.world_level`). The union of item ids over many events gives
  a leaf's `dropVec` items, the count spread gives each `countRange`, and the frequency of each
  item gives its weight. A node's `randomType` (all or one of) shows as items that always arrive
  together or never do. Each drop id needs tens of events per level band for weights; one event
  proves an item exists.
- **Recoverable:** partial: item lists and count ranges; weights are estimates and the tree's
  inner nodes are a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-20-2026] Re-checked CustomGCResources and the AstaPS drop snapshot: none of the 1,409 empty
  rows (1000100 included) is filled in any allowed source.
- [11-23-2026] Home crops (`052_WORLD_HOME.md`): of the 58 `dropID`s in
  `HomeWorldPlantExcelConfigData`'s gathers, 25 are missing from `Server/DropTable.json`; the 33
  present each drop the gather point's own item once, so 052 harvests through the gather row's
  item and never rolls them.
- [11-23-2026] Open-world trees (`032_GAME_SEAM.md`, `seam/tree.rs`): `TreeDropExcelConfigData`
  names drop ids 21300001 to 21300034, one per 7.2 tree type, but `Server/DropTable.json` has
  only 21300001 to 21300017 (each one wood, 101301 to 101317), so trees of types 18 to 34 drop
  nothing. To settle: hit each newer tree type (`HitTreeNotify`, up, 27250, gives `tree_type`)
  and read the wood its `DropHintNotify` (down, 24196) and `ItemAddHintNotify` (down, 5662) name;
  the item and count fill that type's drop row.
- [11-29-2026] Stygian Onslaught artifact domains (`083_FEATURE_LEY_LINE.md`): the statue drops of
  `LeyLineReliquary` ids 12 to 22 are missing from `Server/DropTable.json`: 12 (dungeon 5063,
  drop 85245500), 13 (5067, 85345500), 14 (4483, 85155500), 15 (4487, 85255500), 16 (4513,
  85355500), 17 (5021, 85165500), 18 (5025, 85265500), 19 (4668, 85175500), 20 (4686, 85275500),
  21 (4690, 85375500) and 22 (4706, 85185500). The Stygian Onslaught claim without a drop row and
  the reward statue claim in those dungeons (DUN-42) both refuse with `FAIL`, charging nothing.
- [11-29-2026] Pack wave60 seeds the statue drops of the 140 domains after 3.4 that had none
  (the 11 above among them) as equal fallbacks: each copies the official 3.4 statue tree of the
  same domain kind and level band, fills it from the domain's reward preview with equal weights,
  and adds group rows for artifact sets 15027 to 15048. A server-only tree replaces the fallback.
  Dungeon 5116 (a test domain) has a statue cost but statue drop 0 and stays without one.
- [12-03-2026] WLD-222: pack `7.2.0-wave98` adds the trees and leaves of official 4.0 data the
  pack lacked (293 drop rows, 107 sub rows), among them chest drops 1050256 to 1050269 and
  草龙's 461000000 to 461002400, and drop rows 21300018 to 21300034, so trees of types 18 to 34
  drop their wood (101318 to 101334). 1,464 rows are empty; the 381, 384 and 385 tag rows are
  empty in official 4.0 too. Boss tag rows naming no drop row fall from 625 to 599. Still
  missing: the trees newer than official 4.0 data.
- [12-29-2026] ACC-165: the 20 expedition rewards newer than official 4.0 (drops 205170100 to
  205360700, four lengths each) had no row, so collecting one was refused with `FAIL`. They are
  inferred from the client's reward preview of the same length, which 61 of the 64 older rows
  equal in items and counts. The other three, the 8 to 20 hour ore rewards (205010300, 205010500,
  205010700), lacked the Iron Chunks the page shows; they pay them now, as 702's ore does.

### Chest drop tags

- **Plans:** `017_RESOURCES_TABLES.md`, `018_RESOURCE_PACK.md`, `048_WORLD_GADGET.md`
  (`open-shen-world-gadget`, `Server/ChestDrop.json`).
- **Missing:** official `ChestDropData`: each `drop_tag`'s drop id and count by `minLevel`, plus
  its `category` and `item_limit_type`. The pack's 1,771 rows over 215 tags are the AstaPS seed.
  In-game, a common chest gave no Primogems: in the seed, `解谜低级蒙德` and `战斗低级蒙德` reach
  item 201 only from their `minLevel` 26 rows (52010500, 51010500), never at levels 1 to 21, so
  either those rows lost it or official grants chest Primogems another way.
- **Why server-side:** group scripts name only the tag; the tag table is server excel.
- **Packets:** as for [Drop trees](#drop-trees), opening chests; `GadgetInteractRsp` (down,
  20297) and `WorldChestOpenNotify` (down, 22094) mark the open.
- **Derivation:** a chest's tag and `level` come from its group script (scene, group, config
  id). Open chests of one tag across the level bands; the item set per band names the drop id
  behind that band (match it against [Drop trees](#drop-trees)) and the band edges give
  `minLevel`. Primogem and Mora counts per chest settle `dropCount`. One tag needs several chests
  per band.
- **Recoverable:** partial: level bands and item sets; the exact drop id is a guess when two
  trees give the same items.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [12-03-2026] WLD-222: pack `7.2.0-wave98`'s `Server/ChestDrop.json` holds 1,797 rows: official
  4.0's rows for 灵龛枫丹 and 草龙's 25 level bands join the seed, each naming a drop row the pack
  holds. Still missing: official rows for the seed's tags and the tags newer than official 4.0
  data.

### Chest drop fields in group scripts

- **Plans:** `017_RESOURCES_TABLES.md`, `018_RESOURCE_PACK.md`, `048_WORLD_GADGET.md`
  (`Server/ChestDropFix.json`), listed in `docs/data/chest-drops.md` and
  `chest-empty-drop-rows.md`.
- **Missing:** 3,674 common chests in the 7.1-era scripts have neither `chest_drop_id` nor
  `drop_tag` and answer `FAIL`; 273 more sit on `chest_drop_id = 1000100`, empty in every source,
  and open with nothing. Chests in the scripts that fail to load are not counted. The
  `ChestDropFix` overlay that would fix them is empty.
- **Why server-side:** these are group Lua fields; the client sees the chest gadget, not its
  drop.
- **Packets:** as for [Chest drop tags](#chest-drop-tags), opening each listed chest.
- **Derivation:** match one chest's items against the tag tables at its level: a match gives a
  `dropTag` row, a unique tree gives a `chestDropId`. One open per chest, two when the first is
  ambiguous.
- **Recoverable:** partial: most chests settle on a tag; unique drop ids stay a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-20-2026] Re-checked every AstaPS-Resource commit and branch and the CustomGCResources scene
  dump: none gives a drop for the 3,674 bare chests; `ChestDropFix` stays empty.
- [11-30-2026] WLD-224: the pack's `Server/ChestDropFix.json` holds entries, most in scene 3,
  each a `dropTag` the `ChestDrop` table holds: one on a chest whose script has no drop gives it
  that tag, and one naming a chest its group script lacks, or a group with no script, does
  nothing. No entry overrides a script drop. The other chests without a drop still answer `FAIL`.
- [12-03-2026] WLD-224: the live pack's `Server/ChestDropFix.json` holds 2,320 entries and gives
  1,175 chests whose script has no drop a drop tag. The other chests without a drop remain.

### Monster drop tags

- **Plans:** `018_RESOURCE_PACK.md`, `032_GAME_SEAM.md`, `049_WORLD_MONSTER_NPC.md`
  (`open-shen-game` seam `monster_drop.rs`, `Server/MonsterDropTag.json`).
- **Missing:** official `MonsterDropData` (`drop_tag`, `min_level`, `drop_id`, `drop_count`).
  The pack's 1,150 rows over 46 tags are the AstaPS seed; group script `drop_tag` and `drop_id`
  fields the 7.1-era scripts lost behave like the chest case. The poly-drop path
  (`getCurrentMonsterDropTag` through `MonsterRelationship`) is not built.
- **Why server-side:** server drop excel; the client never sees a monster's tag.
- **Packets:** `LifeStateChangeNotify` (down, 7450) for the kill, then
  `SceneEntityAppearNotify` (down, 4469) trifles, `DropHintNotify` (down, 24196) and
  `ItemAddHintNotify` (down, 5662).
- **Derivation:** group drops by the dead monster's `monster_id`, group and config id and its
  level (the `PROP_LEVEL` entry in `SceneEntityInfo.prop_list` of its `SceneEntityAppearNotify`,
  down, 4469, or the group's level); the item set per level band names the tag's drop id and
  `minLevel`, the number of rolls gives `dropCount`. Tens of kills per monster kind per band.
- **Recoverable:** partial, as for [Drop trees](#drop-trees).
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [12-23-2026] The 7.3 pack infers tags for the 29 enemy families since 3.4
  (`inferred_monster_<InvestigationMonsterConfigData id>`): the rows of an official tag of the same
  rank, with the family's own materials. Still missing: the real tags, counts and chances of those
  families, and the drops of bosses newer than 3.4.

### Boss and blossom chests

- **Plans:** `048_WORLD_GADGET.md`, `050_WORLD_DUNGEON.md` (`open-shen-world-gadget`).
- **Missing:** the drop rows behind boss and ley line chests (160 of them in the scripts sit on
  empty drop rows and stay shut), and the `take_num` and `life_time` each group script's
  `boss_chest` sets (group Lua fields, see
  [Server group, block and scene Lua](#server-group-block-and-scene-lua)); the tag is resolved at
  the boss's dead level. Boss chests open through 048's `boss_chest.rs` with the script's
  `take_num` and `life_time`, in dungeon scenes too (050, the take count per dungeon serial). The
  weekly boss domains newer than 3.4 have no drop rows for their tags (`正机之神` in scene 20199,
  `仆人` in 20214, `魔女` in 20258, `博士` in 20335 and 20342), so their chests answer `FAIL`;
  scene 20236 has no `boss_chest` gadget in its scripts at all. Scene 20179 (dungeons 139 to 142)
  names Scaramouche's `「正机之神」` tag, as 20154 does, so its chest claims with that tag's rows,
  whatever its official drop was.
  A blossom chest `CreateBlossomChestByGroupId` makes is claimed through world-gadget's
  `blossom_chest.rs` (069), rolling the `BlossomRefresh` row's `dropVec` ids from
  `Server/DropTable`; group blossom chests it did not make still refuse.
- **Why server-side:** drop trees and the reward choice are server excel and code.
- **Packets:** `SceneEntityAppearNotify` (down, 4469) with `boss_chest` (`resin`,
  `qualify_uid_list`, `monster_config_id`) or `blossom_chest` (`resin`, `dead_time`,
  `refresh_id`) after the boss dies or the ley line is cleared; `GadgetInteractRsp` (down,
  20297) and the drop packets of [Drop trees](#drop-trees) on claim;
  `WorldOwnerBlossomBriefInfoNotify` (down, 20409) for the ley line's `reward_id` and
  `monster_level`; `SceneEntityDisappearNotify` (down, 1530) when the chest goes.
- **Derivation:** `resin` from the chest info; `life_time` from the gap between the chest's
  appear and its `SceneEntityDisappearNotify` (or its first refusal); `take_num` from how many
  claims succeed. Items per claim, keyed by boss or `refresh_id` and world level, rebuild the drop
  rows as in [Drop trees](#drop-trees). One claim per boss per world level for the item set, tens
  for weights.
- **Recoverable:** partial, as for [Drop trees](#drop-trees); `resin` full, `life_time` and
  `take_num` partial.
- **Recorded:** `[11-19-2026]` plan 079 sweep; `[11-24-2026]` world boss chests built (048);
  `[11-28-2026]` dungeon boss chests built (050).
- [12-02-2026] Partly settled: the chests' `resin` and `life_time` are those the pack's scripts set
  (40 and 600 s for the world bosses, 60 and 1800 s for the weekly bosses but Andrius, whose
  chest in group 133002259 keeps official 3.4's 60 and 600 s), so no rule by resin is needed.
  Group 133719015's chest (config 15002) also has `monster_config_id` 15001 and
  `life_time` 600, which its script lacks, and group 220258004's (config 4060) has
  `monster_config_id` 4063, not the script's 1002, a monster the group lacks; both are pack fixes.
  Still missing: the drop rows, and `take_num` of 133719015's chest (`docs/server-data-new-cases`).
- [12-02-2026] WLD-239, DUN-44: the live pack carries both chest fixes: 133719015's config 15002
  names monster 15001 with `life_time` 600, and 220258004's config 4060 names 4063. Its `take_num`
  100 on 133719015's chest is a pack choice, not official. Still missing: the drop rows, and that
  chest's official `take_num` (`docs/wave79-unblocks`).
- [12-02-2026] The live pack gives scene 20236's chest (group 220236004, config 4017) a
  `boss_chest` naming the group's only monster (config 4001), 60 resin, 1800 s and one take, as
  every weekly boss domain chest. The gadget has no `drop_tag`, so it still claims nothing. Still
  missing: its drop and the drop rows above (`docs/wave80-unblocks`).

### Subfield drops

- **Plans:** `048_WORLD_GADGET.md`, `053_SCRIPT_LIB.md` (`DropSubfield` ScriptLib, ore veins).
- **Missing:** official `DropSubfieldData` (subfield name and level to drop id) and
  `EntityDropSubfieldData`. Not bound, so ore veins and the other `DropSubfield` sources drop
  nothing. The subfield names are client data: the 7.2 ability configs' `DropSubfield` actions
  carry them as `subfieldName` (`Ore_Dig`, `ElementBall`, `MoraDrop`, `ElectricRock_Destroy` and
  others). Trees are not here: they drop through `HitTreeNotify` and the 7.2 client's
  `TreeDropExcelConfigData` `dropId`, so only [Drop trees](#drop-trees) is missing for them.
- **Why server-side:** server drop excel; the client names the subfield, never its drop.
- **Packets:** `CombatInvocationsNotify` (up, 5791) hitting the ore or gadget;
  `SceneEntityAppearNotify` (down, 4469) trifles; `DropHintNotify` (down, 24196) and
  `ItemAddHintNotify` (down, 5662).
- **Derivation:** key each break by the `subfieldName` the entity's ability config fires at that
  hit stage (crack, break) and the entity's level; the items and counts give that subfield's drop
  row as in [Drop trees](#drop-trees). Tens of breaks per subfield.
- **Recoverable:** partial, as for [Drop trees](#drop-trees).
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-20-2026]` 049: bound now. The server reads `Server/DropSubfield.json` (`id`, `maxLevel`,
  `dropId`) and `Server/EntityDropSubfield.json` (`entityType`, `entityId`, `maxCount`,
  `subfields` of `name` and `dropSubfieldId`), both optional and absent from the 7.2.0 pack. The
  7.2 ore veins reach them through their `SubfieldDrop_*` controller's `OnDie`. A packet set also
  gives `maxCount`: the breaks or hits after which an entity stops dropping. Still missing: the
  per-player `dailyMaxCount` (the day's drops before one player stops getting any).
- `[11-20-2026]` 049: the daily count is not built yet. `dailyMaxCount` would join
  `Server/EntityDropSubfield.json` rows, 0 taking the 7.2 client's
  `CONST_VALUE_DROP_SUBFIELD_PARAM` (9999, slot unconfirmed). To see it, one player breaks the
  same entity kind (for example ore vein 70520001) across one server day, counting the breaks
  whose `DropHintNotify` (down, 24196) still names items; the count where drops stop is the row's
  value, and none stopping by a few hundred means the const.
- `[11-29-2026]` 055: the server reads each `Server/DropSubfield.json` row's optional
  `sourceType`, official `DropSubfieldExcelConfig`'s item limit type (one-off or daily subfield
  drop), which the subfield's drop counts under (ACC-101); the 7.2.0 pack's rows lack it, so those
  drops count under none; a subfield newer than the 3.4 rows stays untyped.
- `[11-30-2026]` 048 (`feat/world-gather-drops-misc`): the live pack carries the official 3.4
  `Server/DropSubfield.json` (37 rows) and `Server/EntityDropSubfield.json` (58 rows), so the 3.4
  ore veins and crates drop. Every 3.4 row leaves `dailyMaxCount` empty (the const's 9999), so
  the daily count changes nothing on 3.4 rows. Still missing: rows for subfields and entities
  newer than 3.4; for a break per gadget and level, the subfield it fired must be matched from the
  client's ability configs by hand.

### Drop landing and spread constants

- **Plans:** `048_WORLD_GADGET.md`, `049_WORLD_MONSTER_NPC.md` (`open-shen-world-gadget`,
  `Server/DropMaterial.json`, `[game.world.drop]`).
- **Missing:** official 3.4's `MAX_SPLIT_COUNT` (30 today, from 7.2 behaviour); the range of
  `getDropSurroundPlayers` (owners are the killer or the world owner today; its list is also who
  qualifies for a boss chest, official `onBossMonsterDie`, so it bounds the co-op claim range);
  `KillDropSightRange`. The material `autoEnterBag` flag is not here: the pack seeds its column
  (018, format 2.12).
- **Why server-side:** server code constants.
- **Packets:** trifles in `SceneEntityAppearNotify` (down, 4469) after a kill or chest, counted
  per item line; in co-op between two clients the recorder runs, which client receives the
  trifles and `ItemAddHintNotify` (down, 5662), with each client's avatar position from
  `SceneEntityMoveNotify` (down, 1647).
- **Derivation:** the largest trifle count for one split material line gives `MAX_SPLIT_COUNT`,
  counted per drop line: one appear notify can carry several drops of one item, and skill
  particles are not split drops;
  the farthest of the recorder's co-op clients still given a share bounds the surround range.
  Tens of split drops, a few co-op kills at growing distances.
- **Recoverable:** full for `MAX_SPLIT_COUNT`; the ranges partial.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-20-2026]` 048: the two ranges are one. Official `Scene::getDropSurroundPlayers(pos)` takes
  `ConstValueExcelConfigMgr::getKillDropSightRange()` and keeps each scene player whose current
  avatar is strictly closer than it in 3D (`getAvatarsInRange`, a dead avatar included). The
  getter's body and member are not in the 3.4 decompile, no 3.4 `CONST_VALUE_*` name matches, and
  no 7.2 `ConstValueExcelConfigData` row holds it, so the value comes only from the packet set
  above. Surround drops wait on it.
- `[11-20-2026]` 049: subfield drops stand in every player in the creature's scene for
  `getDropSurroundPlayers`, a superset of the unrecovered range; none in the scene drops nothing.
- `[11-28-2026]` 049 recheck: still unrecovered. The 3.4 decompile lacks `loadConfig`, where the
  getter's member is filled. Every 3.4 const row has a name, and the only one naming a kill drop
  is `CONST_VALUE_KILL_DROP_EXP_CONFIG` (63), one value of 100 in 3.4 and in 7.2; nothing
  decompiled reads it by name, so it is a candidate only. Official uses the one surround list for
  every drop, banned or not: `Monster::dropDie` (script and excel drops, `owner_player_vec` taken
  from it), `dropChangeHp`, `Gadget::dropDie` and the subfield drop. When the scene owner is in
  simulation (`Player::getIsInSimulation`) the list is his current avatar alone, range unread.
  Our stand-ins (killer and engaged players, killer else world owner, every scene player) stay
  until the range lands. The packet set above settles the candidate: a co-op sharer past 100 or a
  non-sharer inside it rules it out.
- `[11-30-2026]` 048 (`feat/world-gather-drops-misc`): `[game.world.drop] max_split_count`
  defaults to 30, from 7.2 behaviour: a split line longer than 30 lands as 30 single pieces and
  one holding the rest. Official 3.4's value stays unread (a function-local static the decompile
  never shows); the surround range stays open.
- `[12-02-2026]` 048 (`docs/catalogue-blocker-rewording`): 30 is the value the server uses
  (`[game.world.drop] max_split_count`'s default, WLD-252 and WLD-254), from 7.2 behaviour;
  official 3.4's stays unread. A per-item trifle total over one appear notify is no cap reading:
  each drop line splits on its own (`split_drops`, as official `dropAndSplitItems`), so two lines
  of one item can land more trifles together; only one line split short of its count shows it.

### Item output limits

- **Plans:** `032_GAME_SEAM.md`, `055_PLAYER_ITEM.md` (`open-shen-player-core`).
- **Missing:** the caps (`ItemLimitData`) and refresh types (`OutputControlLimitData`) of items
  and item limit types newer than 3.4, which the pack's `Server/ItemLimit` and
  `Server/OutputControlLimit` (the official 3.4 rows) lack, so those are never capped; the output
  control count columns of `OutputControlLimitData`, `ItemLimitConstValueData`,
  `ItemLimitWhiteListData` (alerts only) and `TagArrangeLimit`.
- **Why server-side:** server excel only; the client sees just the reduced reward.
- **Packets:** `ItemAddHintNotify` (down, 5662) and `DropHintNotify` (down, 24196) over a long
  farming session; `PlayerStoreNotify` (down, 20892) at login for the starting counts.
- **Derivation:** the point in a day where a repeatable source stops giving an item, or gives
  less, is that item's cap for that limit type. One full day of farming per source kind, repeated
  on a second day to tell daily from total caps.
- **Recoverable:** partial: caps that were hit during the packet set.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-28-2026]` 062: the op activity daily double limit (official `checkDropBonus`) uses 3.4's
  `LIMIT_CONST_VALUE_DAY_BONUS_COUNT` of 3, both bonus output switches on, as code constants
  until the pack carries `ItemLimitConstValueData`.
- `[11-28-2026]` 055: the caps are applied (ACC-101) from the pack's official 3.4 rows; only
  newer items and limit types stay uncapped.
- `[11-29-2026]` 055: the drop row counts (`everydayLimit`, `historyLimit`, `activityLimit`) are
  applied from `Server/DropTable.json`, whose columns match the official 3.4 drop trees row for
  row; the rows newer than 3.4 (the equal fallbacks among them) carry none and are never counted.
  To settle: in the same farming session, the roll at which a newer source stops dropping
  anything at all (no `DropHintNotify`, no `ItemAddHintNotify`) gives its row's count.
- `[11-30-2026]` 055: the limit types' own output counts (`OutputControlLimitData`'s count
  columns) and the caps' `isForbidAlert` are read (ACC-101). Not server data: the pack's
  `OutputControlLimit` rows carry official 3.4's counts and daily no-alert flag, `everydayLimit`
  on 9 rows (28, 29, 30, 32, 33, 1509, 1510, 2007, 2300), `activityLimit` on 9 (94, 99, 101,
  1511, 2403, 2604, 2802, 3001, 3202) and `isForbidAlertOnDailyLimit` on 32 and 33; no 3.4 row
  sets `historyLimit`. The server reads `everydayLimit`, `historyLimit`, `activityLimit` and
  `isForbidAlertOnDailyLimit` on `Server/OutputControlLimit` and `isForbidAlert` on
  `Server/ItemLimit` (no 3.4 row sets it); any other spelling fails the item limit load. With the
  counts in, a monster kill must roll as many drops as official: each `roll_drop` call counts once
  under its limit type. `ItemLimitWhiteListData` stays unread: it only mutes
  alerts and log levels.
- `[12-01-2026]` 055: the reward side is built (official `checkAndRecordBeforeReward`, ACC-101).
  Each reward's limit type (`sourceType`) and its `everydayLimit`, `historyLimit` and
  `activityLimit` are server-only `RewardExcelConfig` columns; official 3.4's rows carry them and
  the server reads them from `Server/RewardOutputControl.json`, which the 7.2.0 pack lacks, so
  every reward passes with only its limit type counted until a pack carries it. Rewards newer than
  3.4 have no official row and stay uncounted. To settle: a reward whose claim succeeds while no
  `ItemAddHintNotify` (down, 5662) follows, on a second claim or a claim under another source,
  gives its row's count or its source type.
- `[12-01-2026]` 055: a parent quest's reward passes official `getParentQuestItemLimitType`,
  whose first choice is the main's activity type (`MainQuestExcelConfig.activity_type`, then the
  activity's reward limit type); that server-only column is missing from the 7.2
  `MainQuestExcelConfigData`, so every main rewards under `QUEST` (3) or, repeatable,
  `REPEATABLE_QUEST_REWARD` (38). Official 3.4's rows carry the column for 3.4 mains. The limit
  type never reaches the client, so no packet records it.
- `[12-01-2026]` 055: a parent quest's reward now passes the reward limit type of the activity its
  7.2 `activityId` names, standing in for the missing activity type. Still missing: the activity
  type of an activity main whose 7.2 row names no activity, and the mains whose official activity
  type differs from their activity's (official passes `QUEST` for a main naming an activity but no
  type). The reward rows of those mains keep their caps in `Server/RewardOutputControl.json` with
  no source type (`sourceType` 0 admits every limit type), so their rewards are not type-checked.
  Not in the packets: the type stays on the server.
- `[12-01-2026]` 055: the pack carries `Server/RewardOutputControl.json`, official 3.4's rows
  (5,882; the 110 with `sourceType` 0 are the ones the line above names). Rewards newer than 3.4
  still have no row.
- `[12-01-2026]` 061: a world watcher reward (QST-292) names its limit type through
  `WorldWatcherRewardedGoalConfigData`, by name only; none of its seven names
  (`ITEM_LIMIT_LOCAL_LEGEND`, `ITEM_LIMIT_NORDKALAI_OFFERING_QUEST_REWARD`,
  `ITEM_LIMIT_HOLIDAY_MEMORY_BOOK_REWARD`, `ITEM_LIMIT_MOON_NIGHT_CARD_REWARD`,
  `ITEM_LIMIT_SNEZHNAYA_BOOK_REWARD`, `ITEM_LIMIT_AVATAR_LINNEA_PLAY_REWARD`,
  `ITEM_LIMIT_ACTIVITY_MARIONETTE_PLAY_REWARD`) has a 3.4 code, and the client holds none, so the
  take grants under no limit type until their codes and caps land. Not in the packets: the type
  stays on the server.

### Gather respawn and gather point lists

- **Plans:** `030_GAME_RUNTIME.md`, `048_WORLD_GADGET.md`, `053_SCRIPT_LIB.md`
  (`open-shen-world-gadget`, `GetGatherConfigIdList`).
- **Missing:** which `CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID` slot each `GatherSaveType` takes
  (the four periods are the client's `RefreshPolicyExcelConfigData` rows; a flat 48 h today, human
  ruling), and official
  `gather_point_list_map`, whose loader is not recovered and whose source no 7.1-era group script
  carries (`GetGatherConfigIdList` is a stub). Official also loads `MultiStateGatherData`, which
  no plan reads yet.
- **Why server-side:** the slot meaning lives in server code, and the point lists in a server
  config the client never receives.
- **Packets:** `SceneEntityAppearNotify` (down, 4469) with `gather_gadget.item_id`, revisiting a
  picked point; `GadgetInteractRsp` (down, 20297) on pick-up; `PlayerGameTimeNotify` (down, 2518)
  and the packet clock for elapsed time.
- **Derivation:** match each observed respawn gap (picking a point to seeing it appear again) to
  one of the four periods, keyed by the gather row's save type, using only rows that carry one
  (159 of the 763 7.2 rows); that gives the save type's slot. The `config_id`s of gather gadgets
  one group shows give that group's point list. Several revisits per save type, spread over three
  or four days.
- **Recoverable:** full for the slots of save types revisited; point lists only for groups
  visited.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-30-2026] WLD-203: official 3.4 group scripts carry no point list key; a tree's fruit gather
  (point type 3011) names the tree as `owner`, which the pack's scripts keep (8,219 `owner`
  entries). `GetGatherConfigIdList` now reads the list as those `owner` gathers (agent); a
  packet set of a struck tree's `GadgetStateNotify` (down, 4303) on its fruit would confirm it.
  The list keeps the group script's order, while official's loader order is unrecovered;
  `ElementFlora02.lua` treats its first and second gather apart, so a packet set of one would
  confirm the order too.
- `[11-30-2026]` 048 (`feat/world-gather-drops-misc`): built on official 3.4 data and the wiki.
  The 3.4 `GatherData` save types put iron chunks under `LOW`, white iron under `MID`, crystal
  chunks under `HIGH` and local specialties under `OWN`; the Fandom wiki gives them 24, 48 and 72
  hours and 46 hours. Only one slot order fits: `OWN` takes slot 0 (990000, a 172,800 s interval),
  `LOW`, `MID` and `HIGH` slots 1 to 3 (990010 to 990030, 1 to 3 day begins). A row without a save
  type keeps the flat `respawn_after`. As official, a day-begin point counts from its group's
  time for its save type (`group_refresh_time_map_`), an `OWN` point from its own pick.
- [12-23-2026] The 7.3 pack gives 11,724 gather objects of the newer groups the `point_type` of their
  `GatherExcelConfigData` row, so they grow back. For a gadget two rows name, the first is taken.

### Artifact stat weights

- **Plans:** `018_RESOURCE_PACK.md`, `055_PLAYER_ITEM.md` (`open-shen-resources`
  `server/reliquary_weight.rs`, `open-shen-player-core`).
- **Missing:** official `ReliquaryMainData` weights and `ReliquaryAffixData` `weight` and
  `upgrade_weight` (the pack's 66 and 350 rows come from an older client's excel through
  AstaPS-Resource, and the 7.2 client strips the column); `ReliquaryPowerupWeight` (not in the
  pack, so every power up is 1; Grasscutter's 90, 9, 1 is the nearest seed); and
  `ReliquaryMainPropGuaranteeExcelConfig` (official `ReliquaryPoolData`), the per-set main stat
  guarantee, not built. Without weights an artifact classifies `None` and a chest that can drop
  one stays closed.
- **Why server-side:** the client's reliquary tables carry no weight columns, and the guarantee
  and power up tables are server excel.
- **Packets:** `StoreItemChangeNotify` (down, 7608) for each new artifact, with its
  `main_prop_id` and `append_prop_id_list`; `ReliquaryUpgradeRsp` (down, 26976) with
  `power_up_rate`, `old_append_prop_list` and `cur_append_prop_list`, enhancing artifacts.
- **Derivation:** main prop frequency per slot and depot gives the main weights, the first append
  props per depot the affix `weight`, the prop chosen on each upgrade `upgrade_weight`, and the
  `power_up_rate` spread the power up weights. A run of same-set main stats followed by a forced
  one hints at the guarantee. Thousands of artifacts for usable estimates.
- **Recoverable:** partial: estimated weights; the guarantee's rule is a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-20-2026] `ReliquaryPowerupWeight` is seeded with Grasscutter's 90, 9, 1 per hundred (pack
  format 2.3), so power ups roll; still fan-made, not official.
- [11-24-2026] The pack carries `Server/ReliquaryMainPropGuarantee.json`, a server-only overlay
  table (source label `Extracted`) of the 26 guarantee rows (`mainPropId`, `propType`,
  `baseGuaranteeCount`, `baseGuaranteeCountRange`). Still missing: the guarantee depot id of each
  set, a server-only `ReliquarySetExcelConfig` column (0, 1 or 2) official checks before any
  guarantee runs; until a table carries it the guarantee is not built (055's progress line).
  `ReliquaryMainStatWeight`, `ReliquarySubStatWeight` and `ReliquaryPowerupWeight` in the same pack
  are read as before.
- [12-01-2026] The guarantee is built (055, ACC-121) and reads the set's depot from a
  `guaranteeDepotId` column on `ReliquarySetExcelConfigData`. Official 3.4's `ReliquarySetData`
  names it for its domain sets (14001 to 14004 and 15002 to 15028: of each domain's two sets the
  lower id is depot 1, the higher depot 2), so the
  pack tool can seed those; the 7.2 sets newer than 3.4 (15029 on) have no official value and stay
  0, unguaranteed. Packets: `StoreItemChangeNotify` (down, 7608) for each 5 star artifact a player
  gains from one domain pair's sets, with its `main_prop_id`. Derivation: a forced main stat shows
  as a main prop coming up right as its miss run reaches the row's count range; which sets share
  one run of misses gives each set's depot. Recoverable: partial: the depots, from long runs.
- [12-02-2026] ACC-121: the pack's `ReliquarySetExcelConfigData` carries official 3.4's
  `guaranteeDepotId` on its 24 domain sets: depot 1 on 14001 to 14004, 15007, 15014, 15017,
  15019, 15021, 15023, 15025 and 15027, depot 2 on 15002, 15005, 15006, 15008, 15015, 15016,
  15018, 15020, 15022, 15024, 15026 and 15028, so the line above's lower-id pairing is wrong. The
  depots are filled; the official weights and power up weights are still missing, and the sets
  newer than 3.4 have no depot (`docs/wave77-unblocks`).
- [12-14-2026] 7.3 adds sets 15049 and 15050, which also lack `guaranteeDepotId`
  (plan 099, `fix/resources-7-3-pack-keys`).

### Strongbox output pools

- **Plans:** `055_PLAYER_ITEM.md`, `068_FEATURE_CRAFT.md` (`open-shen-player-core`).
- **Missing:** the server `drop_id` column of `ReliquaryDecomposeExcelConfig` and its drop tree
  for the 7.2-only recipes 15 to 40. Recipes 1 to 14 carry their official 3.4 drop ids in the
  pack and their trees are in `Server/DropTable.json`; a recipe past them reads drop id 0, so
  `ReliquaryDecomposeReq` on it answers `FAIL` at official's drop step and takes nothing. The set
  each recipe gives is client data: the recipe's `rewardPreviewId` row (40101 to 40140 for the 40
  recipes) names the set's preview item.
- **Why server-side:** official reads only `drop_id` and the tree behind it from its own excel;
  the client row has no drop column.
- **Packets:** `ReliquaryDecomposeReq` (up, 24368) and `ReliquaryDecomposeRsp` (down, 340),
  using a strongbox recipe from 15 to 40; `StoreItemChangeNotify` (down, 7608) for the artifacts
  made.
- **Derivation:** the artifacts made per recipe id, their slots, rarities and main stats, give
  the spread of the recipe's drop tree as in [Drop trees](#drop-trees). Tens of uses per recipe.
- **Recoverable:** partial: the drop id stays a guess, and slot and main stat weights are
  estimates, as for [Drop trees](#drop-trees).
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-28-2026] Recipes 1 to 14 are no longer missing: the pack carries their official 3.4 drop
  ids (23100000 to 23100130 in steps of 10) and the strongbox decomposes on them (055, ACC-264).
  Only recipes 15 to 40 remain.
- [12-03-2026] Recipes 15, 18, 19, 21, 23, 24, 30 to 33 and 35 to 40 are no longer missing: pack
  `7.2.0-wave97` gives each its official set in a 3.4-shaped tree on the 3.4 drop numbering (055,
  ACC-264, `fix/feature-natlan-official-values`). Still missing: recipes 16, 17, 20, 22, 25 to 29
  and 34.

### Duplicate character conversion

- **Plans:** `056_PLAYER_AVATAR.md`, `063_FEATURE_GACHA.md` (`open-shen-player-core`).
- **Missing:** official `AvatarCardChangeExcelConfig` (`AvatarCardChangeData`), the item a
  duplicate character turns into by repeat count. A rule rebuilt from the 7.2 item tutorial and
  `CONST_VALUE_RARE_GROWTH_PARAM` stands in, marked recovered.
- **Why server-side:** server excel read by `MaterialExcelConfigMgr::findAvatarRepeatAward`.
- **Packets:** `DoGachaRsp` (down, 6373), wishing until a duplicate lands, whose
  `gacha_item_list[].transfer_items` and `token_item_list` show what each duplicate became;
  `ItemAddHintNotify` (down, 5662) for a duplicate from any other source.
- **Derivation:** per character rarity and constellation count, the transfer item and its count
  give one row. One duplicate per rarity per repeat count, up to past constellation six.
- **Recoverable:** full.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [12-03-2026] Filled from official 3.4 and 4.0 data: the pack carries `Server/AvatarCardChange.json`
  (`[{"avatarId", "repeatTransferList": [{"repeatCountMin", "repeatCountMax", "transferItems"}]}]`),
  read as `AvatarTables::card_changes` and used by `duplicate_items` as official
  `findAvatarRepeatAward` (`feat/player-avatar-duplicate-conversion`). Still missing: the rows of
  characters newer than the table; each takes its rarity's lowest-id row with its own
  constellation item swapped in, an equal fallback since every official row of a rarity is alike.

### Quest accept data

- **Plans:** `018_RESOURCE_PACK.md`, `058_QUEST_CORE.md` (`open-shen-player-quest`,
  `Server/QuestAccept.json`), listed in `docs/data/quest-accept.md`.
- **Missing:** each sub quest's `acceptCond`, `acceptCondComb`, `beginExec`, `finishCondComb` and
  `failCondComb`. The pack's 28,288 rows are a seed from older AstaPS-Resource data; 5,961 of
  34,249 sub quests (4,926 quest 0 placeholders and 1,035 absent) have none, so 4,395 main quests
  are blocked with `NoAcceptData` and need a GM `--force`. Some dynamic-load groups, Seelie
  groups among them, only load through these quests.
- **Why server-side:** the 7.2 client's quest data omits accept conds, begin execs and the
  combs; official holds them in its quest excel.
- **Packets:**
  - `QuestListNotify` (down, 7876) at login: every quest's state.
  - `QuestListUpdateNotify` (down, 24303): a quest accepted, started, finished or failed, with
    `accept_time`, `start_time`, `finish_progress_list`.
  - `ServerCondMeetQuestListUpdateNotify` (down, 27761): the quests whose accept conds just
    became true.
  - `FinishedParentQuestUpdateNotify` (down, 26691), `QuestProgressUpdateNotify` (down, 4955),
    `QuestGlobalVarNotify` (down, 2810), `QuestUpdateQuestVarNotify` (down, 2181),
    `OpenStateUpdateNotify` (down, 5804), `GroupSuiteNotify` (down, 22857): the begin execs'
    effects.
- **Derivation:** the event that comes just before a quest enters `ServerCondMeetQuestList`
  (a parent quest finishing, a level reached, an open state set) is its accept cond; packets that
  follow a quest's start with no player action between are its begin execs. Several conds firing
  at once settle the comb. One playthrough per main quest, with a second account of the
  recorder's ordering prerequisites differently when the comb is ambiguous.
- **Recoverable:** partial: conds and execs with a visible effect; silent execs and comb logic
  stay a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-20-2026] plan 058 source survey: no other source in reach holds the 5,961 missing sub
  quests. The earlier AstaPS-Resource revisions hold the same placeholders; animegamedata2,
  AnimeGameDataModels, CustomGCResources, AGS-GC, Grasscutter, Starlight and hk4e-sources (code
  only) carry no accept data.
- [11-20-2026] plan 058: `gainItems` (official `quest_item_id_list`, granted on finish before the
  finish execs) is missing too. Pack format 2.2 seeds 29 rows, all FanSeed: AstaPS-Resource hand
  restorations of `BinOutput/Quest/` (commits 6994005a, 680d8d75, 01c4afc6, 5c4fccd0), unchecked
  against official. Among them is 35402's Amber card `1021`; it is permanent
  (`ITEM_USE_GAIN_AVATAR` 10000021), so nothing removes it. Act I to III trial grants keep their
  removals in client `finishExec` or seeded `beginExec`. `seededFrom` names each field's seed file.
- [11-20-2026] plan 058: a step's gain items arrive as it finishes, as `ItemAddHintNotify` (down,
  5662, reason `QUEST_ITEM`), `StoreItemChangeNotify` (down, 7608) and, for an avatar card,
  `AvatarAddNotify` (down, 3231); recoverable in full. A packet set of 35402's finish confirms or
  replaces the seeded `1021`.
- [11-21-2026] main 303 (the Statues of The Seven, 63 hidden steps 30302 to 30364, each finished
  by its own statue's talk and unlocking that statue's point and area) had no row for 30302,
  30338, 30363 and 30364, and the seed chained the rest (each step waiting on the one before), so
  no statue offered its talk. No source holds official's accept conds: hk4e-sources accepts by
  data (`tryAcceptQuestByCond`, at login over every unaccepted parent's entrances), Grasscutter
  and AstaPS force every 303 step at each login, and no 3.4 open state or 7.2 talk cond gates a
  statue. The resource pack's `overlay/7.2.0/QuestAccept.json` now holds 63 `Curated` rows, each
  waiting only on 35205 finished, the Act I step that resonates the first statue, which statue
  talks 31141, 31150 and 31153 also wait on. Recoverable from one fresh account: the
  `QuestListUpdateNotify` that first carries a 303 step, and what came just before it. The
  missing accept list is now 5,957 steps in 4,394 mains.
- [11-21-2026] the seed's accept conds are mostly a generated chain: of the seed's 33,217 rows,
  27,788 wait on the step before by `order` and 4,942 hold the quest 0 placeholder, 4,285 of
  those on a main's first step. Of the pack's 4,926 placeholder steps, 4,268 are a main's first
  step and 658 a later one; 64 multi-step mains with a placeholder share 303's shape (every step
  finished by its own talk). No one rule fills them: a first step's real cond is another main's step, a
  level or an open state, which the chain never names. Steps of parallel mains like 303 that the
  chain orders are suspect too.
- [11-22-2026] the ascension mains `PlayerLevelLockExcelConfigData` names as
  `unlockMainQuestId` (25001, 25005, 25009, 25011, 25015; official `calcWorldLevelLimit` only asks
  `isParentQuestOnceFinished`) had the quest 0 placeholder on their first step and nothing else,
  so a player stuck at Adventure Rank 25 never got 25001. No source holds the official conds.
  The resource pack's `overlay/7.2.0/QuestAccept.json` gives each first step a `Curated` row on
  `QUEST_COND_PLAYER_LEVEL_EQUAL_GREATER` at the adventure rank the quest becomes available at in
  game, as the maintainer reports it: 25, 35, 45, 50 and 58 (25015's lock row also asks
  `unlockPlayerLevel` 58). Their second steps keep the seed's chain. The hidden mains (the even
  ids 25000 to 25014, each finished by `PLAYER_LEVEL_UP` `[0, 0]`) and the visible
  `MAINQUEST_TAG_GUIDE` ascensions no lock row names (25003, 25007 and 25013, finished on
  dungeons 2010, 2012 and 2015) are placeholders too and stay unfilled. Recoverable from one account per ascension: the
  `QuestListUpdateNotify` (down, 24303) that first carries the step, and the
  `PlayerPropNotify` (down, 22660) of `PROP_PLAYER_LEVEL` just before it. The missing accept
  list is now 5,952 steps in 4,389 mains.
- [11-22-2026] the seed's chain also breaks `ADD_QUEST_PROGRESS` counters. Official delivers the
  exec only to quests live when its queued update runs and keeps no progress for later ones
  (058's Progress, 11-22 21:30:20), so its data must accept each counter before the steps that
  feed it finish. In the 7.2.0 pack 1,228 producer and counter pairs, all finish execs, have the
  counter accepted only after the producer finished: 321 counters in 195 mains. Main 398 (39805
  and 39806, fed by 39802 to 39804) is the only one of those mains with an accept row on every
  step; the other 194 are `NoAcceptData` already. Recoverable from one fresh account per main:
  the `QuestListUpdateNotify` (down, 24303) that first carries the hidden counter step, and the
  step finish it follows.
- [11-22-2026] agent pick (058's Progress, 11-22 21:52:40): the resource pack's
  `overlay/7.2.0/QuestAccept.json` gives 39805 and 39806 `Curated` rows waiting on 39801
  finished, as 39802 does; not official. A packet set of 398 replaces them.
- [11-22-2026] plan 080 audit: the rows that exist are mostly the wrong shape too. 27,726 of the
  28,227 `FanSeed` rows are the seed's order chain; 1,791 mains carry a finding, 910 of them one
  that client data settles offline (080's rules R0 to R6, rows `Curated`), and 881 only hints.
  Those, and every finding the rules leave open, need packet sets: per main, `QuestListNotify`
  (down, 7876) at a login before the entrance and at a relog after each step finish,
  `QuestListUpdateNotify` (down, 24303) runs after each finish (equal `accept_time` marks
  co-accepted steps), `QuestProgressUpdateNotify` (down, 4955), `QuestDelNotify` (down, 21564) on
  each fail path, and the closing `NpcTalkReq` (up, 28616) or `AddQuestContentProgressReq` (up,
  6284). 080's "Settling packets" has the moments and the derivation; its task C1 writes the
  per-main server-only data list here.
- [11-22-2026] plan 058: hand-authored rows not yet seen in game are now `source: Inferred`;
  `Curated` keeps rows seen working in game or confirmed by the maintainer (human). Of main
  303's rows, 30302 and 30303 stay `Curated` and the other 61 are `Inferred`; the five ascension
  rows stay `Curated`. A packet set as described above turns an `Inferred` row `Curated`.
- [11-23-2026] plan 074: the card game's level lock mains (`GCGLevelLockExcelConfigData`: 70666
  at Invokation level 2, 70667 at 4, 70668 at 6, 70669 at 9) have no accept row on their first
  steps 7066604, 7066704, 7066801 and 7066901. Official accepts them through
  `QUEST_COND_GCG_EXP_OVERFLOW` (param: the lock's level), which feature-gcg now raises, but no
  row names that cond, so feature-gcg skips each lock (logged once at start) and its level rises
  without it. Recoverable from one account per lock: the
  `QuestListUpdateNotify` (down, 24303) that first carries the step, and the
  `GCGGrowthLevelNotify` (down, 6893) of the exp gain just before it.
- [11-23-2026] plan 074: the card game's opening main 70665 has no accept row on its first step
  7066501 (the 7.2 quest table holds only the quest 0 placeholder), so the chain that opens the
  deck system (3304 on 7066510) and the level (3300 on 7066521) never starts and its reward
  170665 never comes. Recoverable from one fresh account that reaches the card game: the
  `QuestListUpdateNotify` (down, 24303) that first carries 7066501, with the
  `PlayerPropNotify` (down, 22660) and `FinishedParentQuestNotify` (down, 897) just before it.
- [11-23-2026] plan 060: no personal line's start quest (`PersonalLineExcelConfigData`
  `startQuestId`, 27 of them in the 7.2.0 quest table) has an accept row, so unlocking a line
  spends the key and accepts nothing (official accepts it through
  `QUEST_COND_PERSONAL_LINE_UNLOCK`, param the line id). The cond and its line follow from the
  client's `startQuestId` link, so the rows are offline `Inferred` overlay rows, not a packet set;
  a packet set turns them `Curated`: the `UnlockPersonalLineRsp` (down, 27915) and the
  `QuestListUpdateNotify` (down, 24303) carrying the start step right after it.
- [11-23-2026] plan 062: fungus plot quest 4008206 (dungeon 8111) has no `beginExec` in any
  source, only its seeded accept cond. Its partners spawn from group 247103001's
  `EVENT_QUEST_START` for 4008206, which only a `QUEST_EXEC_NOTIFY_GROUP_LUA` raises; 4008207's
  client `finishExec` (`['47103', '247103001']`) shows the shape the missing begin exec likely
  has. Recoverable: `QuestListUpdateNotify` (down, 24303) starting 4008206 in dungeon 8111,
  followed by `SceneEntityAppearNotify` (down) with the picked fungus monsters and no action
  between.
- [11-24-2026] plan 062: official `CommonMiscs::evaluateLogicComb` reads an absent or
  `LOGIC_NONE` comb as `LOGIC_AND` (its `default` branch), as `LogicType::eval` does, so a step
  whose fail conds are alternatives never fails without its `failCondComb`. Delivery 5006's
  4112102 fails on `NOT_FINISH_PLOT` 4112102, `ITEM_LESS_THAN` 100646 or
  `ACTIVITY_TRIGGER_FAILED` 5006; official `onActivityTriggerQuestEvent` only sets the third
  counter, so only `LOGIC_OR` lets a glide fail it and run its `DEL_PACK_ITEM` and
  `ROLLBACK_QUEST` 4112101. Neither the 7.2 binout, the 7.2 excel nor the pack's
  `Server/QuestAccept.json` row carries it, so the server keeps official's default and the
  delivery waits on all three.
  Recoverable from one glide per delivery step: the `QuestProgressUpdateNotify` (down, 4955)
  setting one fail counter, then a `QuestListUpdateNotify` (down, 24303) with the step failed in
  the same burst, means `LOGIC_OR`.
- [11-25-2026] plan 062: delivery 5006's talk steps (each daily row's `talkQuestId`, 21 steps
  from 4112101 to 4116001) carry no `gainItems` and no `beginExec`; official grants each the
  delivered dish its daily row names as `itemId` (count 1) on finish and opens it with
  `QUEST_EXEC_DEL_PACK_ITEM` of the same item. Without them no dish is granted and the delivery
  step's `ITEM_LESS_THAN` fail cond holds from its start. Of the 21 delivery steps
  (`deliveryQuestId`), 14 also lack a `beginExec` `QUEST_EXEC_REGISTER_DYNAMIC_GROUP` (scene 3)
  of the customer's group (4112102's is 133003770, the group its finish and fail execs
  unregister). Recoverable per step: the talk step's finish burst, `ItemAddHintNotify` (down,
  5662, reason `QUEST_ITEM`) with the dish, and the delivery step's start, a `GroupSuiteNotify`
  (down, 22857) or `SceneEntityAppearNotify` (down) of the customer's group right after its
  `QuestListUpdateNotify` (down, 24303). The item half also follows from the client's daily row,
  so those rows can be offline `Inferred` overlay rows.
- [11-26-2026] plan 060: the personal lines added after 3.4 (30 to 50 in
  `PersonalLineExcelConfigData`) have no step waiting on `QUEST_COND_PERSONAL_LINE_UNLOCK`, so
  unlocking one spends the key and accepts nothing; their mains are also blocked by other steps
  with no accept row (13030 by 1303006 and 1303007, 14007 by 1400703, 14004 by 1400407, 14023 by
  1400307, 12044 by 1204404). The client's pre quest finish execs set a quest global var the start
  step likely also waits on (line 9: 38406 sets 10002); the `Inferred` rows for lines 1 to 29
  leave it out, so the unlock's pre quest check is their only gate. Recoverable per line from one
  account that unlocks it: the `UnlockPersonalLineRsp` (down, 27915) and the
  `QuestListUpdateNotify` (down, 24303) right after it naming the step that accepted; each later
  step's own accept follows from the `QuestListUpdateNotify` that first carries it.
- [11-26-2026] plan 060: the `Inferred` rows for lines 1 to 29 now carry the
  `QUEST_COND_QUEST_GLOBAL_VAR_EQUAL` conds of their official 3.4 rows (15 rows; 1104001 waits on
  10002 at 1, which 38406's finish sets). Still missing: every accept cond of lines 30 to 50's
  first steps, which step each line accepts, and the official rows of 1102701, 1301901 and
  1302401 (lines 29, 28 and 27), which official 3.4 lacks. Every var cond of those 15 rows is one
  their line's `preQuestId` finish execs set, though not every such var is a cond (lines 2, 4, 7,
  12, 23, 24 and 26 have none, line 3 one of two); a packet set settles only which held at the
  unlock: the `QuestGlobalVarNotify` (down, 2810) state before the `UnlockPersonalLineRsp` (down,
  27915). Official accepts inside the request handler, so the step's `QuestListUpdateNotify`
  (down, 24303) goes out just before the reply, not after it.
- [12-26-2026] plan 060 (QST-137): the 7.3 pack has a step waiting on the unlock of every line, 30 to
  50 and 26 too, each `Inferred`. Still missing: the official rows of 26 to 50.
- [11-26-2026] plan 080 ("Accept cycles", `formula::accept_cycle`): an accept cycle is a set of
  step accepts and finishes each of which official reaches only after another of the set, so its
  main stops for good. Rule: a step's accept comes before its finish; a required state cond
  `[p, 3]` puts p's finish before the accept (`[p, 2]` p's accept); a required
  `QUEST_STATE_EQUAL` content does the same for the finish; a progress producer the count cannot
  do without comes after the consumer's accept and before its finish, as official counts progress
  only for accepted steps. The 7.2.0 pack held 511, each but main 77278's through `FanSeed`
  rows: the seed's order chain, not the pack tool's merge and not a 7.2 change. Main 11019 (test
  run L14-1): the seed accepted 1101923 on 1101929's finish and 1101929 on 1101928's, but 1101929
  counts the finishes of 1101925 to 1101928 and its finish feeds 1101923; official 3.4 accepts
  1101923 and 1101925 to 1101929 together on 1101922's finish. The resource pack's
  `overlay/7.2.0/QuestAccept.json` now holds 748 `Official` rows, the official 3.4 accept conds of
  the seeded steps in the 232 cycles (164 mains) whose every accepted step has an official 3.4
  row; a pack rebuilt with them keeps
  279, listed in `crates/open-shen-resources/tests/fixtures/accept-cycles.txt`: 273 in 225 mains
  with no official 3.4 row for any step (main 77278's has no accept in it, only finishes), 4 in
  mains 8010, 73235 and 73281 with rows for only some steps, and 2 in main 8009 that its official
  3.4 rows close too (800914 counts 800911 to 800913, accepted after them). Recoverable per main
  as above: the `QuestListUpdateNotify` (down, 24303) run after each step finish shows which steps
  are accepted together, and `QuestProgressUpdateNotify` (down, 4955) right after a producer's
  finish proves its counter was live.
- [11-26-2026] plan 080 B1: withdrawn, no rows. Official 3.4 accepts 101407, 101510, 101512,
  101515, 200905 and 200926 exactly as the seed does, so rule R2 (a hidden step finished by a
  talk offered only while its plot step runs is co-accepted with that step) contradicts official
  for mains 1014, 1015 and 2009. On those rows a hidden step finishes only if the client's
  `NpcTalkReq` (up, 28616) for the shared talk reaches the server after the plot step's
  `AddQuestContentProgressReq` (up, 6284, `FINISH_PLOT`). Recoverable from one account playing
  1014: the order of those two up messages, then the `QuestListUpdateNotify` (down, 24303) runs
  that finish 101404 and accept and finish 101407.
- [11-26-2026] plan 080, official 3.4 over the seed: the resource pack's
  `overlay/7.2.0/QuestAccept.json` now carries official 3.4's accept row (conds and comb) for
  every seeded step whose row differs from it, in the 1,021 mains whose 7.2.0 step set equals
  official 3.4's (5,485 steps), and for 398's counters 39805 and 39806 (on 99902's finish). Still
  missing: the 77 mains 7.2 reworked keep the seed; 2,368 steps of the matching mains that
  official 3.4 holds have no seed row and stay without one (080 open question); every main added
  after 3.4. One new cycle: official 3.4 accepts 7308708 on its own finish, so it never runs there
  either. Recoverable for the reworked and later mains as above.
- [11-26-2026] plan 080 B3: 109 `Inferred` rows over 39 post-3.4 AQ mains from rules R1 to R4;
  R5 is withdrawn, since official 3.4 serializes 904 of the 1,048 `LOGIC_OR` talk steps it holds
  rows for. Left for a packet set: mains 601, 605, 4005, 4012, 4015, 5018, 5024, 6000, 6001, 6011,
  6015, 6026 and 8022 (an anchor with no row, a step with two anchors, a talk needing a later step
  finished, a new hint, or a cycle), and every `ParallelTalk` group of a main official 3.4 does
  not hold. Recoverable per main: a `QuestListNotify` (down, 7876) after a relog while a talk
  group runs shows which of its steps are live together, and the `QuestListUpdateNotify` (down,
  24303) run after each step finish shows which steps are accepted on it.
- [11-26-2026] plan 080, the rest of official 3.4's rows: the 2,364 steps of those matching mains
  that official 3.4 holds but the seed had no row for now carry official's row, and so do the 4
  ascension and 11 personal line first steps it holds (1302001, line 26's, waits only on 99902
  finished, never on the unlock). Still missing: 7066604, 7066704, 7066801 and 7066901, whose
  official 3.4 rows wait on a cond (code 86) with no known 7.2.0 name. Recoverable from one
  account that reaches mains 70666 to 70669: the `QuestListUpdateNotify` (down, 24303) that first
  carries each step, and the conds that changed just before it.
- [11-26-2026] plan 080, human answer 2026-11-26: official 3.4's rows win over the seed in the
  2,084 mains whose 7.2 sub quest ids equal official's; 13 personal line first steps whose
  `Inferred` row already was official's row are now `Official`. Nothing new is missing.
- [11-27-2026] plan 080 B4: 98 `Inferred` rows over 34 post-3.4 LQ mains from rules R1 to R4.
  Left for a packet set: mains 11035, 13031, 13032, 14045, 15000, 15006, 15019, 15024, 15032,
  15046, 15050, 16003, 16004 and 16010 (an entrance with no row as the anchor, a step with
  several anchors, or a talk needing a later step finished), 13021 (7.2 reworked it), and every
  `ParallelTalk` group of the LQ mains official 3.4 does not hold. Recoverable per main as for B3.
- [11-27-2026] plan 080 B5: 110 `Inferred` rows over 35 post-3.4 IQ and EQ mains from rules R1
  to R4. Left for a packet set: mains 24007 to 24010, 24012, 24018, 24022, 25018, 25019, 25021,
  25025, 25026, 25030, 40097, 40099, 40109, 40113, 40132, 40140, 40190, 40192 and 40197 (an
  anchor with no row, a step with several anchors, two steps anchoring each other, a talk needing
  a later step finished, or a new hint), 21034 and 21036 (7.2 reworked them), and every
  `ParallelTalk` group of the IQ and EQ mains official 3.4 does not hold. Recoverable per main as
  for B3; an EQ main whose event has closed on official is out of reach.
- [11-27-2026] plan 080 B6: 293 `Inferred` rows over 125 post-3.4 WQ mains from rules R1 to R4,
  in five batches by id. Left for a packet set: the 97 mains 080's Progress (11-27, 03:05:09)
  lists (an entrance with no row as the anchor, a step with several anchors, a finding step with
  no row or no anchor, anchors looping back, an accept cycle the rules do not break, a fail on a
  rowless entrance, or rows that make a step fail at once), the ten WQ mains 7.2 reworked (800,
  71047, 71654, 72013, 72736, 73212, 73220, 73264, 73281 and 73287), and every `ParallelTalk`
  group of the WQ mains official 3.4 does not hold. Recoverable per main as for B3.
- [11-27-2026] plan 080: the rows of mains 25032 (B5) and 75261 (B6) are withdrawn, as they
  co-accept steps whose fail content waits on each other live; both are left for a packet set,
  recoverable per main as for B3.
- [11-27-2026] plan 080 B7: `finishCondComb` and `failCondComb` are server-only in 7.2 (no 7.2
  binout or excel row carries one), so a list of branch talks read AND and never held (24021's
  2402101, test run L20-1). 171 `Inferred` rows give `LOGIC_OR` to the lists of talks that each
  begin only on their own value of one var (080, "Branch talk combs"; official 3.4 has `LOGIC_OR`
  on all 108 it holds). Still missing: the 28 such steps with no accept row, and the 38 lists 080's
  Progress (11-27, 08:31:46) leaves open (partial clashes, a content that is not a talk, chains).
  Recoverable per step: the `QuestProgressUpdateNotify` (down, 4955) for one talk of the list and
  a `QuestListUpdateNotify` (down, 24303) finishing or failing the step in the same burst means
  `LOGIC_OR`; a step that stays live until every content is met means `LOGIC_AND`.
- [11-27-2026] plan 080: 110 more `Inferred` rows over 20 mains B3 to B6 had left for a
  packet set (4012; 15006, 16003, 16010; 24008, 24018, 24022, 25018, 25019, 25025, 25026, 25030,
  40109, 40140; 74072, 74077, 74223, 75064, 75097, 76085): their anchors end on one accept cond,
  or the commission entrance they anchor on now carries its `QUEST_COND_DAILY_TASK_START` row.
  Still missing, recoverable per step as for B7: the comb of finish lists whose talks are the
  `nextTalks` of one talk, so one dialog plays only one of them (4012's 401203 on talks 401225
  and 401226; 48 post-3.4 steps with an accept row, 12 without). Official 3.4 to 4.0 give 86 such
  lists `LOGIC_OR` and 3 another comb, so no offline rule settles them.
- [11-27-2026] plan 080 B8: 49 `Inferred` rows give `LOGIC_OR` to finish lists of the talks one
  dialog branches into (all `nextTalks` of one talk, none running on into another), 4012's 401203
  among them; an assumption pending the maintainer's answer (080, "Dialog branch combs"), since
  official 3.4 to 4.0 give all 85 such lists they hold `LOGIC_OR`. Still missing: the comb itself
  as official holds it, and the 12 such steps with no accept row (600210, 2401108, 7493501,
  7604801, 7605501, 7614001, 7666101, 7666501, 7666901, 7713414, 7731601 and 7906101).
  Recoverable per step as for B7, one account per dialog choice.
- [11-28-2026] plan 080 B7 widened: 13 more `Inferred` rows give `LOGIC_OR` to finish lists of
  talks that clash only under their own begin comb or over several vars at once (080, "Branch talk
  combs"; official 3.4 has `LOGIC_OR` on all 125 lists of the widened shape it holds), 76085's
  7608502 among them (test run L24-1). Still missing: the accept of 76085's hidden plot steps
  7608504 to 7608506, which the rows accept on 7608502's finish though the client reports their
  `FINISH_PLOT` during talk 7608502, and the comb of 7608503's finish list (three talks and a
  `QUEST_STATE_EQUAL`). Recoverable from one account playing 76085: the `QuestListUpdateNotify`
  (down, 24303) run after 7608501's finish shows whether 7608504 to 7608506 are accepted with
  7608502, and the burst after the outcome talk shows whether 7608503 finishes on it alone.
- [11-28-2026] plan 080 B9 and B10: 229 `Inferred` rows over 43 mains B3 to B6 had left for a
  packet set, by two rules official 3.4's rows back (080, Offline rules, R7 and R8): anchors the
  rows chain are co-accepted with the first, and a step anchored on a step with no row waits on
  it live. B10's 18 mains still need their anchors' own accept data (mostly the entrance). Still
  missing, no offline rule: a talk gate needing a step finished that the rows accept after it
  (5024, 6001, 15019, 40097, 40099, 71121, 74001, 75030), where official 3.4 co-accepts, accepts
  after or runs alongside with no one pattern; the anchor-loop mains (16004, 25021, 25032, 40192,
  40197, 74228, 74246, 75104, 76004); and the rowless-anchor mains of other kinds (73351, 74014,
  74082, 75952, 77012, 77669). Recoverable per main as for B3: the `QuestListUpdateNotify` (down,
  24303) run that accepts the talk step shows which step's event accepts it.
- [11-28-2026] plan 080 B11: 304 `Inferred` rows for steps with no accept row over 190 post-3.4
  Archon, story and event mains, from what the client's successor links and the wiki's quest pages
  say (080, "Accept conds from quest text"), calibrated on official 3.4's rows. Still missing: the
  other 3,112 rowless steps. World quest, event, hangout and commission entrances match official in
  under half the calibration cases, since official starts them on a talk
  (`QUEST_COND_COMPLETE_TALK`), a region, an activity cond or a var no text names; hidden steps and
  steps after them likewise. Recoverable per main as above: the `QuestListUpdateNotify` (down,
  24303) that first carries the entrance and the up message just before it (`NpcTalkReq`, up,
  28616, for a talk).
- [11-28-2026] plan 080 B12: 110 `Inferred` rows over 72 post-3.4 mains give a step finished on
  an item giving nothing opens the begin exec `QUEST_EXEC_ACTIVE_ITEM_GIVING` for it (080, "Item
  giving activation"; official 3.4 opens 393 of its 442 such givings in the step's own begin exec
  and has no other way to open one), commissions 24018 and 25022 among them (test run L24-3).
  Still missing: the begin execs official holds for these steps, which may open the giving a step
  earlier or do more (24021's 2402102 also registers groups 133409386 and 133409147), and the 30
  such steps with no accept row. Recoverable per step: the `GivingRecordChangeNotify` (down,
  22665, `is_deactive` false) that opens the giving and the `QuestListUpdateNotify` (down, 24303)
  in the same burst name the step whose accept or finish opened it; `GivingRecordNotify` (down,
  27680) at login lists the open givings.
- [11-28-2026] plan 080 T3: a row may now carry `finishExec`, the finish execs official runs that
  the 7.2 client's step lacks; the server runs them after the client's own as the step finishes
  (080, "Finish execs in the accept rows"). No pack row carries one yet. Recoverable per step: a
  burst with a `QuestListUpdateNotify` (down, 24303) finishing that step and starting none,
  followed by an effect no client finish exec of the step explains (a `GivingRecordChangeNotify`,
  down, 22665, `is_deactive` false, for a giving).
- [11-28-2026] plan 080 B13: 65 `Inferred` rows over 9 mains co-accept a `subIdSet` the rules had
  split and a counter's producers the rows accepted only after it finished (080, Offline rules,
  R10 and R11; official 3.4 co-accepts 188 of 197 such sets and accepts 452 of 456 such producers
  before the counter finishes). Still missing, no offline rule clears them (080, the "No rule"
  lines): the talk gates needing a step finished that the rows accept after it (5024's 502421 to
  502430, 6001's 600115 and 600124, 15019's 1501911 and 1501912, 40097's 4009705,
  40099's 4009906, 71121's 7112103, 74001's 7400112, 75030's 7503011); the anchor-loop mains
  (16004, 25021, 25032, 40192, 40197, 74228, 74246, 75104, 76004); the mains whose finding step
  has no row (5018, 15046, 70678, 74716, 75000, 75006, 75039, 76070, 77131); the rowless-anchor
  mains of other kinds (73351, 74014, 74082, 75952, 77012, 77669); 601, 70065, 74131 and 76101;
  and the finish comb of 40140's 4014013, three `QUEST_CONTENT_QUEST_STATE_EQUAL`s over branch
  steps 4014014 to 4014016 that fail each other. Recoverable per main from one account: the
  `QuestListUpdateNotify` (down, 24303) run after each step's closing up message (`NpcTalkReq`,
  up, 28616, for a talk gate) shows which steps it accepts and which are already live; a relog
  mid-main gives the live set in `QuestListNotify` (down, 7876). For 4014013, the burst after the
  chosen branch's talk shows whether it finishes on that branch alone (`LOGIC_OR`).
- [11-28-2026] plan 080 B14: 498 `Inferred` rows over 133 post-3.4 mains: R7 and R8 over 13
  non-blocking mains whose anchors B11 gave rows, and R10 over every other `subIdSet` set the rows
  split, each co-accepted on the accept cond of its first step (080, Offline rules; official 3.4
  co-accepts 188 of the 197 sets the seed serializes, but gives the steps after a set R0
  re-anchors that cond in only 129 of 187). Still missing: the accept conds official holds for
  those sets and the steps after them, and the 22 mains whose split sets keep the seed (a rowless
  set step in 15025, 19080, 75169, 76095 and 77160; 601, 4015, 6026, 11034, 15019, 40190, 40192,
  70065, 74000, 74001, 74043, 74140, 74150, 74151, 75006, 75104 and 76653). Recoverable per main
  as for B13: the `QuestListUpdateNotify` (down, 24303) run after the step before the set
  finishes shows whether the whole set and the step after it are accepted in it.
- [11-28-2026] plan 080 (human answer 2026-11-28): a server-only data row is now
  `source: Recorded`, not `Curated`. Where the lines above say a packet set turns a row `Curated`,
  read `Recorded`; `Curated` keeps rows seen working in game or confirmed by the maintainer.
- [11-29-2026] plan 059 (L29 note): 400809 (main 4008) finishes on `FINISH_PLOT` 400809,
  `TEAM_DEAD` and `LEAVE_SCENE_RANGE` with no `finishCondComb` in the 7.2 data or the seed, and
  official 3.4 has no row for it, so it reads AND and a team wipe alone moves only its counter.
  Recoverable per step as for B7: one counter's `QuestProgressUpdateNotify` (down, 4955) with a
  `QuestListUpdateNotify` (down, 24303) finishing 400809 in the same burst means `LOGIC_OR`.
- [11-30-2026] The pack holds accept data for 32,402 of the 34,249 sub quests. 296 mains that had
  none now have it, all `Inferred` or `Curated` (843 sub quests, every step of 77681 among them),
  and main 75024's first step 7502401 has a `Curated` entry. 1,847 sub quests in 1,529 mains still
  have none, so those mains stay `NoAcceptData`.
- [11-30-2026] WLD-334: 7221001's `Official` begin exec refreshes group 133217160 to suite 2, the
  suite whose quest start trigger starts gallery 9001 for 7221003, so that check no longer waits.
- [11-30-2026] plan 080 C2: the next pack carries more rows for this entry, all `Recorded`
  (human answer 2026-11-28; the rule rows they leave in place stay `Inferred`). They fill steps
  that had none (`NoAcceptData` mains 1,529 to 1,310) and replace seeded `FanSeed` or 080
  `Inferred` rows in mains whose 7.2 step set official 3.4 does not hold. 7.2 behaviour differs
  from 080's rule rows no more often than from official 3.4's own rows, so no rule is withdrawn.
  A main takes them only where it keeps every shape finding, accept cycle, static chain end and
  forced playthrough it had; the others keep their old rows (080, Progress). Three of the rowless
  steps finished on an item giving nothing opens take rule R9's begin exec too (7519801, 7727503,
  7727603).
- [11-30-2026] plan 080 C1, the open list. Still missing after C2's `Recorded` rows, recoverable
  per main as for B3:
  - 1,519 steps in 1,310 mains with no row (WQ 1,055, EQ 142, LQ 81, AQ 30, IQ 2), each step in
    `docs/data/quest-accept.md`. 119 of the EQ mains belong to an activity the
    official schedule no longer runs, so their data is out of reach: 40090, 40097 to 40105,
    40107 to 40119, 40123 to 40136, 40139 to 40141, 40144 to 40146, 40150, 40152 to 40154, 40157
    to 40168, 40171 to 40186, 40188 to 40198, 40203, 40205, 40206, 40210 to 40213, 40217 to
    40221, 40225 to 40233, 40236 to 40238, 40240 to 40243 and 40248 to 40252.
  - 86 mains with a derived shape finding, each step, kind and anchor in
    `docs/data/quest-accept-shape.md`: AQ 605, 1014, 1015, 2009, 3022, 4015,
    5018, 6001, 8009, 8011, 8022; LQ 487, 11103, 13021, 15019, 15046, 15050, 16004; IQ 21034,
    21036, 25021, 25032; EQ 40089, 40097, 40099, 40192, 40197; WQ 800, 999, 70065, 70075, 70115,
    70516, 70660, 70678, 70818, 71047, 71121, 71654, 72013, 72266, 72736, 73007, 73212, 73220,
    73235, 73238, 73264, 73281, 73285, 73287, 73351, 74000, 74001, 74014, 74082, 74092, 74131,
    74152, 74228, 74246, 74716, 75000, 75006, 75030, 75039, 75090, 75104, 75261, 75952, 76004,
    76070, 76113, 76158, 76193, 76653, 76656, 76667, 77012, 77100, 77131, 77164, 77165, 77243,
    77278 and 77669. 1014, 1015, 2009, 487, 11103, 40089, 999, 70516, 70660, 72266, 73007 and
    73285 keep the rows official holds as they are; the rest need the run after each step's
    finish that shows which steps it accepts.
  - 7 mains with an accept cycle and no finding: 8010, 73087, 74043, 74140, 74150, 74151, 76101.
  - 805 mains with hints only (WQ 472, LQ 153, AQ 94, IQ 57, EQ 29), in the shape page: a relog
    while a hinted step runs shows which steps are live together.
  - The finish and fail combs B7 leaves open (35 lists) and B8 assumes (q253), and every comb of
    a step with no row.
- [11-30-2026] The pack holds accept data for 32,984 of the 34,249 sub quests, on every step of
  3,408 of the 4,507 mains; 7417902 (main 74179) has its row. 1,265 sub quests in 1,099 mains
  still have none, so those mains stay `NoAcceptData`.
- [11-30-2026] QST-87: the pack holds accept data for 33,019 of the 34,249 sub quests, on every
  step of 3,440 of the 4,507 mains. 1,230 sub quests in 1,067 mains still have none.
- [11-30-2026] QST-87: the pack holds accept data for 33,044 of the 34,249 sub quests, on every
  step of 3,461 of the 4,507 mains. 1,205 sub quests in 1,046 mains still have none.
- [11-30-2026] QST-87: the pack holds accept data for 33,046 of the 34,249 sub quests, on every
  step of 3,462 of the 4,507 mains. 1,203 sub quests in 1,045 mains still have none.
- [11-30-2026] QST-87: the pack holds accept data for 33,047 of the 34,249 sub quests, on every
  step of 3,463 of the 4,507 mains. 1,202 sub quests in 1,044 mains still have none.
- [12-01-2026] QST-87: the pack holds accept data for 33,054 of the 34,249 sub quests, on every
  step of 3,468 of the 4,507 mains. 1,195 sub quests in 1,039 mains still have none.
- [12-01-2026] QST-87: the pack holds accept data for 33,067 of the 34,249 sub quests, on every
  step of 3,479 of the 4,507 mains. 1,182 sub quests in 1,028 mains still have none.
- [12-01-2026] QST-87: the pack holds accept data for 33,080 of the 34,249 sub quests, on every
  step of 3,491 of the 4,507 mains. 1,169 sub quests in 1,016 mains still have none.
- [12-01-2026] QST-87: the pack holds accept data for 33,091 of the 34,249 sub quests, on every
  step of 3,501 of the 4,507 mains. 1,158 sub quests in 1,006 mains still have none.
- [12-01-2026] QST-87: the pack holds accept data for 33,100 of the 34,249 sub quests, on every
  step of 3,510 of the 4,507 mains. 1,149 sub quests in 997 mains still have none.
- [12-03-2026] (`feat/player-quest-shared-rollback`, QST-297) Also missing: each sub quest's
  `exclusiveNpcList`, `sharedNpcList`, `exclusivePlaceList` and `exclusiveNpcPriority`, which
  official reads from its quest excel for the exclusive NPC and place occupancy,
  `tryRollbackSharedQuests` and `notifyOccupiedQuest`; the 7.2 quest data carries none.
  `Server/QuestAccept.json` rows read all four, written onto a sub quest whose own lists are
  empty. Without them every list reads empty, so no fixed quest holds an NPC or place and none
  waits: the neutral fallback. Official 3.4 data holds the lists, so they are seeded into the pack
  from 3.4 and need no packet set. A quest newer than 3.4 keeps the fallback until a packet set
  settles it: `QuestListUpdateNotify` (down, 24303) of a step waiting on another main's step
  names the NPCs and places it lacks (`lacked_npc_list`, `lacked_place_list`), and the quest it
  waits on. Recoverable: yes (3.4), partial past it (the waits a packet set shows).
- [12-03-2026] plan 080 B15: 6 `Inferred` rows give R9's begin exec to post-3.4 steps whose rows,
  written after B12, opened no giving (080, "Item giving activation"). Still missing: the begin
  exec of 74179's entrance 7417902, whose `Recorded` row carries none, and the accept data of the
  10 giving steps with no row (7369501, 7465101 to 7465801, 7727903), which the chain check stalls
  `GivingNeverOpened`. Recoverable per step as for B12: the `GivingRecordChangeNotify` (down,
  22665, `is_deactive` false) and the `QuestListUpdateNotify` (down, 24303) in the same burst.
- [12-05-2026] plan 074 (GCG-3): the live pack carries accept rows for 7066604, 7066704, 7066801
  and 7066901 (`QUEST_COND_GCG_EXP_OVERFLOW` on the lock's level), so the 11-23 and 11-26 lines
  above no longer hold for them and feature-gcg skips none of the four level locks.
- [12-25-2026] plan 102: 7712301, the only step of main 77123, and 7724307 of main 77243 have no row, so 77123
  never starts by itself and 7724307 is skipped. Both open topics of the glasses' chat (QST-330).

### Post-3.4 quest, talk and watcher server types

- **Plans:** `059_QUEST_HANDLERS.md`, `060_QUEST_TALK_TASKS.md`, `061_WATCHER.md`
  (`open-shen-player-quest`, `open-shen-player-watcher`).
- **Missing:** what the quest execs, cond and content types, talk finish execs
  (`NOTIFY_GROUP_LUA_TALK_FINISH`, `UNLOCK_EVENTS_ITEM`, `CHANGE_WEAPON_MODE`, `FINISH_ANECDOTE`;
  060 recovered `CHANGE_OPENSTATE`) and server-mode watcher trigger types added after 3.4 do (watchers: up to
  329 types over 3,410 rows, less the client-mode types 061 recovers from the 7.2 client). Each
  blocks its main quest or never progresses.
- **Why server-side:** these run on the server; the 7.2 client holds only their names and
  parameters. Client-mode watchers and talk begin conds are client recovery, not this entry.
- **Packets:** every packet of [Quest accept data](#quest-accept-data) around the step that uses
  the type; `WatcherAllDataNotify` (down, 329) at login and `WatcherChangeNotify` (down, 682) on
  each watcher event the step triggers; `OpenStateUpdateNotify` (down, 5804) and
  `StoreItemChangeNotify` (down, 7608) for the exec effects.
- **Derivation:** for each type, the packets between its trigger (talk finish, quest start,
  watcher event) and the next player action, set against the type's parameters across several
  rows, give its behaviour. One packet set per type, three or more rows with different parameters
  to tell parameter roles apart.
- **Recoverable:** guess only for the code; the observed effects are full.
- **Recorded:** `[11-19-2026]` plan 079 sweep.

- [11-22-2026] `LOCK_MIRROR_AVATAR_TEAM` (059, `feat/player-quest-mirror-avatar-team`): its
  `;`-split trial avatar lists and two or three trailing numbers are unexplained. Record, on 6016,
  6036, 15036 and 16011, the step finish that runs it: `AvatarAddNotify` (down, 3231) for each
  avatar it adds (`avatar_type`, both `mirror_avatar_info` fields, `trial_avatar_info`),
  `AvatarTeamUpdateNotify` (down, 29481) and `SceneTeamUpdateNotify` (down, 1144) for the team,
  `MirrorAvatarDataUpdateNotify` (down, 922), any request the client sends to pick a team,
  then the same at the `UNLOCK_MIRROR_AVATAR_TEAM` that ends it (`AvatarDelNotify`, down, 7646).
  Once with an account that owns the listed avatars and once without tells the numbers apart.
- [11-22-2026] `UNLOCK_MIRROR_AVATAR_TEAM` and `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` are
  unrecovered too (059, `fix/player-quest-mirror-team-review`). Record on through 6017's 601709
  and 15037's 1503716, unlocks in mains that lend no team, to see whether one is still held.
- [11-22-2026] (21:43:22) Static analysis of the 7.2 client found no code that runs any of the
  mirror team execs (059, `feat/player-quest-mirror-avatar-team-execs`), so only these
  packet sets settle them. Add `MirrorAvatarDataUpdateNotify` (down, 922 in the
  maintainer-supplied 7.2 version dump) to every packet set above.
  - `UNLOCK_MIRROR_AVATAR_TEAM`, cross-main: while 6016's team lent at 601623 is still held,
    fail a step of another running main whose fail execs hold the unlock (773 of its 833 fail
    uses sit beside `ROLLBACK_QUEST`). Team
    packets and `AvatarDelNotify` there mean any held team is released; none, and the team
    leaving only at 6016's own unlock, mean a main releases only what it lent.
  - `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM`: enter 1345 through 7025 (unlock at 702511) or 7029
    (702919), and 1349 through 7027 (702707); watch `PlayerEnterSceneNotify` (down, 27748) and
    the avatar and team packets above at entry, then the same at the unlock step and on leaving.
    Packets at entry mean the dungeon lends the team (the `MIIDLGLEBDP` `SYNC` column, 059);
    repeat on a plot dungeon, 1321 through 7005 (700513), for the non-mirror case.
- [11-27-2026] `SCENERY_STATE_EQUAL` and `ACTIVATE_SCENERY` (059,
  `feat/player-quest-post-34-content-kinds`): the content reads a scenery's state
  (`QuestSceneryState`: `NONE` 0, `PAUSING` 1, `RUNNING` 2, `FINISH` 3) by scenery id, 101001 or
  101002, and the exec activates a sub scenery (10100102 to 10100204), but which steps pause or
  finish one is server-held. Record, through mains 40222 to 40246, 71139 and 71162, every
  `QuestSceneryInfoUpdateNotify` (down, 7226 in the maintainer-supplied 7.2 version dump; each
  entry a scenery id, sub scenery id and state) with the step start, finish or fail it follows,
  and the scenery list the login burst carries. The step or exec before each state change gives
  the state machine; three runs that leave a scenery in a different state tell pausing from
  finishing.
- [11-28-2026] `SET_IS_GAME_TIME_LOCKED_V2`, `SET_MAP_LAYER_UNLOCK_STATE` and
  `UNLOCK_AVATAR_TEAM_V2` (059, `feat/player-quest-post34-execs`) keep two readings each.
  - `SET_IS_GAME_TIME_LOCKED_V2`: through 40218, watch `PlayerPropNotify` (down, 22660; prop
    10008) and `PlayerGameTimeNotify` (down, 2518) at 4021820's lock and 4021814's unlock, and
    the `GetGameTimeLockedQuestListRsp` (down, unmapped) the Paimon menu clock asks for between
    them and after. A prop change and a frozen game time with an empty list mean the 3.4 lock
    renamed; 40218 in the list means a per-main lock. Then finish 76096 past 7609618 and ask
    again: whether 76096 stays listed, and the prop stays 1, tells if a main's end releases it.
  - `SET_MAP_LAYER_UNLOCK_STATE`: through 7719213 (layer 3701 to 1) and 7714629 (layer 2901
    to 0), watch `SceneDataNotify` (down, 3377), `PlayerWorldSceneInfoListNotify` (down, 29592)
    and the next `PlayerEnterSceneNotify` (down, 27748): the scene whose `map_layer_info` gains
    or loses the layer, and which of its three lists moves.
  - `UNLOCK_AVATAR_TEAM_V2`: lock a team with the 3.4 `LOCK_AVATAR_TEAM` (12008's 1200802 path)
    and, while held, run a V2 unlock (14008's 1400807 finish); `AvatarTeamUpdateNotify` (down,
    29481) and `SceneTeamUpdateNotify` (down, 1144) there mean it releases any quest lock, none
    that it releases only a V2 one.
- [11-28-2026] `SET_MAP_LAYER_UNLOCK_STATE` is built (059,
  `feat/proto-v72-map-layer-and-time-lock`): the 7.2 client places each layer in a scene itself,
  so the scene is not server data. Its packet set above now checks the build: the layer in scene
  3's `unlock_map_layer_list`, and whether `unlock_map_layer_group_list` (never sent) moves.
- [11-28-2026] (10:39:35) Groups are sent now (059, same branch): the asked-for ones and those of
  the quest-unlocked layers. Add to the packet set above: walk into a layer area of a locked group
  and watch `UnlockMapLayerGroupReq` (up, 27899), `UnlockMapLayerGroupRsp` (down, 5200) and the
  next `PlayerWorldSceneInfoListNotify`, for the retcode and whether the group is listed there.
  And through main 7013 (its "2401 0" on a layer only ever relocked, so one the client unlocks by
  default), watch the same three notifies: the packet, if any, that hides a default layer.
- [11-30-2026] Built on assumed readings (059 Progress 11-30 02:36:46, build-first sprint):
  `SET_IS_GAME_TIME_LOCKED_V2` as the 3.4 lock (reading (a)), `UNLOCK_AVATAR_TEAM_V2` releasing
  any quest lock (reading (a)), and the V2 lock and grants with `params[0]` unread. The
  packet sets above now check them; add for the V2 lock and grants, through 4012407 and 1303202,
  the `AvatarTeamUpdateNotify`, `SceneTeamUpdateNotify` and `AvatarAddNotify` at the step, to
  tell what `params[0]` (1 or 2) changes.
- [11-30-2026] Mirror team execs built on assumed readings (059 Progress 11-30 02:40:41): the lock
  lends its trial list as a locked team (`0` locks the team as it stands), either unlock releases
  any held loan. The packet sets of 11-22 above check them; the `copy_from_avatar_type` of the
  922 notify there also says whether the official loan is mirror avatars or trial ones.
- [11-30-2026] Mirror team readings narrowed (059 Progress 11-30 03:52:10): a loan ends with the
  main that lent it and goes at relog, and either unlock releases only its own main's loan.
  Evidence against "`0` locks the team as it stands" holding past the main: the `0` rows of 75106
  (7510605 `['0','0','0','3']`, its last step), 76089 (7608939 `['0','0','1','1']`) and 76173
  (7617302 `['189','2','3']`, unlocked only by 7617303's fail exec) lock and never unlock on
  success. `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM`'s 27 rows sit in mains 7005 to 7029 and 40250 to
  40251, which lend nothing, and name `DUNGEON_BIGWORLD_MIRROR` dungeons (1322, 1345, 1347, 1349)
  or plot and summon ones, so it likely releases the mirror dungeon's team. The packets of the
  `AvatarTeamUpdateNotify` and `SceneTeamUpdateNotify` at 75106's last step and as 76173 ends
  settles both.
- [11-30-2026] Vehicle execs built on assumed readings (059 Progress 11-30 02:54:30):
  `ENTER_VEHICLE` summons and seats, `CREATE_VEHICLE` summons, `EXIT_VEHICLE` unseats,
  `CLEAR_VEHICLE` kills the player's vehicles of a gadget. To check them, watch through 75083
  (7508301), 15048 (1504806, 1504808) and 7012 (701257, 701220) the `SceneEntityAppearNotify`
  (down, 4469) of the vehicle, `VehicleInteractRsp` (26532) and `VehicleStaminaNotify` (3393) at
  the step, whether the server summons the vehicle or seats the player in one already standing.
  At the clear, watch `EntityFightPropChangeReasonNotify` (2257, its `change_hp_reason`),
  `LifeStateChangeNotify` (7450) and `SceneEntityDisappearNotify` (1530): the HP reason rides on
  the first two, not on the disappear type. The clear is built with the 3.4
  `clearVehicleByUidAndConfigid`'s `ATTACK_BY_RECYCLE` (19); quest summons stay unsaved and a
  player past the enter distance stays on foot (059 Progress 11-30 03:52:10).
- [11-30-2026] `NOTIFY_GROUP_LUA_TALK_FINISH` built on an assumed reading (060 Progress 11-30
  03:02:11): the group hears `EVENT_QUEST_FINISH` with the talk id. Its group Lua is server-held
  too (079 "Server group, block and scene Lua"); the packets of the group's `GroupSuiteNotify`
  (down, 22857) and gadget state changes right after talks 4023011 and 7011602 shows what the
  event set off.
- [11-30-2026] `NOTIFY_GROUP_LUA_TALK_FINISH`'s payload stays unchecked against group Lua: none of
  its 39 groups has real 7.2 group Lua in the pack (spawn-only groups, empty triggers), so
  `param1` the talk id and `param2` 1 are unverified. 46 of the 55 talk ids equal a sub quest id,
  so a group keyed on `EVENT_QUEST_FINISH` for that quest would fire when the talk ends, maybe
  before the quest does. The packet sets above settle it; a talk naming a group with no script is
  now skipped (060 Progress 11-30 03:52:10).
- [11-30-2026] The rest of the post-3.4 execs the 059 triage names are built on assumed readings
  (059 Progress 11-30 12:15:34 and 13:20:21, 060 same times): `ACTIVATE_SCENERY` (the row's
  primary records the sub scenery running), the Abyss war level, limit region and two-param
  account execs (`"low,high"` a draw between the ends; the four-param form is not built), the
  holy soil begin, finish and map region execs, `UNLOCK_EVENTS_ITEM` (quest and talk),
  `SET_SCENE_VAR`, `CHANGE_WEAPON_MODE`, `FINISH_ANECDOTE`, the `DEFERRED_DUNGEON_*` execs and
  `MODIFY_DUNGEON_EXIT_POINT` (run in their dungeon, else held until its next entry),
  `CLEAR_PERSISTENT_DUNGEON_SCENE` (the GM reset official `resetPlayerPersistentDungeonByMuip`
  does, borrowed), `CHANGE_CURRENT_AVATAR`, and `DEL_SCENE_TEMP_RES` (`["3", "2", "1409"]`: a
  scene, a kind and a `PersonalSceneJumpPoint` of it) and `CLEAR_QUEST_CHECK_DATA` doing nothing.
  What settles them:
  - The held execs: through 7029, the `GroupSuiteNotify` (down, 22857) and scene tag packets at
    702915's finish and at the next entry into dungeon 1345: a change only at the entry means
    held, one at the step means immediate. Through 3034, the `PlayerEnterSceneNotify` (down,
    27748) on leaving dungeon 1314 after 303401: its position against scene 3's point 2061.
  - `CLEAR_PERSISTENT_DUNGEON_SCENE`: through 5013, the dungeon 1222 entry before and after 501311:
    whether its way points and group states start over, and whether a player inside is sent out.
  - Each state exec (scenery, Abyss war, holy soil, events items, scene var, weapon mode,
    anecdote): every down packet between the step or talk and the next player action, which
    names the message the 7.2 client reads; for the account add, the value after 501101 against
    its ranges across several runs tells a draw from a fixed end, and the values after 501313
    against the run's outcome tell what picks the four-param form's range.
  - `DEL_SCENE_TEMP_RES`: through 6007, the scene's packets after 600713's finish name what a
    scene temp resource is and whether one goes.
- [11-30-2026] Watcher kinds built on assumed readings (061 Progress 11-30 15:50:33): the three
  `*_AREA_EXPLORE_PERCENT` kinds (the listed areas pooled for `MULTI_AREA`, any one area alone for
  the two level 1 kinds) and the six activity play level kinds (play, level, then the kind's
  threshold or `FINISH_ACTIVITY_PLAY_LEVEL`'s cond expression). What settles them: for the explore
  kinds, the activity and reunion watcher update notifies (down) around each chest or waypoint that
  adds explore points in areas 43 to 46 (watcher 15241002) or 33 to 35 (reunion 53002), set against
  the `GetAreaExplorePointRsp` points before and after; a progress equal to the pooled percent, and
  a level 1 watcher finishing on one area alone, confirm the readings. For the play level kinds, the
  watcher updates after a finished level of a play whose rows use them (`FruitPick`, `DigV2`,
  `TradeShowStg`), with the level's result: a finish below a row's threshold that still moves it
  would refute the reading.
- [11-30-2026] The post-3.4 contents paired with those execs are built on assumed readings (059
  Progress 11-30 15:49:02): the scenery, Abyss war and events item contents read what the execs
  record, a quest check reads 0, a place is taken while a step it lists runs, and the guide
  progress is a won level's place in its tutorial group. What settles them: through 40244, whether
  4024405 finishes right after 4024402's `ACTIVATE_SCENERY` and what makes 4024406 fail (state 1,
  `PAUSING`, which no exec writes); through 5011, the down packets around an Abyss war level or
  region starting, which name what moves one to state 3 (running or started); through 19182, the result packet of a quest
  check and the step 1918220 or its fail that follows; through 70665, the step progress after each
  tutorial level won.
- [11-30-2026] What moves a primary scenery on from `RUNNING` (2) to `PAUSING` or `FINISH` (a
  timer, an exec or the end of the mains its `QuestPrimarySceneryExcelConfigData` row lists) is
  server behaviour no client file carries. Until it is known, a main with a step failing on
  `RUNNING` stays refused at accept (71139, 059 Progress 11-30 16:35:50). Through 40223, 40224 and
  71162, the down packets after `ACTIVATE_SCENERY` 10100102 and 10100103 up to the next login, and
  any step of 71139 accepted or failed then, name when 101001 leaves `RUNNING` and what moves it.
- [12-30-2026] The intelligence shop's refresh policy 990211 (`IntelligenceConstExcelConfigData`,
  FEA-431) is in no policy table either. Its 6 scans come back each Monday at the daily reset hour,
  by the wiki's tutorial text ("each week"). Missing: the day and hour. `next_refresh_time` of
  `IntelligenceScanInfoNotify` at any login gives both.
- [12-01-2026] `TIME_VAR_PASS_REFRESH_POLICY` (059 Progress 12-01 02:36:31, built on a guess):
  its `param_str` names a `RefreshPolicyExcelConfigData` row, and 990210, 200004 and 200005 are in
  no 7.2 or 3.4 policy table, so they read as one daily reset. Through 76046 (7604605's
  `INIT_TIME_VAR` 1, then 7604603 on 990210), 76215 to 76217 (on 76202's time var 1, policy 200004)
  and 77659 to 77663 (7765904's `INIT_TIME_VAR` 1, policy 200005), the time each waiting step's
  `QuestListUpdateNotify` (down) reports it finished, set against the time var in
  `QuestUpdateQuestTimeVarNotify` or the parent's `time_var_map`, gives each policy's refresh
  rule; two runs set at different hours of the day tell a daily point from an interval.
- [12-01-2026] `EXHIBITION_ACCUMULATE_GT_EQ` (059 Progress 12-01 02:36:31), settled 12-30-2026:
  74025's 7402526, 7402529, 7402534 and 7402539 count the Credit Coupons (item 120400) got since
  the step began (300 or 500). Each of 13502001, 13503001, 13504001 and 13505001 needs a
  `Server/PlayerExhibition.json` row with the server key `ITEM_GAIN` and the item in its second
  param; a pack without them keeps 74025 refused at accept (`NoExhibitionData`). The key's name is
  ours, as is counting in the step instead of in the player's exhibition values.
- [12-01-2026] `UNREGISTER_DYNAMIC_GROUP`'s 7.2 third param (QST-71, 059 Progress 12-01
  13:49:41) names a `QuestPlaceConfigData` place; 3.4 never reads it, so it is ignored. Missing:
  what the out-of-range unregister does with the place (waits while it is occupied, frees it,
  or something else). Through 77226 (7722609 on group 133719012, place 37190978) and 22030
  (2203011 on groups 133220391, 133209020 and 133209022, place 32200839), the down packets that
  remove the groups' entities after the step finishes, once while the player stays in range and
  once after walking out, set against the place's other running steps, settle it.
- [12-01-2026] Five more watcher kinds built on assumed readings (061 Progress 12-01): the two
  `*_UNLOCK_ANY_SPECIFIC_AREA` kinds (any listed area unlocked finishes them, areas unlocked before
  the add count), `ANY_AVATAR_UPGRADE_LEVEL` and `ANY_WEAPON_UPGRADE_LEVEL` (each level gained adds
  one, none before the add) and `BEYOND_FINISH_PLAY_CNT_REACH` (one per Wonderland play finished).
  What settles them: the reunion watcher update notifies (down) after a statue unlocks an area of
  53046's or 53058's list, and on an account that unlocked one before the reunion starts; after a
  character level-up of several levels at once and an exp add that gains none (53040), and the
  same for a weapon (53043); and after a finished Wonderland stage, set against 53095 to 53097.
- [12-02-2026] Also server behaviour the client holds no evaluator for: what
  `CALL_PLAYER_TRAIN_IN_RANGE` and `SPECIFIC_WIDGET_ATTACHED` count (QST-59, QST-286, main 7016).
  Packets: `QuestProgressUpdateNotify` (down, 4955) around each train call and each widget slotted
  during 701608.
- [12-02-2026] What starts an Abyss war level or limit region (QST-59, QST-286, 059 Progress
  12-02 00:46:14). State 3, which every Abyss war content of 5011 to 5013 waits on, is the 7.2
  client's `QuestAbyssWarLevelStatusRunning` for a level and `QuestAbyssWarLimitRegionStatusStart`
  for a limit region, not a clear; the execs write it only to levels 130, 131, 133, 134, 136, 137
  and 201. Missing: what moves a level from `ReadyToAccept` (2) or unset to `Running`, and a region
  from `ToBeStarted` (2) or unset to `Start` (a 7.2 request sent from the Abyss war map, entering
  the region, or the server group Lua of scene 20238, whose groups carry no triggers). Through
  5011, the down packets and any up request between 501107's finish (region 20238005 to 2) and
  501116 finishing, and between 501123 and 501124 finishing (level 10), name the start and what
  sets it off. Until then only the GM `abysswar start` starts one, and the gate keeps 5011 to
  5013 refused at accept.
- [12-02-2026] The client half of the entry above (009 12-02): the 7.2 Abyss war map asks to start
  a level with `QuestAbyssWarStartLevelReq` (1864, the level id) and sends the level's region on
  1708 once the level runs. Still missing: whether the server accepts every level asked for or
  checks its quest first, and what 1708 makes it do with the region; the same packets settle it.
- [12-02-2026] Built on the assumed answer to the entry above (059 12-02): the server starts every
  level 1864 names that has a `QuestAbyssWarLevelExcelConfigData` row, finished or not (5011
  starts level 10 again after 501130 finishes it), with no quest check, and sends
  `QuestAbyssWarDataNotify` (29802) at login and on each level or region write. Still missing:
  whether official checks the level's quest or state first, and what 1708 does with the region.
- [12-02-2026] The client half of 1708 (009 12-02): `QuestAbyssWarSetLimitRegionReq` carries the
  running level's region, and 0 once the avatar has stayed outside every watched region for 5 s;
  entering one sends 9393. Every region 5011 to 5013 wait on is a level row's region. Built on the
  assumed answer (059 12-02): the server starts every region a `QuestAbyssWarLevelExcelConfigData`
  row names, whatever its state, and ignores 0 and 9393. Still missing: whether official checks
  that the region's level runs, and what 0 and 9393 make it do; the same packets settle it.
- [12-02-2026] What the missing running-level check above costs (059 12-02): levels 17 and 22
  both name region 20238015, and no exec or step ends level 17. Once 501225 (5012) sets the
  region to 4, picking level 17 on the map before 5013 starts sends 1708 and puts it back at 3,
  so 501302 (5013, waiting on it at 3) finishes at accept, before level 22 runs. A packet set of
  1708 for a region at 4 whose first level still runs settles whether official checks the level.
- [12-02-2026] When the server adds the Beyond handbook's watchers
  (`BeyondHandbookWatcherExcelConfigData`, 073 "Beyond handbook watchers", QST-148). Built as every
  row not disused at every login. Record `WatcherAllDataNotify` (down, 329) at the login of a
  fresh account and of one past Beyond level 3, and `WatcherChangeNotify` (down, 682) as the
  Beyond level rises: when 120013 and 120016 are first listed names the add.
- [12-02-2026] `CLEAR_FEATURE_TAG_VEHICLE` (`["30010", "20238"]`, 501249) and
  `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE` (no params, 501308), built on assumed readings (059
  12-02): the first as `CLEAR_VEHICLE` on every vehicle gadget whose tag group holds the tag, the
  second as nothing. Still missing: whether official's clear reaches vehicles of the tag that are
  not the player's own, and what official sends after the account performance finishes. A
  packet set of 501249 finishing in scene 20238 with a saurian out (`SceneEntityDisappearNotify`,
  down) and of 501308 finishing (`QuestAbyssWarDataNotify`, down, 29802) settles both.
- [12-02-2026] The Abyss war account values (types 1001 to 1006), reworked on
  `feat/player-quest-abyss-war-account` (059 12-02): the 7.2 client reads them from
  `QuestAbyssWarDataNotify` (29802)'s list at 12 and the `QuestAbyssWarAccountRsp` (7658) reply,
  each entry a value, the value the battle report counts from and the report stages (009 12-02).
  The server sends each value as its own start and no stages; the two-param account add and the
  performance finish send the notify. Still missing: the start value official sends, when it
  sends the notify after an account add, what the finish changes (a new start, the stages folded
  in), and the four-param `ADD_ABYSS_WAR_ACCOUNT_DATA` (`["1002", "1", "150,150", "-300,-200"]`,
  501313), which the client's stage layout reads as a stage index and two change ranges. A
  packet set of 501307 to 501313 finishing with the battle report page opened in 501308's talk
  (`QuestAbyssWarDataNotify`, down, 29802; `QuestAbyssWarAccountReq`, up, 7295;
  `QuestAbyssWarAccountRsp`, down, 7658) settles them.
- [12-02-2026] The Abyss war map's mist areas (009 12-02 r93): the 7.2 client reads them from
  `QuestAbyssWarDataNotify` (29802)'s list at 4, each a mist index and whether it is open. No 7.2
  quest row uses `SET_ABYSS_WAR_MIST_AREA`, so nothing on the server opens one and the list goes
  out empty. Still missing: which mist areas official opens, and when. A packet set of
  `QuestAbyssWarDataNotify` (down, 29802) through mains 5011 to 5013 settles it.
- [12-03-2026] The quest check roll (059 12-03, QST-59): the 7.2 client asks for a check with
  command 1054 (the parent quest and the check id) and reads the reply 22650 (a value, a result
  bool and a uint32 list) and the records in `ParentQuest`'s field 7. `QuestCheckExcelConfigData`
  gives each check a target out of 20 and `QuestCheckBonusExcelConfigData` its cond-gated bonuses.
  Still missing: how official rolls (the die, how the bonuses add, whether a check may be rolled
  again) and which reply value is the roll and which the total. Packets: command 1054 (up), its
  reply 22650 (down) and 20814 (down) through main 19182's checks 1005 to 1009 (or 14032's 2001
  and 2007).

### Random tasks and encounter quests

- **Plans:** `053_SCRIPT_LIB.md`, `058_QUEST_CORE.md`, `060_QUEST_TALK_TASKS.md`
  (`open-shen-player-quest` `random.rs`, the game seam's `rand_task.rs`).
- **Missing:** the map from a random task id to the groups it spawns, the random quest and
  pattern group Lua official loads for scene encounters (`SceneEncounterRandQuest`), the rand
  task reward cap row, and the random steps' `exclusiveNpcList` and `sharedNpcList`, which the
  pack's random quest rows do not hold. Random quests are built (QST-16); the 12 templates whose
  steps spawn a pattern group are held back until its script exists.
- **Why server-side:** official reads them from its random quest and pattern group script
  folders; the client gets only the result.
- **Packets:** `AddRandTaskInfoNotify` (down, 6579) with `rand_task_id` and `pos`, and
  `RemoveRandTaskInfoNotify` (down, 29932), while roaming; `SceneEntityAppearNotify` (down,
  4469) and `GroupSuiteNotify` (down, 22857) for the groups that come with it;
  `QuestListUpdateNotify` (down, 24303) for the random quest; `ItemAddHintNotify` (down, 5662)
  for its reward.
- **Derivation:** the `group_id`s that appear within a few seconds of an `AddRandTaskInfoNotify`
  at its `pos` give that task's groups; repeated sightings give the spawn positions per task; the
  reward stopping after N encounters in a day gives the cap. Several sightings per task id, one
  full day for the cap.
- **Recoverable:** partial: task to group map and positions; the encounter scripts are guess
  only.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-20-2026]` `046_WORLD_GROUP.md` (`dynamic.rs`): pattern groups
  (`CREATE_PATTERN_GROUP`, official `createPatternGroup`) wait on the same pattern group scripts;
  the groups that come with a quest's pattern group appear through the same
  `SceneEntityAppearNotify` and `GroupSuiteNotify` sightings. World-group builds them on test
  fixtures: a recovered script goes into its `PatternScripts`, keyed by pattern id.
- `[11-26-2026]` What is missing, narrowed: official `SceneEncounterRandTask` creates a task's
  group with `createPatternGroup(rand_task_id, pos, revise_level, 0)`, so the pattern id is the
  task id and the task to group map is the pattern scripts themselves, one group each, placed
  relative to the add's `pos`. Random quests (`SceneEncounterRandQuest`) load the same scripts
  through `QUEST_EXEC_CREATE_PATTERN_GROUP` (the 7.2 elem pool's `{PatternID}` names 1, 19, 23,
  29 and 30); their share Lua (`Q30000ShareConfig.lua` onward) is in the 7.2 pack. The cap is
  `getRandTaskRewardMaxNum`'s const, which random quest rewards count against too; the 7.2
  `ConstValueExcelConfigData` has no row for it.
- [11-26-2026] (`feat/world-group-rand-task-patterns`) The server reads pattern scripts from the
  pack as `Scripts/RandTask/pattern_<id>.lua`: a group script whose id is the pattern (a random
  task's id for a random task), members at offsets from the spot the task or exec gives, no NPCs,
  suites as any group. Random tasks (QST-128) and the pattern execs spawn wherever such a file
  exists; the rand task reward cap now reads `CONST_VALUE_RAND_TASK_REFRESH_PARAM` (060 open
  question 4), so the cap needs no packet set unless that slot pick proves wrong.
- `[11-26-2026]` (`feat/player-quest-random-parent-quests`) What random quests still miss: the
  pattern scripts of patterns 1, 19, 23, 29 and 30, named by the `{PatternID}` samples of
  templates 30000 to 30007 and 30029, 30030, 30032 and 30033; without one, the encounter does not
  create that template. Packets for each: `QuestListUpdateNotify` (down, 24303) with a quest id
  above 10000000 and its `quest_config_id` names the step; `FinishedParentQuestUpdateNotify`
  carries `random_info` (template, entrance and the rolled sample rows, so the `{PatternID}` and
  `{QuestRescuePos}` the step used); the `SceneEntityAppearNotify` (down, 4469) and
  `GroupSuiteNotify` (down, 22857) right after the step starts, at that dummy point, give the
  pattern group's members and offsets, as for a random task. `QuestProgressUpdateNotify` on the
  step shows when its monsters count as cleared. Recoverable: partial, as the task scripts.
- [11-29-2026] Sweep: the live pack carries `Scripts/RandTask/pattern_1.lua` to `pattern_34.lua`,
  official 3.4's script for each of the 34 7.2 random tasks, patterns 1, 19, 23, 29 and 30
  among them, so every random task and random quest template spawns. Left to confirm in game:
  the reward cap's slot pick (`CONST_VALUE_RAND_TASK_REFRESH_PARAM`).
- [12-02-2026] (`feat/player-quest-table-readers`, QST-297) Random steps' exclusive NPC lists:
  official fills each random step's `exclusive_npc_list` and `shared_npc_list` from random quest
  columns the 7.2 rows lack (placeholder text such as `{QuestNpcID}`, or NPC ids), and orders the
  steps waiting on a freed NPC by `exclusiveNpcPriority`, which the 7.2 rows carry. Official 3.4
  data holds both lists, so they are seeded into the pack from 3.4 and need no packet set.
  Recoverable: yes (3.4).
- [12-02-2026] (`feat/player-quest-exclusive-npc-occupancy`, QST-297) The random steps' rows read
  `exclusiveNpcList` and `sharedNpcList` as text or an id list; absent, both read empty and no
  step occupies an NPC. The occupancy code waits on no packet set.
- [12-02-2026] (`feat/player-quest-exclusive-npc-wiring`, QST-297) The pack's random quest rows
  hold neither NPC list, so both are listed under Missing; QST-297's in-game check waits on them.
- [12-03-2026] (`docs/stale-plan-lines-a21`) Plans line: `SpawnRandTask` dropped, as 032 and 060
  dropped the intent; the encounter's spawn is the game seam's `rand_task.rs`.

### Daily commission pools

- **Plans:** `018_RESOURCE_PACK.md`, `060_QUEST_TALK_TASKS.md` (`open-shen-player-quest`
  `daily/`, `Server/DailyTaskPool.json`).
- **Missing:** the `DailyTaskExcelConfigData` columns 7.2 strips: `weight`, tags, satisfied
  conds, finish actions and cycle counts, which feed the sure, possible and common pools and the
  backup list (the `poolId` column is present). The overlay is unseeded, so only the first
  refresh's custom pool issues tasks and the common pool is built but not run.
- **Why server-side:** server excel columns; the client receives only the day's four tasks.
- **Packets:** `WorldOwnerDailyTaskNotify` (down, 27757) with `task_list` (`daily_task_id`,
  `reward_id`) and `filter_city_id` after each daily reset; `DailyTaskFilterCityRsp` (down,
  27919) after choosing a city; `DailyTaskProgressNotify` (down, 22202),
  `DailyTaskDataNotify` (down, 26315) and `DailyTaskScoreRewardNotify` (down, 26619) as tasks
  finish.
- **Derivation:** per city and adventure rank band, how often each `daily_task_id` is issued
  over many days, grouped by `poolId`, estimates `weight`; a task that never repeats within N
  days gives its cycle count; tasks issued only after a quest finished give satisfied conds and
  finish actions. One packet set per day per account; months of days on one account, or several
  accounts the recorder controls each day, for weights.
- **Recoverable:** partial: weights are estimates; tags and conds are a guess unless a task only
  ever appears after one event.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-20-2026] No allowed source carries the stripped columns (AstaPS-Resource in any commit,
  AstaPS, Grasscutter, AGS-GC, CustomGCResources); the overlay stays unseeded and open-shen has no
  `Server/DailyTaskPool.json` reader yet.
- [11-24-2026] The resource is `Server/DailyTaskPool.json`, read by `open-shen-resources`
  (`DailyTaskPoolRow`) and drawn by the common pool (060, `feat/player-quest-daily-task-weights`);
  absent or empty, every refresh past the first custom list issues nothing. One row per daily
  task id, 3.4's column names and spelling, unknown fields refused:
  `{"id": 10100, "weight": 30, "tagVec": [{"value": 3}], "relatedTag": 2,
  "statisfiedCondComb": "LOGIC_AND", "statisfiedCond": [{"type": "CONDITION_QUEST", "param1":
  35104, "param2": 0, "param3": 0}]}`. `type` is a 3.4 `CONDITION_*` name, the comb a `LOGIC_*`
  one; a row left out, or with weight 0, is never drawn. `taskCycleRefreshTimes` and the finish
  actions are not in it.
- [11-24-2026] Finish actions and cycle counts filled: the pack carries
  `Server/DailyTaskFinishExec.json`, a server-only overlay table (source label `Extracted`), one
  row per daily task id with `cycleCount` and the optional `finishExec` list (3.4's
  `DailyTaskAction`: `condType`, `condParam`, `type`, `param`), read into
  `DailyTaskTables::finish_execs` and run by 060's finish step and pools
  (`feat/resources-extracted-overlays`). Quest tasks without a row have no cycle limit.
- [12-03-2026] QST-114, PLT-270: pack `7.2.0-wave98`'s `Server/DailyTaskPool.json` holds 692 rows:
  official 3.4's 527 with their weights, tags and conds, and 165 tasks newer than 3.4, 160 of them
  with their own weight (43070, 43170, 43171, 44060 and 44230 keep the fallback 30). Still
  missing: the newer tasks' tags and conds and those five weights.
- [12-04-2026] QST-114, PLT-270: pack `7.2.0-wave104` gives task 43170 its own weight. Still
  missing: the newer tasks' tags and conds and the weights of 43070, 43171, 44060 and 44230.

### Challenge settle and counting

- **Plans:** `018_RESOURCE_PACK.md`, `047_WORLD_GROUP_CHALLENGE.md` (`open-shen-world-group`).
- **Missing:** whether and how the server reads `isSuccessWhenNotSettled` (parsed, unused, so
  `SURVIVE_IN_TIME` fails at its deadline; absent in 3.4). The exit-sight settle rule is official
  3.4 code and its column a 7.2 client column, so it is client recovery (047, 018). In-game, an exploding-barrel challenge counted 1/4 with no barrel
  exploded; the count most likely comes from the group or gadget controller Lua the pack lacks
  ([Gadget and monster controllers](#gadget-and-monster-controllers)), which a packet set would
  confirm.
- **Why server-side:** challenge progress is counted by the server from group events; the client
  only shows `ChallengeDataNotify`.
- **Packets:** `DungeonChallengeBeginNotify` (down, 5314) with `challenge_id`, `param_list` and
  `group_id`; `ChallengeDataNotify` (down, 3386) with `param_index` and `value` after each
  counted event; `DungeonChallengeFinishNotify` (down, 5786) with `is_success` and
  `finish_type`; `LifeStateChangeNotify` (down, 7450) and `GadgetStateNotify` (down, 4303) for
  what was counted.
- **Derivation:** the event immediately before each `ChallengeDataNotify` names what the
  challenge counts; a survive challenge left to run out shows what `isSuccessWhenNotSettled`
  does. One run per challenge type, plus one for the settle rule.
- **Recoverable:** full for the settle rule; per-group counting partial.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-21-2026]` 047 (`feat/world-group-challenge-7x-flags`): `isSuccessWhenNotSettled` is built
  as 047's best guess, a flagged child still running when its father ends finishes as a success.
  A child that runs out its own time is settled before that, so the survive recipe above settles
  nothing. Record a father ending over a running flagged child instead, e.g. the sandworm's
  2012002 when father 2012004 times out or is stopped: `DungeonChallengeFinishNotify` (down,
  5786) for the child index, or its absence.
- `[11-26-2026]` 018 (`feat/resources-pack-seed-leftovers`): the exit-sight settle column is not a
  7.2 client column after all: the 7.2 `DungeonChallengeConfigData` has no obfuscated key, so it is
  server data, and official 3.4 sets it on challenges 235 and 236 only. To see it, run a child
  challenge in co-op and walk every related player out of its group's sight:
  `DungeonChallengeFinishNotify` (down, 5786) for the child at that moment means the flag is on,
  none means off. One packet set per child challenge id.
- `[11-26-2026]` 018 (`feat/resources-named-key-readers`): the exit-sight settle column is
  seeded from the official 3.4 server rows (true on 235 and 236, pack format 2.14). A packet set is
  still needed for challenges newer than 3.4: run the child in co-op, walk its related player out
  of the group's sight while another stays, and a `DungeonChallengeFinishNotify` (down, 5786) for
  the child at that moment means the flag is on.
- `[11-28-2026]` 047 (`feat/world-group-challenge-flag-bytes`): the 7.2 client reads
  `isSuccessWhenNotSettled` from its own row byte and holds the pack's values, so only the
  server's use of it is missing; the packet set above (a father ending over the sandworm's running
  2012002) still settles it.
- [12-02-2026] Partly settled: what raises each challenge's count is known per challenge id (the
  monster or gadget whose death, or the gadget whose state change, counts, in its own group or
  another), enough to check the built counting and to feed the controller-fed counts without the
  controller Lua. Still missing: the server's use of `isSuccessWhenNotSettled` and the exit-sight
  flag of challenges newer than 3.4 (`docs/server-data-new-cases`).
- [12-02-2026] Built (`feat/feature-challenge-count-table`, DUN-12): the optional
  `Server/ChallengeCount.json`, one row per challenge id naming the monster or gadget whose
  death, or the gadget whose state change, raises one condition's count, in its own group or a
  named other group (`challengeId`, `counts` of `event`, `param`, `state`, `paramIndex`,
  `otherGroup`). `paramIndex` is the condition's `ChallengeDataNotify` `param_index`; on
  `CHALLENGE_TRIGGER2_AVOID_TRIGGER1` 1 is the avoid counter and 0 the success counter, which
  sends no data notify, so a packet set can name only the avoid one. `otherGroup` is the member's
  group id. World-group counts each such event on a running challenge unless its group's own
  triggers or Lua already counted it (047). Still missing: the server's use of
  `isSuccessWhenNotSettled` and the exit-sight flag of challenges newer than 3.4.
- [12-02-2026] DUN-12: the live pack carries `Server/ChallengeCount.json`, challenge 282's row
  (gadgets 70330503 and 70330895 dying) among them. Group 133401349 still lacks the trigger that
  starts 282 and those gadgets ([Server group, block and scene
  Lua](#server-group-block-and-scene-lua)) (`docs/wave80-unblocks`).

### Lua key server messages

- **Plans:** `053_SCRIPT_LIB.md` (`open-shen-script` `SendServerMessageByLuaKey`).
- **Missing:** the `lua_keys` column of `ServerMessageExcelConfigData`, which official
  `rewriteServerMessageExcelConfig` splits into the key to message map
  `SendServerMessageByLuaKey` reads. The 7.2 rows (9) carry only id, text and show type, so the
  call returns -1 and sends nothing.
- **Why server-side:** a server-only excel column; the client only receives the message id.
- **Packets:** `ServerMessageNotify` (down, 28577) with `index`, while playing a group whose
  script calls `SendServerMessageByLuaKey`.
- **Derivation:** the `index` that follows the call is the `ServerMessageExcelConfigData` id for
  that key. One packet set per key; the 7.1-era scripts list the keys in use.
- **Recoverable:** full for keys seen.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-30-2026] WLD-174: the official 3.4 server rows carry the keys of all 9 messages (1
  `GUEST_CHALLENGING` to 9 `HOMEOWRLD_DUPLICATE_GALLERY`, the same texts as 7.2's rows), so no
  packet set is needed. The server reads them from a `luaKeys` column on
  `ServerMessageExcelConfigData`, which the next pack seeds; until then the call answers -1.
- [11-30-2026] WLD-174: the pack seeds the `luaKeys` column on every message row, so the call
  sends its message.

### Post-3.4 ScriptLib and region behaviour

- **Plans:** `046_WORLD_GROUP.md`, `053_SCRIPT_LIB.md` (`open-shen-script`).
- **Missing:** the server side of ScriptLib functions newer than 3.4 whose meaning is unknown
  (`TrySetPlayerEyePoint` acts as its Lua twin), the server's conversion of a fractional
  `CreateMonster` `delay_time` (truncated, agent), `GetGadgetAbilityUIntValue`'s cast (reads
  nothing, agent), and the post-3.4 `PlayerControlled` region rules (own category, no reload,
  silent, agent).
- **Why server-side:** these are server code bound to Lua; the client sees only their effects.
- **Packets:** whatever follows the call in a group that uses it: `SceneEntityAppearNotify`
  (down, 4469) timing for `CreateMonster`, `ClientScriptEventNotify` (up, 2568) and
  `CombatInvocationsNotify` (up, 5791) around `PlayerControlled` regions, camera and
  `CutSceneBeginNotify` (down, 21974) traffic for `TrySetPlayerEyePoint`.
- **Derivation:** one packet set per function in a group whose 7.1-era script calls it, matched
  against the script's arguments.
- **Recoverable:** guess only.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [12-23-2026] WLD-159: `EnterCurve` sends the message the 7.3 client has for each kind of curve, so
  nothing of it is missing.
- [11-30-2026] WLD-364: `TrySetPlayerEyePoint` acts as its Lua twin of the same name and arguments
  in the pack's `Common/TD_Lib.lua` (also copied into `Activity_ArenaChallengeMain.lua`): set the
  small region's eye point inside it, clear it outside the big one, and on `opt_type` 1 set the
  player's vision types (`{1}` on a clear) whatever the set or clear answered; only spheres and
  cubes are tested. A packet set of a group that calls it would settle whether official's native
  call does more than its Lua twin.

### Gear start and stop values

- **Plans:** `048_WORLD_GADGET.md` (`open-shen-world-gadget`).
- **Missing:** the `startValue` and `stopValue` maxima of gear gadgets, so both clamp to 0.
  Official `GearComp::initByConfig` reads them from the gadget json's `misc.gear`, group Lua
  `ChangeGroupGadget` sets them, and ScriptLib `SetGearStartValue` and `SetGearStopValue` set the
  current values. No 7.2 `ConfigGadget` names them; 70900006 carries an obfuscated
  `JDELNJFEIPI: 8` (048).
- **Why server-side:** `unknown`; most likely a 7.2 client config field not yet decoded, else
  server Lua.
- **Packets:** `EntityPropNotify` (down, 27039) with `PROP_GEAR_START_VAL` (2001) and
  `PROP_GEAR_STOP_VAL` (2002), while turning the gear. The appear carries neither (official
  `Creature::toClient` sends only `PROP_LEVEL`).
- **Derivation:** the props carry the current value, clamped only when it reaches the maximum, so
  the largest value before the gear completes bounds the maximum; the current value is not
  the maximum. One packet set per gear gadget, turned to completion.
- **Recoverable:** `unknown`; partial if server-side: a bound on each maximum. Settled by
  decoding the 7.2 `misc.gear` block (e.g. 70900006 `JDELNJFEIPI`) through the 3.4 names.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-27-2026] (14:51:05) Decoded (048): 70900006's `JDELNJFEIPI: 8` is `stopLastTime`, no
  maximum, and no 7.2 or official 3.4 gadget config sets a non-zero `startValue` or `stopValue`.
  So the config gives 0 and the maxima are server Lua (`ChangeGroupGadget`, the gadget
  controllers); the packets above still bound them.

### Scene point arrays

- **Plans:** `017_RESOURCES_TABLES.md`, `041_WORLD_SCENE_ENTER.md` (`open-shen-world-scene`).
- **Missing:** `BinOutput/Scene/PointArray` for 7.2: the pack has the 7.1-era set (86 scenes),
  and the 7.2 point binout holds points only. An array id the table lacks answers `FAIL`.
- **Why server-side:** `unknown`; official reads them through `JsonConfigMgr`, and whether the
  7.2 client carries them in an asset the dump skipped is unsettled.
- **Packets:** `PlatformStartRouteNotify` (down, 28296) and `PlatformChangeRouteNotify` (down,
  1089), whose `PlatformInfo.route` lists the points, and `SceneEntityAppearNotify` (down, 4469)
  with `gadget.platform`, when a group puts a platform on a point array.
- **Derivation:** the route points and their speeds per `point_array_id` used by the script give
  the array. One run per array.
- **Recoverable:** `unknown`; partial if server-side: only arrays a platform runs. Settled by
  searching the 7.2 client assets for `BinOutput/Scene/PointArray` jsons.
- **Recorded:** `[11-19-2026]` plan 079 sweep.

### Activity schedules and conditions

- **Plans:** `017_RESOURCES_TABLES.md`, `018_RESOURCE_PACK.md`, `036_MULTI_SERVICES.md`,
  `046_WORLD_GROUP.md`, `051_WORLD_PLAY.md`, `062_FEATURE_ACTIVITY.md` (`open-shen-multi`
  calendar, `Server/ActivitySchedule`).
- **Missing:**
  - Schedules: official `t_activity_schedule_config` (schedule id, activity id, begin, end) and
    `NewActivityScheduleData`, and the content close time before the end (`isContentClosed`).
    The pack's `Server/ActivitySchedule` table holds no rows, so the calendar is empty until an
    operator adds entries, the end stands in for content close, and activity-gated groups are
    not loaded.
  - `NewActivityCondExcelConfigData` server columns `defaultState`, `isOnlyMeetOnce`,
    `meetExec`, `expireExec`, read as active, false and empty.
  - Activity drops and limits: `NewActivityDropData`, `NewActivityItemLimitData`, and the
    rewards an activity's plays settle with; group state such as `GetLanternRiteValue` (a stub
    returning -1).
- **Why server-side:** official kept schedules in its ops database and the rest in server excel;
  the client receives only the open window and its own state.
- **Packets:**
  - `ActivityScheduleInfoNotify` (down, 23766) at login: `schedule_id`, `activity_id`,
    `begin_time`, `end_time`, `is_open`.
  - `GetActivityScheduleRsp` (down, 3417) and `GetActivityInfoRsp` (down, 26746), opening the
    events menu; `ActivityInfoNotify` (down, 3191) on change: `ActivityInfo.begin_time`,
    `end_time`, `first_day_start_time`, `schedule_id` and the per-activity detail.
  - `ActivityCondStateChangeNotify` (down, 26073): a cond meeting or expiring, in
    `meet_cond_list` (11) and `expire_cond_list` (6).
  - `MultistagePlaySettleNotify` (down, 23332) and `ItemAddHintNotify` (down, 5662): finishing an
    activity play.
- **Derivation:** each `ActivityScheduleInfo` is one schedule row as it stands that day, one
  `Server/ActivitySchedule` row: `schedule_id` as `scheduleId`, `activity_id` as `activityId`,
  `begin_time` and `end_time` (Unix seconds) as `beginTime` and `endTime` in UTC;
  `is_open` flipping before `end_time` gives content close. A cond that meets only once or runs
  an effect on meeting shows as one `ActivityCondStateChangeNotify` followed by that effect. One
  login per day of a schedule for windows; one packet set per activity for conds and rewards.
- **Recoverable:** partial: windows and conds of schedules live in the packets; earlier
  schedules are out of reach.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-21-2026]` `defaultState` now reads inactive on `LOGIC_OR` rows (22 in 7.2) and active on
  the rest (062). A `LOGIC_OR` cond meeting while none of its items holds, seen as its id in an
  `ActivityCondStateChangeNotify` `meet_cond_list`, shows that row's official state was active.
- `[11-21-2026]` `GetActivityOpenAndCloseTimeByScheduleId` and `GetActivityDayIndexByScheduleId`
  read official `NewActivityScheduleExcelConfig`; here they read the operator calendar (053).
  Official held past rows for the schedules 7.2 scripts name, so a schedule nobody entered
  answers a closed window, `{0, 0}`, and day 0 (agent pick, pending human review). Group
  133102769 (scene 3) reads schedule 5020001 on every Oceanid fight and takes its closed branch
  that way.

- `[11-22-2026]` `GetLanternRiteValue` now reads official's Lua-use value, runtime state of the
  Lantern Rite activity and never server data (062). Three `meetExec` actions official runs and
  the kinds here stand in for: `NEW_ACTIVITY_ACTION_OPEN_VINTAGE_PRESENT_STAGE` (vintage present
  stages open on their rows' `openDay` instead), `NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE`
  (no kind registers its bundles; 034's `grouplink` does by hand) and
  `NEW_ACTIVITY_ACTION_OPEN_REGION_SEARCH` (no region search play opens, so
  `AddRegionSearchProgress` adds nothing, 053 and 069). A packet set of a `VINTAGE` schedule's
  `ActivityInfoNotify` `VintageActivityDetailInfo.present_stage_map` (field 3) gives each stage's
  `is_open` day; `GroupLinkChangeNotify` (down) after a cond meets gives the bundle a cond
  registers; `RegionSearchNotify` (down, 28985) after one gives the play.
- `[11-22-2026]` Two more stand-ins (062 "Group link bundles"): the luminance stage track
  registers the current stage's `bundleID` from its `dayIndex`, and each vintage camp stage
  opens with `NEW_ACTIVITY_ACTION_OPEN_VINTAGE_CAMP_STAGE`'s effect and registers its first
  camp's bundle on its stage's `openDay`. `GroupLinkChangeNotify` (down, 22695) for bundles
  50790101 to 50790105 (activity 5079) and 20160107 to 20160121 (activity 2016) on each day of a
  given schedule gives each registration's day; `VintageActivityDetailInfo.camp_stage_map`
  (field 5 in 7.2) `is_open` gives each camp stage's.
- `[11-22-2026]` `NewActivityCondGroupExcelConfigData` is missing too: official 3.4 resolves
  `NewActivityExcelConfigData.condGroupId` through it (`rewriteNewActivityCondGroupExcelConfig`,
  then `getActivitySetByCondId`), and 243 of the 247 7.2 entries name a group (`201301` for
  2013) where only 4 (2003001 among them) name a cond. Without it 062's cond index and cond
  evaluation see those 4 alone, so 059's `ACTIVITY_COND` and `ACTIVITY_SCHEDULE_OPEN_AND_COND`
  conds and `ACTIVE/INACTIVE_ACTIVITY_COND_STATE` execs reach almost no activity. Neither the 7.2
  excel output nor the 3.x data holds it. Every cond id an activity's `ActivityInfo` lists
  (`ActivityInfoNotify`, `GetActivityInfoRsp`; `meet_cond_list` at 3 and `expire_cond_list` at
  12) or its
  `ActivityCondStateChangeNotify` carries belongs to that activity's group; a cond that never
  meets stays a guess (7.2 ids follow `activity * 1000 + n`, 2013001 to 2013016 for 2013).
- `[11-22-2026]` 059's `ACTIVITY_END` reads the operator calendar: a schedule nobody entered
  reads not ended, as official reads a schedule with no row (agent pick, pending human review).
  Official's excel held every past schedule, so the 7.2 accepts waiting on 2013001 (101907,
  102901 and 103001, one branch of an OR there), 2005001 (200001) and 2003001 (800001) wait for
  an operator entry with a past end.
- `[11-22-2026]` 059's `ACTIVITY_END` reads 062's `ActivityCalendar::schedule_ended`: a schedule
  missing from the operator calendar counts as ended (human answer, not official: official's
  excel held every past schedule). The 7.2 accepts waiting on 2013001 (101907, 102901 and
  103001), 2005001 (200001) and 2003001 (800001) need no operator entry. A packet set of one of
  those quests entering `ServerCondMeetQuestListUpdateNotify` (down, 27761) on an account past
  the event still confirms the official end.
- `[11-23-2026]` One more stand-in (062 "Char amusement stage records and effigy V2 rooms"):
  official opens char amusement stages with `NEW_ACTIVITY_ACTION_OPEN_CHAR_AMUSEMENT_STAGE`
  (its params the stage ids); here a stage opens on its row's `dayIndex`, for the detail's
  `is_open`, the entry check and the stage record. `ActivityInfoNotify` (down, 3191) on each day
  in a given 5099, 5141 or 5232 schedule gives each stage's open day: `ActivityInfo`
  `char_amusement_info` (7.2 field 1849), its `stage_data_list` entries' `is_open` (field 2).
- `[11-23-2026]` One more stand-in (062 "Lantern Rite salvage stages"): official opens a Lantern
  Rite salvage stage with `NEW_ACTIVITY_ACTION_LANV2_OPEN_SALVAGE_STAGE` (its param the stage id);
  here a stage opens once its `SalvageStageDataExcelConfigData` row's `unlockCondId` cond holds.
  `ActivityInfoNotify` (down, 3191) in a given 2010 schedule, `lantern_rite_activity_info`
  (7.2 field 365), its `stage_info_list` (field 2) entries' `is_open` (field 2), gives each
  stage's opening; `GroupLinkChangeNotify` (down, 22695) for bundles 20104101 to 20104501 gives
  each registration's moment, against the quest and day that preceded it.
- `[11-23-2026]` One more stand-in (062 "Effigy V2 level list"): official opens effigy challenge
  V2 levels with `NEW_ACTIVITY_ACTION_OPEN_EFFIGY_CHALLENGE_V2_STAGE`; here a level opens on its
  row's `dayIndex`. `ActivityInfoNotify` (down, 3191) on each day of a given 5107 schedule,
  `effigy_challenge_info` (7.2 field 1504), its `level_data_list` entries' `is_level_open` (field
  3), gives each level's open day.
- `[11-24-2026]` A partial stand-in for `NewActivityCondGroupExcelConfigData` (062's
  `ActivityIndex::activity_conds`): a cond a `BlossomRefreshExcelConfigData` row pairs with an
  activity in its `BLOSSOM_REFRESH_COND_ACTIVITY_COND` params (2005041 with 2005, island blossom
  17) joins that activity's conds, since official `isActivityCondMeet` could only meet it if the
  activity's group held it. The group table itself is still missing; an
  `ActivityCondStateChangeNotify` (down) in a given 2005 schedule that lists 2005041 confirms
  the pairing.
- `[11-24-2026]` The cond group table's resource is the optional
  `Server/NewActivityCondGroupExcelConfigData.json`: one row per group, `{"condGroupId": u32,
  "condIds": [u32]}` (official `NewActivityCondGroupExcelConfig`), an unknown field failing the
  load. 062's `ActivityIndex` resolves each `condGroupId` through it into the activity's
  evaluated conds, members without a cond row dropped; a group the file lacks reads as a cond id,
  so a pack without the file behaves as before. 5049's `GROUP_BUNDLE_FINISHED` cond 50490402 is
  evaluated only once the file carries group 504901 with it. The blossom stand-in above applies
  only to an activity none of whose groups the file holds.
- `[11-26-2026]` The 7.2.0 pack carries official 3.4's 85 cond groups (504901 with 50490402
  among them, 062's 11-26 entry); the 7.x activities' groups still have no row.

- `[11-24-2026]` Cond server columns filled: the pack carries
  `Server/NewActivityCondExcelConfigData.json`, a server-only overlay table (source label
  `Extracted`) with `defaultState`, `isOnlyMeetOnce`, `meetExec` and `expireExec` for 1,135 of the
  3,063 7.2 conds, written onto `ActivityCondRow` (017) and read by 062's `eval_group` and
  `next_state` (`feat/resources-extracted-overlays`). Conds without a row keep the stand-in above.
  The execs are loaded but not run yet (062's progress line).
- `[11-25-2026]` The base runs the cond execs now (062 "Cond execs"): quest accepts and cancels,
  dynamic groups, points, scene tags, weather areas and group bundles; the other types are logged
  and not run. A cond without a server row still runs nothing, so an activity-gated step or NPC
  group of such a cond stays missing; an `ActivityCondStateChangeNotify` naming the cond followed
  by `QuestListUpdateNotify` and `SceneEntityAppearNotify` for the group's entities gives its
  `meetExec`.
- `[11-26-2026]` The vintage market's execs have no stand-in (062 "Vintage market"): official
  opens the market and its stores with `NEW_ACTIVITY_ACTION_VINTAGE_OPEN_MARKET_CONTENT`,
  `VINTAGE_OPEN_MARKET_SHOP` (its param the store id) and `VINTAGE_OPEN_MARKET_SHOP_CONTENT`, and
  closes it with `VINTAGE_CLOSE_MARKET_CONTENT`, all `meetExec`s of the 2016 conds. Here no
  store opens, so `open_store_list` stays empty. `ActivityInfoNotify` (down, 3191) in a given
  2016 schedule after each cond meets, `vintage_info` (7.2 field 1180), its `market_info`
  (field 6) `open_store_list` (field 7) entries' `store_id` (1) and `slot_count` (2), gives each
  store's opening cond and starting slots; the content flags have no 7.2 field.
- `[11-30-2026]` The pack's cond overlay carries the vintage market execs for conds 2016023 to
  2016033, and 062 "Vintage market store" runs them (FEA-341).
- `[11-27-2026]` The schedules' resource is the optional `Server/ActivitySchedule.json` (pack
  format 2.17, 036 and 062): `{"scheduleId", "activityId", "beginTime", "endTime"}`, times RFC
  3339 UTC, keyed by `scheduleId`. Multi serves each row as a pack calendar entry; an operator
  entry on the same schedule id replaces it. The table ships empty: still missing are every
  official window, past schedules (which are out of reach) and content close before the end,
  which has no column.
- `[11-28-2026]` The resource pack's 7.2.0 overlay infers a row for each of the 164 7.x cond
  groups that still had none (526901 for Stygian Onslaught 5269 among them, so its conds 5269001
  to 5269005 meet): every 7.2 cond from the activity id times 1000 to the next thousand. Inferred,
  not official: the rule rebuilds 63 of the 69 groups of that id scheme the pack already holds,
  and on the other six adds client-only conds the official row leaves out. The packets above
  still settle it: a cond of the range that never shows in any activity's
  `meet_cond_list` or `ActivityCondStateChangeNotify` while its items hold is not in the group.
- `[11-28-2026]` 062: score rewards read `NewActivityItemLimitData`'s reward column from the
  optional `Server/NewActivityItemLimit` (018), not yet seeded. Seeded from the official 3.4
  rows it covers 3.4's activity types only; newer types stay uncapped.
- [11-30-2026] The pack's `Server/ActivitySchedule.json` holds one schedule each for
  activities 2052, 5002, 5119, 5148, 5269, 5294, 5299, 5338, 5350, 5352, 5353, 5354, 5356 and 6015;
  other activities still need an operator entry, and content close is still missing.
  `Server/NewActivityCondExcelConfigData.json` carries the server columns of some
  conds, 2052008, 5269002, 5350013, 5350015, 5350017 and 5350018 among them.
- [11-30-2026] 062 (FEA-286, FEA-267): the overlay's gear stage execs (conds 5082102 to 5082107)
  and `NEW_ACTIVITY_ACTION_COMMON_CLOSE_CONTENT` (cond 2017501, day 19 of 2017) now run. The gear
  plays stay unreachable from the 7.2 client, so no packet set of 5082 shows a level or picture
  finish: neither start request has a command id, and 7.2 has neither finish (658 and 659 are
  base-schema only). Quest 7051502's key 101 needs that client recovery, not server data.
- [11-30-2026] PLT-271: `Server/NewActivityCondExcelConfigData.json` carries the server columns of
  1,147 of the 3,063 conds, 5350009 and 5350020 among them.
- [12-01-2026] 062 (FEA-228, ACC-300): no cond of Film Festival 2027 has a server row, so no
  `SET_SCORE_LIMIT` exec sets its limit (its limit rows 2027001 to 2027004 are client data) and
  no score is added before the GM `activity setscorelimit`; which of its plays raise its score is
  newer than 3.4 and unknown too. `ActivityInfoNotify` (down, 3191) of a 2027 schedule on each
  day gives the limit (`score_limit`) and the cond that set it, and its `score` after each play
  settle gives the play that raised it.
- `[12-03-2026]` 049 (WLD-425): a monster's death drops the scene owner's open activities'
  `NewActivityDropData` rows, read from the optional `Server/NewActivityDrop.json` (`activityId`,
  `condId`, `activityDropSubject` of `subjectType` and `dropParam`, `minLevel`, `dropId`), seeded
  from official 3.4's rows; those name activities 2002 and 3001 only, so newer activities drop
  nothing extra. A kill during an open activity of a monster whose drop tag, id or climate area a
  row could name gives that row: the drop's `ItemAddHintNotify` (down, 5662) with reason
  `ACTIVITY_MONSTER_DROP` (44) or its world drop gadgets in `SceneEntityAppearNotify`, beside the
  usual drops, once per tag and level band, with each of the activity's conds met and not.

### Sign-in, bonus and op activity schedules

- **Plans:** `018_RESOURCE_PACK.md`, `036_MULTI_SERVICES.md`, `062_FEATURE_ACTIVITY.md`
  (`op.rs`, `sign_in.rs`).
- **Missing:** the rows of official `t_sign_in_schedule_config` and
  `t_op_activity_schedule_config`, whose tables ship empty, so no sign-in or op activity opens;
  official `t_login_reward_config` and `OpActivityScheduleData`, the bonus activity windows and
  the login reward mails, which have no pack table: bonus activities answer empty or
  `OP_ACTIVITY_NOT_OPEN`, and login rewards send nothing.
- **Why server-side:** ops database tables.
- **Packets:** `SignInInfoRsp` (down, 27018) and `GetSignInRewardRsp` (down, 9501) opening and
  claiming a sign-in; `BonusActivityInfoRsp` (down, 867); `GetOpActivityInfoRsp` (down, 8609);
  `MailChangeNotify` (down, 1675) at login for login reward mails.
- **Derivation:** `SignInInfo` and `OpActivityInfo` rows give `schedule_id`, `begin_time` and
  `end_time` directly. `BonusActivityInfo` has only `bonus_activity_id` and `state`, so a bonus
  activity's window is bounded by the first and last day its `state` shows open. The `config_id`
  of mails arriving at login gives the login reward entries. One login per day while each runs.
- **Recoverable:** partial, as for
  [Activity schedules and conditions](#activity-schedules-and-conditions).
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-27-2026]` The sign-in and op activity windows' resources are the optional
  `Server/SignInSchedule.json` (`{"scheduleId", "configId", "beginTime", "endTime"}`) and
  `Server/OpActivitySchedule.json` (`{"scheduleId", "activityId", "beginTime", "endTime"}`), pack
  format 2.18, times RFC 3339 UTC, keyed by `scheduleId` (018, 062 "Operation activities"); the
  game reads them, with no operator override. Both ship empty: still missing are every official
  window, past schedules (which are out of reach), the bonus activity windows and the login
  reward entries.
- [12-02-2026] Bonus activity windows: the optional `Server/BonusActivitySchedule.json`,
  `{"bonusActivityId", "beginTime", "endTime"}` keyed by `bonusActivityId` (a
  `BonusActivityExcelConfigData` id), RFC 3339 UTC, checked as `Server/OpActivitySchedule.json`
  less the overlap check (018, 062 "Operation activities"). A row's window bounds the span its
  activity is listed in, taken as given. Official 3.4 gives bonus activities no window (each row
  opens once its conds hold), so the game reads the rows only behind `[game.activity]
  bonus_activity_windows`, off by default. Still missing: every official sign-in and op activity
  window, past schedules and the login reward entries.
- [12-02-2026] A bonus activity window ending at its begin loads as empty, and a row for an id the
  7.2 `BonusActivityExcelConfigData` lacks is dropped with a warning, so neither fails the pack.
- [12-03-2026] FEA-243: pack `7.2.0-wave98` carries `Server/BonusActivitySchedule.json` with
  windows for bonus activities 50001 to 50003, read only behind `[game.activity]
  bonus_activity_windows`; 50004 to 50006 have no row, as the 7.2 `BonusActivityExcelConfigData`
  lacks them. Still missing: every official sign-in and op activity window, past schedules and
  the login reward entries.

### Gacha banners and pools

- **Plans:** `017_RESOURCES_TABLES.md`, `018_RESOURCE_PACK.md`, `024_SDK_ENDPOINTS.md`,
  `036_MULTI_SERVICES.md`, `063_FEATURE_GACHA.md` (`Server/GachaScheduleConfig`,
  `Server/GachaPool`, `Server/GachaProbRuleConfig`, `Server/GachaRuleConfig`,
  `Server/GachaWishConfig`, `Server/GachaTokenDrop`).
- **Missing:** official `GachaPoolData`, `GachaRuleData`, `GachaProbData`, `GachaNewbieData`,
  `GachaTokenDropData`, `GachaWish` and the database `t_gacha_schedule_config` and
  `t_gacha_newbie_url_config`: banners, their windows, record and probability urls, pools, pity
  rules, starglitter and stardust drops. All four overlays are blocked, so `GetGachaInfoReq`
  answers `GACHA_INAVAILABLE` (1401) as official does with no active schedule, and the wish
  details page reads "Wish details are unavailable on this server." The Capturing Radiance `chanceByStreak` values are fan-made.
- **Why server-side:** server excel and ops database; the client is shown only the banner and
  the published rates page.
- **Packets:**
  - `GetGachaInfoRsp` (down, 1508), opening the wish screen: each `GachaInfo` gives
    `schedule_id`, `gacha_type`, `begin_time`, `end_time`, `cost_item_id`, `cost_item_num`,
    `ten_cost_item_id`, `ten_cost_item_num`, `gacha_prefab_path`, `gacha_preview_prefab_path`,
    `title_textmap`, `display_up4_item_list`, `display_up5_item_list`, `gacha_up_info_list`,
    `gacha_times_limit`, `gacha_sort_id` and the urls.
  - `DoGachaRsp` (down, 6373), wishing: `gacha_item_list` with `transfer_items` and
    `token_item_list`, `is_flash_card`, `wish_progress`, `wish_max_progress`, `ten_cost_item_num`.
  - `GachaWishRsp` (down, 25996), setting Epitomized Path.
- **Derivation:** one `GachaInfo` per banner is a full `GachaBanner` row. The pool is every item
  id ever pulled on that banner together with the up lists; pity and rate rules come from the
  pull index at which each five-star and four-star arrives; token drops come from
  `token_item_list` by rarity and repeat. The banner row takes one packet set per banner window;
  the pool and rules take thousands of pulls. Guarantee rule ids (official `gacha_rule_id`) are
  not on the wire, yet they decide which pity counters carry over: give one rule the same id on
  every banner row that shares its counter (both character event rows, every rerun of a banner
  type), and different rules different ids. The official 3.4 model adds what this needs per
  table: a `GachaProbRuleConfig` row per item type, its `baseProb` from how often each item type
  lands outside any pity (the parent's soft pity follows from the client constants), and its
  `startGuaranteeCount` and `incGuaranteeProb` from the pull index since the last drop of that
  item type at which a long-missing type (a five-star weapon on the standard wish) starts winning
  more often; `GachaRuleConfig` rows from pulls that land the same item or rarity at a fixed
  count whatever the draws (the beginner's Noelle on the 10th pull, as a `SPECIFIED_COUNT` rule);
  `GachaWishConfig` from `wish_max_progress` in `GetGachaInfoRsp` per gacha type; the newbie
  costs from `ten_cost_item_num` on a fresh account and after its first ten-pull; each pool
  row's `flashCardProb` from the share of its pulls with `is_flash_card` set.
- **Recoverable:** full for banner rows and token drops; pools and probability rules partial,
  checked against the published rates.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-22-2026] (20:58:12) Curated from Grasscutter (`Banners.tsj`, `GachaBanner.java` and
  `GachaSystem.java` at `f373827a83d3e688fd3c6afb1e1c3759ca1d61c9`), not official: the pack
  repository's 7.2.0 overlay seeds `GachaBanner` rows `16` (Beginners' Wish, permanent schedule
  `803`), `22` (Wanderlust Invocation, permanent schedule `893`) and `19` (the 1.0 Venti banner, an
  operator calendar entry), their `GachaPool` rows, two `GachaProbRule` rows from its `weights5` and
  `weights4`, and `GachaTokenDrop` rows from its starglitter and stardust amounts (063,
  `feat/feature-gacha-permanent-banners`). A packet set of `GetGachaInfoRsp` and `DoGachaRsp` on the
  official server still replaces them.
- [11-22-2026] (22:29:26) Written by a script, not official: 188 event banner rows, one per
  prefab, with their pools (Grasscutter `Banners.tsj` rows `A018` to `A108`; AstaPS
  `data/GachaEpitomizedPrefabMap.json` and `data/GachaEpitomizedCompanions.json` at
  `a49f51aa6f2787ffbc25cee46801b70dee860d23` for `A121` to `A303`) and weapon rule `3` from
  Grasscutter's weapon weights (063, pack repository `feat/pack-more-banners`). Still missing: the
  four-star up lists of most banners after 3.2, every rerun after 3.2 but the one AstaPS names, and
  any prefab for Vesna, Vodyanitsa and Mitya; one `GetGachaInfoRsp` per official banner window
  gives each.
- [11-22-2026] (22:30:13) Avatars in `GachaPool` rows and `GachaBanner` up and display lists
  are their `MATERIAL_AVATAR` card ids (`1036` for Chongyun), as official 3.4 `doGacha` adds the
  pool item and sends it in `gacha_item`; a packet set's `gacha_item.item_id` is the pool row's id
  as it stands (063, `fix/feature-gacha-avatar-item-ids`).
- [11-22-2026] (22:47:23) Format 2.7 reshapes the overlay to the official 3.4 config model,
  Inferred where official held the rows in its database: `GachaProbRuleConfig` from the published
  base rates (five-star 0.6%, four-star 5.1%, weapon wish 0.7% and 6.0%, each split evenly
  between avatars and weapons, no item type balancing), `GachaRuleConfig` rule `1` the beginner's
  Noelle on the 10th pull, no `GachaWishConfig` row and no `flashCardProb` (063,
  `feat/feature-gacha-hk4e-parity`).
- [11-23-2026] (15:26:06) Authored, not recovered: one `GachaWishConfig` row,
  `GACHA_TYPE_ACTIVITY_WEAPON` with `wishMaxProgress` 2 (the 3.4 Fate Points, Grasscutter's
  `GachaBanner.java` default), so weapon banners offer an Epitomized Path. One `GetGachaInfoRsp`
  carrying a weapon banner gives 7.2's own `wish_max_progress` and replaces it (063,
  `feat/feature-gacha-all-banners`).
- [11-23-2026] (15:29:04) Inferred from the 7.2 client's banner art, not recovered: rows `302`,
  `304` to `306` (and `308` before them) for prefabs no source names. Their windows, the four-star
  up lists of `304` and `305` and the order of each phase's two character banners come from one
  `GetGachaInfoRsp` per official window (063, `feat/feature-gacha-all-banners`).
- [11-23-2026] (15:29:44) `title_textmap` needs no packet set: every banner title is a key of the
  7.2 client's `ManualTextMapConfigData`, and each row's key is checked against it (063).
- [11-23-2026] (15:30:14) Prefabs are client data too: Vesna's is `A307` and Vodyanitsa's `A308`.
  Mitya's and the six five-star weapons' are still to be found in the 7.2 client (063).
- [11-24-2026] (02:27:24) `displayUp4ItemList` is a panel list, not the up list: official 3.4 sends the
  row's `display_up4_item_vec` as is, and the 7.2 client writes one name per four-star slot of the
  panel and adds "etc." only to the list's last entry. Weapon panels have one slot, so a weapon
  row lists the one weapon its panel names (the inferred `306` lists all five, so 1306 shows the
  first without "etc."). One `GetGachaInfoRsp` per weapon window gives the official list (063).
- [11-24-2026] (11:22:07) The chronicled wish (`GACHA_TYPE_ACTIVITY_CITY`, 500) loads as a banner
  type but the pack has no row, pool, prob rule, guarantee rule or `GachaWishConfig` row for it,
  and 3.4 had no such banner, so every one is server data. `GetGachaInfoRsp` (1508) on a
  chronicled window gives its row (with `wish_max_progress` for the Chronicled Path),
  `DoGachaRsp` (6373) pulls on it give its pool and pity as above, and `GachaWishRsp` (25996)
  shows whether its path takes a character and a weapon alike (063).
- [11-30-2026] The pack holds banners 316 to 318 in `GachaScheduleConfig` (two character event
  banners and the weapon banner, 318 displaying four-star 15427) and their pools in `GachaPool`.
  A banner window is not a pack resource, so an operator calendar entry opens each. The pity, wish
  and radiance values and the other banners' official rows are still missing.
- [12-04-2026] Their prefabs, `GachaShowPanel_A316` to `A318`, are not in the 7.2 client, so the
  game leaves rows 316 to 318 out at load and their calendar entries stay closed (063, FEA-15).
  The rows stay in the pack for a client that ships the prefabs.
- [11-30-2026] Chronicled wish fallback for the next pack (FEA-31), from the Fandom wiki's
  "Chronicled Wish" page, not official: the character event rates (0.6% five-star, 5.1%
  four-star, the five-star at 90 and a four-star every 10, so the character event's
  `GachaProbRuleConfig` row serves) and a Chronicled Path of one Fate Point, a `GachaWishConfig`
  row `{"gachaType": "GACHA_TYPE_ACTIVITY_CITY", "wishMaxProgress": 1, "wishParentType":
  "GACHA_ITEM_PARENT_S5"}`. No banner row can follow it yet: the 7.2 client's chronicled panel
  prefab is not identified, and the pool needs the banner's item list.

### Battle pass seasons

- **Plans:** `018_RESOURCE_PACK.md`, `036_MULTI_SERVICES.md`, `064_FEATURE_SHOP.md`
  (`open-shen-multi` calendar, `CalendarKind::BattlePassSeason`).
- **Missing:** official `t_battle_pass_schedule_config`: season windows (the 7.2 rows carry
  placeholder 1998 dates), and the refresh of missions whose row has no `refreshType` (daily,
  agent). No battle pass runs until an operator adds a calendar entry.
- **Why server-side:** ops database.
- **Packets:** `BattlePassAllDataNotify` (down, 8477) at login: `cur_schedule.schedule_id`,
  `begin_time`, `end_time`, `cur_cycle`, and `mission_list`; `BattlePassCurScheduleUpdateNotify`
  (down, 23165) at a season change; `BattlePassMissionUpdateNotify` (down, 9580) across resets.
- **Derivation:** one login per season gives its window; which missions reset at the daily,
  weekly or season boundary gives their refresh type. A few days around each reset.
- **Recoverable:** full for seasons live in the packets.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [12-23-2026] 103: seasons no longer wait for an operator. The pack dates 7200, and 7100 and 7300
  by the usual six weeks; later rows follow by rule. Still missing: the real dates of 7300 and of
  every later season.

### Mail by reason

- **Plans:** `065_FEATURE_MAIL.md` (`open-shen-feature-mail`, `[game.mail]`).
- **Missing:** which mails official sends on first login, and which `MailExcelConfigData` id each
  caller of `grantRewardsOrSendMail` uses when the bag overflows. Both are empty config today, so
  a new player gets no mail and overflow sends a plain text "Bag full".
- **Why server-side:** server code and config choose the template; the client holds only the
  template rows.
- **Packets:** `MailChangeNotify` (down, 1675) and `GetAllMailRsp` (down, 204), on a fresh
  account's first login and after a reward with a full bag; each `MailData` gives `config_id`,
  `item_list`, `send_time`, `expire_time` and `argument_list`.
- **Derivation:** the `config_id` and items of each first-login mail form the first-login list;
  the `config_id` of an overflow mail, keyed by the action that overflowed (quest, chest,
  activity), forms the reason map. One fresh account; one full-bag packet set per reward source.
- **Recoverable:** full for the reasons carried.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- [11-30-2026] Overflow half settled from official 3.4: only two callers of
  `grantRewardsOrSendMail` exist. The Spiral Abyss first pass and commemorative rewards mail as
  `CONST_VALUE_TOWER_OVERFLOW_FIRST_PASS` (3, in the 7.2.0 pack), and the battle pass Chorus
  delivery as the schedule's server column `overLimitMailId`, which 3.4's battle pass schedule
  table sets to 6 on every row. Next pack: seed `overLimitMailId` into
  `BattlePassScheduleExcelConfigData` (6 on the 3.4 ids and, as the equal fallback, on the 7.2-only
  ones). No other 3.4 overflow is mailed, so the reason map stays empty and overflows in the packets
  is no longer needed. Still open: the first-login mails (`firstLogin`).
- `[11-30-2026]` `feat/account-items-mail`: the mails by reason (FEA-77) need nothing more from
  the server: the birthday mail reads the client's own birthday mail table, and official 3.4's
  other mail senders are built or have nothing to send here (065 System mails).
- [11-30-2026] `overLimitMailId` 6 is on every pack battle pass schedule, the 7.2-only ones by the
  equal fallback.
- [12-14-2026] 7.3 adds battle pass schedule 7300, which also lacks `overLimitMailId`
  (plan 099, `fix/resources-7-3-pack-keys`).

### GCG skill configs

- **Plans:** `074_FEATURE_GCG.md`, `076_GCG_ENGINE.md` (`open-shen-gcg-engine`).
- **Missing:** the server-only config behind each of the 3,168 `skillJson` names: triggers,
  conditions (about 60 kinds) and effects (about 43 kinds). Authored data is the only source, so
  no duel can run with an unwritten card.
- **Why server-side:** official's card game server loads them; the 7.2 client carries only the
  card tables and `BinOutput/GCG/Gcg_DeclaredValueSet` numbers.
- **Packets:** `GCGMessagePackNotify` (down, 24089), playing duels: each `GCGMessagePack` lists
  the messages (damage, element, status added, dice change, card moves) one operation caused;
  `GCGOperationReq` (up, 21496) for the operation itself.
- **Derivation:** for each card or skill, the messages after its operation, against the board
  state before it, give its effects; statuses that fire later give its triggers and conditions.
  Several duels per card, covering its conditional branches.
- **Recoverable:** partial: effects and common triggers; rare branches stay a guess.
- **Recorded:** `[11-19-2026]` plan 079 sweep.
- `[11-24-2026]` 076 wave 15: the configs also hold the random card pools, such as the Melusine
  Supports' curated Food, Artifact, Weapon and Event picks; each created card in
  `GCGMessagePackNotify` over many plays of one card names its pool.
- `[11-30-2026]` 076, `feat/gcg-engine-gaps` (GCG-81): 82 of the 637 deck-buildable cards (35
  characters, 36 talents, 10 supports, 1 event) still name 215 unwritten skills; official 3.4 to
  4.0 configs exist for only one of them (`Char_Skill_15032_Talent_1`), so the packets above or
  the text maps remain the source for the rest.
- `[11-30-2026]` 076, `feat/gcg-engine-reactions-pve` (GCG-65): rule 3's reaction skills 121 to
  137 and the skills of the cards they create (1311, 1331, 1391, 1442, 1501, 1511, 1512) run as
  built-ins read from the 7.2 rule text; their official configs would settle the agent picks
  listed under 076 "Rule 3 reactions (7.2)" (which numbers Elemental Mastery scales, when
  Frostbite leaves, how Catalyzing Field and Dendro Core spend their stacks). The packets above
  apply, from Automatic Artistry duels.
- [11-30-2026] GCG-81: the pack's `Server/Gcg/Skill/` carries the scripts of slices 1 and 2
  (`feat/gcg-engine-card-authoring` and `-2`) but `Char_Skill_22081_Talent_1` and
  `Char_Skill_24063`, whose `Heal` target and `CharacterEnergy` condition only slice 2's engine
  reads; a pack that goes live with slice 2 needs them.
- `[11-30-2026]` 076, `feat/gcg-engine-card-authoring` (GCG-81): slice 1 is authored from the 7.2
  card text (Cryo Hypostasis, Abyss Herald: Wicked Torrents, Hydro Hypostasis, Fatui Electro Cicin
  Mage, Dvalin, Golden Wolflord and five of their talents; 51 scripts); 71 of the 637
  deck-buildable cards still name unwritten skills. Two readings a packet set of each would settle:
  `Char_Skill_22037` ("Broken Ward") carries no text and is written empty, and which of Hydro
  Hypostasis' two "Hydro Crystal Core" passives (`Char_Skill_22084`, `Char_Skill_22086`) attaches
  the core and which reattaches it is a guess.
- `[11-30-2026]` 076, `feat/gcg-engine-card-authoring-2` (GCG-81): slice 2 is authored from the
  7.2 card text (12 characters, 12 of their talents and Treacherous Torrent; 96 scripts); 46 of
  the 637 deck-buildable cards still name unwritten skills. Readings a packet set of each would
  settle: which of a kit's two same-named passives holds the rule (Rockbreaker Ax, Consecrated
  Fanged Beast, Millennial Pearl Seahorse), how the Energy Block cooldown counts Consecrated
  Fanged Beast's extra play, and which shields and damage reductions Rockbreaker Ax and
  Windcutter count.
- `[11-30-2026]` 076, `feat/gcg-engine-card-authoring-3` (GCG-81): slice 3 is authored from the
  7.2 card text (nine Elemental Transfigurations and their blessings, five characters, seven
  talents; 106 scripts); 25 of the 637 deck-buildable cards still name unwritten skills. Readings a
  packet set of each would settle: how far Overloaded: Thunderstrike's Piercing grows, which
  character an "independent" Proliferated Organism or Half-Tulpa takes, and whether the blessings
  and Flamelord's Blessing read a card's current or printed cost.
- [11-30-2026] GCG-81: the pack's `Server/Gcg/Skill/` now carries every script of slices 1 to 3,
  `Char_Skill_22081_Talent_1` and `Char_Skill_24063` included, with their review fixes.
- `[11-30-2026]` 076, `feat/gcg-engine-card-authoring-4` (GCG-81): slice 4 is authored from the
  7.2 card text (eight characters, eight talents and Overload Blessing; 63 scripts); 8 of the 637
  deck-buildable cards still name unwritten skills. Readings a packet set of each would settle:
  whether Blood-Bonded Shadow counts a skill's damage before or after shields, the Lord of Eroded
  Primal Fire's base damage (its text or its declared values), whether Pursuing Fire fires
  again after three more opposing switches, and which side a Seed of Skandha's Piercing and the
  reactions it sets off count for.
- [12-01-2026] GCG-81: the pack's `Server/Gcg/Skill/` now carries every script of slices 1 to 4;
  the 8 cards no slice covers still name unwritten skills.
- `[12-01-2026]` 076, `feat/gcg-engine-card-authoring-5` (GCG-81): slice 5 is authored from the
  7.2 card text (Skirk, Columbina, All-Devouring Narwhal, Azhdaha, their four talents,
  Lunar-Crystallize and Moondrift Harmony; 47 scripts); every deck-buildable card now names only
  written skills. Readings a packet set of each would settle: whether Deep Devourer's Domain reads a
  card's current or original cost, what Dark Shadow does with nothing devoured, whether Moondew
  Cascade's part answers a Lunar reaction or Columbina's Normal Attack, where Lunar Domain's +2
  lands, whether a talent's choose row still takes a character whose card changed (Azhdaha's
  forms, Skirk's Seven-Phase Flash), and whether Aura of Majesty crystallizing the element Azhdaha
  already holds counts as an absorption (built: it does, so it attaches no Elemental
  Crystallization).
- [12-01-2026] GCG-81: the pack's `Server/Gcg/Skill/` now carries every script of slices 1 to 5;
  every deck-buildable card's skills are in it.
- `[12-01-2026]` 076 "Automatic Artistry (7.2)", `feat/gcg-engine-automatic-artistry` (GCG-65):
  the `GCG_TAG_ABC` characters' Bursts and passives, the mode's `_Global_ABC_*` skills and its
  event, equipment and support cards name no script in the pack; only `Effect_ABC_Damage*` runs
  (the user's ATK, built in). The packets above apply, from Automatic Artistry duels.
- `[12-06-2026]` 076, `fix/feature-vintage-hunt-start` (GCG-81): after Reptilian Rage with two
  Energy Blocks the 7.2 client shows the Horned Crocodile 1 HP under the server's 13/13. Each
  block's Max HP raise goes out as the MAX_HP token change, then the HP one; no source holds
  official's order or message split for it. One `GCGMessagePackNotify` of Reptilian Rage
  (`Char_Skill_22073`) played with two blocks and a hurt character would settle it.

### GCG AI trees and timing

- **Plans:** `037_MULTI_MATCH_MP.md`, `076_GCG_ENGINE.md` (`Server/Gcg/Ai/*.xml`,
  `Server/Gcg/DeckAi.json`, `Server/Gcg/CardAi.json`, `Server/Gcg/RuleAi.json`; 076 "Official
  trees and AI rows").
- **Missing:** the pack carries official 3.4's tree files, each deck's
  `behavior_tree_file_name` and `protected_priority_list`, each card's `block_ai_card_id`,
  `pay_card_ai_min_dice_num`, `pay_card_ai_max_dice_num`, `revise_priority` and target exclude
  tags, and the rules' five `ai_*_think_time` lists, all read since GCG-67. Still missing:
  - the same rows for decks, cards and rules added after 3.4: the later NPC decks play the
    built-in `default` tree with no protected priorities, later cards have no AI row, and a
    rule without a `RuleAi` row waits `gcg.ai_think_ms`;
  - the skill AI columns of 3.4's `GCGSkillData` (`block_ai_card_id`, `block_ai_card_list`,
    `block_ai_card_sum_num`, `block_ai_summon_num`, `is_not_add_ai_direct_use_skill_num`):
    official `checkAICanUseSkill` holds a skill back while those cards or that many summons are
    out, and `getAIDirectUseSkillTotalNum` leaves the flagged skills out of the trees' per-round
    skill limit. Without them the AI re-casts statuses and summons it would hold, and every skill
    counts toward the limit;
  - each rule's `monster_think_time_ms`, the flat delay of a PvE intention seat, as
    `RuleAi.json`'s optional `monsterThinkMs`; without it a monster seat thinks by the AI ranges.
- **Why server-side:** server config for the AI opponent; no 7.2 client table holds a tree, a
  protected priority or a think time.
- **Packets:** `GCGMessagePackNotify` (down, 24089) against each post-3.4 NPC opponent, with the
  packet clock between the AI's turn starting and its operation. Its opening and fallen-character
  choices, kept hand cards and dice, and which card it plays or skips with which dice, give the
  deck's tree among the seven official files, its protected priorities and the card AI fields.
- **Derivation:** the AI's chosen operation per board state, over many turns, picks the official
  tree file it matches; the delay per operation kind gives the think times. Several duels per
  opponent deck.
- **Recoverable:** partial: the tree choice and protected priorities by matching the official
  files' behaviour; think times only as measured delays, which include network time.
- **Recorded:** `[11-19-2026]` plan 079 sweep; `[11-23-2026]` 076 stage 4 (deck and card AI
  fields).
- `[11-24-2026]` 037, `feat/m8-recovery-r4`: the think times are not in the 7.2 client. Its
  rule class holds two lists and seventeen scalars, each matched by value to a 3.4 or client
  column, and none is a think time, so `Recoverable` for them is partial (measured delays only).
- [11-29-2026] Sweep: the live pack carries official 3.4's trees as `Server/Gcg/Ai/<name>.xml`
  (`ai_easy_1` to `_3`, `ai_easy_noob`, `ai_hard`, `ai_hard_nocard`, `default_ai`),
  `Server/Gcg/DeckAi.json` (`deckId`, `behaviorTree`, `protectPriority`; 284 decks, 14206 absent
  from the 7.2 excel), `Server/Gcg/CardAi.json` (145 card rows) and `Server/Gcg/RuleAi.json` (the
  reroll, onstage, swap, first and later action think time ranges of rules 1 and 2). The engine
  reads `Server/Gcg/Ai/<name>.json` and `Server/Gcg/AiDecks.json`, so none of them is loaded.
  Still missing: rows for decks newer than 3.4.
- `[11-29-2026]` 076, `feat/gcg-engine-official-ai` (GCG-67): the official 3.4 trees, deck,
  card and rule AI rows in the live pack are read; the entry now covers post-3.4 rows, the skill
  AI columns and the monster think time. Same packets: a skill the AI never uses while one of its
  own cards or that many summons are out, over many duels, marks its block; the delay between a
  PvE monster's turn opening and its operation, in a PvE duel, gives the monster think time.
- `[11-30-2026]` 076, `feat/gcg-engine-gaps` (GCG-67): the skill AI columns and the monster
  think time are official 3.4 table data, not packet sets: 3.4's skill table holds 34 rows with a
  block (4.0 adds 17 more), and both 3.4 rules hold an adventure mode action delay of 3 s (official
  multiplies it by 1000 into `monster_think_time_ms`). The engine reads the skill columns from the
  new optional `Server/Gcg/SkillAi.json`, built on the assumed rows; the pack needs that file and
  `RuleAi.json`'s `monsterThinkMs` 3000 for rules 1 and 2. Still missing: every row for decks,
  cards, skills and rules newer than 4.0; such a deck plays the `default` tree (equal fallback).
- [11-30-2026] GCG-67: the pack carries `Server/Gcg/SkillAi.json` (the 3.4 and 4.0 rows) and
  `RuleAi.json`'s `monsterThinkMs` 3000 on rules 1 and 2. Still missing: every row newer than 4.0.

### Traveler Pyro, Hydro and Cryo ability groups

- **Plans:** `056_PLAYER_AVATAR.md`, `044_WORLD_ABILITY_RUNTIME.md` (`open-shen-player-core`
  `props.rs` `depot_abilities`, the resources `AbilityGroupTable`).
- **Missing:** `Avatar_Player_AbilityGroup_{Boy,Girl}_{Fire,Water,Ice}`, the
  `skillDepotAbilityGroup` of depots 502, 503, 505, 702, 703 and 705, with their
  `targetAbilities`. Those depots grant no `SkillDepot` abilities today, so the client is never
  sent the abilities the groups list.
- **Why server-side:** the 7.2 client's
  `BinOutput/AbilityGroup/AbilityGroup_Other_PlayerElementAbility` holds the same 10 groups it has
  since 6.7 (Common, Wind, Rock, Electric and Grass per gender),
  and the client receives an avatar's ability list from the server, so only the official server
  holds these three per gender.
- **Packets:** with a traveler of the element on the team, `SceneTeamUpdateNotify` (down, 1144),
  sent on scene entry and team change: `scene_team_avatar_list[].ability_control_block`
  (`ability_embryo_list` of `ability_id`, `ability_name_hash`, `ability_override_name_hash`) for
  the traveler's entry; `PlayerEnterSceneInfoNotify` (down, 21761):
  `avatar_enter_info[].avatar_ability_info.applied_abilities` (instanced id and name hash), as a
  cross-check; `AbilityChangeNotify` (down, 3232): `entity_id` and `ability_control_block`, sent
  for the traveler after switching to the element at a Statue of The Seven
  (`AvatarChangeElementTypeReq`, up, 9279).
- **Derivation:** take the traveler's embryo list from the packet set and the list this server
  builds for the same avatar, constellations, weapon and depot (where the group adds nothing);
  the embryos only the packet set has, in packet order at the `SkillDepot` position, are the
  group's `targetAbilities`. Resolve each `ability_name_hash` by hashing every ability name in the
  7.2 client's `BinOutput/Ability` configs (056 lists the traveler ones present); each
  `ability_override_name_hash` should be `"Default"`'s, as official passes override 0 for depot
  groups. `abilityGroupTargetType` follows the four other element groups. One packet set per
  element and gender: six.
- **Recoverable:** full when every hash resolves to a client ability name; partial otherwise (a
  hash can still be granted, `GrantedAbilities` is hash-only, but the server has no config for it).
- **Recorded:** `[11-20-2026]` plan 056, `fix/player-core-answer-batch`.
- `[11-30-2026]` Cryo found: the next pack's server group file
  (`BinOutput/AbilityGroup/AbilityGroup_Other_Server.json`) defines
  `Avatar_Player_AbilityGroup_{Boy,Girl}_Ice`, 15 abilities each, every hash resolved. Pyro and
  Hydro are still defined nowhere; depots 502, 503, 702 and 703 grant no group abilities until
  they are (neutral fallback, CMB-99 and ACC-150 built on it). A switch into those depots
  also changes the depot's talents and proud skills, so the abilities it adds must be split from
  theirs (`Player_Fire_PermanentSkill_2`, `Avatar_Player_Fire_Constellation_*`) before the
  remainder is taken as the group.

### Trial avatar loadouts

- **Plans:** `056_PLAYER_AVATAR.md` (`crates/open-shen-player-core/src/avatar/trial.rs`),
  `059_QUEST_HANDLERS.md` (`crates/open-shen-player-quest/src/exec/trial.rs`).
- **Missing:** the server columns of `TrialAvatarExcelConfigData`: `trialWeaponParamList`
  (weapon id, level, promote level), `trialReliquaryList`, `trialTalentList`,
  `trialInherentProudSkillList`, `trialCoreProudSkillLevel`, `trialAvatarSkillLevel` and the
  `isTrial*UseTemplate` flags; and `QuestExcelConfigData.trialAvatarList`, the sub quests that
  keep a trial avatar across a relog. Today the weapon is the avatar row's `initialWeapon` at
  the trial level, the skill levels, talents and artifacts come from the template of the trial
  level, and a trial avatar survives a relog while its granting main quest runs.
- **Why server-side:** the 7.2 client's `TrialAvatarExcelConfigData` carries only
  `trialAvatarId`, `trialAvatarParamList`, `isDynamicLevel`, `trialSkillDepotId`,
  `specifiedCostumeId` and four unnamed fields, and its quest data has no `trialAvatarList`; the
  client gets the loadout in the avatar's `AvatarInfo`.
- **Packets:** `AvatarAddNotify` (down, 3231), sent when a quest's `GRANT_TRIAL_AVATAR` runs (306
  to 308 and 394 in the Prologue): `avatar.trial_avatar_info.trial_avatar_id`,
  `trial_equip_list[]` (`item_id`, `equip.weapon.level`, `promote_level`, `affix_map`;
  `equip.reliquary.level`, `main_prop_id`, `append_prop_id_list`), `skill_level_map`,
  `talent_id_list`, `inherent_proud_skill_list`, `core_proud_skill_level`, and the level and
  promote level in `prop_map` (4001, 1002); `AvatarDataNotify` (down, 20143) at login, whose
  `avatar_list` still holds the trial avatar or not, and `temp_avatar_guid_list`.
- **Derivation:** one packet set per trial id, at world level 0 (where the dynamic level equals
  the row's): the weapon id and levels give `trialWeaponParamList`, the artifacts match
  `TrialReliquaryExcelConfigData` rows by item, level and props (a full match means the template
  flag, else the row's own list), the talents and proud skills index into the depot's lists.
  For `trialAvatarList`, relog during each sub quest between the grant and the removal and note
  whether `AvatarDataNotify` lists the trial avatar.
- **Recoverable:** full for the loadout; partial for `trialAvatarList` (only the sub quests a
  packet set relogs in).
- **Recorded:** `[11-20-2026]` plans 056 and 059, `feat/player-core-trial-avatars`.
- `[11-20-2026]` 059: the keep rule's stand-in is now the granting sub quest still finished in
  a running main, or still unfinished when its begin exec granted it (20101's 2010102, the one
  begin exec grant in the 7.2 data) (`TrialAvatarBin.grant_quest`), checked with notifies after
  every quest op drain (official `afterQuestOpProcessed` calls `checkAndClearInvalidTrialAvatar`)
  and silently at login (official `checkAndClearInvalidInformalAvatarOnLogin`), not only at
  login. For
  `trialAvatarList`, also note when `AvatarDelNotify` (down, unmapped) arrives without a
  `REMOVE_TRIAL_AVATAR` step: the step that ended is the last one in the list.
- [11-30-2026] Official 3.4 data holds the loadout columns for 189 trial ids, every one in the
  7.2.0 pack with the same avatar: weapon `id;level`, the reliquary list, talents, inherent proud
  skills and skill level, each column either a list or the template marker, and no core proud
  skill level. The server now reads them as the trial row's `trialWeaponParamList` (`[id,
  level]`), `trialReliquaryList`, `trialTalentList`, `trialInherentProudSkillList`,
  `trialAvatarSkillLevel` and `isTrialReliquaryListUseTemplate`,
  `isTrialTalentListUseTemplate`, `isTrialInherentProudSkillListUseTemplate`,
  `isTrialAvatarSkillLevelUseTemplate` (a template marker sets the flag and leaves the list
  empty). Next pack: seed those columns into `TrialAvatarExcelConfigData` for the 189 ids, and
  add 3.4's 73 `TrialReliquaryExcelConfigData` rows the pack lacks (1441 to 10005), which the
  seeded lists name; a missing one fails the grant. The 7.2-only trial ids still need the
  packet sets above.
- [11-30-2026] ACC-172: the pack's trial rows carry official 3.4's loadout columns, and its
  `TrialReliquaryExcelConfigData` holds the 3.4 rows 1441 to 10005 they name. Trial ids newer than
  3.4 take the template and still need the packet sets above.
- [12-14-2026] 7.3 adds 28 trial avatars whose rows lack the loadout (skill levels, inherent
  skills, relics, weapon params): 236 to 244, 1147, 1149, 6227, 6228, 10093 to 10101 and 10565 to
  10570 (plan 099, `fix/resources-7-3-pack-keys`).

### Trial avatar combat force

- **Plans:** `056_PLAYER_AVATAR.md` (`crates/open-shen-player-core/src/avatar/force.rs`,
  `trial.rs`).
- **Missing:** how the 7.2 server weighs a trial avatar against a fielded formal avatar of the
  same id. 3.4 compares `calcAvatarCombatForce` times `calcCombatForceComparisonFactor` of both,
  with `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM`'s nine ratios; the 7.2 pack adds
  `CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM_V2` (`1,18,20,15000,12000,20000,10000,25000,45,2`, ten
  values, order unknown) and sets `CONST_VALUE_QUEST_TRIAL_AVATAR_COMBAT_FORCE_CONVERT_RATIO`
  to 0.9, which 3.4 defines but never reads. Today the 3.4 formula runs on the 7.2 nine-value
  row and the ratio and V2 are unused.
- **Why server-side:** the comparison runs only on the server; the 7.2 client has the two
  constants' enum names (4718 and 150) and no code that reads them, and no reference server
  implements either.
- **Packets:** `AvatarDataNotify` (down, 20143) at login, for the formal avatar's `prop_map`,
  `fight_prop_map`, `skill_level_map`, `talent_id_list` and
  `proud_skill_extra_level_map`; `AvatarAddNotify` (down, 3231) or its absence, and
  `AvatarTeamUpdateNotify` (down, unmapped) `temp_avatar_guid_list`, when a quest's
  `GRANT_TRIAL_AVATAR` runs with that formal avatar in the party (306 to 308: Amber, Kaeya,
  Lisa).
- **Derivation:** repeat the grant with the owned character at different levels, skill levels,
  constellations and artifacts; each packet set gives one side of the threshold where the trial
  avatar stops being granted. Fit the V2 weights and the 0.9 ratio (likely a multiplier on one
  side) to the thresholds; several packet sets per character.
- **Recoverable:** partial (thresholds bound the formula, the exact form stays a fit).
- **Recorded:** `[11-20-2026]` plan 056, `feat/player-core-trial-avatars`.
- [12-02-2026] Partly settled: 7.2 fields a granted trial avatar and benches the owned copy, a
  stronger owned copy included. Still missing: a grant while the owned copy is fielded and outweighs
  the trial under the 3.4 formula, the only case the comparison decides
  (`docs/server-data-new-cases`).

### Scene nav data

- **Plans:** `032_GAME_SEAM.md` (`open-shen-game` `seam/pathfinding.rs`).
- **Missing:** the per-scene static nav meshes official's pathfinding service loads (its
  `NavMesh/scenepolygon` `.navmesh` files, plus activity variants) and the voxel (SVO) world and
  block data its tothemoon service loads. Without them, `QueryPathReq` and
  `ToTheMoonQueryPathReq` are answered with a straight line from the source to the first
  destination, and both scene entry requests answer `SUCC` without loading anything.
- **Why server-side:** official loads them only in its two path services, and the client asks
  the server for these paths. Whether the 7.2 client's assets carry the same meshes is unchecked.
- **Packets:** `QueryPathReq` (up, 2302) and `QueryPathRsp` (down, 2377), sent while monsters
  chase and path around obstacles; quest navigation (V) is expected to send it, unconfirmed until
  the `seam/INDEX.md` V check shows `QueryPathReq` on 2302. `ToTheMoonQueryPathReq` (up, unmapped
  in 7.2; AstaPS's 7.2 opcode table names 6111, unconfirmed against the maintainer-supplied 7.2
  version dump) and `ToTheMoonQueryPathRsp` (down, 6156), sent by flying or swimming monsters;
  `ObstacleModifyNotify` (up, 2330) and `ToTheMoonObstaclesModifyNotify` (up, 6108) for the
  dynamic obstacles each query ran against.
- **Derivation:** pair each request and reply by `query_id`; `scene_id`, `source_pos` and
  `destination_pos` with the reply's `corners` and `query_status` give one sampled path over the
  mesh, and `ToTheMoonQueryPathRsp.index_list` the voxel cells it crossed. Many packet sets per
  scene only sample walkable corners; they do not rebuild the mesh.
- **Recoverable:** unknown; settled by checking the 7.2 client assets for the scene nav meshes.
  If they are absent, guess only (a mesh fitted to the carried corners).
- **Recorded:** `[11-20-2026]` plan 032, `feat/game-pathfinding-enter-scene`.
- [11-20-2026] 009 batch 3: `ToTheMoonQueryPathReq` is 6111 on 7.2; its `FIRST_CAN_GO` (2)
  candidates arrive in `destination_pos_list`, so watch that list beside `destination_pos`.

### Gate per-command frequency limits

- **Plans:** `026_GATE_SESSION.md` (`open-shen-gate`, `session/inbound.rs`).
- **Missing:** official's `CmdFrequencyConfig` rows: per client command, a `frequency_limit` that
  only logs, a `discard_packet_freq_limit` that drops the packet and a `disconnect_freq_limit`
  that closes the session, each in packets a second, judged per `check_interval` window. The gate
  judges rows from `[gate.limits.cmd_frequency]`, empty by default, so no single command is
  dropped or closed on until an operator adds one.
- **Why server-side:** official loads the table from its server database
  (`DbCmdFrequencyConfigMgr` in hk4e-sources); the client never sees it.
- **Packets:** none carries the limits. The only signal is the server's reaction to a client that
  sends one command faster and faster: the session closing (`ServerDisconnectClientNotify`, down,
  or the KCP close) or its requests going unanswered.
- **Derivation:** per command, the lowest rate at which requests start going unanswered gives the
  discard limit and the lowest rate that closes the session gives the disconnect limit; the log
  limit leaves no trace. Takes a client that can replay one request at a chosen rate.
- **Recoverable:** guess only, and against a live official server, which this project does not
  probe.
- **Recorded:** `[11-20-2026]` `fix/gate-openstate-burst`.
- `[11-30-2026]` `feat/account-items-mail`: the check is built and reads the rows from the
  gate config; neither official 3.4 data nor the 7.2 client data holds them, so the default stays
  empty.
- [12-02-2026] Unobtainable: no packet carries them; PLT-77 stays `blocked:` with that reason.

### Level tag series beyond the client table

- **Plans:** `039_WORLD_SCENE_CORE.md` (`open-shen-world-scene`, `tags.rs`'s `change_level_tag`).
- **Missing:** the series and subgroup of each level tag the 7.2 `LevelTagGroupsExcelConfigData`
  leaves out (114 of 352, most of the quest targets from 3.6 on). Today such a tag is applied and
  kept, removing no other level tag, so a quest line's successive tags pile up in the save.
- **Why server-side:** unknown. Official 3.4 refuses a tag in no series, yet 7.2 quests change
  to these tags, so either the server holds a series table the client lacks or its code changed.
- **Packets:** `LevelTagDataNotify` (down, 25174) after each quest step whose finish runs
  `QUEST_EXEC_CHANGE_SCENE_LEVEL_TAG` on such a tag, with `QuestListUpdateNotify` (down, 24303)
  to tie the notify to the sub quest; the login `LevelTagDataNotify` of the same account after.
- **Derivation:** `level_tag_id_list` before and after one change: a tag that drops out when the
  new one goes in shares its subgroup; one that stays does not. One packet set per quest line
  (127 to 129, 137 to 138 and the like) settles that line's tags.
- **Recoverable:** unknown; settled first by checking the 7.2 client for a second series table
  or a series field on `LevelTagExcelConfigData`. If none, full from packet sets.
- **Recorded:** `[11-20-2026]` plan 039, `feat/script-level-tag-and-reminders`.
- [12-02-2026] Partly settled: the 7.2 server holds its own series for many of these tags. Changing
  to one drops the others of its set, one subgroup each: 92-93, 94-95, 96-97, 98-99, 108-110,
  115-116, 117-118, 124-125, 126-129, 136-138, 142-144, 147-149, 150-152, 153-154, 155-156, 171-173,
  176-177, 180-181, 183-184, 185-186, 187-188, 189-190 and 191-192. The pack's
  `LevelTagGroupsExcelConfigData` can carry them as rows past its last id. Still missing: the series
  of the other out-of-table tags, and these sets' initial tags and change cooldowns
  (`docs/server-data-new-cases`).
- [12-02-2026] WLD-99: the live pack's `LevelTagGroupsExcelConfigData` carries the 23 sets above as
  series 32 to 54, one subgroup each, with no initial tags or change cooldowns (the loader's empty
  list and 0). Still missing: the series of the other out-of-table tags, and these series' initial
  tags and change cooldowns (`docs/wave79-unblocks`).

### Dungeon first pass rewards

- **Plans:** `057_PLAYER_TEAM_PROGRESS.md` (`open-shen-player-core`, `dungeon_records`).
- **Missing:** the `RewardExcelConfigData` rows behind `DungeonExcelConfigData`'s
  `firstPassRewardPreviewID`: 36 dungeons name one in 7.2 and none of the ids has a reward row.
  `dungeon_records::settle` records the first pass and grants nothing for them, with a warning.
- **Why server-side:** reward rows are server excel; the 7.2 pack's preview rows carry no id key,
  so the client's preview list cannot be matched to a dungeon.
- **Packets:** `ItemAddHintNotify` (down, 5662) and `StoreItemChangeNotify` (down, 7608) with
  reason `ACTION_REASON_DUNGEON_FIRST_PASS`, sent when a player clears one of the 36 dungeons
  alone for the first time; `DungeonSettleNotify` (down, 26907) marks the run.
- **Derivation:** the items and counts of the first-pass hint become the reward row's
  `rewardItemList`, keyed by the settled `dungeon_id`'s `firstPassRewardPreviewID`. One fresh
  account clear per dungeon.
- **Recoverable:** full from packet sets, if a fresh account reaches each dungeon.
- **Recorded:** `[11-21-2026]` plan 057, `feat/world-dungeon-core`.
- [11-30-2026] The pack's `RewardExcelConfigData` holds reward 10102, the first pass reward of
  dungeons 4011 and 4015. The other 32 of the 33 ids (34 dungeons) still have no reward row.
- [11-30-2026] The client's `firstPassRewardPreviewID` is only a preview id; official grants the
  server column `first_pass_reward_id`, which 3.4's dungeon table holds for every 3.4 dungeon with
  a first pass reward (4011 and 4015 name 230002, 4007 names 230001, 1008 names 230013, ...), and
  the 7.2.0 pack already holds those 3.4 reward rows. The server now reads it as the dungeon row's
  `firstPassRewardId` before the preview. Next pack: seed `firstPassRewardId` into
  `DungeonExcelConfigData` from the 3.4 column for every dungeon id 3.4 knows. That leaves 4061 to
  4064 (previews 10317 to 10320) and 7201 to 7203 (preview 31301), newer than 3.4: for those, a
  first clear's `ItemAddHintNotify` with `ACTION_REASON_DUNGEON_FIRST_PASS` gives the reward row,
  as the packets above say.
- [11-30-2026] ACC-204: the pack's dungeon rows carry 3.4's `firstPassRewardId` on every 3.4
  dungeon with a first pass reward, and rewards 10100, 10101, 10301, 10302, 10305, 10310, 10315
  and 10320 exist, the last 4064's preview. Still missing: 4061 to 4063 (previews 10317 to 10319)
  and 7201 to 7203 (preview 31301).
- [11-30-2026] ACC-204: rewards 10317 to 10319 exist, the previews of 4061 to 4063. Still missing:
  7201 to 7203 (preview 31301).
- [12-14-2026] None of the 53 dungeons 7.3 adds carries `firstPassRewardId`: 177 to 181, 1352 to
  1354, 1361 to 1369, 1371, 1372, 1378, 1389, 1390, 3701 to 3706, 4719 to 4722, 6147, 6148, 7020
  to 7023 and 10994 to 11008 (plan 099, `fix/resources-7-3-pack-keys`).

### Dungeon previous difficulty gates

- **Plans:** `050_WORLD_DUNGEON.md` (`open-shen-world-dungeon`, `entry.rs`'s `dungeons_at`).
- **Missing:** `DungeonExcelConfigData`'s `prevDungeonId`. Official `getDungeonEntryPointInfo`
  leaves a `dungeonIds` dungeon off the entrance panel until its previous dungeon is passed;
  today every listed dungeon shows from the start.
- **Why server-side:** official 3.4 reads `prev_dungeon_id` from its server-side
  `DungeonExcelConfig` txt, and no client export names the column. A candidate exists: the
  obfuscated `DGINDCCGHIM` (7.2; `GPGDOEEBBOH` in 3.4) holds other dungeons' ids on 5 rows
  (3094-3097 -> 2025, 9150 -> 5214). If it is the column, no 7.2 entrance dungeon has a gate and
  the filter is a no-op.
- **Packets:** `DungeonEntryInfoReq` (up, 23010) and `DungeonEntryInfoRsp` (down, 25586), sent
  when the player presses F at a domain entrance: once per entrance on a fresh account, then
  again after each `DungeonSettleNotify` (down, 26907) that reports a first pass.
- **Derivation:** a dungeon in the point's `dungeonIds` (with a `DungeonExcelConfigData` row)
  that is missing from `dungeon_entry_list` is gated; the dungeon whose first pass makes it
  appear in the next packet set is its `prevDungeonId`. A dungeon listed on the fresh account has
  none. One account cleared through every difficulty of each entrance in order.
- **Recoverable:** unknown. One packet set at entrance 38 (scene 3, dungeons 2020-2025), or a
  client check of `DGINDCCGHIM`, settles whether the candidate is the column; if not, full for
  the entrances an account clears through.
- **Recorded:** `[11-21-2026]` plan 050, `feat/game-dungeon-entry-info`.
- `[11-28-2026]` 050 (`feat/world-dungeon-prev-difficulty-gate`): the gate is built and reads the
  row field `prevDungeonId` (absent is 0, no gate); official 3.4 sets it on no dungeon, so a
  value is only missing for the dungeons newer than 3.4. Official gates the entry panel's
  `dungeonIds` part and the handbook's random and `dungeonIds` parts, and refuses no entry.

### Match punish daily recover

- **Plans:** `071_FEATURE_MATCH.md` (`open-shen-feature-match`, `punish::DAILY_RECOVER`).
- **Missing:** official `ConstValueExcelConfigMgr::getMatchPunishDailyRecover`, the match play
  force quits forgiven per daily reset (`refreshMatchPunish`). Today every force quit is forgiven
  at the first reset.
- **Why server-side:** no `CONST_VALUE_MATCH_PUNISH*` row in the 7.2 client's
  `ConstValueExcelConfigData`; hk4e-sources only shows the getter.
- **Packets:** `PlayerStartMatchRsp` (client-bound, 7.2 id known; the request is unmapped) on a
  general match start while banned, and `PlayerGetForceQuitBanInfoRsp` (unmapped) in a hide and
  seek play, after force quitting a matched play N times on one day, then once more on a later
  day.
- **Derivation:** the ban after the later force quit is `punish_end_time` minus the force quit
  time; the `MatchPunishExcelConfigData` row whose `punishTime` it equals is `times`, so the
  recover count is N + 1 - `times` per reset crossed. Two packet sets with different N and reset
  counts settle it.
- **Recoverable:** full, once the matched plays run (their minigames are stub-only).
- **Recorded:** [11-21-2026] 071, `feat/feature-match`.
- [11-22-2026] `PlayerStartMatchReq` is 20106 and `PlayerGetForceQuitBanInfoRsp` 26490 in 7.2;
  `PlayerGetForceQuitBanInfoReq` is still unmapped, a client recovery left open in 009.

### Blossom day offset

- **Plans:** `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration`, `blossom.rs`'s
  `section_day`).
- **Missing:** official `ConstValueExcelConfigMgr::getTimeOffsetSec`, the offset that sets where a
  blossom day starts (`tryRefreshSectionData`, `genInitialSectionId`): `3600 *
  next_day_clock_`. Today the day starts at `DailyRules.reset_hour` (04:00).
- **Why server-side:** unknown. hk4e-sources never shows which const fills `next_day_clock_`; the
  7.2 client's `ConstValueExcelConfigData` holds `CONST_VALUE_NEXT_DAY` (4), the likely source,
  in which case this is client data and the entry goes.
- **Packets:** `BlossomBriefInfoNotify` (down, 4404) and `WorldOwnerBlossomBriefInfoNotify`
  (down, 20409), logged in the owner's world across a day rollover, plus
  `GetBlossomBriefInfoListRsp` (down, 20090) from opening the map before and after it.
- **Derivation:** a camp refresh after the offset draws the city's first section anew (its
  `circle_camp_id` sits in another `BlossomSectionOrder` section); one before it keeps the day's
  first section. Two packet sets of a refresh, one each side of the expected hour.
- **Recoverable:** unknown. Settled by the 7.2 client's reader for `CONST_VALUE_NEXT_DAY`, or by
  one packet set.
- **Recorded:** `[11-21-2026]` plan 069, `feat/feature-exploration-city`.
- [12-02-2026] Settled: the offset is the daily reset hour. Official 3.4 reads the same
  `getTimeOffsetSec` for the player's daily refresh (`checkAndSetLastRefreshTime`), and the first
  60 s check after the 04:00 reset (official `Player::onTimer`) moves the camps of a `"04:00:00"`
  refresh without a relog, while a later `refreshTime` keeps its camps past it. Open Shen already
  reads `DailyRules.reset_hour` there; nothing is left to settle (069,
  `feat/feature-blossom-refresh-rule`).

### Home furniture group configs

- **Plans:** `052_WORLD_HOME.md` (`open-shen-world-home`, `groups.rs`).
- **Missing:** the `ConfigHomeworldGroup` json each group furniture names through its `jsonName`
  (`HomeworldGroup_0001` to `_0010` in the 7.2 furniture table): radius, height, group units and
  the `scene_group_map` from home scene to group id. Without it a placed racing, balloon, stake,
  seek or explosion piece names no group, so no home group or home gallery loads.
- **Why server-side:** official reads it in `loadHomeFurnitureGroupConfig` from the server's json
  config folder (hk4e-sources); no file of that name is in the supplied pack.
- **Packets:**
  - `GroupSuiteNotify` (down, 22857): entering a realm with a group piece placed; its group id.
  - `SceneEntityAppearNotify` (down, 4469): the same entry; the group's members and positions.
- **Derivation:** the group id that appears for each home scene with one piece of each of the ten
  group furniture placed gives `scene_group_map`; member positions relative to the piece bound
  the radius and height. One packet set per piece per home scene kind (exterior, room).
- **Recoverable:** unknown. Settled by finding whether the 7.2 client carries the
  `HomeworldGroup_*` json in its assets; if it does, it is client recovery for 052 instead.
- **Recorded:** `[11-21-2026]` plan 052, `feat/world-home`.
- [11-22-2026] The stake record needs it too: official `getRecordTypeByGroupId` maps a group to
  the furniture that placed it through these configs, then reads that piece's `groupRecordType`
  (in the 7.2 table). Without the link no home group record is created, so `ScriptLib`
  `UpdateStakeHomePlayRecord` answers -1 (053 batch 22, `feat/script-ugc-home-records`).
- [11-23-2026] The configs have a home: the optional `Server/HomeworldGroup/<jsonName>.json`, in
  official's `ConfigHomeworldGroup` shape (`radius`, `height`, `sceneGroupMap`, `groupUnits` of
  `groupConfigID` and `furnitureID`; unit poses read and ignored, as official), unknown keys
  refused. `radius` and `height` may be absent, and the size check is then skipped; a file with
  `sceneGroupMap` and `groupUnits` only is enough (017 `server/home_group.rs`). A piece without a
  file keeps today's behaviour. 052's arrangement check reads them (the scene's group, the exact
  units, the cylinder); the home scene group loading and the stake record still have no reader
  (`feat/resources-home-group-and-fleur-fair-overlays`).
- [11-28-2026] The group records and the home galleries read them too: `UpdateStakeHomePlayRecord`
  adds stake plays, and a home gallery sends its events to the group its row's `groupFurnitureId`
  config names for the scene (052, `feat/world-home-galleries`).
- [11-24-2026] The 7.2 client carries part of it: `BinOutput/HomeFurniture/HomeworldGroup/`
  holds `HomeworldGroup_0001` to `_0010` with `radius`, `height` and `groupUnits` of
  `furnitureID` (some with a pose), but no `sceneGroupMap` and no unit `groupConfigID`. Those two
  stay server-side; the rest is client recovery for 052 once the pack carries the folder
  (M8 recovery batch R5, `feat/m8-recovery-r5`).
- [11-24-2026] In-game: a balloon gallery (376151, `HomeworldGroup_0006`) placed and saved stands
  in edit mode only; no gadget or record board appears in the realm (052, B-7). One packet set of
  each group piece placed is enough to see its group id in `GroupSuiteNotify`.
- [11-24-2026] The pack carries `Server/HomeworldGroup/HomeworldGroup_0001` to `_0008` with
  `sceneGroupMap` (scenes 2001 to 2005) and every unit's `groupConfigID`, and the exterior group
  Lua `scene<N>_group4200N000<k>` for those eight. 052's `groups.rs` loads each placed piece's
  group from them and the group record answers the naming piece's `groupRecordType`
  (`fix/world-home-furniture-groups`). Still missing: `HomeworldGroup_0009` (376191, the
  explosion record) and `_0010` (376201) and their groups; a placed one names no group, as before.

### Home reward event conditions

- **Plans:** `075_FEATURE_HOME.md` (`open-shen-feature-home`, `companion.rs`).
- **Missing:** `HomeWorldEventExcelConfigData`'s `condition_type1`, `condition_param1`,
  `condition_type2` and `condition_param2`, which official `HomeAvatar::isEventCanReward` checks
  before a companion's reward event may appear. Without them every reward event of a deployed
  companion in its suite appears at once.
- **Why server-side:** official reads them from its event config (hk4e-sources
  `isEventCanReward`); neither the 7.2 client's table nor AstaPS-Resource carries the columns.
- **Packets:**
  - `HomeAvatarRewardEventNotify` (down, 748): placing a companion in a suite one of its events
    names, at several friendship levels and trust ranks; which events enter `pending_list`.
  - `AvatarFetterDataNotify` (down) and `HomeBasicInfoNotify` (down, 27499): the friendship level
    and trust rank at the time of each packet set.
- **Derivation:** an event that appears only from some friendship level or trust rank gives that
  condition and its parameter; one packet set per event per threshold crossed.
- **Recoverable:** partial (the condition kinds stay a guess until a threshold is seen).
- **Recorded:** `[11-21-2026]` plan 075, `feat/feature-home`.
- `[11-25-2026]` 052 (`feat/world-home-companion-summon`): official
  `HomeAvatar::isEventCanSummon` checks the same four columns on a companion's summon row
  (`HOME_AVATAR_SUMMON_EVENT`) before `HomeAvatarSummonEventReq` (up, 25293) may start it, so they
  are not checked there either. Record `HomeAvatarSummonEventRsp` (down, 449) for summons of
  companions at several friendship and avatar levels: a refused summon answers -1 with no
  `event_id`, a started one the row's id.

### Home wood exchange limit

- **Plans:** `075_FEATURE_HOME.md` (`open-shen-feature-home`, `wood.rs`).
- **Missing:** `HomeWorldWoodExcelConfigData`'s `exchange_limit` and the refresh of the exchanged
  count (official `PlayerHomeComp::refreshWoodExchangeData` with the time offset). Without them
  the exchange has no limit.
- **Why server-side:** official `onHomeExchangeWoodReq` reads `exchange_limit` from its wood
  config; the 7.2 client's table and AstaPS-Resource carry only the wood id and `materialList`.
- **Packets:**
  - `GetHomeExchangeWoodInfoRsp` (down, 25452): opening the wood exchange, before and after an
    exchange and across a day start; `next_refresh_time` per wood (the only 7.2 field).
  - `HomeExchangeWoodRsp` (down, 5942): exchanging up to and past the limit; the retcode of the
    refused one.
- **Derivation:** the count at which the exchange is refused gives `exchange_limit` per wood;
  `next_refresh_time` across a day start gives the refresh rule. One packet set per wood.
- **Recoverable:** partial (the 7.2 response lost the limit and count fields, so the limit comes
  from the refusal point only).
- **Recorded:** `[11-21-2026]` plan 075, `feat/feature-home`.
- [11-24-2026] The 7.2 response did not lose them: `HomeExchangeWoodInfo` carries `exchange_limit`
  at 14 and `exchanged_count` at 2 under obfuscated names, now mapped (075, B-4). A packet set of
  `GetHomeExchangeWoodInfoRsp` gives every wood's limit directly, so this is recoverable in full.
- `[11-24-2026]` Filled: the pack carries `Server/HomeWorldWood.json`, a server-only overlay table
  (source label `Extracted`) with `exchangeLimit`, `refreshType` and `materialList` for the 16
  woods 3.4 has (each 50, weekly), written onto `HomeWoodRow` (018) and enforced by 075's
  `wood.rs` with the weekly refresh. The 17 7.2-only woods (101318 to 101334) have no row and take
  50, weekly, the official 3.4 value for every other wood (a human-approved seed, not server-only
  data); a `GetHomeExchangeWoodInfoRsp` packet set of those woods' `exchange_limit` replaces it.
  The 7.2 client's `materialList` (eight materials) wins over the overlay's 3.4 list (five).
- [12-02-2026] Settled: every 7.2 wood, the 7.2-only ones included, has an `exchange_limit` of 50
  with the weekly refresh, so the seed above is the 7.2 value and nothing is missing
  (`docs/server-data-new-cases`).

### Tribal chapter states

- **Plans:** `058_QUEST_CORE.md` (`open-shen-player-quest`, `tribal.rs`).
- **Missing:** when official sends a Tribal Chronicles row as `NOT_OPEN` or `LOCK`, and what
  `TribalChapterInfo.start_time` (field 9) holds. The server sends only `UNLOCK` for a begun quest
  chapter and `FINISH` for an ended one, `start_time` 0, and leaves every other row out.
- **Why server-side:** the rule postdates hk4e-sources (3.4); the client only shows the state the
  server sends, and no client table maps a chapter to `NOT_OPEN` or `LOCK`.
- **Packets:**
  - `TribalChapterDataNotify` (down, 27792): login; every entry's row id, state and `start_time`.
  - `TribalChapterUpdateNotify` (down, 20150): accepting a tribal chapter's first quest, finishing
    its last, reaching its adventure rank, and opening the next chapter of a tribe.
- **Derivation:** per row, the state against the account's quest chapter states, adventure rank
  and tribe progress at login gives the rule; `start_time` against the packet time says whether
  it is an unlock time. One packet set per state, on accounts at different tribe progress.
- **Recoverable:** partial (rows the packet set never shows in a state stay a guess).
- **Recorded:** `[11-21-2026]` plan 058, `feat/player-quest-tribal-chapters`.

### Scene climate areas

- **Plans:** `017_RESOURCES_TABLES.md`, `039_WORLD_SCENE_CORE.md`, `053_SCRIPT_LIB.md`
  (`open-shen-resources` `climate_area.rs`, `open-shen-world-scene` `climate.rs`, the pack's
  `Scripts/Scene/<N>/scene<N>_climate_areas.json`).
- **Missing:** the climate areas of scenes newer than the pack's 7.1-era set, which holds 23
  files (scene 3, 4, 20114 and a few dungeons). A scene without a file has no climate area, so
  `CloseClimateArea` and `ModifyClimatePolygonParamTable` there answer -1. Every file's
  polygons, heights and trans points are unread until a climate meter exists.
- **Why server-side:** official reads them from the server's script tree
  (`JsonConfigMgr::findClimateAreaConfig` in hk4e-sources); the client BinOutput carries no
  climate area file.
- **Packets:**
  - `PlayerPropNotify` (down, 22660): walking into and out of each climate area of a scene, and
    a script closing or changing one (the La Signora fight's phase change in scene 20114);
    props 10037 `CUR_CLIMATE_AREA_ID` and 10038 `CUR_CLIMATE_AREA_CLIMATE_TYPE`, 10036
    `CUR_CLIMATE_TYPE` and 10035 `CUR_CLIMATE_METER`.
  - `CombatInvocationsNotify` (up, 5791): the player's own position at each change above.
- **Derivation:** each area id seen gives an area and its climate type; the positions at which
  prop 10037 changes bound its polygon and height range. One packet set per area, walked across
  its edge on several sides.
- **Recoverable:** partial (ids and types full; polygon shapes are only bounded by the crossing
  points).
- **Recorded:** `[11-21-2026]` plans 017, 039 and 053, `feat/script-scene-tips-level-tags`.
- [11-23-2026] 039's climate meter now reads each file's polygon, `bottom` and `top`. The
  meter's rates and buff tables (`ConfigClimate`) are client data, not here (039). The same
  `PlayerPropNotify` props, with `ServerBuffChangeNotify` (down, 714) for the climate team
  buffs, check the meter against official while walking into a cold area and out again.
- `[12-02-2026]` 039: the pack holds climate areas for 29 scenes; the new ones are scenes 6,
  1010, 20127, 20374, 20389 and 48131. Their polygons, heights and area ids are fitted, not
  official, so official shapes and ids are still missing, as are the areas of every scene with
  no file.
- [12-04-2026] 039: pack `7.2.0-wave105` holds climate areas for 32 scenes; the new ones since
  are scenes 1034, 1075 and 51369, one fitted area each.
- [12-05-2026] 039: pack `7.2.0-wave107` holds climate areas for 33 scenes; the new one is scene
  1060, one fitted area.

### Exhibition keys, series and displays

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `exhibition.rs`),
  `053_SCRIPT_LIB.md` (`open-shen-script-feature-activity` `exhibition.rs`).
- **Missing:** official `PlayerExhibitionExcelConfig` (each exhibition id's series and Lua keys),
  the Lua key table's writer groups and group tags (`checkLuaWriteExhibition`),
  `ExhibitionSeriesExcelConfig` (series type `PERMANENT`, `ACTIVITY` or `DUNGEON` and its param)
  and `ExhibitionDisplayExcelConfig` (what a settle shows). Today 12 key pairs and 6 series are
  recovered as constants (062 "Exhibitions"); any other key's write is -1 and any other id's
  write is dropped, so exhibition values stay 0 outside the Sumeru nursery and the 2.8 summer
  activity. Any group may write a recovered key.
- **Why server-side:** the client only receives exhibition values inside settle notifies; the
  key, series and display tables are server excel, and 7.2's `ExhibitionListExcelConfigData`,
  `ExhibitionCardExcelConfigData` and `ExhibitionScoreExcelConfigData` carry only display rows.
- **Packets:**
  - `DungeonSettleNotify` (down, 26907) `exhibition_info_list` (4), each
    `DungeonSettleExhibitionInfo.card_list` (10) of `ExhibitionDisplayInfo` (`id`, `param`,
    `detail_param`), at the end of an activity dungeon whose scripts write exhibitions.
  - The gallery and multistage settles that carry `ExhibitionDisplayInfo` lists
    (`cmd_scene_play.proto`, `cmd_multistage_play.proto`; ids per 009), at the end of such a play.
  - `ActivityUpdateWatcherNotify` (down, 24207) for activity watchers whose trigger is
    `TRIGGER_EXHIBITION_ACCUMULABLE_VALUE` or `_REPLACEABLE_VALUE_SETTLE_NUM`, after each write.
- **Derivation:** a script's key write followed by a watcher step or a settle card on exhibition
  id N pairs that key with N; the id's series is `N / 1000` (every list row has it). A series
  whose values move only while one activity is open, or only inside listed dungeons, is
  `ACTIVITY` with that activity or `DUNGEON` with those dungeons; one written on the open world
  with no activity is `PERMANENT`. A write from a group that leaves the value unchanged shows the
  group is not a writer. One packet set per activity or dungeon.
- **Recoverable:** partial (key pairs and series kinds from packet sets; writer groups only by
  their absence; display formulas guess only).
- **Recorded:** `[11-21-2026]` plans 053 and 062, `feat/script-exhibition-bindings`.
- [11-26-2026] Series 10102 (hide and seek V3, activity 5111) and the 17 keys
  `V3_3/HideAndSeek_Gallery_V3` writes are seeded from the official 3.4 rows (062 "Exhibitions",
  051 L19); a hide and seek round's settle cards are the packet set that confirms them.
- [11-27-2026] The settle score lists (official `getSettleScoreVec`, the hide and seek settle's
  activity score, 062 and 051 Progress 11-27 22:13) need `ExhibitionScoreExcelConfig`'s server
  columns: each score row's `displayId` (its row counts only while that display's value is
  non-zero) and `displayParamOrder` (which of the display's cond params a `DISPLAY_PARAM_FACTOR`
  score multiplies). 7.2's rows keep only `id`, `seriesID`, `scoreType`, `score`, `showOut` and
  the text. Derivation: each settle's `score_list` entries (`id` the score row, `param` its
  value, `detail_param` the display param) pair the score row with the display whose condition
  held that run; a `param` that is `score` times `detail_param` marks a factor row's param.
- [11-29-2026] The 3.4 key, series, writer and display rows are read (062 "Exhibitions", 053
  "M8 exhibition bindings"); the 29 keys and 7 series once kept as constants all have their row.
  Still missing: a key a post-3.4 script writes with no 3.4 row (`Activity_BD_*`,
  `GeneralBattle_*` and the like) is -1 and writes nothing, and a post-3.4 series has no kind, so
  its ids take no write.
- [12-01-2026] The chess settle (official `ChessMultistagePlay::onDungeonSettle`, 051 "Chess
  kind", FEA-345) writes its `EXHIBITION_SERVER_TRIGGER_CHESS_*` keys and grants chess exp (item
  129) as its series' settle scores; it waits on the same score rows' `displayId` and
  `displayParamOrder`. The cards it counts are built (051 "Chess cards").
- [12-02-2026] Unobtainable: FEA-345 waits on the Irodori chess settle, a limited event that never
  reruns; it stays `blocked:` with that reason.

### Instable spray buff gacha

- **Plans:** `053_SCRIPT_LIB.md` (`open-shen-script-world-play`, `kinds.rs`'s
  `InstableSprayRandomBuffs`), `051_WORLD_PLAY.md` (the base runs `GALLERY_TYPE_INSTABLE_SPRAY`).
- **Missing:** official `InstableSprayGachaData.txt` (`InstableSprayGachaExcelConfig`): per gacha
  stage id from 1, `stage_end_time` (seconds since the gallery started; official
  `getGachaStageByGalleryTime` takes the first stage whose end the time has not passed) and
  `buff_count_weight_list` (weight of drawing 1, 2, ... buffs). `doBuffGacha` then draws that
  many of the level's `buffIdList` by `buffWeightList`, without repeats, a buff drawn last time
  weighted down by the overall row's `weight_down_percent`. Without the table the binding answers
  `{}` as official does for a missing stage, so `UnstableSpray.lua` sets no buff SGV.
- **Why server-side:** official loads it from the server's `txt` folder (hk4e-sources
  `loadInstableSprayGachaExcelConfig`); neither the 7.2 pack nor AstaPS-Resource has the table.
  The overall row's `weight_down_percent` is scrambled in 7.2 (`PBGEDKGKBDP` 7 is a candidate by
  position only).
- **Packets:**
  - `ServerGlobalValueChangeNotify` (down, 21972): each buff's SGV (the buff row's `sgv`) set to
    1 on the team by `SetTeamServerGlobalValue` in the script's `SLC_TriggerAbility`, during an
    instable spray level (dungeons 9100, 9101 and 9102 on scenes 35910, 35911 and 35912, under a
    scheduled activity 5129).
  - `SceneGalleryInfoNotify` (down, 8663): the `instable_spray_info` buff list, unmapped in the
    7.2 numbering, so the SGVs are the readable trace.
- **Derivation:** per draw, the count of buffs set gives one sample of `buff_count_weight_list`
  for the stage its time falls in; the change of count distribution over the level's time gives
  the stage ends. Weights need many draws per stage (tens per stage), the down-weight a run of
  draws with a repeated buff.
- **Recoverable:** guess only (weights and stage ends from samples).
- **Recorded:** `[11-21-2026]` plan 053, `feat/script-gallery-world-kinds`.
- [11-30-2026] WLD-343: official 3.4 data holds the table: stage 1 ends at 40 s (weights 80, 20,
  0, 0), stage 2 at 80 s (40, 60, 0, 0), stage 3 at 120 s (0, 40, 60, 0). The pack carries it as
  `Server/InstableSprayGacha.json` (`stage`, `stageEndTime`, `buffCountWeightList`), which nothing
  reads yet. `weight_down_percent` stays as above.
- [11-30-2026] WLD-343 reads `Server/InstableSprayGacha.json` and rolls with official 3.4's
  `weight_down_percent` of 50, kept in code since no pack file carries the overall row's server
  column. A later run's own value would replace it.
- [12-03-2026] Plan 062: unobtainable on 7.2. The 7.2 client gives `InstableSprayEnterDungeonReq`,
  its reply, `InstableSprayLevelFinishNotify` and the team switch and both restart requests no
  command id (009 12-03), so a 7.2 client never enters an instable spray level and no packet set
  can hold these SGVs. The table stays official 3.4's.

### Gadget play configs

- **Plans:** `051_WORLD_PLAY.md`, `053_SCRIPT_LIB.md` (`open-shen-script-world-gadget`
  `play.rs`; official `GadgetPlayComp`, listed in `048_WORLD_GADGET.md`).
- **Missing:** the per-gadget values of official's play config
  (`GadgetScriptConfig.crucible_config`: `duration`, `start_cd`, `progress_stage_vec`,
  `mp_play_id`). The Lua key is known from
  AnimeGamesLua, a group script gadget entry's `crucible_config = { duration = 300, start_cd = 3,
  progress_stage = { 0, 300, 3300 }, mp_play_id = 33 }` (example numbers), but no 7.2 group
  script, AstaPS-Resource, CustomGCResources, animegamedata2 or Grasscutter carries any values.
  The one exception is mp play 1's gadget, whose values official 3.4's group 305001001 holds.
  So no gadget gets a play, and the nine gadget play `ScriptLib` calls answer official's failure
  (-1, 0 for `GetGadgetPlayUidValue`).
- **Why server-side:** the server's group scripts hold it; the client gets only the play's state
  in `SceneGadgetInfo.play_info`.
- **Packets:**
  - `SceneEntityAppearNotify` (down, 4469): the gadget appearing; its `SceneGadgetInfo.play_info`
    (field 100, `GadgetPlayInfo`) with `play_type`, `duration`, `progress_stage_list`,
    `start_cd`, `start_time`, `progress` and `crucible_info`.
  - `GadgetPlayStartNotify` (down, 1850), `GadgetPlayDataNotify` (down, 21288) and
    `GadgetPlayStopNotify` (down, 25600): the play starting, its progress changing and ending.
  - `GadgetPlayUidOpNotify` (down, 24520): a controller's `GadgetPlayUidOp`, such as
    `BigAster.lua`'s "clear_energy" when a player submits Aster energy at gadget 70900361
    (group 133001413). Seeing it at all proves that gadget had a play.
- **Derivation:** `play_info` gives the config directly (`progress_stage_list` is
  `progress_stage`, first entry 0), and `mp_play_id` is its `crucible_info.mp_play_id`
  (`GadgetCrucibleInfo`) in the same `SceneEntityAppearNotify`. One packet set per gadget that has
  a play; the values go under the gadget's `crucible_config` key.
- **Recoverable:** partial (values from packets, key from AnimeGamesLua).
- **Recorded:** `[11-22-2026]` plans 051 and 053, `feat/script-gadget-play-bindings`.
- [11-30-2026] WLD-202: the official 3.4 server scripts hold one `crucible_config`, on a gadget of
  activity 5001's group 305001001, and no group of a 7.2 scene; the 4.0 values add none. The play
  itself is official `GadgetCruciblePlay`, an mp play battle keyed by `mp_play_id`, so the
  packet sets above stay the only source for 7.2 gadgets.
- [11-30-2026] WLD-202 built: a group gadget's `crucible_config` now gives it the play, so a
  recovered config goes into its group script as the key above. Still missing: every 7.2
  gadget's values.
- [12-02-2026] FEA-386 and FEA-387: the crucible play's start and stop now run the mp play's
  battle and its reward gadget. Mp play 1's born and reward points and its crucible gadget all
  live in activity 5001's group 305001001, which official 3.4 holds and the 7.2 pack lacks, so
  the 7.2 Crucible waits on a build: a pack carrying that group and the server loading it as a
  head group.
- [12-02-2026] FEA-386 and FEA-387: the live pack carries official 3.4's group 305001001, its
  entry in scene 3 block 3003 (`dynamic_load`), so its born and reward points resolve. The
  Crucible still waits on a build: the server loading it as a head group, since no mp play group
  list names it (`docs/wave79-unblocks`).
- [12-02-2026] FEA-386 and FEA-387: the pack now carries group 305001001 in scene 3's block 3003,
  but official 3.4 never registers that head group (071 "Mp play battle"), so it stays unloaded
  and its crucible gadget never spawns; loading it anyway waits on 071 open question 2.
- [12-03-2026] FEA-386 and FEA-387: with `[game.groups] mp_play_head_groups` on, an open mp play
  1 registers group 305001001, so its crucible gadget's `crucible_config` gives the 7.2 Crucible
  its play. Every other 7.2 gadget's values are still missing.

### Gadget chain event groups

- **Plans:** `053_SCRIPT_LIB.md` (`open-shen-script`, `fns/chain.rs`), `057_PLAYER_TEAM_PROGRESS.md`
  (`scene_progress/chains.rs`).
- **Missing:** the chain ids of official `LuaConfigMgr::gadget_chain_event_chain_to_groupset_map`,
  which sends `EVENT_GADGET_CHAIN_LEVEL_CHANGE` (3101) for a chain only to the groups whose
  registered event condition names it. The client block scripts carry the registration without
  the condition (`group_register_event_type_list = { 3101 }` on 89 scene 3 groups, each a
  `V3_1/PermissonOperator` user). The server sends the event for every chain to every active
  group whose block registers 3101 in the owner's scenes instead; groups with a 3101 trigger
  and no registration (9 of the 98) hear nothing.
- **Why server-side:** the condition lives in the server's group info config; the client never
  receives group events.
- **Packets:** none carries the condition; the effect shows when a chain moves.
  - `GadgetChainLevelChangeNotify` (down, 21874): raising a chain (the urn of group 133309500).
  - `WorktopOptionNotify` (down, 5287): the options each loaded `V3_1/PermissonOperator` group
    sets right after the change.
- **Derivation:** which loaded listener groups react to a chain's change gives that chain's set;
  one packet set per chain with each listener group loaded.
- **Recoverable:** partial (every listener re-reads its own chain with `GetChainLevel`, so an
  extra event only repeats what it shows; the per-chain set stays a guess).
- **Recorded:** `[11-21-2026]` plan 053, `feat/script-world-records-bindings`.
- [11-30-2026] WLD-369: official 3.4 `loadGroupInfoScriptConfig` reads the condition from the
  block's group entry, `event_condition = { [3101] = { <chain ids> } }`, and only 3101 is
  supported there. Neither the official 3.4 block scripts nor the 4.0 values carry the key on any
  group, nor does the pack. The server now reads it and routes by it; a 3101 listener without one
  keeps hearing every chain (agent fallback), so a server-only set lands as that key on the group
  entry.

### Group link bundle server fields

- **Plans:** `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration` `group_link.rs`),
  `017_RESOURCES_TABLES.md` (`excel/group_link.rs`), `053_SCRIPT_LIB.md`
  (`InvaildGravenPhotoBundleMark`).
- **Missing:** `GroupLinksBundleExcelConfig.isDefaultActivate`, absent from every 7.2 row and from AstaPS-Resource's 3.x rows, so every
  registered bundle starts deactivated until its Lua activates it.
  `GroupLinksBundleRewardExcelConfig.dropID` is on 6 of the 43 7.2 rows; the other 37 finish rewards pay
  nothing. `GravenInnocenceExcelConfig.photoGroupVarName`, the group variable official reads to
  hide a photo bundle's mark, is absent too (7.2's `Common/V3_0/Activity_Photo.lua` sets
  `Act_GI_Photo_MonsterClear`, a likely value, unconfirmed).
- **Why server-side:** official reads the three in `ActivityGroupLinksExcelConfigMgr` and
  `ActivityGravenInnocenceExcelConfigMgr` (hk4e-sources `hk4e_data` `txt_data_auto`); the client
  is sent only the bundle state, never the default or the drop.
- **Packets:**
  - `GroupLinkChangeNotify` (down, 22695): the bundle as registered, before any Lua touches it,
    for each bundle an activity registers (Vintage camp challenges, Lantern Rite, Graven
    Innocence photo stages); `is_activated` there is `isDefaultActivate`.
  - `ItemAddHintNotify` (down, unmapped here) and `StoreItemChangeNotify` (down): items gained on
    finishing each `FINISH` bundle with a `rewardId`, against `rewardPreviewID`'s preview.
- **Derivation:** `isDefaultActivate` is the first change notify's `is_activated`, one packet set
  per bundle family. `dropID` is not readable from a packet; the items of several finishes per
  bundle bound its drop tree. `photoGroupVarName` needs a photo bundle whose mark hides while its
  group's `Act_GI_Photo_MonsterClear` is 1.
- **Recoverable:** partial (`isDefaultActivate` full, the drops and the variable name guess only).
- **Recorded:** `[11-22-2026]` plans 053 and 069, `feat/script-group-link-bindings`.
- [11-23-2026] `isDefaultActivate` has a home: the optional `Server/GroupLinksBundleDefault.json`
  (`[{"bundleId": 50910102, "isDefaultActivate": false}]`, one row per bundle), written onto the
  bundle rows at load (017 `server/group_link_default.rs`). A bundle the excel lacks, or one listed
  twice, fails the load. The drops and the photo variable still have none.
- [11-28-2026] Official 3.4 data sets `isDefaultActivate` on 153 of the 209 bundles it shares
  with 7.2 (017's entry of that date), which can seed the overlay for those; the post-3.4
  bundles still need a packet set.
- [11-28-2026] Seeded: pack format 2.21's `Server/GroupLinksBundleDefault.json` carries
  official 3.4's rows for those 209 bundles (153 `true`, 56 `false`), so a 3.4 bundle registers
  in its official state. The 355 post-3.4 bundles have no row and still start deactivated until
  a packet set fills them; the drops and the photo variable are unchanged.
- [11-30-2026] `Server/GroupLinksBundleDefault.json` also sets bundles 53500101 to 53500108 active
  by default: 217 of the 564 7.2 bundles have an entry, 161 of them active, and the other 347 have
  none. `dropID` and `photoGroupVarName` are as before.
- [11-30-2026] 062's `GRAVEN_INNOCENCE` kind is built (FEA-284) without its photo records:
  `photoGroupVarName` is still missing, and the 7.2 client has no command id for
  `GravenInnocencePhotoFinishReq`, which is client recovery, not server data
  (`feat/activity-kinds-d`).
- [12-01-2026] Official 3.4 data sets row 2015's `photoGroupVarName` to
  `Act_GI_Photo_MonsterClear`. The server reads it as an optional column and builds the photo
  tracking marks on it (062 "Stubbed kinds, part 7"); until a pack carries it, no photo bundle
  counts as cleared until its script invalidates it.
- [12-01-2026] FEA-284: the pack's `GravenInnocenceExcelConfigData` row 2015 carries official
  3.4's `photoGroupVarName` `Act_GI_Photo_MonsterClear`, so the photo variable is no longer
  missing. The post-3.4 bundles without a default and the 37 rewards without a drop remain
  (`docs/wave76-unblocks`).
- [12-03-2026] FEA-171, FEA-172: the live pack's `Server/GroupLinksBundleDefault.json` holds 219
  bundle defaults, 163 of them active. The other bundles' defaults and the 37 rewards without a
  drop remain.

### Expedition content duration

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `expedition.rs`).
- **Missing:** official `ConstValueExcelConfig`'s `activity_expedition_content_duration_`, the
  number of days an expedition schedule's content (its daily challenges and paths) stays open.
  Official sends `content_close_time` as the start of day `duration + 1` of the schedule and its
  `NEW_ACTIVITY_ACTION_CLOSE_EXPEDITION_CONTENT` exec closes the content. Without it the kind sends
  the record's end as `content_close_time` and closes the content only at the settle.
- **Why server-side:** official reads it from the server's const value table; the 7.2
  `ConstValueExcelConfigData` (1,027 rows) has no expedition entry, nor does AstaPS-Resource.
- **Packets:**
  - `ActivityInfoNotify` (down, 3191) and `GetActivityInfoRsp` (down, 26746): the
    `ExpeditionActivityDetailInfo.content_close_time` (field 5 in 7.2) of activity 5017 or 5044
    while scheduled, and `is_content_closed` (4) turning true near the end.
- **Derivation:** `content_close_time` minus the schedule's first reset day start, in days, minus
  one gives the duration. One packet set of either activity.
- **Recoverable:** full.
- **Recorded:** `[11-22-2026]` plan 062, `feat/script-activity-world-event-bindings`.
- [11-22-2026] Withdrawn: the 7.2 `ConstValueExcelConfigData` has
  `CONST_VALUE_ACTIVITY_EXPEDITION_CONTENT_DURATION` (7), the name official
  `getActivityExpeditionContentDuration` reads, so this is client data, not server-only. 062
  reads it; nothing here needs a packet set.

### Summer time float signal order

- **Plans:** `053_SCRIPT_LIB.md` (`open-shen-script-feature-activity`'s `UnlockFloatSignal`),
  `062_FEATURE_ACTIVITY.md` (a `NEW_ACTIVITY_SUMMER_TIME` kind, not built).
- **Missing:** `ActivitySummerTimeFloatSignalExcelConfig.relative_order`, each float signal's
  place within its mist zone (unique per zone, official `mist_zone_signal_order_map`). Official
  `SummerTimeActivity::unlockFloatSignal` disables every earlier signal of the zone by it and
  `findNextFloatSignal` walks it to the next signal, then the next zone's first. The binding
  answers -1, official's failure, and the 60 scene 4 groups that call it unlock nothing.
- **Why server-side:** the 7.2 `ActivitySummerTimeFloatSignalExcelConfigData` and AstaPS-Resource's
  copy carry `Id`, `configId`, `groupId`, `mistZoneId`, `vehicleConfigId`, `vehicleGadgetId` and
  `isTransferAnchor` only.
- **Packets:**
  - `SummerTimeFloatSignalUpdateNotify` (down, unmapped in 7.2): after each signal's region
    (`UnlockFloatSignal` in its group, scene 4 under a scheduled activity 2005), its
    `float_signal_id` is the next signal official picked.
  - `SummerTimeFloatSignalPositionNotify` (down, unmapped): the same id with its position.
- **Derivation:** unlocking a zone's signals one by one and reading each next id orders the zone;
  one packet set per mist zone (three in 7.2), walked from its first signal.
- **Recoverable:** full once the two notifies' 7.2 ids are recovered from the client; until then
  unknown.
- **Recorded:** `[11-22-2026]` plan 053, `feat/script-activity-world-event-bindings`.
- `[11-22-2026]` 062's `SUMMER_TIME` kind now registers every float signal's group, so the 60
  groups load and call `UnlockFloatSignal`; the order is still missing and the binding still
  answers -1 (`#activity-group-loading-execs`).
- [12-02-2026] The order needs no packet set: official 3.4 data fills it (12-03 line below). Only
  the two notifies' 7.2 ids stay open, a client recovery.
- [12-03-2026] Filled from official 3.4 data: the pack's
  `ActivitySummerTimeFloatSignalExcelConfigData` rows carry `relativeOrder`, read as
  `SummerTimeFloatSignalRow::relative_order`; `UnlockFloatSignal` now runs official
  `unlockFloatSignal` and `findNextFloatSignal` (`feat/player-avatar-duplicate-conversion`). Still
  missing: the 7.2 ids of `SummerTimeFloatSignalUpdateNotify` and
  `SummerTimeFloatSignalPositionNotify`, so neither is sent.

### Gallery and activity ability groups

- **Plans:** `044_WORLD_ABILITY_RUNTIME.md` (`open-shen-world-ability` `group.rs`, the resources
  `AbilityGroupTable`), `051_WORLD_PLAY.md` (`open-shen-world-play` `gallery/ability.rs`).
- **Missing:** the `abilityGroupTargetType`, `targetAbilities` and `targetTalents` of most names
  `GalleryExcelConfigData` lists in `abilityGroupList`, `teamAbilityGroupList`,
  `selectableAbilityGroups` and `selectableTeamAbilityGroupList`: 335 of its 575 distinct names
  have no definition in the pack's `BinOutput/AbilityGroup` (e.g. `Team_AbilityGroup_Party_Level5`,
  `ActivityAbility_EffigyChallenge_V5_AssistBuff_Level1`). `attach_ability_groups` skips each with
  one warning per world, so those galleries start and stop with only their known groups applied,
  while the four gallery `ScriptLib` calls still answer 0.
- **Why server-side:** official resolves each name through the server's ability group configs
  (`JsonConfigMgr::findAbilityGroupConfig` in hk4e-sources) and sends the client only the
  resulting abilities; the pack's `BinOutput/AbilityGroup` holds 71 files (the server group file
  `AbilityGroup_Other_Server.json` among them) and none of these names. `unknown` whether another
  7.2 client file holds them: search the client's ability group data for one missing name to
  settle it.
- **Packets:**
  - `GalleryStartNotify` (down, 21594) and `GalleryStopNotify` (down, 20042): the `gallery_id`
    whose row's lists were just added or removed.
  - `AbilityChangeNotify` (down, 3232): `entity_id` and `ability_control_block`
    (`ability_embryo_list` of `ability_id`, `ability_name_hash`, `ability_override_name_hash`),
    sent for the player's team entity and each avatar right after a gallery start, after its stop,
    and after each Lua `AttachGalleryAbilityGroup`, `DelGalleryAbilityGroup` or team variant.
  - `SceneTeamUpdateNotify` (down, 1144) `scene_team_avatar_list[].ability_control_block`, as a
    cross-check when the team changes during the gallery.
- **Derivation:** diff each entity's embryo list before and after the change: the embryos added on
  the team entity are the team list's groups' `targetAbilities`, those on the avatars the avatar
  list's. One gallery whose list has a single name gives that group alone; a list of several
  needs a gallery or a selectable index that adds one name at a time to split them. Resolve
  `ability_name_hash` by hashing every ability name in the 7.2 client's `BinOutput/Ability`
  configs. `targetTalents` (dynamic talents) leaves no direct trace in these packets, so it stays
  a guess.
- **Recoverable:** partial (target abilities whose hashes resolve; talents guess only).
- **Recorded:** `[11-22-2026]` plans 044 and 051, `feat/script-gallery-ability-bindings`.
- `[11-30-2026]` The next pack's server group file defines 44 groups the pack lacked, 42 of them
  gallery names (the ley line challenge, Teyvat dispatch and rescue, Imaginarium Theater and
  The Grey ones among them); 364 of the 575 gallery names stay undefined and are skipped as
  before (CMB-98 built on it). A gallery listing two missing names (93002 to 93008:
  `DynamicAbility_Team_AbilityGroup_ForbidIdle` with `AbilityGroup_PhotoGraphV72_WarmSource_Team`)
  needs a second gallery naming one of them alone to split its three abilities.
- [12-02-2026] CMB-97, CMB-98: the pack's server group file defines 12 more groups, the area
  group `DynamicAbility_IceCreature_V7_2_Team` and 11 gallery names:
  `AbilityGroup_PhotoGraphV72_WarmSource_Team`, `AbilityGroup_V5_0_NatlanTourParkour`,
  `Ability_Scene_5_0_ArcLight_Challenge`, `ActivityAbility_WQ_Ending_5_5_Stage1_AvatarBuff`,
  `ActivityAbility_WQ_Ending_5_5_Stage2_AvatarBuff`, `DynamicAbility_Bannish_Widget`,
  `DynamicAbility_EnergyChallenge_7_0_Team`, `DynamicAbility_Team_AbilityGroup_ForbidIdle`,
  `DynamicAbility_YZTD_Boss_Stage_2`, `LevelAbility_V5_2_Flamingo_WindZoneCreateForbid` and
  `TeamAbility_Natsaurus_Tribe_Visa`. 348 of the 575 gallery names stay undefined. Both names
  galleries 93001 to 93010 list are now defined, so their pair needs no split. No
  `ActivityAbility_EffigyChallenge_V5_*` group is defined yet (FEA-246) (`docs/wave77-unblocks`).
- [12-02-2026] Recount on the live pack: 335 of the 575 gallery names stay undefined, 240 are
  defined. Counted as the distinct non-empty names across the four lists of every
  `GalleryExcelConfigData` row, against every entry with an `abilityGroupTargetType` in any
  `BinOutput/AbilityGroup` file of the pack (the set `AbilityGroupTable` loads).
- [12-02-2026] FEA-246 needs none of these names: the pack defines all 14 room skill groups
  `EffigyChallengeV2SkillExcelConfigData` names, and its V2 galleries list no ability groups. The
  five `ActivityAbility_EffigyChallenge_V5*` names (`ActivityAbility_EffigyChallenge_V5` and
  `_AssistBuff_Level1` to `_Level4`) are listed only by the V5 galleries 77400 to 77403, and none
  is defined.
- [12-02-2026] Unobtainable, closed for those five names: galleries 77400 to 77403 belong only to
  activity 5188, Specially-Shaped Saurian Search, a limited 4.6 event that never reruns (Fandom
  wiki). The other effigy V5 activity, 5245 (On the Trail of Behemoths, a limited 5.3 event),
  lists no ability group in its galleries 81101 to 81104. No catalogue feature waits on them.

### Char amusement overall server fields

- **Plans:** `062_FEATURE_ACTIVITY.md` (`dungeon_context.rs`' `start_char_amusement`),
  `051_WORLD_PLAY.md` (`multistage/char_amusement.rs`' `CharAmusementContext::new`),
  `017_RESOURCES_TABLES.md` (`excel/char_amusement.rs`).
- **Missing:** two columns of official `ActivityCharAmusementOverallExcelConfig`: `dungeon_id`
  (the dungeon `createActivityDungeon` makes) and `level_list` (the pool a `STAGE_TYPE_RANDOM`
  stage draws `randomLevelCount` levels from, by each level's `weight`, never two of one gallery
  type). The 7.2 row and AstaPS-Resource's carry neither; their unnamed list (`DLNEDPNJPCH` in
  7.2) holds the schedule's stage ids. The dungeon is derived instead (062), and a random stage
  (5 and 10) is refused, so `CharAmuse_Main.lua` never runs one.
- **Why server-side:** official reads both from its own `txt` copy of the overall table
  (hk4e-sources `checkCharAmusementOverallConfig`, `rewriteCharAmusementOverallConfig`); the
  client only shows the stage list.
- **Packets:**
  - `MultistagePlayInfoNotify` (down, 23302): `char_amusement_info.level_id` for each preview of a
    random stage run (stage 5 of schedule 5099, 10 of 5141), during dungeon 5311 or 5312.
  - `PlayerEnterSceneNotify` (down): the scene id entered from the draft of each schedule's
    stages gives `dungeon_id` through `DungeonExcelConfigData.sceneId`.
- **Derivation:** `dungeon_id` is the `DUNGEON_CHAR_AMUSEMENT` dungeon of the entered scene, one
  packet set per schedule. The pool is the union of every level id carried in random runs, many runs
  per schedule; the weights stay the level rows' own.
- **Recoverable:** partial (`dungeon_id` full; the pool only as complete as the runs seen).
- **Recorded:** `[11-22-2026]` plans 051, 053 and 062, `feat/script-multistage-char-amusement-bindings`.
- [12-02-2026] Unobtainable: a limited event that never reruns; WLD-346 and FEA-249 stay `blocked:`
  with that reason.
### Fungus fighter opening execs

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `fungus_fighter.rs`).
- **Missing:** the `NewActivityExec` rows of activity 2017 (`FUNGUS_FIGHTER`) whose
  `NEW_ACTIVITY_ACTION_OPEN_FUNGUS_FIGHTER_FUNGUS_CAMP`, `..._FUNGUS_PLOT`, `..._FUNGUS_TRAINING`
  and `..._FUNGUS_CALTIVATE` actions open each capture camp, plot stage, training stage and
  cultivation, and the `NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE` rows that register each
  camp's group link bundle (`groupLinkId`, 20170101 to 20170105 in 7.2), and when each runs.
  Without them a camp or stage opens on its row's `unlockDay` of the schedule (agent pick), the
  camp's bundle groups registering that day, and cultivation never opens.
- **Why server-side:** official `FungusFighterActivity::execAction` runs them from the server's
  activity exec table; the 7.2 pack has no exec table, only each row's `unlockDay`.
- **Packets:**
  - `ActivityInfoNotify` (down, 3191) and `GetActivityInfoRsp` (down, 26746) for activity 2017:
    `FungusFighterDetailInfo` (field 1343 in 7.2) `plot_stage_detail_list` and
    `training_dungeon_detail_list` with `is_open`, on each day of the schedule.
  - `GroupLinkChangeNotify` (down, 22695) and the login's `GroupLinkAllNotify` (down): the
    camps' bundles as registered.
- **Derivation:** the first day each stage's `is_open` turns true is its exec's day; the first
  day a camp's bundle shows in the group link notifies is its registration day. One login per
  day of a schedule.
- **Recoverable:** partial (stage and camp bundle days full; cultivation opening guess only).
- **Recorded:** `[11-22-2026]` plans 053 and 062, `feat/script-fungus-fighter-bindings`.
- [11-30-2026] plan 062 (FEA-267): the pack's server cond overlay holds the cultivation execs
  (conds 2017301 to 2017310, `..._FUNGUS_CALTIVATE` params 1 to 10), and they now run, so
  cultivation opens as official. Camps and stages still open on their rows' `unlockDay`.
- [12-02-2026] Unobtainable: activity 2017 is a limited event that never reruns; FEA-266 stays
  `blocked:` with that reason.

### Roguelike dungeon weights

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Roguelike runs and the rogue diary start", "Roguelike
  cards and curses"), `053_SCRIPT_LIB.md` (`open-shen-script-feature-activity`'s `roguelike.rs`).
- **Missing:** official `RoguelikeDungeonWeightExcelConfig`: per row `id`, `stage`, `level`,
  `dungeon_id`, `weight`, `revise_level_id`, the card pools (`normal_card_pool_id`,
  `elite_card_pool_id`, `elite_hard_card_pool_id`, `shop_card_pool_id`, `boss_card_pool_id`),
  `curse_pool_id`, `shop_curse_prob`, `trap_curse_prob`, `refresh_card_cost`, and the gadget
  counts (`trap_count_range` and `trap_group_id`, `breakages_*`, `blast_bucket_*`, `byobu_*`,
  `guard_count_range` and `guard_point_tag`). Official `randomDungeonIdByStageAndLevel` picks a
  stage level's dungeon by `weight` from it, `constructDungeon` refuses without it, and
  `getCellCardDepotId` and `getRoguelikeDungeonCurseDataPair` read it. Without it no roguelike
  dungeon is entered: `EnterRogueCell`, `SetRogueCellState`, `EnterRogueDungeonNextLevel` and
  `DoRoguelikeCardGachaByLua` answer -1, `GetRogueCellState` 0, and
  `TriggerRoguelikeCurseByLua` 0 with no curse triggered.
- **Why server-side:** no 7.2 client excel carries it: of the `Rogue*` and `Roguelike*` tables
  in the pack and in AstaPS-Resource, none maps a stage level to its dungeon or a dungeon to its
  card and curse pools, and no reference server loads it.
- **Packets:**
  - `PlayerEnterSceneNotify` (down, 27748, mapped): sent right after
    `RoguelikeSelectAvatarAndEnterDungeonReq` (9347) for level 1, or after a level's
    `EnterRogueDungeonNextLevel` for the next. Its `scene_id`, 47001 to 47010, maps one to one to
    `dungeon_id` 3017 to 3026 through `DungeonExcelConfigData.sceneId`.
  - `RoguelikeDungeonActivityDetailInfo` in `GetActivityInfoRsp` (down, `ActivityInfo` 1468): the
    stage records after each level.
  - Not in the packets: `EnterRoguelikeDungeonNotify` (the dungeon's weight row, revise level,
    refresh cost and cells) and `RoguelikeCardGachaNotify`; the 7.2 client has no such message (009
    12-01), and no 7.2 message is known to carry a card draw (009 12-03).
- **Derivation:** each entry gives one `(stage, level) -> dungeon_id` from the mapped
  `PlayerEnterSceneNotify` now, the stage and level being the ones the recorder entered; the row
  id and `revise_level_id` have no 7.2 message to come from. `weight`
  needs enough entries per stage level to estimate the split. The card pool ids stay a guess
  (only drawn cards show); the curse and gadget counts need many packet sets per dungeon.
- **Recoverable:** partial (the pack carries the row ids, dungeons and weights; pools and counts
  estimates; revise levels not, as the 7.2 client has no message carrying them).
- **Recorded:** `[11-22-2026]` plans 053 and 062, `feat/script-roguelike-rogue-diary-bindings`.
- [11-30-2026] plan 062 (FEA-283): official 3.4 data holds the run's columns, one dungeon per
  stage level at weight 100 (stages 1 to 5, levels 1 and 2, dungeons 3017 to 3026). The pack
  carries those ten rows as `Server/RoguelikeDungeonWeight.json` (`id`, `stage`, `level`,
  `dungeonId`, `weight`), which resources reads; without it a stage start is refused. The card
  pools, curse pool and gadget counts are not in it and wait on the cell runtime, not built.
  stage level at weight 100 (stages 1 to 5, levels 1 and 2, dungeons 3017 to 3026). Resources
  reads them from the optional `Server/RoguelikeDungeonWeight.json` (`id`, `stage`, `level`,
  `dungeonId`, `weight`), which no pack carries yet (the next pack will); without it a stage
  start is refused. The card pools, curse pool and gadget counts wait on the cell runtime, not
  built.
- [12-01-2026] plan 062 (FEA-283): the cell runtime is built from the 7.2 client's cell,
  sequence, cell weight, monster pool and token tables, so the room calls answer from a run once
  the weight rows are in the pack. Still missing for the cards, curses and traps, which are not
  built: the weight row's card pools, `curse_pool_id`, `shop_curse_prob`, `trap_curse_prob`,
  `refresh_card_cost` and gadget counts, and official `RogueCardPoolData` (each card pool's
  cards and weights). Official 3.4 data holds all of them.
- [12-01-2026] plan 062 (FEA-283, "Roguelike cards and curses"): the cards, curses and trap
  disable are built and read these optional columns, which the next pack needs from official 3.4
  data. Without them no depot has cards and no curse triggers:
  - `Server/RoguelikeDungeonWeight.json`, each of the ten rows: `normalCardPoolId`,
    `eliteCardPoolId`, `eliteHardCardPoolId`, `shopCardPoolId`, `bossCardPoolId`,
    `cursePoolId`, `shopCurseProb` and `refreshCardCost` (`[item, count]`). Official 3.4: stage
    1 pools 1 to 5, stage 2 6 to 10, stage 3 11 to 15, stages 4 and 5 16 to 20; curse pool 1
    (stage 5: 2); `shopCurseProb` 20 (stage 5: 50); `refreshCardCost` `[132, 120]`.
    `trapCurseProb` (official 25) and the gadget counts are not read: official never reads the
    first, and the gadgets are not built.
  - `Server/RoguelikeCardPool.json`, new: official `RogueCardPoolData`, every row with `id`,
    `cardPoolId`, `cardType`, `prob`, `cardId` and `weight` (pools 1 to 20).
  - `ExcelBinOutput/RoguelikeCardExcelConfigData.json`: official's server-only `stackLimit`,
    `exclusiveGroupId`, `relatedGroupId` and `relatedAddWeight` on each card row; the 7.2 rows
    otherwise match official 3.4's.
  - `ExcelBinOutput/RoguelikeCursePoolExcelConfigData.json`: official `RogueCursePoolData`'s
    `weight` per row (rows 1 to 10: 10, 5, 10, 20, 10, 10, 10, 10, 25, 15).
  - `ExcelBinOutput/RogueStageExcelConfigData.json`: official `ssrMaxRandCount` (14 on every
    stage).
- [12-01-2026] Filled: the pack carries every column listed above, all official 3.4: the ten
  weight rows' card pools, curse pool, `shopCurseProb` and `refreshCardCost`,
  `Server/RoguelikeCardPool.json` (1,211 rows, pools 1 to 20), the cards' four server-only
  columns, the curse pools' `weight` and the stages' `ssrMaxRandCount`.
- [12-01-2026] 009, `fix/proto-v72-roguelike-detail-artistry-open`: the packets list drops
  `EnterRoguelikeDungeonNotify` and `RoguelikeCardGachaNotify`, which the 7.2 client lacks; a
  draw shows in `DoRoguelikeDungeonCardGachaRsp` (29382) and the stage records from the
  detail, now mapped at `ActivityInfo` 1468.
- [12-02-2026] Not a blocker: the pack carries every column (the 12-01 line); PRO-178 no longer
  names this entry.
- [12-03-2026] 009 12-03: the packets list drops 29382, which is the quest reply
  `QuestMutualContinueRsp`, not a card draw.
- [12-03-2026] plan 062 (FEA-283, "Roguelike spring heal and room gadgets"): the doors and
  operators are built from the 7.2 client's gadget, gadget rotation and cell tables. The guards,
  traps, breakages, blast buckets, screens and balls are not built; they would read the weight
  rows' `guardCountRange` and `guardPointTag`, `trapCountRange` and `trapGroupId`, and the
  `breakages*`, `blastBucket*` and `byobu*` pairs, plus official `RogueGadgetWeightData`, none of
  which the pack carries. Official 3.4 data holds them all (guards: rows 3 and 4 tag 32 for 2
  to 3, rows 5, 6 and 10 tag 32 for 3 to 5, row 7 tag 256 and row 8 tag 16 for 4 to 5, row 9 tag
  256 for 3 to 5, rows 1 and 2 none).

### Rogue diary card pools

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Rogue diary dungeon runtime"; resources'
  `excel/rogue_diary.rs`).
- **Missing:** official `RogueDiaryCardDepotExcelConfig` (per row `id`, `depot_id`, `buff_id`,
  `buff_type` 1 R or 2 SR, `weight`) and `RogueDiaryStageExcelConfig.card_depot_id`, the depot
  each stage draws from. Official `randNextRoundCardInfo` draws a round's offered cards from the
  stage's depot by `weight`; without a depot no card is offered, so the entry and the repair can
  only take no card.
- **Why server-side:** the 7.2 client carries `RogueDiaryBuffDataExcelConfigData` (each card's
  look and effect) and `RogueDiaryCardWeightExcelConfigData` (the SR count weights), but no table
  that lists which cards a stage's depot holds, and its stage rows have no depot column.
- **Packets:**
  - `RogueDiaryRepairInfoNotify` (down, unmapped in 7.2): `stage_id` and `rand_card_list` after a
    start and after each round's repair, the cards one draw offered from that stage's depot.
  - `RefreshRogueDiaryCardRsp` (down, unmapped): `rand_card_list` after a redraw, from the same
    depot.
- **Derivation:** the union of the cards drawn for a stage gives its depot's cards; each card's
  type is its `RogueDiaryBuffDataExcelConfigData` `type`. Weights need many draws per stage.
- **Recoverable:** partial (the depot's cards and types; weights an estimate), once the notifies'
  7.2 command ids are recovered.
- [12-01-2026] plan 062 (FEA-283): official 3.4 data holds the depot rows (depots 601 to 604,
  every card at weight 10) and stage 1 to 4's depots 601 to 604. Resources reads them from the
  optional server-only `Server/RogueDiaryCardPool.json` (`id`, `depotId`, `buffId`, `buffType`,
  `weight`) and the stage rows' `cardDepotId` column, which no pack carries yet (the next pack
  will).
- [12-01-2026] Filled: the pack carries `Server/RogueDiaryCardPool.json` (88 rows, official 3.4's
  depots 601 to 604) and stages 1 to 4's `cardDepotId`.
- [12-01-2026] 009, `fix/proto-v72-roguelike-detail-artistry-open`: the 7.2 client has no such
  message as `RogueDiaryRepairInfoNotify`, nor any other message holding `RogueDiaryAvatar`, so
  the depots stay the official 3.4 rows the pack carries.

### Hide and seek skill gallery indexes

- **Plans:** `062_FEATURE_ACTIVITY.md` (`hide_and_seek.rs`' `skill_gallery_indexes`),
  `053_SCRIPT_LIB.md` (`GetHideAndSeekPlayerSkillList`), `017_RESOURCES_TABLES.md`
  (`excel/hide_and_seek.rs`).
- **Missing:** official `HideAndSeekSkillExcelConfig.gallery_ability_group_index`, the index into
  the map gallery's `selectableAbilityGroups` each skill attaches (official
  `skill_to_ability_group_map`, read by `getSkillGalleryIndex`). Without it
  `GetHideAndSeekPlayerSkillList` answers `{}`, so `HideAndSeek_Gallery_V3.lua`'s
  `LF_Init_Player_Skill` attaches no skill ability group to anyone.
- **Why server-side:** the 7.2 `HideAndSeekSkillExcelConfigData` rows and AstaPS-Resource's carry
  `id`, `skillCategory`, `skillSubCategory`, `isDefault`, `skillID` and `order`, no index; official
  reads it from its own `txt` copy (hk4e-sources `rewriteHideAndSeekSkillExcelConfig`).
- **Packets:**
  - `AbilityChangeNotify` (down, mapped): each avatar's embryos after the hide stage starts
    (`MultistagePlayInfoNotify` with `hide_and_seek_info.stage_type` 3), one per player of a
    round.
  - `MultistagePlayInfoNotify` (down, 23302): `hide_and_seek_info.hunter_uid` and
    `hider_uid_list` tell each uid's camp; `map_id` names the gallery (017's map row).
- **Derivation:** the ability names added to a hunter's avatar in that notify, matched against the
  map gallery's `selectableAbilityGroups` (each group's `targetAbilities` in
  `BinOutput/AbilityGroup`), give the indexes of the hunter's three default skills, likewise for
  a prey; one round per camp covers the defaults, and one per selected skill the rest. A weaker
  derivation without packet sets: the `*_SwitchSkill_*` ability of each group names the skill's
  `skillID` in `ConfigAbility_Activity_HideAndSeek_V3.json` (for some groups only).
- **Recoverable:** full for the default skills from packet sets; partial from the client alone.
- **Recorded:** `[11-22-2026]` plans 053 and 062, `feat/script-hide-and-seek-bindings`.
- [11-30-2026] WLD-386: the official 3.4 server rows carry the index of all 14
  `HideAndSeekSkillExcelConfigData` rows (ids and skill ids as 7.2's): 1 to 14 take 1, 2, 0, 3,
  4, 5, 7, 8, 6, 9, 10, 11, 12, 0. The next pack seeds them as `galleryAbilityGroupIndex`; no
  packet set is needed for the 3.4 table. The v4 table's skills (q207 picks) have none: a pick
  takes the index of the 3.4 row with its `skillID` and camp, else its slot's default (agent),
  so the six v4-only skill ids stay unrecovered.
- [11-30-2026] WLD-386, q207: the six v4-only skill ids are 20532, 20533, 20534, 20538, 20539 and
  20541; a player who picks one gets the slot default's ability group, not the card's, until q207
  is confirmed and a packet set of such a pick gives its index.
- [11-30-2026] The pack seeds `galleryAbilityGroupIndex` on the 3.4 table's 14 skills. Still
  missing: the six v4-only skill ids.
- [12-02-2026] Unobtainable: a limited event that never reruns; FEA-275, WLD-347 and WLD-386 stay
  `blocked:` with that reason.

### Tower defense controller scripts

- **Plans:** `051_WORLD_PLAY.md` (`multistage/mechanicus.rs`, the unbuilt chess kind),
  `053_SCRIPT_LIB.md` (`open-shen-script-world-play`'s `tower_defense.rs`), `062_FEATURE_ACTIVITY.md`
  (the unbuilt `CHESS` kind).
- **Missing:** nothing. The pack carries the official bodies of `Common/TowerDefense_Challenge`,
  `Common/V2_0/TowerDefense_Challenge_V2.0` and `Common/V2_6/TowerDefense_Challenge_V3.0`, with
  their gear, monster and wave modules, which the main groups of the 15
  `DUNGEON_THEATRE_MECHANICUS` dungeons (7000 to 7013 and 57; scenes 42001 to 42014 and 50030),
  the 12 `DUNGEON_CHESS` dungeons (7400 to 7411; scenes 45000 to 45012) and the eight
  `DUNGEON_IRODORI_CHESS` dungeons require. They init the mechanicus (type 1), chess (type 5) and
  Irodori chess (type 6) plays on their group's load, and every tower defense name they call is
  bound; 051's mechanicus, chess and Irodori chess plays run on them.
- **Why server-side:** shared server Lua that group scripts `require`; no client file carries it.
- **Packets:**
  - `MultistagePlayInfoNotify` (down, 23302): `play_type` 1 or 5, each stage's `stage_type`,
    `duration` and `stage_index`, and `mechanicus_info` (field 408: `stage`, `round`,
    `player_list`, `monster_list`) or the chess detail, from the dungeon entry to the settle.
  - `MultistagePlayStageEndNotify` (down, 9751) and `MultistagePlayEndNotify` (down, 26192): the
    stage and play ends.
  - `FoundationNotify` (down, 27524): the foundations the module creates (`CreateFoundation` and
    `CreateFoundations`), by gadget.
  - `InBattleMechanicusBuildingPointsNotify` and the `Chess*` notifies (down, unmapped in 7.2):
    building points after each kill, build and card, once their command ids are recovered.
- **Derivation:** the stage sequence and durations give the module's stage loop; the play
  index, rounds and initial points come from the first info notify and the group's `defs`. One
  packet set per map, more for each card and gear branch.
- **Recoverable:** not needed; the packets above would only check the plays against the
  modules.
- **Recorded:** `[11-22-2026]` plans 051, 053 and 062, `feat/script-tower-defense-bindings`.
- `[11-22-2026]` The Irodori chess modules are empty too: `V2_6/TowerDefense_Challenge_V3.0`,
  `_Gear_V3.0`, `_Monster_V3.0`, `_MonsterWaveConfig_V3.0` and `_SpecialGears_V3.0`, required
  by the groups of the eight `DUNGEON_IRODORI_CHESS` dungeons (7500 to 7507; scenes 45013 to
  45020, groups `2450xx001` to `2450xx005`). No script inits type 6 or calls the six Irodori chess names. Record
  `MultistagePlayInfoNotify` with `play_type` 6 and `irodori_chess_info` (field 1258), and
  `FoundationNotify`, as above (053 batch 20, `feat/script-irodori-fleur-fair`).
- `[11-27-2026]` 062's `CHESS` kind (FEA-345, `feat/feature-activity-chess-dungeons`) keeps the
  level, finished maps and map unlocks; a won chess dungeon reaches it only through the play's
  settle (official `ChessMultistagePlay::onDungeonSettle`), so the same packet set also shows the
  activity's `chess_info` before and after a settle: the map joining the finished list, the teach
  flag and the exp (the settle's reward items, virtual 129 and 130).
- `[11-30-2026]` 051's chess play (type 5) and 062's settle are built on the assumed module
  (WLD-388, FEA-345, `feat/activity-kinds-b`): a packet set also checks the play's
  `chess_info` (round, total round, escapes, each player's building points) against the level's
  `initialBuild` and `homeHP`, and the 0.6 co-op factor on a two-player kill's points. The
  settle's exp still waits on the exhibition settle scores (entry "Exhibition keys, series and
  displays").
- `[11-30-2026]` The pack now carries the bodies: `Common/TowerDefense_Challenge` inits type 1,
  `Common/V2_0/TowerDefense_Challenge_V2.0` type 5 and `Common/V2_6/TowerDefense_Challenge_V3.0`
  type 6 on its group's load, with the gear, monster and wave modules beside them, and every
  tower defense name they call is bound. Nothing in this entry is missing any more; 051's
  mechanicus stages and values (WLD-387) and Irodori chess play (WLD-389) are checked against
  these scripts.
- `[12-03-2026]` The entry above is reworded to match: nothing is missing. 051's mechanicus
  settle (kills, difficulty and its two watchers) and the chess settle's tower count run on these
  modules (`feat/world-play-tower-defense-settles`).

### Fleur fair dungeon params and section execs

- **Plans:** `051_WORLD_PLAY.md` (the fleur fair kind), `053_SCRIPT_LIB.md`
  (`open-shen-script-world-play`'s `fleur_fair.rs`), `062_FEATURE_ACTIVITY.md` (the unbuilt
  `FLEUR_FAIR` kind).
- **Missing:**
  - `FleurFairDungeonExcelConfigData`'s two server columns: the gallery weights (one gallery id
    to weight map per room, official `getFleurFairDungeonGalleryWeightVec`) and the ability
    groups (one id list per `energyGradeList` entry, `getFleurFairDungeonAbilityGroupMap`).
    Official `FleurFairActivity::initDungeonParam` draws a gallery per room and a group per
    grade from them and refuses without them, so no type 2 play is ever inited here.
  - The `NewActivityExec` rows of activity 2003 (`NEW_ACTIVITY_FLEUR_FAIR`):
    `NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON` and
    `NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION` (its section id), and when each runs.
    Without them no section opens, so `GetFleurFairDungeonSectionId` answers 0.
  - The body of `Common/WindFlora_Main`, required by group 235800001 of dungeon 5310 (scene
    35800); the pack holds a placeholder line. It is the only script
    that would init type 2 and call the seven fleur fair names.
- **Why server-side:** the 7.2 row and AstaPS-Resource's carry only the client columns
  (`energyGradeList`, `initialEnergy`, `energyLimit`, `miniGameList`, `openDay`); official reads
  the rest from its own `txt` copy (hk4e-sources `ActivityFleurFairExcelConfigMgr`). The exec
  table and the shared Lua are server files.
- **Packets:**
  - `GetActivityInfoRsp` (down, 26746) and `ActivityInfoNotify` (down, 3191) for activity 2003:
    `fleur_fair_info` (field 362) `is_dungeon_unlocked` and `dungeon_section_info_map`
    (`is_open`, `open_time` per section), on each day of a schedule.
  - `MultistagePlayInfoNotify` (down, 23302) in dungeon 5310: `play_type` 2, each stage's
    `stage_type` (4 gallery, 5 boss, 6 preview), `stage_index` and `duration`.
  - `GalleryStartNotify` (down, 21594) in dungeon 5310: the gallery of each gallery stage.
  - `AbilityChangeNotify` (down, 3232): the ability groups the avatars gain as the buff energy
    passes each grade (100, 200 and 300 in 7.2).
- **Derivation:** a section's open day is the first day its `is_open` reads true, the unlock
  the first day `is_dungeon_unlocked` does; one login per day of a schedule. Each run gives one
  gallery per room in stage order; the weights need many runs per section. Each grade's group
  is the one added as it is passed; its pool needs many runs. The module's stage loop follows
  the stage sequence, its energy rules stay a guess.
- **Recoverable:** partial (open days and gallery and group pools full; weights estimates; the
  Lua guess only).
- **Recorded:** `[11-22-2026]` plans 051, 053 and 062, `feat/script-irodori-fleur-fair`.
- [11-23-2026] Both tables have a home. The exec rows go in the optional
  `Server/NewActivityExec.json`, official `NewActivityExec` with the activity day each ran on:
  `[{"activityId": 2003, "openDay": 1, "type":
  "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION", "param": ["1"]}]` (017 `server/activity_exec.rs`); an activity the excel lacks, day 0 or a
  repeated row fails the load. The two columns go on the excel row as `galleryWeights` (per room,
  `{"<galleryId>": <weight>}`) and `abilityGroups` (per `energyGradeList` entry, an id list),
  one non-empty pool per grade or the load fails (017 `excel/fleur_fair.rs`). 062's
  `latest_dungeon_section` reads the open section execs and 053's
  `GetFleurFairDungeonSectionId` moved to script-feature-activity to answer it; the unlock exec,
  the two columns and `Common/WindFlora_Main` still have no reader, as no fleur fair kind or type
  2 play is built (`feat/resources-home-group-and-fleur-fair-overlays`).
- [11-30-2026] The exec half is filled: the live pack carries activity 2003's official cond rows,
  whose meet execs unlock the dungeon (2003401), open the sections (2003301 to 2003304) and the
  minigames (2003201 to 2003212) and close the content (2003402); 062's `FLEUR_FAIR` kind runs
  them (FEA-279), the day exec rows still opening sections by their day beside them. The pack's
  day exec rows for 2003 unlock and open on their day alone, looser than the conds' quest
  gates, so the next pack can drop them. Still missing: the two dungeon columns (official 3.4
  data carries them for sections 1 to 4, a pack change) and `Common/WindFlora_Main` (051's type
  2 play, WLD-349) (`feat/activity-kinds-d`).
- [11-30-2026] WLD-349: the pack carries both columns on activity 2003's four sections, the
  section execs and `Common/WindFlora_Main`, so nothing here is missing; 051's type 2 play, which
  reads them, is not built.
- `[11-30-2026]` 051's fleur fair play (type 2, WLD-349) runs the pack's `Common/WindFlora_Main`
  and draws from the two dungeon columns. The pack's `ActivityAbilityGroupExcelConfigData` rows
  13 to 26 (activity 2003) carry official 3.4's server column `abilityGroup`, each naming a group
  of the pack's `AbilityGroup_Activity_FleurFair.json`, so the boss stage gives its groups.
### Death zone and regional play configs

- **Plans:** `053_SCRIPT_LIB.md` (`open-shen-script-feature-exploration` `regional_play.rs`),
  `069_FEATURE_EXPLORATION.md` (`regional_play`, not built).
- **Missing:** the rows of the regional plays newer than 3.4. The live pack holds official 3.4's
  `death_zone/ConfigDeathZone.json` (per zone `id`, `isDefaultOpen`, `level`, `groupList`,
  `polygonList`) and `regional_play/ConfigRegionalPlay.json` (per play name `playType`
  `DeathZone`, `LightStone` or `MichiaeMatsuri`, `modeType`, `bindScene`, `bindPolygonType`,
  `defaultConfigId`, `varList` of `varType`, `initValue` and `isCanBeResetAfterRespawn`,
  `playStatusSGV`, `abilityGroupNameList`, `isTeam`, and per type its erosion, dark pressure,
  crystal or energy SGV names and `offeringID`) as `Server/ConfigDeathZone.json` and
  `Server/ConfigRegionalPlay.json`. Its `DirtyWater` and `MoonFatigue` rows carry only their play
  and var types: what starts each (`bindScene` or `bindPolygonType`), the vars' `initValue`,
  `abilityGroupNameList`, `isTeam` and the official maximums are missing.
  `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration` `death_zone.rs`,
  `regional_play.rs`).
- **Missing:** official `death_zone/ConfigDeathZone.json` (per zone `id`, `isDefaultOpen`,
  `level`, `groupList`, `polygonList`) and `regional_play/ConfigRegionalPlay.json` (per play name
  `playType` `DeathZone`, `LightStone` or `MichiaeMatsuri`, `modeType`, `bindScene`,
  `bindPolygonType`, `defaultConfigId`, `varList` of `varType`, `initValue` and
  `isCanBeResetAfterRespawn`, `playStatusSGV`, `abilityGroupNameList`, `isTeam`, and per type its
  erosion, dark pressure, crystal or energy SGV names and `offeringID`). Official seeds each
  player's death zone map from the first, finds a group's zone through `groupList` and the zone a
  player stands in through `polygonList`, and creates the plays and their vars from the second.
  Without them `GetDeathZoneStatus` and `ChangeDeathZone` answer -1, `GetRegionalPlayVarValue`
  0.0, the var writes and `SetDarkPressureLevel` -1, and no death zone notify is sent; the 328
  scene 3 groups that read or switch a zone act as if none covered them
  (`V3_0/DeathFieldStandard` logs that its group has no death zone and returns).
- **Why server-side:** both are server JSON configs, in neither the 7.2 pack nor AstaPS-Resource
  nor CustomGCResources, and no reference server loads them. The zone ids and `polygonList` are
  client data, a recovery in 069 (`regional_play`); the client gives no `isDefaultOpen`, `level`,
  `groupList` or play config, which this entry covers.
- **Packets:**
  - `DeathZoneInfoNotify` (down, 6911): `death_zone_info_list` (6) of `id` (5) and `is_open` (6),
    the owner's whole map, on every scene entry and world join, and to the world after a switch.
    A login on a fresh account gives every zone id and its default.
  - `PlayerDeathZoneNotify` (down, 22687): `cur_death_zone_id` (1) each time the player crosses
    into another polygon's zone (0 outside every zone), while walking the polygons.
  - `ServerGlobalValueChangeNotify` (down, 21972), if group logic states reach the client this
    way (unverified): `SGV_DeathZoneState` on a group's monsters and gadgets, the group's zone
    state, set at its load and after each switch.
  - `RegionalPlayInfoNotify` (down, 7103): `play_name` (13), `play_type` (9), `is_enabled` (1),
    `is_in_region` (14) and `var_list` (4) of `type` (5), `value` (2), `base_value` (11) and
    `max_value` (15), when a play starts in its zone or scene (the Sumeru death zones, Michiae
    Matsuri's scene 7); `max_value` is the var's official maximum.
- **Derivation:** the login `DeathZoneInfoNotify` gives `isDefaultOpen` per zone id.
  `PlayerDeathZoneNotify` while walking the polygons confirms 069's polygon-to-zone mapping.
  Clearing a `V3_0/DeathFieldPlay` group shows which id closes, its `groupList` entry; the
  standard groups of that zone are those whose `SGV_DeathZoneState` follows the switch. `level`
  (1 to 3, `DeathRegionLevelExcelConfigData`) shows only in erosion values. The play config's names and
  var types come from `RegionalPlayInfoNotify`; its SGV names and limits stay a guess.
- **Recoverable:** partial (defaults, group lists, and each play's name, type, vars and value
  bounds from packet sets; the play config's SGV names, `offeringID` and
  `isCanBeResetAfterRespawn` guess only).
- **Recorded:** `[11-22-2026]` plans 053 and 069, `feat/script-death-zones-bindings`;
  `[11-23-2026]` plans 017, 053 and 069, `feat/resources-reward-plan-and-death-zone-overlays`
  (the zone config's overlay below).
- [11-23-2026] `death_zone/ConfigDeathZone.json` has a home: the optional
  `Server/ConfigDeathZone.json`, official's rows as they are, `[{"id": 330101, "isDefaultOpen":
  true, "level": 2, "groupList": [133301142], "polygonList": [330101]}]`; a row with only `id`
  and `isDefaultOpen` is enough (017 `server/death_zone.rs`). The login `DeathZoneInfoNotify` of
  a fresh account gives `id` and `isDefaultOpen`; `groupList` per zone comes from the switches as
  described above. A zone listed twice, or a group two zones list, fails the load. 069 seeds,
  saves and sends the owner's map and 053 reads and switches it; `level`, `polygonList` and
  `regional_play/ConfigRegionalPlay.json` still have no reader.
- [11-23-2026] Without the overlay, 069 matches the zones from the client polygons: one zone per
  `DeathZone` polygon (zone id = polygon id, `polygonList` that id), `groupList` the death field
  groups inside it alone, and every zone closed at level 0 as a placeholder, so no death field
  acts. A packet set replaces them through the overlay: the fresh account's login
  `DeathZoneInfoNotify` gives the real `isDefaultOpen` of each zone, `PlayerDeathZoneNotify`
  while walking checks the polygon-to-zone match 069 now walks too, and the switches give the
  group lists (above).
- [11-29-2026] The live pack now carries official 3.4's `regional_play/ConfigRegionalPlay.json` as
  `Server/ConfigRegionalPlay.json` (`MichiaeMatsuri` on scene 7, `LightStone` on scene 6,
  `DeathZone` on the `DeathZone` polygons) and its `death_zone/ConfigDeathZone.json` as
  `Server/ConfigDeathZone.json` (45 zones, one per 7.2 `DeathZone` polygon, each zone's
  `polygonList` its own id); 017 reads both and 069 builds the scene plays over them. Still
  missing: the rows of the plays newer than 3.4. The 7.2 client's abilities name two more var
  types, `DirtyWaterErosion` and `MoonFatigueValue`, whose plays (`playType`, `bindScene` or
  `bindPolygonType`, `varList` with `initValue`, `abilityGroupNameList`, `isTeam`) and var ids no
  file holds; those vars read 0 and every write is refused. Their packet set is the
  `RegionalPlayInfoNotify` above on entering the play's scene or region: name, type, var ids and
  starting values (`initValue` on a fresh account); the ability groups, `isTeam`, the value
  bounds and the play SGV names stay a guess (`feat/feature-exploration-regional-play-config`).
- [12-01-2026] The two newer plays have a home: `Server/ConfigRegionalPlay.json` rows `DirtyWater`
  (type 4100, var `DirtyWaterErosion` 4100) and `MoonFatigue` (type 6700, var `MoonFatigueValue`
  6700) load, the ids from the 7.0 and 7.1 client enums (7.2's not read). Still missing: what
  starts each (`bindScene` or `bindPolygonType`), the vars' `initValue`, `abilityGroupNameList`,
  `isTeam` and the official maximums; 069 caps dirty water at `CONST_VALUE_DIRTY_WATER_PARAM` slot
  0 and moon fatigue at 100 until a packet set of `RegionalPlayInfoNotify` at the cap settles them
  (`feat/feature-exploration-newer-regional-plays`).
- [12-02-2026] FEA-176: the live pack's `Server/ConfigRegionalPlay.json` carries the `DirtyWater`
  and `MoonFatigue` rows with their play and var types only. Still missing: what starts each, the
  vars' `initValue`, `abilityGroupNameList`, `isTeam` and the official maximums
  (`docs/wave78-unblocks`).

### Activity group loading execs

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `treasure_seelie.rs`,
  `channeller_slab.rs`, `summer_time.rs`).
- **Missing:** the `NewActivityExec` rows, and when each runs, of activity 5091
  (`TREASURE_SEELIE`, `NEW_ACTIVITY_ACTION_OPEN_TREASURE_SEELIE_REGION` with an open day, and
  whatever registers each region's group or its bundle 50910101 to 50910106), activities 2004 and
  5053 (`CHANNELER_SLAB`, `NEW_ACTIVITY_ACTION_OPEN_CHANNELLER_SLAB_STAGE` and `..._CLOSE_...`
  with a stage id) and activity 2005 (`SUMMER_TIME`, the base's
  `NEW_ACTIVITY_ACTION_LOAD_DYNAMIC_GROUP` or `..._REGISTER_GROUP_BUNDLE` with its group list).
  Without them a seelie region's group registers from its row's `openDay`, a slab stage's first
  camps from its chapter's `openDay`, and the summer time kind registers every float signal's
  group for the whole schedule while every other scene 4 event group stays unloaded (agent
  picks).
- **Why server-side:** official runs them from the server's activity exec table, which the 7.2
  pack does not carry; the client only sees their effects.
- **Packets:**
  - `ActivityInfoNotify` (down, 3191) and `GetActivityInfoRsp` (down, 26746) on each day of a
    schedule: `TreasureSeelieActivityDetailInfo` `region_data_list` `is_open`,
    `ChannelerSlabActivityDetailInfo` `stage_list` `is_open` and `open_time`,
    `SummerTimeDetailInfo` `stage_map` `is_open`.
  - `GroupLinkChangeNotify` (down, 22695) and the login's `GroupLinkAllNotify` (down): the
    seelie region bundles as registered.
  - `SceneEntityAppearNotify` (down, 4469): walking each candidate group's area (scene 4's event
    groups for 2005) under a running schedule; a group whose entities appear is loaded.
- **Derivation:** the first day a region's or stage's `is_open` turns true is its exec's day; the
  first day a bundle shows in the group link notifies is its registration day; the groups seen
  appearing under 2005 are its load list. One login per day of a schedule, one walk per group.
- **Recoverable:** partial (open days full; the summer time group list only as far as the walk
  covers).
- **Recorded:** `[11-22-2026]` plan 062, `feat/feature-activity-world-group-kinds`.
- [11-23-2026] Plan 062's slab detail (`feat/feature-activity-channeller-slab-detail`) adds
  activities 2004's and 5053's `NEW_ACTIVITY_ACTION_OPEN_CHANNELLER_SLAB_LOOP_DUNGEON_STAGE` (and
  `..._CLOSE_...`) and `NEW_ACTIVITY_ACTION_OPEN_CHANNELLER_SLAB_LOOP_DUNGEON` (with a loop dungeon
  index) to the missing execs. Without them the loop dungeon stage opens from its
  `ChannellerSlabLoopDungeonPreviewExcelConfigData` `openDay` and each loop dungeon from its
  `ChannellerSlabLoopDungeonExcelConfigData` `openDay` (agent picks). Packets: the same
  `ActivityInfoNotify` and `GetActivityInfoRsp` per day, `ChannelerSlabActivityDetailInfo`
  `loop_dungeon_stage_info` `is_open` and each `dungeon_info_list` entry's `is_open`, by
  `dungeon_index`. Derivation as above: the first day each turns true is its exec's day.
- [11-28-2026] Plan 062's treasure seelie region chests (`feat/watcher-battle-pass-activity-kinds-2`)
  count only the active region's chests: the earliest open region not yet done, open read off
  the same `openDay` stand-in, so a missing `OPEN_TREASURE_SEELIE_REGION` day also decides which
  region's chests finish it. The same `region_data_list` `is_open` per day recovers it.
- [11-29-2026] Sweep: Fleur Fair 2003's Stage A gallery groups, 133003788 (balloon 1001) and
  133001591 (fall 2001), are `dynamic_load` and no cond or day exec row of the live pack loads
  them, so the galleries cannot start though their common modules are in. A packet set of the
  activity's `SceneEntityAppearNotify` sightings of those groups names the exec that loads them.
- [11-30-2026] Not server data after all: official `BaseGallery::init` registers the gallery row's
  `groupId` list (7.2 client data) at the start and unregisters it at the end, which 051 now does
  (FEA-280); the galleries start from draft gadgets in groups 133003795 and 133001601, which the
  pack's official 2003 cond rows load (`feat/activity-kinds-d`).
- [12-02-2026] WLD-325, WLD-326, WLD-329 and WLD-335 no longer name this entry (the 11-30 line).
  WLD-331 and FEA-256 wait on the seelie, slab and summer time stage days, each a limited event that
  never reruns, so they stay `blocked:` with that reason.
- [12-03-2026] 062's treasure hunt V4 regions (FEA-377): activity 5174's region open exec is
  missing as the seelie's is, so each region's group registers, and its chests count, from its
  `TreasureHuntV4ExcelCongfigData` `openDay` (agent pick). The protocol has no 7.2 treasure hunt
  V4 detail, so the per-day `is_open` read above has no message to come from until it is mapped.

### Hunting bounty finish type and associated group

- **Plans:** `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration` `hunting.rs`).
- **Missing:** `HuntingMonsterExcelConfigData`'s `huntingFinishType` and
  `associatedMonsterGroupId`, absent from all 137 7.2 rows (every row reads `NONE` and 0).
  Official finishes a `HUNTING_FINISH_TYPE_TARGET_MONSTER` bounty on the bounty monster's death
  and a `HUNTING_FINISH_TYPE_ALL` one once every monster of its final group is dead; `NONE`
  never finishes. Official's final group also spawns every `HuntingClueMonster` row of
  `associatedMonsterGroupId` beside the bounty. Without the columns the server finishes every
  bounty on the kill (agent) and spawns the bounty alone.
- **Why server-side:** the 7.2 client's bounty row type has a finish type field, yet every row
  is blank, which official would never let finish: the client copy is stripped, so the values
  live only in the server's excel.
- **Packets:** per bounty monster config id (137), one chase to its end in its final group:
  - `HuntingRevealFinalNotify` (down, 7247): `hunting_pair` (11) of `refresh_id` and
    `monster_config_id`, `finished_group_id` (1); marks the chase reaching its final group.
  - `SceneEntityAppearNotify` (down, 4469): `entity_list` (2), each monster's `config_id` and
    `monster_id`, when the final group loads.
  - `LifeStateChangeNotify` (down, 7450): `entity_id` (10) and `life_state` (13) as each
    monster of the final group dies.
  - `HuntingSuccessNotify` (down, 23514): `hunting_pair` (4), when the bounty succeeds.
- **Derivation:** a final group whose appear list holds config ids of `HuntingClueMonster` rows
  besides the bounty gives `associatedMonsterGroupId` as those rows' shared `monsterGroupId`;
  none gives 0. `HuntingSuccessNotify` right after the bounty monster's death, with others of
  the group alive, gives `TARGET_MONSTER`; one only after the last monster of the group dies,
  killed after the bounty, gives `ALL`. One packet set per bounty config id.
- **Recoverable:** full (both columns, one chase per bounty).
- **Recorded:** `[11-22-2026]` plan 069, `feat/feature-exploration-hunting-rest`.

### Custom dungeon tables and stages

- **Plans:** `073_FEATURE_UGC.md` ("Custom dungeon script reads", not built), `053_SCRIPT_LIB.md`
  (`open-shen-script-feature-ugc` `custom_dungeon.rs`).
- **Missing:** official's custom dungeon config (`CustomDungeonExcelConfigMgr`: the brick and
  room tables, which bricks are coins, the official stages and the groups holding them) and the
  stages themselves (each `CustomDungeon`: `dungeon_id`, `dungeon_guid`, rooms of bricks and the
  `CustomDungeonSetting` of open rooms, start room, lives, coin limit, forbidden skills,
  arrive-finish and time limit). Official enters a player into one with `EnterCustomDungeonReq`
  or `TryCustomDungeonReq` and five `ScriptLib` names read it. Without them nobody enters a
  custom dungeon: `GetCurrentCustomDungeonParamVec` and `GetCustomDungeonOpenRoomVec` answer
  `{}`, `GetCurrentCustomDungeonForbidSkill` false, `GetCustomDungeonCoinNum` 0, and
  `EnterCustomDungeonOfficialEdit` 11057 in a dungeon scene.
- **Why server-side:** the stages are player-made content official kept in its UGC service and
  never shipped; no custom dungeon table is in the 7.2 pack, AstaPS-Resource or
  CustomGCResources, and no reference server loads one.
- **Packets:** none carries it on 7.2 today. Its numbering maps only `RemoveCustomDungeonRsp`
  and `CustomDungeonAbstract` of the custom dungeon commands. Were the menu reachable (073's
  in-game check), `EnterCustomDungeonRsp` and `CustomDungeonUpdateNotify` (down, unmapped) would
  carry a stage's `CustomDungeon` (`room_list` of bricks, `setting`) as the player enters it.
- **Derivation:** one packet set per stage gives its rooms, bricks and setting; the brick and
  room tables stay unknown beyond the ids seen.
- **Recoverable:** unknown. Settled by 073's in-game check of whether the 7.2 client still
  offers the custom dungeon menu; if it does not, nothing is recoverable.
- **Recorded:** `[11-22-2026]` plans 053 and 073, `feat/script-ugc-home-records`.
- [12-02-2026] Unobtainable: no 7.2 packet carries them; FEA-223 stays `blocked:` with that reason.

### Battle pass reward plans

- **Plans:** `064_FEATURE_SHOP.md` (`open-shen-feature-shop` `battle_pass/handlers.rs`, Reward
  plans).
- **Missing:** the reward plan a player holds per tier before choosing one, and whether official
  sends a plan in the notifies before the client's plan prompt is answered. Without plan options
  the 7.2 client shows an empty level track; nothing is sent today.
- **Why server-side:** a player's plan choice is server state, and official 3.4 predates plans,
  so no source shows the default official gives a new season.
- **Packets:** `BattlePassAllDataNotify` (down, 8477) at login with a season running and no plan
  ever chosen: `cur_schedule` field 2 (each option's fields 11, 7 and 3) and field 12;
  `BattlePassCurScheduleUpdateNotify` (down, 23165) as a new season opens: `cur_schedule` field 2
  and field 3; then `BattlePassSetRewardPlanReq` (up, 25062 per AstaPS) and its response after
  choosing a plan, to tell the default from a choice.
- **Derivation:** the options of a never-chosen account give the default plan per tier; one
  fresh account per season is enough, plus one choice to see which fields it changes.
- **Recoverable:** full for seasons live in the packets.
- **Recorded:** `[11-23-2026]` plan 064, `fix/feature-shop-battle-pass-blank`; `[11-23-2026]`
  plans 064 and 017, `feat/resources-reward-plan-and-death-zone-overlays` (the overlay below).
- [11-23-2026] `BattlePassSetRewardPlanReq` (25062) names a plan and no tier, so which tiers a choice
  changes is the server's: 064 gives every tier the plan, as AstaPS does. One choice made mid-season,
  with the reply (3808, `affected_tier_id_list` at 5 per AstaPS) and the next
  `BattlePassCurScheduleUpdateNotify`, settles it (`feat/proto-base-escoffier-and-reward-plan`).
- [11-23-2026] The 3808 reply also carries bools at 12 and 15 that base lacks; the 7.2 client
  fires one event for 15 instead of reading the tier list and never reads 12. The same plan
  choice packet sets show when official sets each (`fix/proto-v72-client-recovered-ids-3`).
- [11-23-2026] The data has a home: the optional `Server/BattlePassRewardPlan.json`, one row
  per `BattlePassScheduleExcelConfigData` id, `[{"scheduleId": 2101, "plan": 1, "options":
  [{"optionValue": 1, "optionFlag": false, "battlePassPlan": 1}]}]`. `plan` is the never-chosen
  login notify's field 12 (and the season-open notify's field 3); each option is one
  `reward_plan_option_list` entry, its fields named after the base proto (7.2 field 7 is
  `optionValue`, 3 `optionFlag`, 11 `battlePassPlan`), in the order sent. 064 sends a row's
  options and plan, and pays claims from its plans until one is chosen (017
  `server/reward_plan.rs`). A schedule the excel lacks, one listed twice, or a row without
  options fails the load.
- [11-23-2026] A choice now lands on each `optionValue` the schedule offers, any value. Whether
  official changes the notifies' field 12 (and 3) after a choice is unknown; 064 keeps the
  row's `plan` there. The plan choice packet set above, with the next
  `BattlePassCurScheduleUpdateNotify`, settles it (`fix/game-integration-n-review`).
- [11-30-2026] The pack's `Server/BattlePassRewardPlan.json` holds schedule 7200: plan 2, options 1
  to 5 each on plan 2 with `optionFlag` false. Other schedules have none, and the reply's bools
  (FEA-53) are still unknown.
- [11-30-2026] The 3808 reply holds 0 at 3 (no plan echoed), an empty tier list for a plan
  already held and the changed tiers (1 to 5) for a switch. The bools at 12 and 15 are unknown:
  they need reading beside the request (FEA-53), and Open Shen maps neither yet.
- [11-30-2026] The 3808 reply's bools are mapped as base `unknown_02` (12, the same 7.2 field as
  the notifies' 10 and 8) and `unknown_03` (15) (009, same date); the packet set still says when
  official sets each.

### Parent quest video keys

- **Plans:** `059_QUEST_HANDLERS.md` (`open-shen-player-quest` `handlers.rs`, and 058's
  `notify.rs` `parent_proto`), `017_RESOURCES_TABLES.md` (`server/video_key.rs`).
- **Missing:** `MainQuestExcelConfig.video_key`, the u64 key that decrypts a main quest's
  cutscene videos. Official answers `GetParentQuestVideoKeyReq` with it for a running parent and
  puts it on each running `ParentQuest` it sends. Open Shen reads it from the optional
  `Server/QuestVideoKey.json` (`[{"parentQuestId": 35, "videoKey": "1234567890123456789"}]`, the
  key a decimal string); with no row the answer is 0, official's default, and an encrypted
  cutscene cannot play.
- **Why server-side:** official reads it from its main quest excel (hk4e-sources `hk4e_data`
  `txt_data_auto` `QuestExcelConfig`); the 7.2 `MainQuestExcelConfigData` has no such column, and
  the client is handed the key only when it asks, so no client file holds it.
- **Packets:**
  - `GetParentQuestVideoKeyRsp` (down, unmapped in 7.2; 28560 in 7.0): `parent_quest_id` (1),
    `retcode` (2), `video_key` (3, uint64) in base numbering, sent each time the client is about
    to play an encrypted cutscene of a running main quest. Its request,
    `GetParentQuestVideoKeyReq` (up, unmapped), carries only `parent_quest_id`.
  - `FinishedParentQuestNotify` (down, 897) at login and `FinishedParentQuestUpdateNotify` (down,
    26691): official 3.4 put `video_key` on each running `ParentQuest`. 7.2's `ParentQuest` maps
    no such field; whether an unmapped one carries the key is unknown.
- **Derivation:** `video_key` of a response with retcode 0 is the key of its `parent_quest_id`;
  one packet set per main quest with an encrypted cutscene, made while the quest runs and the
  cutscene plays. A key of 0 means the main has none.
- **Recoverable:** full, once the 7.2 cmd id of the response is known.
- **Recorded:** `[11-23-2026]` plans 059 and 017, `feat/player-quest-video-keys`.
- [11-23-2026] 7.2 carries the key as decimal text: `GetParentQuestVideoKeyRsp` is 9768 (request
  2974) with the key text at 4 (base `video_key_text`) and `ParentQuest` holds it at 395; the
  second strings, 3 and 773, are unmapped. A packet set reads the key from that text.
- [11-23-2026] 7.2 sends the key as text: the 9768 reply's string 4 (`ParentQuest` 395) is the
  decimal key and string 3 (773) the AES video key, as text, of cutscenes with encryption type 1,
  whose string 4 is then the audio key. Record both strings per parent quest; the AES key is
  as server-only as the decimal one (`fix/proto-v72-client-recovered-ids-3`).
- [11-30-2026] Filled: the pack's `Server/QuestVideoKey.json` holds the keys of 89 mains, every main
  with an encrypted cutscene the 7.2 client can play; six limited-event mains from 2.8 have no
  video in 7.2 and need none. Mains 7017, 7019, 7020, 7023, 7025 and 7031 also need the second key
  string (string 3, `ParentQuest` 773), which is not yet sent.
- [11-30-2026] `Server/QuestVideoKey.json` rows take an optional `aesKey`, the AES key string
  as is (`{"parentQuestId": 35, "videoKey": "1099511627781", "aesKey": "<32 hex digits>"}`),
  omitted for a main with none. Open Shen sends it at 3 of the 9768 reply and 773 of a running
  `ParentQuest`, beside the decimal key; the pack's file has no `aesKey` yet, so the six mains
  above still lack it (`fix/quest-video-aes-key-clean`).
- [12-03-2026] Filled: the live pack's `Server/QuestVideoKey.json` holds the `aesKey` of mains
  7017, 7019, 7020, 7023, 7025 and 7031; nothing is missing (QST-28, PLT-266).

### Escoffier cook drops

- **Plans:** `068_FEATURE_CRAFT.md` (`open-shen-feature-craft` `cook/mod.rs`, `ability_cook`).
- **Missing:** tree 21600018, the rarest of the three drop trees that the `ConstValueExcelConfigData`
  row `CONST_VALUE_AVATAR_ESCOFFIER_SKILL_COOK_DROP_PARAM` names beside their shares, 60, 30 and 10.
  Until a pack has it, a cook rolls among the other two.
- **Why server-side:** drop trees live in the server's drop excel (`079#drop-trees`); the client
  holds only the ids in the const row.
- **Packets:**
  - `AvatarEscoffierSkillCookReq` (up, 2787, 7.3 25906, no field): sent when Escoffier's held skill
    fills its cook progress.
  - `AvatarEscoffierSkillCookRsp` (down, 2713, 7.3 3698): `item_list` holds the dish and its count,
    `finished_weekly_cook_num` (11, 7.3 13) the week's cooks with this one,
    `last_refresh_time` (8, 7.3 6) when that count last started again, `retcode` a refusal.
  - `AvatarEscoffierSkillCookDataNotify` (down, 9613, 7.3 24915): the same count (5, 7.3 10) and time
    (8, 7.3 13), at login and as the week turns.
- **Derivation:** each reply with retcode 0 is one draw. The shares fit 108558, 108606 and 108823 in
  tree 21600016, 108822 and 108825 in 21600017 and 108824 alone in 21600018, equal inside a tree.
- **Recoverable:** full: the dishes are known, their weights inside a tree are estimates.
- **Recorded:** `[11-23-2026]` plan 068, `feat/feature-craft-escoffier-and-video-key-text`.
- [12-03-2026] FEA-106: pack `7.2.0-wave98` holds tree 21600016 (dishes 108558 and 108823,
  weight 5000 each).
- [12-04-2026] FEA-106: pack `7.2.0-wave101` holds tree 21600017 too (dishes 108822 at weight
  3333 and 108825 at 6666).
- [12-26-2026] FEA-106: the weekly cap is settled at 10, the default of `[game.craft]
  escoffier_weekly_cook_cap`; the count starts again with the week. The shares 60, 30 and 10 hold for
  the three trees. Still missing: tree 21600018, and dish 108606 in 21600016; the next pack brings
  both.

### Fish catch drops

- **Plans:** `069_FEATURE_EXPLORATION.md` (the seam's `seam/fishing.rs`), `048_WORLD_GADGET.md`
  (`fish_pool.rs`).
- **Missing:** official `FishExcelConfigData.dropIdList`, the drops a caught fish adds beside its
  `rewardId` row. No 7.2 fish row has the column, so a catch grants only the reward row and the
  pool's `dropIdList` (14 of 162 7.2 pool rows carry one, all three ids in the pack's
  `Server/DropTable.json`).
- **Why server-side:** a server-only excel column; the client reads a fish's reward row only.
- **Packets:**
  - `FishBattleEndRsp` (down, 2697): `reward_item_list` (15), `is_got_reward` (11),
    `no_reward_reason` (8); the 3.4 `drop_item_list` and `talent_item_list` are unmapped in 7.2
    (069's client recovery), so a 7.2 reply may merge them into `reward_item_list`.
  - `ItemAddHintNotify` (down, 5662) right after it, with the items as granted.
  - `FishChosenNotify` (down, 29721) and the fish's `SceneEntityAppearNotify` (its
    `SceneMonsterInfo.fish_info.fish_id`), to know which fish bit; `EnterFishingRsp` (down,
    20313) for the pool entity, whose appear carries `fish_pool_info.pool_id`.
- **Derivation:** per catch, take the granted items, remove the fish's reward row lines and the
  pool's drop rolls; what is left recurring for one fish id is that fish's drops. Tens of catches
  per fish id to tell a fixed drop from a rolled one; a talent catch (Inazuma pools) adds one to
  each reward line and is not a drop.
- **Recoverable:** partial: drop items and rough chances; the drop tree ids stay guesses.
- **Recorded:** `[11-23-2026]` plan 069, `feat/feature-exploration-fishing`.
- [12-01-2026] FEA-318: official 3.4's fish table leaves the drop column empty on all 57 of its
  rows, so a 3.4 fish pays only its reward row and the pool's drop, as built. Only the 64 fish
  newer than 3.4 could still carry drops (`docs/wave76-unblocks`).
- [12-02-2026] FEA-318: the resource is the optional `Server/FishDrop.json`, `{"fishId",
  "catches", "dropItems": [{"list", "itemId", "catches", "min", "max"}]}` keyed by `fishId` (018):
  each line drops on its `catches` of the row's `catches`, `min` to `max` of the item. The game
  pays it for a fish whose row lists no drop id (069). A row for a 3.4 fish contradicts official's
  empty column and stays out of the pack; the drop tree ids stay unknown.
- [12-02-2026] FEA-318: the load now fails a row for a 3.4 fish and a line whose item a pool
  stocking the fish can drop (the pool's `dropIdList` pays it already), so the derivation's pool
  drop rolls must be gone from every line, as must unknown item ids.
- [12-02-2026] FEA-318: the live pack carries `Server/FishDrop.json`, with rows for fish 30 to
  33, 48 and 55. Still missing: the drops of the fish newer than 3.4 (`docs/wave78-unblocks`).

### Dungeon strengthen points

- **Plans:** `050_WORLD_DUNGEON.md` (the seam's `DungeonSettleNotify`), `070_FEATURE_TOWER.md`
  (the Abyss failure screen).
- **Missing:** official `StrengthenBasePointExcelConfig`'s `baseScores` (per dungeon, a base
  score for each strengthen point type: avatar, talent, weapon, reliquary) and the
  `StrengthenPointExcelConfig` table `Avatar::getStrengthenPoint` sums per avatar by level. The
  7.2 `StrengthenBasePointExcelConfigData` keeps only `dungeonId` and `dungeonType` (814 rows,
  tower levels among them); the point table is absent. Official fills
  `DungeonSettleNotify.strengthen_point_data_map` on a failure from both (`base_point` the
  dungeon's score, `cur_point` the team's summed points per type); the server leaves the map
  empty, so the 7.2 client shows no Abyss failure screen.
- **Why server-side:** server-only excel columns and a server-only table; the client only draws
  the map it is sent.
- **Packets:** `DungeonSettleNotify` (down, 26907) on a failed domain or Abyss chamber:
  `strengthen_point_data_map` (keyed by type 1 to 4), each `StrengthenPointData` two uint32s at 1
  and 4 in 7.2 (not yet told apart in v72, so keep the raw bytes). Record with the team's
  `AvatarDataNotify` or `AvatarPropNotify` state (levels, talent levels, weapon and artifact
  levels) and the `dungeon_id` of the settle.
- **Derivation:** the value that stays fixed for one dungeon across teams is that type's base
  score; the other is the team's sum. One failure per dungeon gives its base scores; the per
  level point table needs failures with teams that differ in one avatar's level, one talent, one
  weapon or one artifact at a time.
- **Recoverable:** full for base scores per dungeon carried; partial for the point table (levels
  never carried stay guesses).
- **Recorded:** `[11-23-2026]` plans 050 and 070, `fix/world-home-batch7-follow-ups`.
- [11-29-2026] Sweep: the live pack carries official 3.4's `Server/StrengthenBasePoint.json`
  (`dungeonId`, `baseScores` of `strengthenPointType` and `baseScore`; 369 dungeons) and
  `Server/StrengthenPoint.json` (`strengthenPointType`, `rankLevel`, `level`, `point`; 620 rows),
  which nothing reads yet. Still missing: base rows for the dungeons newer than 3.4, and which of
  `StrengthenPointData`'s 7.2 uint32s (1, 4) is the base and which the team's points.
- [11-29-2026] `feat/world-dungeon-strengthen-advice`: both tables are read and a failed settle
  sends the map; the 7.2 client's end dialog fills each bar with field 4 over field 1, so 1 is the
  base. Still missing: base rows for the dungeons newer than 3.4, which send no map.
- [11-30-2026] The pack's `Server/StrengthenBasePoint.json` also gives Abyss chambers 3689 and 3694
  and daily domains 4662, 4686 and 4690 their base scores (374 dungeons); the other dungeons newer
  than 3.4 still have none.
- [11-30-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives boss domain 155 and
  Abyss chambers 3665, 3692 and 3693 their base scores (379 dungeons).
- [11-30-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives dungeons 172 and
  4702 their base scores (381 dungeons).
- [11-30-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives daily domains 4668
  and 4698 their base scores (383 dungeons).
- [11-30-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives daily domain 4667
  its base scores (384 dungeons).
- [12-01-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives artifact domain
  5021 its base scores (385 dungeons).
- [12-01-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives talent domain 4697
  and artifact domain 5025 their base scores (387 dungeons).
- [12-01-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives boss domain 168
  and talent domain 4691 their base scores (389 dungeons).
- [12-02-2026] DUN-41: the pack's `Server/StrengthenBasePoint.json` also gives Abyss chamber 3666,
  talent domain 4457 and artifact domain 4705 their base scores (392 dungeons).
- [12-03-2026] DUN-41: the live pack's `Server/StrengthenBasePoint.json` also gives 152, 162,
  2017, 3668, 3690, 3691, 4513, 4694, 4706 and 4718 their base scores (401 dungeons, 32 of them
  newer than 3.4).
- [12-04-2026] DUN-41: pack `7.2.0-wave104`'s `Server/StrengthenBasePoint.json` also gives 148,
  175, 3670, 4487 and 4493 their base scores (406 dungeons, 37 of them newer than 3.4).

### Encounter point amounts

- **Plans:** `060_QUEST_TALK_TASKS.md` (`open-shen-player-quest` `daily/attendance.rs`).
- **Missing:** how many encounter points each source gives (opened chests by kind, finished
  quests by type, collected objects, event rewards) and which sources count at all; the daily
  point max; how much stored point spending resin releases; the commission reward row a claimed
  stage grants; the long-term store's reset date. Every amount is tweakable in the optional
  `Server/DailyAttendanceConfig.json` (018), whose built-in defaults are: a 1600 max over four
  stages, 120 resin releasing a full day (30 a stage, the price the 7.2 client prints; human), a
  quarter stage for a common or exquisite chest and half for a precious or luxurious one (human
  assumption), and 200 for a non-commission parent quest. Reward row 2 is a constant, and the
  long-term store never resets.
- **Why server-side:** the server sends the max and the running total; no client table lists a
  source or an amount (the one `DailyAttendanceBaseExcelConfigData` row holds page settings).
- **Packets:** `DailyAttendanceDataNotify` (down, 7297) after login and after every change:
  field 10 the daily max, 12 today's points, 7 stages claimed, 2 the long-term store, 4 the
  long-term reset time. Record with what caused each change: `WorldChestOpenNotify` and the
  chest's `SceneEntityAppearNotify` (gadget id, group and config id), `QuestListUpdateNotify`
  and `FinishedParentQuestUpdateNotify` (the parent and its type), `ItemAddHintNotify` (the
  action reason), `ResinChangeNotify` around a resin spend, and `DailyAttendanceTakeRewardRsp`
  (down, 4259) with its items after a claim.
- **Derivation:** the field 12 delta (plus any field 2 delta past the max) right after one action
  is that source's amount, and a field 2 drop after a resin spend is what that resin released;
  field 10 is the max outright (one packet set per adventure rank band,
  in case it varies). A claim's items, matched against the `DailyTaskRewardExcelConfigData`
  drops of the player's band, name the reward row. Field 4 across a reset gives the reset date.
- **Recoverable:** full for amounts of the sources carried and the max; sources never carried
  stay unknown.
- **Recorded:** `[11-23-2026]` plan 060, `feat/feature-daily-encounter-points`.
- [12-03-2026] Partly settled (QST-231, PLT-269, `fix/feature-natlan-official-values`): the
  daily max is 8000 at every adventure rank, so a stage is 2000 in the notify's own units (the
  built defaults' 1600 was the same rule at a fifth of the scale); every chest tier pays 1000,
  half a stage; a `WQ` or `IQ` parent quest pays 1000; and 30 resin moves one stage, the
  client's printed price, as built. Pack `7.2.0-wave97` ships them in
  `Server/DailyAttendanceConfig.json`. Still missing: what the other quest types (`AQ`, `LQ` and
  `EQ` among them) pay, the collected object and event reward sources, the reward row a stage
  grants and the long-term store's reset date.

### Gameplay recommendation config

- **Plans:** `056_PLAYER_AVATAR.md` (`open-shen-player-core` `avatar/recommend.rs`).
- **Missing:** official's per-avatar gameplay recommendation config (3.4
  `GameplayRecommendationAvatarConfig`): the recommended skill order per skill depot, artifact
  main stats per slot and element, artifact sets and weapons with their usage rates. Without it
  every recommendation answer is empty or refused (`AVATAR_ID_ERROR`), and the 7.2 Training
  Guide falls back to the client's own skill order.
- **Why server-side:** official 3.4 loads it from its database config (play statistics refreshed
  by operations); the client only asks and caches the answers.
- **Packets:** `BatchGetGameplayRecommendationRsp` (down, 9239) after pressing the handbook's
  Training Guide button, one entry per party avatar; `GetGameplayRecommendationRsp` (down, 28383),
  `GetAvatarRecommendationRsp` (down, 7342) and `GetReliquaryRecommendationRsp` (down, 9326) from
  the character screen's recommendation pages.
- **Derivation:** each entry's `avatar_id`, `type` and detail map straight to that avatar's
  config: a skill response's `skill_depot_id` and `skill_id_list` give the depot's order, the
  reliquary and weapon responses their lists. One packet set per avatar and depot (and element for
  the traveler); repeat per version, since the statistics move.
- **Recoverable:** full for the avatars in the packet set, as of the packet date.
- **Recorded:** `[11-24-2026]` plan 056, `fix/feature-achievement-handbook-domains-training`.
- `[11-30-2026]` `feat/account-items-mail`: the 3.4 config is read from the optional
  `Server/GameplayRecommendation.json`, one row per avatar: `avatarId`, `skills`
  (`skillDepotId`, `skillIdList`), `reliquaries` and `elementReliquaries` (`elementType`,
  `equipType`, `mainProps` of `mainPropId` and `permillage`). It is still missing, and official
  3.4 data does not hold it, so the next pack ships none and every avatar stays refused until
  packet sets fill it as Derivation says.
- `[11-30-2026]` `feat/client-recovery-protocol-readers`: the main stats now also reach the 7.2
  character screen's `GetReliquaryRecommendationRsp` (9326), an entry per slot (per slot of the
  asked element for the travelers), from the same rows. Still missing: the artifact sets and
  weapons (7.2 recommends both; official 3.4 holds neither), and the reliquary responses'
  7.2-only list of two uint32s per entry; a packet set of 9326 per avatar would settle all three.
- `[12-01-2026]` `feat/player-core-recommendation-variants`: the rows gain `weapons`
  (`elementType`, 0 for the plain list, `useWeaponId`, `weaponTier`), which answer the 7.2 weapon
  requests (1901, and 989 for the asked element) in row order; the set requests (802, 1929)
  answer no sets, since the set entry's fields past `permillage` are unread (client recovery).
  Still missing: each avatar's weapons and sets (per element for the travelers).
- [12-02-2026] Partly settled: most avatars' artifact main stats per slot (per element for the
  travelers) and some avatars' weapons are known, as rows in the
  `Server/GameplayRecommendation.json` shape for the next pack. Still missing: every skill order,
  every artifact set and the other avatars' weapons (`docs/server-data-new-cases`).
- [12-02-2026] ACC-177: the live pack carries `Server/GameplayRecommendation.json` with the
  artifact main stats per slot (per element for the travelers) and some avatars' weapons. Still
  missing: every skill order, every artifact set and the other avatars' weapons
  (`docs/wave79-unblocks`).
- [12-03-2026] ACC-177: pack `7.2.0-wave98`'s `Server/GameplayRecommendation.json` gives 51 of its
  124 rows `weapons` (13 before), each a weapon of the avatar's type at tiers 1 to 3. Still
  missing: every skill order, every artifact set and the other 73 avatars' weapons.
- [12-04-2026] ACC-177: pack `7.2.0-wave101` gives 61 of the 124 rows `weapons`. Still missing:
  every skill order, every artifact set and the other 63 avatars' weapons.
- [12-04-2026] ACC-177: pack `7.2.0-wave104` gives 62 of the 124 rows `weapons`. Still missing:
  every skill order, every artifact set and the other 62 avatars' weapons.
- [12-04-2026] ACC-177: pack `7.2.0-wave105` gives 64 of the 124 rows `weapons`. Still missing:
  every skill order, every artifact set and the other 60 avatars' weapons.
- [12-05-2026] ACC-177: pack `7.2.0-wave106` gives 67 of the 124 rows `weapons`. Still missing:
  every skill order, every artifact set and the other 57 avatars' weapons.
- [12-05-2026] ACC-177: pack `7.2.0-wave107` gives 69 of the 124 rows `weapons`. Still missing:
  every skill order, every artifact set and the other 55 avatars' weapons.

### GCG tavern character quests

- **Plans:** `074_FEATURE_GCG.md` (`open-shen-feature-gcg`, `tavern.rs`).
- **Missing:** `GCGCharacterLevelExcelConfigData`'s `preQuestId` (the quest a character waits on
  before it joins the tavern, official `tryUnlockCharacter` and `onQuestFinish`) and
  `condQuestList` (quests during which the character refuses an invite, `GCG_TC_COND_QUEST`,
  official `isCharacterCondQuestAllValid`). Today every character without `isNeedUnlock` joins
  at login and none is ever busy.
- **Why server-side:** the 7.2 client's rows carry neither column (their one scrambled key holds
  a distinct hash per row), and older client dumps never carried `preQuestId`.
- **Packets:** `GCGTCTavernChallengeUpdateNotify` (down, 25489), its `character_id` (5) new, right
  after a `QuestListUpdateNotify` or `FinishedParentQuestUpdateNotify` finishing a quest;
  `GCGTCTavernChallengeDataNotify` (down, 22616) at login on accounts before and after each
  card game quest; `GCGTCInviteRsp` (down, 5308) answering `GCGTCInviteReq` (up, 8457) with
  retcode 12260 while a quest is running.
- **Derivation:** a character first listed right after quest Q finished has `preQuestId` Q; a
  character absent from a login list while its row is free waits on a quest that account has
  not finished. Each 12260 refusal adds the running quests of that moment as candidates for the
  character's `condQuestList`; the quest common to every refusal is the entry.
- **Recoverable:** full for `preQuestId` of characters unlocked in the packets; partial for
  `condQuestList` (quests never running during an invite stay unknown).
- **Recorded:** `[11-23-2026]` plan 074, `feat/feature-gcg-tavern-matching`.
- `[11-30-2026]` plan 074, `feat/gcg-modes-tavern`: official 3.4's rules over both columns are
  built; the official 3.4 and 4.0 server rows carry neither column for any character, so a 7.2
  packet set is the only source left, and an empty one would confirm the built behaviour.

### Snezhnaya frigid

- **Plans:** `045_WORLD_ABILITY_ACTIONS.md` ("Snezhnaya cold"; `open-shen-world-ability`
  `exec/mixins/frigid.rs` and the world area attach in `area.rs`).
- **Missing:** where the frigid team abilities (`SceneObj_Area_Zd_SnezhnayaFrigid_TeamAbility_*`,
  `_SnezBookAvailable`) are attached and removed, and the rules by which the server moves
  `SGV_SnezhnayaFrigid` (0 to 100) and `SGV_SnezhnayaEnergy` (0 to 500) on each
  `ChangeSnezhnayaFrigidVarMixin` tick: speed per tick or per second, the resist sum, what the
  `Cost`, `Add` and `Set` modes act on, whether energy absorbs a rise, the clamps, the start
  values, and what `SnezhnayaFrigidDisableResistMixin` and `SnezhnayaFrigidMuteMixin` change.
  Today the basic ability comes with the area's groups and the ticks run on the fallbacks the
  11-30 line below names.
- **Why server-side:** no client file names the zones or attaches the abilities, and the tick's
  payload is empty (7.0 client), so the arithmetic exists only on the official server.
- **Packets:**
  - `AbilityChangeNotify` (down, 3232) or `AbilityInvocationsNotify` (down, 4433) carrying
    `ABILITY_META_ADD_NEW_ABILITY` on the team entity: walking into a frigid zone, between zones
    of each level, into a warm area and out again; removal on leaving.
  - `CombatInvocationsNotify` (up, 5791): the player's position at each of those moments.
  - `AbilityInvocationsNotify` (up, 4433) entries with argument 161
    (`ABILITY_MIXIN_CHANGE_SNEZHNAYA_FRIGID_VAR`): their head (`instanced_ability_id`,
    `instanced_modifier_id`, `local_id`) names the ticking mixin site; their send times.
  - `ServerGlobalValueChangeNotify` (down, 21972) on the team entity for the key hashes of
    `SGV_SnezhnayaFrigid` and `SGV_SnezhnayaEnergy`, with receive times.
  - `AbilityInvocationsNotify` (up, 4433) `ABILITY_META_MODIFIER_CHANGE` entries adding and
    removing the resist modifiers (`SnezhnayaFrigid_Accelerator_*_Avatar`, the warm buff, item
    buffs) on the avatars, so each tick is known with its active resists.
- **Derivation:** each zone crossing gives a zone bound and its ability. Each pair of a tick and
  the next value change gives one delta for a known site config (`speed`, `priority`, interval
  `NCLCCLKGFMH`, mode `MEMACNMBBDG`) and resist set; a few minutes per level standing still, then
  swimming, then burning and wet, then near a warm point and a crystal, then with an energy
  item used, separate each rule. One packet set per zone level and mode.
- **Recoverable:** full for the meter rules once each case is carried; partial for the zones
  (each an outline approximating the official shape).
- **Recorded:** `[11-24-2026]` plan 045, `feat/world-ability-snezhnaya-cold`.
- `[11-30-2026]` plan 045, `feat/combat-damage-shields-zones`: still missing, the meter values
  above all; CMB-116 stays unbuilt, since every frigid piece is reached only through the zone
  attach, whose zone shape and owning plan (039 or 046) are undecided.
- `[11-30-2026]` plan 045, `feat/world-ability-frigid`: CMB-116 built on fallbacks. The basic
  ability's attach is client data (the 7.2 `WorldAreaConfigData` group lists of areas 55 to 61),
  now held per level 1 area. Still missing: which zone attaches `_Lv2`, `_Lv3`, the
  `_HighPriority_*` and `_WarmArea`; whether energy drains under the resists and absorbs a whole
  tick; whether `Add` and `Set` act on energy only; the start energy (built as 0.5 of the limit);
  what the disable-resist and mute mixins change (built as nothing); whether the energy is saved
  over a relog (built as runtime only). The built rules follow the Fandom wiki's zone rates and
  modifiers (045 "Snezhnaya cold"). The area groups themselves are missing from the pack (079
  "World area ability groups").
- `[11-30-2026]` plan 045, `feat/world-ability-frigid` review fixes: also missing, whether
  official lets only the highest `priority` act (built: one site per 1 s window, the highest)
  and whether the `CostEnergy_Once`, `SmallNerve_TryCostEnergy_Active` and
  `NervePlant_TryCostEnergy_Active` `Cost` sites raise the bar at zero energy (built: they only
  drain energy). Their ticks against the `SGV_` changes after them settle both.
- `[12-02-2026]` plan 045, `feat/world-ability-team-ability-zones` (WLD-417): the zone attach is
  built on the optional pack file `Server/TeamAbilityZone.json` (018), one outline per zone; the
  team entity holds a zone's ability while its player stands inside. Still missing: the official
  zone shapes themselves, for which the file's outlines stand in.
- [12-02-2026] WLD-417, CMB-116: the live pack carries `Server/TeamAbilityZone.json`, outlines
  for the basic, `_Lv2`, `_Lv3`, `_HighPriority_*`, `_WarmArea` and `_SnezBookAvailable` frigid
  abilities and `V7_2_DynamicAbility_IceCreature_SkillDisable_Team`, so the zone attach runs on
  it. Still missing: the official zone shapes, for which the outlines stand in, and the meter
  rules (`docs/wave78-unblocks`).
- [12-03-2026] WLD-417 (`fix/game-area-pushback-and-heat-bar`): some of the live pack's scene 3
  outlines reach far outside Snezhnaya, into Mondstadt, Liyue, Fontaine and Natlan, which showed
  the frigid bar everywhere. The zone hold now ignores a zone inside a level 1 area whose team
  groups give no zone ability (045 "Team ability zones"). Still missing: the official zone
  shapes; a rebuilt file should keep every outline inside Snezhnaya's areas 55 to 61.

### Card game card count limits

- **Plans:** `074_FEATURE_GCG.md` (`open-shen-feature-gcg`, `items.rs`).
- **Missing:** `GCGDeckCardExcelConfigData.limit`, the most copies of a card a player may own.
  Official `addCard` refuses a grant past it with 12206; without it the server caps nothing beyond
  the grant's own `stackLimit`.
- **Why server-side:** the 7.2 client's deck card table has no limit column: its one candidate
  is 1 only on cards 330001 to 330015 and 331004 to 331013 and unset elsewhere, which character
  cards (one copy each) would contradict.
- **Packets:**
  - `GCGDSDataNotify` (down, 24479): login; each card's `num` (field 4).
  - `GCGDSCardNumChangeNotify` (down, 7436): gaining a card item, repeated until the count stops
    rising; `card_id` (2) and `num` (13).
- **Derivation:** the highest `num` a card reaches while further grants of it are used gives its
  limit. One packet set per card kind (character, action, and each action card cap carried).
- **Recoverable:** partial (a card never pushed to its cap keeps a guessed limit).
- **Recorded:** `[11-24-2026]` plan 074, `feat/proto-v72-m8-recovery-r2`.
- [11-24-2026] Filled: the pack carries `Server/Gcg/CardLimit.json`, a server-only overlay table
  (source label `Extracted`), `[{"cardId": 1101, "limit": 1}]`, 146 rows (character cards 1,
  action cards 2), read as `GcgTables::card_limits` and enforced by `items.rs` as official
  `addCard` (`feat/resources-extracted-overlays`). Cards newer than the table carry no row and
  stay uncapped.
- [12-03-2026] Cards newer than the table take an equal fallback: every official 3.4 row follows
  character card 1, action card 2, so `copy_limit` caps a card without a row at 1 when it is in
  `GcgTables::characters` and at 2 when it is in `cards` (`feat/player-avatar-duplicate-conversion`).
  Still missing: the rows of cards newer than the table.

### Mist trial level execs

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `mist_trial.rs`).
- **Missing:** the `NewActivityExec` rows of each `MISTTRIAL` schedule whose
  `NEW_ACTIVITY_ACTION_OPEN_MIST_TRIAL_DUNGEON_CHALLENGE` action opens a level (official
  `MistTrialActivity::openLevel`, which also adds the level's watchers), and when each runs.
  Without them a level opens on its `ActivityMistTrialLevelDataExcelConfigData` row's `openDay`
  of the schedule (agent pick).
- **Why server-side:** official runs them from the server's activity exec table; the 7.2 pack has
  no exec table, only each level row's `openDay`.
- **Packets:**
  - `ActivityInfoNotify` (down, 3191) and `GetActivityInfoRsp` (down, 26746) for a mist trial
    activity: `MistTrialActivityDetailInfo` (field 67 in 7.2) `trial_level_data_list` (12), each
    level's `level_id` (6), `is_open` (2) and `open_time` (4), on each day of the schedule.
- **Derivation:** the first day a level's `is_open` turns true is its exec's day, and its
  `open_time` the exec's time. One login per day of a schedule.
- **Recoverable:** full.
- **Recorded:** `[11-24-2026]` plan 062, `feat/feature-activity-mist-trial-entry`.
- [12-02-2026] Unobtainable: the post-3.4 mist trials are a limited event that never rerunss;
  FEA-250 stays `blocked:` with that reason.
- [12-02-2026] The pack's server cond rows carry the exec for the 3.x mist trials 5022, 5054 and
  5114, so their levels open through it (FEA-250); later mist trials keep the `openDay` stand-in.

### GCG match punish times

- **Plans:** `074_FEATURE_GCG.md` (`open-shen-feature-gcg`, `matching.rs`).
- **Missing:** `GCGMatchExcelConfigData.punishTimeList`, the ban after each refused or timed out
  card game match confirm (official `onMatchRefused`, by refuse count, the last entry repeating).
  Without it `game.gcg.match_punish_secs` holds the list, empty by default: no punishment.
- **Why server-side:** the 7.2 client's three match rows carry only `id`.
- **Packets:**
  - `PlayerGCGMatchDismissNotify` (down, 23926): a card game match the player refused
    or let time out; `uid_list` (5), `match_id` (12), `reason` (6).
  - `PlayerStartMatchRsp` (down, 21663) to the next `PlayerStartMatchReq` (up, 20106) of the same
    card game match right after: `retcode` (3) and `punish_end_time` (14).
- **Derivation:** `punish_end_time` minus the dismiss time is the entry at the refuse count so
  far; refusing again and again walks the list until the ban stops growing. One packet set per
  list entry, per match row (1, 101, 102).
- **Recoverable:** full for the entries reached in the packets; the length is a guess once two
  bans in a row are equal.
- **Recorded:** `[11-24-2026]` plan 074, `feat/m8-recovery-r4`.

### GCG week guest open conditions

- **Plans:** `074_FEATURE_GCG.md` (`open-shen-feature-gcg`, `week.rs`).
- **Missing:** what `GCGWeekLevelExcelConfigData.openQuestId` names on 7.2. 27 guests carry 101
  (Inazuma characters), 102 (one Inazuma regular), 103 (Natlan characters) or 201 (Tartaglia),
  none a quest id; read as official 3.4 reads it (a quest finished), they never come.
- **Why server-side:** the 7.2 client loads the column but never reads it (its row class has
  getters only for `id` and `npcId`); no client table is keyed 101 to 201 for these guests.
- **Packets:**
  - `GCGWeekChallengeInfoNotify` (down, 9792): login and each week refresh; each
    `GCGWeekChallengeInfo` `npc_id` (8) is a guest that came.
  - `FinishedParentQuestUpdateNotify` (down, 26691) and `QuestListUpdateNotify` (down, 24303) at
    login, for the account's finished quests at the time of each notify above.
- **Derivation:** the earliest progress (finished parent quests, opened regions) after which a
  guest of each value first appears; one packet set per account stage around the Inazuma,
  Natlan and Snezhnaya archon chapters, over several weeks for the random draw.
- **Recoverable:** partial: the condition is inferred from progress, not read.
- **Recorded:** `[11-24-2026]` plan 074, `feat/m8-recovery-r4`.
- `[11-30-2026]` plan 074, `feat/gcg-modes-tavern`: still missing. Built on an equal fallback: a
  value no quest row holds reads as no gate, as official 4.0's rows of 108, 205 and 212 carry no
  open quest; a packet set that pins a value to a quest or region replaces it.

### Home block auto-gen configs

- **Plans:** `052_WORLD_HOME.md` (`open-shen-world-home`, the unbuilt `HomeMarkPointNotify`).
- **Missing:** official `ConfigHomeBlockAutoGen` per home scene and block (`centerPos`,
  `centerRot`), read from the server's `home_scene_auto_gen` json folder. Official
  `HomeSceneArrangementData::onDataChanged` moves each persistent and deployed piece by its
  block's center before the mark points list them; without it a mark point would sit at the
  arrangement's own position, which may be block-relative.
- **Why server-side:** official loads it in `loadHomeSceneAutoGenConfig` from the server's json
  config folder (hk4e-sources); no 7.2 dump file carries `centerPos` or `centerRot`.
- **Packets:**
  - `HomeMarkPointNotify` (down, 5234): entering a realm after `HomeSceneInitFinishReq`; each
    scene's `furniture_list` positions (the moved ones) with guid and furniture id.
  - `HomeGetArrangementInfoRsp` (down, 8885): the same realm's
    arrangement, each piece's own position by guid.
- **Derivation:** per block, the offset and rotation that take a piece's arrangement position to
  its mark point position; two pieces of a block settle both. One packet set per realm layout
  (module) and room.
- **Recoverable:** full, or nothing to recover if every block's center is the origin (the two
  positions then agree).
- **Recorded:** `[11-24-2026]` plan 052, `feat/m8-recovery-r5`.
- [11-24-2026] The pack carries `Server/HomeworldSceneAutoGen/<scene>.json` for 2001 to 2005 and
  2201 to 2204 (official `ConfigHomeSceneAutoGen`: `sceneId`, `blockList` of `blockId`,
  `centerPos`, `centerRot`). 017 reads it as `HomeTables::block_centers` and 052's home groups
  pose their pieces through it; every exterior centre is the origin. `HomeMarkPointNotify` stays
  unbuilt, and whether 7.2 room positions are already absolute is still open
  (`fix/world-home-furniture-groups`).
- [11-25-2026] Settled: 7.2 room positions are block relative (the 2201 default save keeps every
  room piece at its block's origin while the room centres are nonzero), so the pack's centres
  apply as official. 052's `marks.rs` sends `HomeMarkPointNotify` with them
  (`fix/proto-v72-home-bgm-make-help-world-level`).
- [12-02-2026] Not a blocker: the pack carries the official configs (the 11-24 and 11-25 lines);
  HOM-21, HOM-22 and PRO-134 no longer name this entry.

### GCG tavern refresh interval

- **Plans:** `074_FEATURE_GCG.md` (`open-shen-feature-gcg`, `scene.rs`, "Tavern scene").
- **Missing:** `CONST_VALUE_GCG_TAVERN_REFRESH_INTERVAL`, the game hours that must pass between
  two reseatings of the card game tavern (official `checkCanRefreshScene`, against the owner's
  game time at the last refresh). Without it the gate reads 0 and never refuses, so the tavern
  reseats on every lone entry 12 real seconds after the last one, unless a duel or an invite
  holds it.
- **Why server-side:** the 7.2 client's `ConstValueExcelConfigData` has no row of that name (3.4
  type 517); the client never reseats the tavern itself.
- **Packets:**
  - `GCGTavernNpcInfoNotify` (down, 28275): each entry into scene 1076 alone; the seats of its
    week guests (5) and regulars (9), each `GCGTavernNpcInfo` `id` (2) and `scene_point_id` (15).
  - `PlayerGameTimeNotify` (down, 2518): `game_time` (9) around each entry.
- **Derivation:** a reseating shows as a changed seat list between two entries. The interval is
  above the longest game-time gap between two entries with the same seats (after the first one
  that reseated) and at or below the shortest gap with changed seats; entries spread over a few
  game hours narrow it, one packet set.
- **Recoverable:** full, to the precision of the gaps carried.
- **Recorded:** `[11-24-2026]` plan 074, `feat/feature-gcg-tavern-scene`.
- `[11-30-2026]` plan 074, `feat/gcg-modes-tavern`: the constant is type 517, not 518 (518 is
  `CONST_VALUE_GCG_DUNGEON_SETTLE_DOWN_COUNT_TIME`, 600), and no official 3.4 to 4.0 server
  constant table carries 517, so official 3.4 reads 0 and never refuses, as built. A 7.2 server
  value is still wanted; a packet set that bounds it turns the gate on.

### Mist trial exhibition server keys

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `mist_trial.rs`).
- **Missing:** official's server exhibition rows that map a mist trial dungeon and an
  `ExhibitionServerTriggerType` (`MIST_TRIAL_SHORTEST_SUCCESS_TIME`, `_LEAST_TAKE_DAMAGE`,
  `_STRONGEST_BLOW`, `_ELEMENT_BURST_COUNT`, `_ELEMENT_REACTION_COUNT`, `_SUCCESS`) to an
  exhibition id, which `onMistTrialDungeonSettle` and `settleExhibitonData` write, and the level
  row's `battleStatisticsData` (the exhibition list ids the settle notify shows). Without them
  the mist trial record keeps the shortest success time and the strongest blow itself, and the
  least damage, burst, reaction and success exhibitions are not written.
- **Why server-side:** official reads the trigger rows from the server's exhibition excel; the
  7.2 client's `MistTrialSettleNotify` no longer carries the exhibition maps, and 7.2's
  `ExhibitionListExcelConfigData` holds display rows only.
- **Packets:**
  - `ActivityUpdateWatcherNotify` (down, 24207) for any activity watcher whose trigger is
    `TRIGGER_EXHIBITION_ACCUMULABLE_VALUE` or `_REPLACEABLE_VALUE_SETTLE_NUM` with a mist trial
    series id in `param[0]`, right after a mist trial dungeon settles.
  - `MistTrialSettleNotify` (down, 1059) of the same run, for the dungeon and the outcome.
- **Derivation:** a watcher stepping on exhibition id N right after a run in dungeon D pairs N
  with D and the trigger whose value the step matches (the run's time, damage taken, bursts,
  reactions or a success). One winning run per level, with distinguishable values.
- **Recoverable:** partial (only ids some 7.2 watcher reads; `battleStatisticsData` guess only).
- **Recorded:** `[11-24-2026]` plan 062, `feat/m8-sweep-e-batch-2`.
- [11-29-2026] The 3.4 rows mapping a mist trial dungeon and trigger to an exhibition id are in
  the pack and read (series 10701, activity 5054, dungeons 7106 to 7112; 062 "Exhibitions"); the
  settle's writes over them (`settleExhibitonData`) are FEA-253, not built. Still missing:
  `battleStatisticsData` and the rows of mist trials after 3.4.
- [11-29-2026] The settle's writes over the 3.4 rows are built (FEA-253, 062 "Mist trial settle
  exhibitions"); series 11801 (activity 5114, dungeons 8301 to 8307) is keyed too. A mist trial
  after 3.4 writes nothing until its rows are recovered.
- [12-02-2026] Unobtainable: the post-3.4 mist trials are a limited event that never rerunss;
  FEA-253 stays `blocked:` with that reason.

### Summer time sprint boat race groups

- **Plans:** `062_FEATURE_ACTIVITY.md` (`GROUP_SUMMER_TIME_SPRINT_BOAT_REACH_POINTS`, 36 watcher
  rows, and the `SUMMER_TIME` kind's sprint boat records), `061_WATCHER.md` (the leaf).
- **Missing:** each race's group, `ActivitySummerTimeRaceExcelConfig.group_id`. Official
  `SummerTimeActivity::onMarkedChallengeEvent` finds the race of a marked challenge by
  `findRaceConfigByGroupId`, sums its time and gather marks by `timeFactor` and `goldFactor`, and
  only then raises the watcher event. Without it no race settles and the watchers never move.
- **Why server-side:** 7.2's `ActivitySummerTimeRaceExcelConfigData` (6 rows) carries `Id`,
  `activityCondId`, `boatPointConfigId`, `playerPointConfigId`, `goldFactor`, `timeFactor`,
  `medalPoint`, `medalWatcher` and `worldCoord`, no group; only group 133113008 among the 7.2
  scripts sets the boat marks, so the other races' groups are not in the pack either.
- **Packets:**
  - `GetActivityInfoRsp` and `ActivityInfoNotify` (down) of a scheduled summer time activity
    (2.8's 2005): `SummerTimeDetailInfo.sprint_boat_info.record_list`, each record's `group_id`
    (5) with its `watcher_id_list` (4), which equals one race row's `medalWatcher`.
- **Derivation:** match each record's watcher list to a race row's `medalWatcher`; that row's
  group is the record's `group_id`. One login with the activity open covers all six races.
- **Recoverable:** full while a summer time schedule is live; otherwise unknown. The race groups'
  own scripts (all but 133113008) are server Lua as well.
- **Recorded:** `[11-24-2026]` plan 062, `feat/m8-sweep-f`.
- [11-30-2026] The groups are client data: official `rewriteRaceConfig` takes each race's group
  from its medal watchers' `param[0]` (144001108, 144004063, 144001127, 144004065, 144001130,
  144002049 in the 7.2 watcher rows), which 062's `SUMMER_TIME` kind now does (FEA-342)
  (`feat/activity-kinds-d`).
- [11-30-2026] Closed, nothing left to settle: the six race groups' Lua is in the pack too; each
  requires the common `V1_6/BoatRace` module, whose start sets both sprint boat marks
  (`SetChallengeEventMark` 2011 and 2013), and the pack's official 2005 conds load the groups
  (062, FEA-342, `feat/activity-kinds-d`).

### Coop point ends and quest coop points

- **Plans:** `060_QUEST_TALK_TASKS.md` (`open-shen-player-quest` `coop.rs`, `CoopPointRow` and
  `CoopTables` in `open-shen-resources`).
- **Missing:** 3.4's `CoopPointExcelConfigData.endQuestList` (the quests whose finish finishes a
  middle or start point, official `quest_finish_point_map`) and `endMainCoop` (`[main coop id,
  ending save point]` naming the end point an ending finishes, `main_coop_finish_point_map`), and
  the quest excel's `coopPointList` (the points each quest of a coop series belongs to,
  `quest_to_coop_point_map`). Without them no point but the start one ever finishes, a finished
  ending finishes no end point (so `finished_end_count` and the `CHAPTER_END_*` and
  `COOP_POINT_FINISH` conds stay at 0), and the current point never advances on a quest start.
- **Why server-side:** the 7.2 client's `CoopPointExcelConfigData` (415 rows) and quest binout
  carry none of the three columns; only `acceptQuest` and `postPointList` reach the client.
- **Packets:** `CoopPointUpdateNotify` (s->c, 1076) when a point finishes; the
  `QuestListUpdateNotify` finishing a quest in the same burst; `FinishMainCoopReq` (c->s, 28348)
  with its `id` and `ending_save_point_id`; `CoopProgressUpdateNotify` (s->c, 8104) carrying
  `cur_coop_point` after a quest is accepted; `CoopDataNotify` (s->c, 7031) and
  `CoopChapterUpdateNotify` (s->c, 21311) for the point states. Play every hangout branch.
- **Derivation:** a point turning `FINISHED` right after quest Q finishes puts Q in that point's
  `endQuestList`; an end point turning `FINISHED` right after `FinishMainCoopReq(id, ending)`
  gives it `endMainCoop = [id, ending]`; a `cur_coop_point` change to P right after quest Q is
  accepted puts P in Q's `coopPointList`, and every quest accepted while P is current belongs to
  P. One run per branch and ending of each chapter.
- **Recoverable:** partial (a quest that ends several points, or a branch never played, stays a
  guess).
- **Recorded:** `[11-24-2026]` plan 060, `feat/quest-coop-graph`.
- `[11-30-2026]` Filled for 3.4's points: the pack carries `Server/CoopPointEnd.json`, a
  server-only overlay table (source label `Extracted`) with 3.4's `endQuestList` (225 points) and
  `endMainCoop` (76 end points) for the 301 points 3.4 holds with the same graph columns as 7.2,
  written onto `CoopPointRow` (018, 060). The 114 points newer than 3.4 have no row, and the
  quests' `coopPointList` is still missing; packet sets as above fill both, and an excel column a
  packet set fills wins over the overlay's.
- `[11-30-2026]` The quests' `coopPointList` now has a home: the optional server table
  `Server/QuestCoopPoint.json`, `[{"subId", "coopPointList"}]`, read as official
  `quest_to_coop_point_map` (060, QST-134); a point the excel lacks or a repeated quest fails the
  load. The pack has none yet. 3.4 data gives the column for 866 quests of the 3.4 hangouts
  (four of them on two points); for the newer ones, the derivation above (a quest accepted while
  P is current belongs to P) needs one run per branch, as a quest seen under several points is
  ambiguous. The data holds one point per quest for many quests only the 7.2 binout has and
  mostly agrees with 3.4 data where both cover a quest, so the next pack can carry both. A main
  loads its rows only when it belongs to a coop chapter's quest series and every step has one
  (official `checkMainCoopConfig` refuses a partial hangout; we drop it with a warning), so a
  hangout the data covers in part, or a main outside the hangouts, keeps no coop points.
- `[12-01-2026]` QST-232, QST-134: the pack's `Server/CoopPointEnd.json` also holds 36 points
  newer than 3.4 (chapters 101501, 107401, 107601 and 108301), 26 with an `endQuestList` and 10
  end points with an `endMainCoop`. The other 78 newer points still have no row, and the quests'
  `coopPointList` is still missing.
- `[12-01-2026]` QST-232, QST-134: the pack's `Server/CoopPointEnd.json` also holds three more
  points newer than 3.4: 10810101 (chapter 108101) and 10150112 with an `endQuestList`, and
  10150193, chapter 101501's second end point, with an `endMainCoop`. The other 75 newer points
  still have no row, and the quests' `coopPointList` is still missing.
- `[12-01-2026]` QST-232, QST-134: the pack's `Server/CoopPointEnd.json` also holds five more
  points of chapter 108301: 10830105 and 10830106 with an `endQuestList`, and end points 10830191
  to 10830193 with an `endMainCoop`. 44 of the 114 newer points have a row (30 with an
  `endQuestList`, 14 end points); the other 70 still have none.
- `[12-02-2026]` QST-134: the pack carries `Server/QuestCoopPoint.json`, 927 rows. It maps every
  step of 110 hangout mains, which keep their rows: the 3.4 hangouts and, of the newer ones,
  19058, 19093, 19180 and 19184. 17 newer mains (19073, 19079, 19080, 19094 to 19096, 19098,
  19151, 19154, 19155, 19170 to 19173, 19182, 19185 and 19187) are mapped in part and keep none.
  Still missing: the `coopPointList` of every newer hangout but those four (`docs/wave77-unblocks`).
- [12-03-2026] QST-232: the live pack's `Server/CoopPointEnd.json` holds a row for 78 of the 114
  points newer than 3.4 (52 with an `endQuestList`, 26 end points with an `endMainCoop`). Still
  missing: the ends of the other 36, in chapters 101501, 107401, 107601, 108101 and 108301.
- [12-03-2026] QST-232, QST-134: pack `7.2.0-wave98`'s `Server/CoopPointEnd.json` adds official
  4.0's `endQuestList` for 10740110, 10740111, 10760105, 10760108, 10760109 and 10760114 to
  10760116, so 86 of the 114 points newer than 3.4 have a row. Its `Server/QuestCoopPoint.json`
  holds 972 rows, and mains 19075, 19152, 19153 and 19158 now keep theirs. Still missing: the
  ends of the other 28 points (chapters 101501, 107401, 108101 and 108301) and the
  `coopPointList` of every newer hangout but 19058, 19075, 19093, 19152, 19153, 19158, 19180 and
  19184.
- [12-04-2026] QST-232, QST-134: pack `7.2.0-wave102`'s `Server/CoopPointEnd.json` adds the
  `endQuestList` of 10740124 (1916204, as official 4.0) and 10810103 (1905903), so 88 of the 114
  points newer than 3.4 have a row. Still missing: the ends of the other 26 points (chapters
  101501, 107401, 108101 and 108301).

### Avatar rename mails

- **Plans:** `056_PLAYER_AVATAR.md` (`open-shen-player-core` `avatar/rename.rs`, `AvatarRenameRow`
  in `open-shen-resources`).
- **Missing:** 3.4's server columns of `AvatarRenameExcelConfigData`: the rename type (only
  `AVATAR_RENAME_TYPE_WANDERER` renamed by item in 3.4), the audit fail mail (90 on row 1), the
  forced reset mail (89) and the inappropriate name reset mail (99). The 7.2 rows carry none of
  them. Without the type every row with a rename item renames by item; without the mails the
  rename audit (whose fail mail returns the rename item) and both resets are not built, and the
  item rename skips the audit.
- **Why server-side:** official `handleAvatarRenameAuditResult` and `resetAvatarRename` read them
  from the server's rename config; the 7.2 client's rename rows hold only the avatar, the quests,
  the rename item, the names and the icon.
- **Packets:**
  - `ItemRenameAvatarRsp` (down, 29499) answering `ItemRenameAvatarReq` (up, 7985) for each
    `rename_id` (1, 3, 4) with its rename item held and its pre-quest finished: `retcode` 0 or
    176 marks an item rename type, -1 another type.
  - `MailChangeNotify` (down, 1675) after a rename the moderation rejects (the audit fail mail,
    with the rename item attached), after an operator's reset (the reset mail, no items) and at
    the login after a name joins `AvatarInappropriateNameExcelConfigData` (the inappropriate name
    reset mail, the rename item attached); each `MailData.config_id`, with
    `AvatarRenameInfoNotify` (down, 24921) clearing the name in the same burst.
- **Derivation:** the response retcode per rename id gives its type; each mail's `config_id`
  gives that mail column for the renamed avatar's row. One rename per row, one rejected rename
  per row for the fail mail.
- **Recoverable:** partial (the fail mail and the type can be carried; the two reset mails need
  an operator's reset or a list change, so they stay a guess unless one happens on a given
  account).
- **Recorded:** `[11-25-2026]` plan 056, `feat/player-avatar-leftovers`.
- `[11-28-2026]` The audit and both resets are built (056, `feat/player-avatar-rename-audit`,
  q131). The row reads the three mails as `auditFailMailId`, `resetMailId` and `ipResetMailId`;
  the 3.4 Wanderer row holds 90, 89 and 99, which the pack tool can seed, and the packet sets
  above give rows 3 and 4. A row without `auditFailMailId` never parks a rename, a fail whose
  `auditFailMailId` is 0 by then grants the rename item straight back, the login inappropriate
  name reset skips a row without `ipResetMailId`, and an operator reset whose mail column is 0
  sends no mail. Also server-side, the slot order of `CONST_VALUE_AVATAR_RENAME_COOL_DOWM` (7.2:
  1, 1440, 3, 10080): watch `ItemRenameAvatarRsp` for three item renames in a row on one
  account, each answered after its verdict; the `cd_time` of the reply refused
  `AVATAR_RENAME_IN_CD` after the first two gives the interval and after the third the
  punishment, which leaves the window the other one of 1440 and 10080.

### Codex capture and fish counts

- **Plans:** `067_FEATURE_ACHIEVEMENT.md` (`open-shen-feature-achievement` `codex/handlers.rs`,
  `on_query_kills`).
- **Missing:** which count the 7.2 server puts in each list of `QueryCodexMonsterBeKilledNumRsp`.
  Official 3.4 answers kills plus fish catches (`PlayerSceneComp::onFishingSucc` bumps the killed
  map) in `be_killed_num_list` and capture widget catches (`onCaptureSuccEvent`) in
  `be_captured_num_list`, each summed over the entry's describe id and 0 while it is locked. The
  7.2 Living Beings page reads field 3 for kill and capture count entries and field 10 for fish
  entries (009's client recovery), so 3.4's lists would show a fish entry 0 caught and a capture
  entry its kills. The server answers kills in field 3 and 0 in field 10 today.
- **Why server-side:** the client only displays the two lists; which events feed each is server
  code.
- **Packets:**
  - `QueryCodexMonsterBeKilledNumReq` (up, 2690) and its `QueryCodexMonsterBeKilledNumRsp`
    (down, 23251): `codex_id_list` (9), field 3 and field 10, sent when the Living Beings page
    opens a category.
  - `FishBattleEndRsp` (down, 2697) for each catch, with the bitten fish from `FishChosenNotify`
    (down, 29721) or the fish's `SceneEntityAppearNotify` (`fish_info.fish_id`).
  - `WidgetCaptureAnimalRsp` (down, 24436) for each capture net catch (`entity_id`, the
    monster from its `SceneEntityAppearNotify`), and `CodexDataUpdateNotify` (down, 27062) for
    any entry a catch unlocks.
  - A hand catch of a capture count animal (a crab or a frog) and a kill of one, each followed by
    a reopened page, to tell catches from kills on capture entries.
- **Derivation:** open the page, catch or kill one known creature, reopen it, and diff both lists
  for that entry's codex id: the list that moved and by how much says which event feeds it. One
  packet set per event type (fish catch, net capture, hand catch, kill) on an unlocked entry of
  each count type (`CODEX_COUNT_TYPE_KILL`, `_CAPTURE`, `_FISH`).
- **Recoverable:** full.
- **Recorded:** `[11-25-2026]` plan 067, `feat/world-script-variable-bindings`.
- `[11-30-2026]` Built on an agent reading of the data (067, QST-241): a hand catch or a kill
  of a capture count animal moves neither list, so the server answers 3.4's counts, but with a
  capture entry's net catches in field 3 in place of its kills and a fish entry's catches in
  field 10 in place of its captures. Still to
  settle: one net capture and one fish catch on an unlocked entry, to confirm both.

### Platform exclusive gliders

- **Plans:** `056_PLAYER_AVATAR.md` (`open-shen-player-core` `avatar/fashion.rs`).
- **Missing:** the `EXCLUSIVE_RULE_FLYCLOAK` rows of official `ExclusiveRuleExcelConfig` (rule id,
  exclusive platform, rule type, object id) for gliders newer than 3.4; the live pack's
  `Server/ExclusiveRule.json` holds official 3.4's table. Official `wearFlycloak` refuses a ruled
  glider on another platform with retcode 169 (`FLYCLOAK_PLATFORM_TYPE_ERR`) and
  `FashionComp::onLogin` puts the default glider back on an avatar wearing one. A glider no row
  names can be worn on every platform.
- **Why server-side:** official reads them from the server's txt config; neither the 7.2 client's
  excel nor its BinOutput carries an exclusive rule table.
- **Packets:**
  - `AvatarWearFlycloakRsp` (down, 3624) answering `AvatarWearFlycloakReq` (up, 679) for each
    glider the account owns, worn on one avatar, on each platform.
  - `AvatarDataNotify` (down, 20143) in the login burst: `owned_flycloak_list` and each avatar's
    `wearing_flycloak_id`, before and after a login from another platform.
  - `PlayerLoginReq` (up, 23172): its `platform_type`, to tell which platform each run used.
- **Derivation:** a glider whose wear answers 169 on platform P is exclusive to a platform other
  than P; one worn before a login from P and back at 140001 after it is the same. A glider worn
  with retcode 0 on P is not exclusive away from P. One wear per owned glider per platform.
- **Recoverable:** partial (only gliders the account owns; the owning platform stays a
  guess unless it is carried too).
- **Recorded:** `[11-25-2026]` plan 056, `feat/player-avatar-glider-and-buffs`.
- [11-30-2026] Official 3.4 data holds the table: three rows, all `EXCLUSIVE_PSN`, rule 2001
  `EXCLUSIVE_RULE_FLYCLOAK` on glider 140003, rules 1001 and 1002 `EXCLUSIVE_RULE_WEAPON_AFFIX`
  on weapons 11412 and 15415. The server reads it as `Server/ExclusiveRule.json`
  (`{"id", "exclusivePlatform": "EXCLUSIVE_PSN", "ruleType", "objectId"}`). Next pack: write the
  three 3.4 rows there. Gliders newer than 3.4 stay unruled unless a packet set shows one refused.
- [11-30-2026] ACC-285: the pack's `Server/ExclusiveRule.json` holds the three 3.4 rows. Still
  missing: a rule for any glider newer than 3.4.

### GCG card preview flags

- **Plans:** `076_GCG_ENGINE.md` (`open-shen-gcg-engine` `preview.rs`).
- **Missing:** `GCGCardExcelConfig.is_need_preview`, the flag official
  `doSpecificControllerSkillPreview` reads to preview playing a hand card. Without it no hand card
  is previewed; skills and switches are.
- **Why server-side:** official reads it from the server's card config; the 7.2
  `GCGCardExcelConfigData` carries no column that matches it.
- **Packets:** `GCGSkillPreviewNotify` (down, 20893; the play card list is field 13), sent
  to the acting side each time its Main turn opens, and `GCGMessagePackNotify` (down, 24089) for
  the `NewCard` and `CardUpdate` that name each hand card's id by guid.
- **Derivation:** a hand card whose guid appears as `hand_card_guid` in the notify's play card
  list has the flag; one held through several turns and never listed has not. The listed
  `target_card_guid`s also show which own characters its choose rules accept. Each card id
  needs one duel where it sits in the hand on a turn that opens.
- **Recoverable:** full (for cards held in the duels carried).
- **Recorded:** `[11-25-2026]` plan 076, `feat/gcg-engine-skill-preview`.
- `[11-25-2026]` (21:12:40) Confirmed server-only for 7.2: the 7.2 card table's three obfuscated
  bool columns flag cards 111162, 112136, 116113 to 116117 and 301020, none a talent card, and the
  7.2 client keys hand card previews only by the notify's play card list (13), so it holds no flag
  of its own. The skill previews it draws come from the per-target list at 11 (PRO-298).
- `[11-30-2026]` 076, `feat/gcg-engine-gaps` (GCG-68): official 3.4's card table holds the column
  (293 rows, 31 set), 4.0's the same plus its new cards (36 set); the set ones are exactly the
  talent cards (`GCG_TAG_TALENT`, the event 114031 included). Hand card previews read the new optional
  `Server/Gcg/CardPreview.json`, which the pack needs: the 3.4 and 4.0 flags, and every talent
  newer than 4.0 by the same rule (equal fallback), 158 talent cards in all. The packets above
  still confirm a post-4.0 talent's flag.
- [11-30-2026] GCG-68: the pack carries `Server/Gcg/CardPreview.json` with the 3.4 and 4.0 flags
  and the later talents by the same rule.

### Platform exclusive weapon affixes

- **Plans:** `056_PLAYER_AVATAR.md` (`open-shen-player-core` `avatar/props.rs`,
  `equip_affix_grants`).
- **Missing:** the `EXCLUSIVE_RULE_WEAPON_AFFIX` rows of official `ExclusiveRuleExcelConfig`
  (the same table as 079 "Platform exclusive gliders") for weapons newer than 3.4; the live pack's
  `Server/ExclusiveRule.json` holds official 3.4's rows. Official `calcWeaponEquipAffix` grants a
  weapon's passive only when `isExclusiveObjectCanUse` allows the player's platform; a weapon no
  row names keeps its passive on every platform.
- **Why server-side:** official reads them from the server's txt config; neither the 7.2 client's
  excel nor its BinOutput carries an exclusive rule table.
- **Packets:**
  - `SceneTeamUpdateNotify` (down, 1144): each `SceneTeamAvatar`'s ability control block, on
    scene entry, for a team whose avatar wears the weapon, on each platform.
  - `AbilityChangeNotify` (down, 3232): the wearer's control block after `WearEquipReq` puts the
    weapon on.
  - `PlayerLoginReq` (up, 23172): its `platform_type`, to tell which platform each run used.
- **Derivation:** the weapon's affix abilities are the `AddAbility` names of its affix rows'
  `openConfig`. A weapon whose wearer's embryo list lacks them on platform P has a rule excluding
  P; one whose list holds them on P has none against P. One wear per weapon per platform.
- **Recoverable:** partial (only weapons the account owns; the owning platform stays a
  guess unless it is carried too).
- **Recorded:** `[11-25-2026]` plan 056, `feat/combat-equip-affix-abilities`.
- [11-30-2026] Official 3.4 data holds the two weapon rows (1001 on 11412, 1002 on 15415, both
  `EXCLUSIVE_PSN`); they ride in `Server/ExclusiveRule.json` with the glider row (079 "Platform
  exclusive gliders"), and `AvatarTables::exclusive_object_can_use` answers for them, but the
  affix grant does not ask it yet.
- [11-30-2026] The pack's `Server/ExclusiveRule.json` holds both weapon rows.
- [12-03-2026] CMB-153: the affix grant asks the rule now (056). Still missing: a rule for any
  weapon newer than 3.4.

### Vehicle const slot order

- **Plans:** `048_WORLD_GADGET.md` (`open-shen-world-gadget` `vehicle.rs`, the seam's
  `CreateVehicleReq` in `seam/scene.rs`).
- **Missing:** which of the five `CONST_VALUE_VEHICLE_CONFIG` slots (`[30, 5, 1, 50, 10]` in 7.2)
  each official getter reads: `getCreateVehicleMaxDistance`, `getCreateVehicleCD`,
  `getEnterVehicleMaxDistance`, `getVehicleMaxDistance` and `getVehicleTransferMaxDistance`.
  Without it the server runs none of their checks: a vehicle is summoned at any distance from its
  point and with no cooldown, boarded from any distance, and a rider teleporting or walking away
  stays seated.
- **Why server-side:** only the server's getters give the slots a meaning. The 3.4 source dump
  calls the getters but holds none of their bodies, and in the 7.2 client every call that passes
  the row's type (279) is an event raise or a type init, never a const read.
- **Packets:**
  - `CreateVehicleReq` (up, 24169) and `CreateVehicleRsp` (down, 8641): summon a Waverider at an
    unlocked point from plane distances stepping across 1, 5, 10, 30 and 50 m from the point, and
    again within a few seconds of a summon that succeeded.
  - `VehicleInteractReq` (up, 23392) and `VehicleInteractRsp` (down, 26532): board from distances
    stepping across 1, 5, 10, 30 and 50 m from the boat.
  - `SceneTransToPointReq` (up, 26942) while seated, to a waypoint the boat lies within 10, 30
    and 50 m of and to one farther away, with the `VehicleInteractRsp` `OUT` that may follow.
  - `CombatInvocationsNotify` (up, 5791) `ENTITY_MOVE` of the rider's avatar and the boat while
    seated, up to the `VehicleInteractRsp` `OUT` a check sends when they drift apart.
- **Derivation:** the distance at which a summon turns `CREATE_VEHICLE_POS_INVALID` is the create
  distance; the seconds a repeat summon answers `CREATE_VEHICLE_IN_CD` are the create cooldown;
  the distance at which boarding answers -1 is the enter distance; the avatar to boat distance at
  the forced `OUT` is the vehicle distance; the teleport length past which the rider gets off is
  the transfer distance. Each boundary matches one of the five values, which are all different,
  so one packet set of each check names its slot.
- **Recoverable:** full.
- **Recorded:** `[11-25-2026]` plan 048, `feat/world-vehicle-team-effects`.
- `[11-30-2026]` 048 (`feat/world-gather-drops-misc`): the enter distance is slot 0 (30 m);
  `enter` checks it. The other four stay open; official measures the summon from the request
  position to the scene point, not from the avatar. To settle them, watch the refusals the
  entry lists, with the scene point position for the summons.
- `[11-30-2026]` 048 (`feat/player-core-limits-and-vehicles`): the create distance is slot 3
  (50 m): the summon points' born points need more than the three smaller slots allow. The other three are built on a guess (`VehicleLimits`): the vehicle distance
  takes slot 4 and the create cooldown slot 2, the most lenient values left, and the transfer
  distance the slot left over, slot 1, which refuses more than official if official's is slot 4.
  Still missing: which slot each of those three reads; a packet set of each refusal the entry
  lists settles it.

### Expiring material delete rows

- **Plans:** `055_PLAYER_ITEM.md` (`open-shen-resources` `server/material_delete.rs`,
  `open-shen-player-core` `item/expire.rs`).
- **Missing:** official `MaterialDeleteExcelConfig` (`MaterialDeleteData.txt`): which materials
  expire, the expire type (`CountDown`, `DateTime`, `DelayWeekCountDown`), its time params, the
  return items with their per unit ratios, and the round type. The `Server/MaterialDelete.json`
  overlay ships empty, so no material expires unless an operator adds a row.
- **Why server-side:** the 7.2 client holds only the Beyond table
  (`BydMaterialDeleteExcelConfigData`); it learns a material's expiry from the server's
  `delete_info`.
- **Packets:**
  - `PlayerStoreNotify` (down, 20892) in the login burst and `StoreItemChangeNotify` (down, 7608)
    when an expiring material is obtained: each `Material.delete_info` (`has_delete_config`; the
    oneof `count_down_delete` with `delete_time_num_map` and `config_count_down_time`,
    `delay_week_count_down_delete` with `config_delay_week` and `config_count_down_time`, or
    `date_delete.delete_time`), with the time each packet arrived.
  - `MaterialDeleteReturnNotify` (down, 25858) after the bag's expired items dialog is taken
    (`TakeMaterialDeleteReturnReq`, up, 5678): `delete_material_map` (14) and
    `return_item_map` (15), and its `type` (4).
- **Derivation:** the row id is the item id; the set oneof gives the expire type; `CountDown`
  takes `config_count_down_time`, `DelayWeekCountDown` takes `config_delay_week` then
  `config_count_down_time`, `DateTime` takes `delete_time` written as server local time
  (`YYYY-MM-DD HH:MM:SS`). The return ratio of an item is its `return_item_map` count over the
  deleted count, from a take that deleted one material only; deletions of two different counts
  tell floor, round and ceil apart. A seed (`MATERIAL_HOME_SEED`) has no returns.
- **Recoverable:** partial (only materials the account obtains; ratios and the round type
  need takes of known counts, one material at a time).
- **Recorded:** `[11-25-2026]` plan 055, `feat/proto-v72-item-recoveries`.
- `[11-26-2026]` 018 (`feat/resources-pack-seed-leftovers`): the overlay now carries the official
  3.4 server's 98 rows (`source` `Extracted`): 3.4-era event materials, Transient Resin and three
  seeds. Packet sets are still needed for materials newer than 3.4 and to show whether the 7.2
  server kept the 3.4 rows.
- [11-30-2026] The overlay holds the 98 3.4 entries plus 132026 (`CountDown`, 86400 s) and 220139
  (`DateTime`, `2026-12-07 03:59:59`), both `Inferred`; the other materials newer than 3.4 still
  have none.
- [11-30-2026] ACC-124: the overlay also holds 108903 and 108930 (`CountDown`, 86400 s), both
  `Inferred`.
- [11-30-2026] ACC-124: the overlay also holds 108900 and 108902 (`CountDown`, 86400 s), both
  `Inferred`.
- [12-03-2026] ACC-124: the live pack's overlay also holds 108901, 108904 and 108966 (`CountDown`,
  86400 s), so its rows newer than 3.4 are 108900 to 108904, 108930, 108966, 132026 and 220139.

### Access card upgrades

- **Plans:** `057_PLAYER_TEAM_PROGRESS.md` (ACC-200, chain 100010) and `055_PLAYER_ITEM.md` (item
  use, `ADD_GADGET_CHAIN_LEVEL`).
- **Missing:** the rule that runs the 7.2-only `ITEM_USE_UPGRADE_ITEM` and
  `ITEM_USE_NOTIFY_UPGRADE_ITEM` ops. The six access cards (121615 to 121620) pair
  `ADD_GADGET_CHAIN_LEVEL` (chain 100010, 1) with `UPGRADE_ITEM` (next card, cost material, count:
  121615 costs one 121630, the others one 121622) and carry no `maxUseCount`; 121622 and 121630
  carry `NOTIFY_UPGRADE_ITEM`. Nothing here upgrades a card or raises chain 100010.
- **Why server-side:** the 7.2 client never uses these items: no request carries them, and on
  obtaining one it only opens the access card dialog (notify type 300) with the item's
  `AccessCardUpgradeExcelConfigData` texts. When the upgrade runs, what it consumes and whether the
  card's other ops run with it are server rules official 3.4 lacks.
- **Packets:** with an account holding 121615, watch obtaining 121630 and later each
  121622:
  - `StoreItemChangeNotify` and `StoreItemDelNotify` (down) in the same tick: the card and the
    material removed, the next card added.
  - `GadgetChainLevelChangeNotify` (down) for chain 100010 and `ItemAddHintNotify` (down) with
    its reason.
  - Any `UseItemReq` (up) the client sends in between, which would show a client-driven use.
- **Derivation:** the deleted card and material against the added card confirm the
  `UPGRADE_ITEM` params; a chain change in the same tick confirms the card's own ops run on
  upgrade; a material obtained without a card held shows whether it waits in the bag. One
  packet set per step of the chain (six).
- **Recoverable:** full (one account taken through the whole chain: 121630, then five 121622).
- **Recorded:** `[11-25-2026]` plan 057, `feat/proto-v72-preview-and-session-recoveries`.

### Weather forecast count

- **Plans:** `039_WORLD_SCENE_CORE.md` (`open-shen-world-scene` `forecast.rs`, `FORECAST_COUNT`).
- **Missing:** official `ConstValueExcelConfigMgr::getWeatherForcastNum`, how many climates a
  weather area keeps forecast after its current one. The server uses 12 (AGS-GC's value); the
  roll is the same for any count of one or more, so it changes only the list length and how many
  intervals a long absence replays before rolling from the default.
- **Why server-side:** an inline getter of the 3.4 server's const config; no 7.2 const value row
  names it (`CONST_VALUE_WEATHER_INTERVAL` carries only the interval).
- **Packets:**
  - `SceneWeatherForcastReq` (up, 23101): `weather_area_id`, if the 7.2 client sends it (unknown
    which screen does).
  - `SceneWeatherForcastRsp` (down, 2833): `forcast_climate_list` and `next_climate_time`.
- **Derivation:** official puts the current climate first, then the forecast, so the count is the
  list length minus one. One response settles it.
- **Recoverable:** unknown (settled once a packet set shows the client asking for a forecast).
- **Recorded:** `[11-25-2026]` plan 039, `feat/world-weather-forecast-refresh`.

### Natlan bounty fights and rewards

- **Plans:** `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration`, `natlan_bounty.rs`).
- **Missing:** what a taken Natlan bounty does after the take: the difficulty pick's checks, which
  `HuntingV2Monster` row (bundle and difficulty) it starts, how the bounty monster spawns in the
  region's group, the fail time, the success rule, the reward each bounty pays (and how much tribe
  exp, to which tribe), and the weekly finish count. The server answers the board, take and give
  up only; nothing spawns, succeeds or pays.
- **Why server-side:** the rule postdates hk4e-sources (3.4); `HuntingV2Monster`,
  `HuntingV2MonsterBundle` and `HuntingV2Region` carry no reward or drop column, and the 7.2 pack
  has no group script for any `HuntingV2Region.groupId` (133503164 and the other eleven).
- **Packets:**
  - `TakeHuntingV2OfferReq` (up, 27080) and `TakeHuntingV2OfferRsp` (down, 28842): taking a bounty
    at a tribe's hunter page; the region and tribe.
  - The difficulty pick (up, 26913, unnamed: group id at 15, difficulty at 9) and its answer (down,
    8205): interacting with the region's board gadget and picking a difficulty.
  - The fight start (down, 1078: fail time at 6, monster config id at 11, region at 12), success
    (down, 5171: region at 1, monster config id at 10), fail (down, 20770: region, monster config
    id and a reason from give up to avatar death), ongoing (down, 25214) and the offer update
    (down, 23694): during and after the fight.
  - `SceneEntityAppearNotify` (down) for the bounty monster when it spawns, and the region group's
    entities.
  - `ItemAddHintNotify` (down) with reason `ACTION_REASON_HUNTING_V2_OFFER_REWARD` (1189) after a
    win, and `GetHuntingV2OfferRsp` (down, 22591) before and after it (`cur_week_finished_count`,
    `next_refresh_time`).
- **Derivation:** the start notify's monster config id against `HuntingV2Monster.id` gives the
  row picked for each difficulty; the fail time minus the packet time gives the limit against
  `limitTime`; the appear notify gives the spawn point, level and affixes per difficulty; the hint
  items per bundle and difficulty give the reward (one win of each of the 36 rows); the board's
  count and refresh time across a week give the cap and the refresh. The region groups' scripts
  come from the group block entry (`079#server-group-block-and-scene-lua`).
- **Recoverable:** partial (the success rule and a fight's script logic stay a guess beyond what
  the notifies show).
- **Recorded:** `[11-25-2026]` plan 069, `feat/feature-exploration-natlan-bounties`.
- [11-30-2026] For regions 102, 106 and 201 at difficulty 2 (groups 133501234, 133504308 and
  133509326): the start notify's monster config ids 2003, 6003 and 7003, a fail time 600 s after
  the start, the bounty monsters 25510401, 25510101 and 25510801 at level 96 with five or four
  affixes each, and a win's reward 240 of item 319 (virtual) and 3 of 105002. The board's finished
  count runs from 0 to 3 and its refresh lies under a week ahead, as the 3.4 bounty week. Still
  missing: difficulties 1 and 3, every other region, the fail
  reasons and the weekly cap. Not built (FEA-352): the difficulty pick (26913, 8205) and the fight
  notifies (1078, 5171, 20770, 25214, 23694) have no protocol mapping yet.
- [11-30-2026] The difficulty pick (26913, 8205), the fight notifies (1078, 25214, 5171, 20770) and
  the offer update (23694) are mapped as base `HuntingV2*` messages (009, same date), so the
  messages decode by name.
- [11-30-2026] Built on documented guesses (FEA-352, `feat/feature-exploration-natlan-bounty-fights`):
  the pick, the fight's start, success and fail, the reward per difficulty from the tribe's
  `CADGKKNAGKF` (client recovery) and a weekly cap from `CONST_VALUE_CITY_REPUTATION_PARAM_V2`
  slot 1 (agent). Still missing: the regions' group scripts (the board gadget and the spawn
  point; the monster spawns at the region's center), what fails a fight on leaving the region or
  an avatar's death, when the ongoing notify is sent, and the weekly cap's source.
- [12-02-2026] The live pack carries the group scripts of 6 of the 12 regions (133501234,
  133503164, 133504308, 133509323, 133509326 and 133515150), members only: the board gadget
  73003028 and the region's monsters. Still missing: 133501233, 133502086, 133502310, 133509324,
  133509325 and 133517016, and every region group's triggers (`docs/wave80-unblocks`).
- [12-03-2026] Settled (FEA-352, `fix/feature-natlan-official-values`): the weekly cap is 3, a
  fight's fail time is its row's `limitTime` (600 s), and a hard win pays the tribe's
  `CADGKKNAGKF[2]` reward (240 of its exp item and 3 of 105002), all as built. Still missing: the
  region groups above, what fails a fight on leaving the region or an avatar's death, when the
  ongoing notify is sent, and which `CONST_VALUE_CITY_REPUTATION_PARAM_V2` slot holds the cap.
- [12-04-2026] Pack wave100 carries 133502310 (block 3502), so all 12 region groups have a
  script, members only. Still missing: every region group's triggers, what fails a fight on
  leaving the region or an avatar's death, when the ongoing notify is sent, and the cap's slot.

### Natlan donation rules

- **Plans:** `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration`, `natlan_donation.rs`).
- **Missing:** which `ReputationDonation` rows each tribe offers and when they refresh, what a
  donation pays (the rows carry only their cost and an unnamed `HCGOAMBFGDM` of 10), and the
  donation limit. The donation page is not answered.
- **Why server-side:** the rule postdates hk4e-sources (3.4) and the rows name no tribe, reward or
  schedule; the client shows only what the info answer sends.
- **Packets:**
  - The donation info (up, 5202, city at 1) and its answer (down, 20272): opening a tribe's
    donation page; per row the donation id, the tribe and a finished flag, two unnamed counts and
    the refresh time at 14.
  - The donation (up, 9391: donation id at 7, city at 5, tribe at 3) and its answer (down, 21715):
    donating once.
  - `ItemAddHintNotify` (down) with reason `ACTION_REASON_CITY_REPUTATION_DONATION` (1182), and
    the tribe's level and exp notify (down, 9664), after a donation.
- **Derivation:** the info answers across refreshes give each tribe's rows and the refresh time;
  the hint items and the tribe exp change per donation give the pay; donating until a
  `CITY_REPUTATION_DONATION_LIMIT` (7206) refusal gives the limit. One packet set per tribe per
  refresh, over two refreshes.
- **Recoverable:** partial (a row never offered to the account stays a guess).
- **Recorded:** `[11-25-2026]` plan 069, `feat/feature-exploration-natlan-bounties`.
- [11-30-2026] For city 6: the info answer lists three rows (donation id at 7), 1001 first and
  the other two drawn each week from 1002 to 1013, and the time to the next weekly refresh at 14
  (under a week). A donated row comes back with 2 set to 1 and the tribe at 13, the answer's 11
  counting the week's donations. A donation's answer echoes donation id (6), tribe (9) and city
  (12); donations 1001 and 1008 each pay 160 of item 320 (virtual) and 2 of 105002. Still missing:
  the draw of the two drawn rows, the limit (the data holds no 7206 reply) and what 1 at the
  info's field 1 means. Not built (FEA-353): 5202, 20272, 9391 and 21715 have no
  protocol mapping yet.
- [11-30-2026] The donation info (5202, 20272) and the donation (9391, 21715) are mapped as base
  `GetCityReputationDonationInfo*` and `CityReputationDonate*` (009, same date); 20272 also
  carries `total_accept_request_num` at 1 and an unnamed uint32 at 11, the one the tribe info's
  member at 213 holds.
- [11-30-2026] Built on documented guesses (FEA-353, `feat/feature-exploration-natlan-bounty-fights`):
  each week a city's page lists its first row and draws the rest of
  `CONST_VALUE_CITY_REPUTATION_PARAM_V2` slot 0 from its other rows uniformly (agent), a row
  donates once, the week's donations stop at the same count (agent), and a donation pays the
  tribe's `OAOIJDKDCHM` reward (client recovery). Still missing: how the rows past the first are
  drawn (their weights, and whether a week may repeat the last one's), the limit's source,
  `total_accept_request_num` and the uint32 at 11.
- [12-03-2026] Settled (FEA-353, `fix/feature-natlan-official-values`): the week's limit is 3
  donations and a donation pays the tribe's `OAOIJDKDCHM` reward (160 of its exp item and 2 of
  105002), as built; the page's rows are drawn from all of the city's rows with none fixed, now
  built with an equal draw. Still missing: the draw's weights, whether a week may repeat the last
  one's rows, which `CONST_VALUE_CITY_REPUTATION_PARAM_V2` slot holds the limit,
  `total_accept_request_num` and the uint32 at 11.

### Gallery transfer points and timeout

- **Plans:** `071_FEATURE_MATCH.md` (`open-shen-feature-match` `draft.rs`, `DraftExec::AutostartGallery`
  refused at the start), `051_WORLD_PLAY.md` (`GalleryRow`).
- **Missing:** four `GalleryExcelConfigData` columns official's autostart and match galleries
  read: the transfer group id, the transfer config id list, the transfer timeout (seconds) and the
  pre-register group list (`transferPlayerToAutoStartGalleryPos`,
  `GallerySceneTransferAwaiter::onStart`). Without them an autostart gallery draft is refused with
  `FAIL`.
- **Why server-side:** the 7.2 client's `GalleryExcelConfigData` carries none of them, not even
  under a scrambled name; hk4e-sources reads them from the server's gallery table.
- **Packets:** from an autostart gallery draft or a matched gallery (every known row is an island
  party one, a 2.8 activity, so a packet set needs that activity running):
  - `PlayerEnterSceneNotify` (down, 27748) with `ENTER_REASON_DRAFT_TRANSFER`, one per player, and
    the time it is sent.
  - `GalleryWillStartCountdownNotify` (down, 487): `gallery_id`, `end_time`, then the `is_end`
    one.
  - `SceneEntityAppearNotify` (down) and the group loads between the start and the first jump.
- **Derivation:** each jump's `pos` matched against the `points` of the gallery's groups gives
  the transfer group and its config ids, in the order the players (by uid) were moved; `end_time`
  minus the first jump's send time is the timeout; groups whose entities appear before any player
  arrives are the pre-register list. One packet set per gallery, with as many players as the row
  has points to see the whole list.
- **Recoverable:** partial (a list longer than the party stays unknown).
- **Recorded:** `[11-25-2026]` plan 071, `feat/feature-match-matched-play-executors`.
- [12-02-2026] Unobtainable: every row is an island party gallery, a limited event that never
  reruns; FEA-220 stays `blocked:` with that reason.
- [12-03-2026] Plan 033 (world-scene `transfer_guard.rs`, WLD-426): the coin collect galleries
  (33001 to 33005) are not island party ones; official 3.4 data carries their transfer group and
  two config ids each, so a pack seeding these columns from it fills the coin collect transfer
  guard's points. No packet set needed for them.
- [12-03-2026] Plan 033: the 7.2 client has no command id for the coin collect prepare request,
  the skill choice request and its reply, the stage preparation notify or the interrupt request
  and its reply (009 12-03: none overrides the cmd id getter, none is in the message type table).
  The coin collect play and its transfer guard start are unreachable on 7.2 and stay unbuilt, so
  the 1251 guard has no starter on a 7.2 server and the coin collect rows' points have no reader.

### Tribal reputation refusals and info extras

- **Plans:** `069_FEATURE_EXPLORATION.md` (`open-shen-feature-exploration`, `tribal.rs`).
- **Missing:** which tribal requests the official server refuses with
  `TRIBAL_REPUTATION_LEVEL_FULL` (7210) and `CITY_REPUTATION_NOT_OPEN_TRIBAL` (7203), and what it
  fills into the three fields of `GetTribalReputationInfoRsp` Open Shen leaves unmapped: the info's
  sub-message at 213 (a bool under `is_open`'s obfuscated name and a uint32 at 10), the info's
  uint32 at 15 and the hunt info's uint32 at 4. Open Shen never sends either refusal and leaves the
  three fields empty.
- **Why server-side:** tribal reputation postdates hk4e-sources (3.4); the 7.2 client only copies
  the fields onto its tribe record and shows a refusal's text, so the rule behind them is the
  server's.
- **Packets:**
  - `GetTribalReputationInfoReq` (up, 2632) and `GetTribalReputationInfoRsp` (down, 20531):
    opening each tribe's page, before and after a level-up, a bounty, a donation and the weekly
    refresh.
  - `TakeTribalReputationLevelRewardRsp` (down, 27642), `TakeTribalReputationExploreRewardRsp`
    (down, 4390) and `TakeTribalReputationParentQuestRsp` (down, 1494), and the bounty and donation
    answers (down, 28842, 21715), with their requests: any retcode 7210 or 7203 and the request it
    answers.
  - `TribalReputationExpNotify` (down, 9664) and `TribalReputationDataNotify` (down, 2674): each
    tribe's level and max level at the time of each answer above.
- **Derivation:** a 7210 or 7203 answer, set against the tribe's level, max level and open state
  at that moment, names the request and the condition; the three info fields read against the
  tribe's bounty count, donations and refresh time across a week give what each one counts.
- **Recoverable:** partial (a refusal no action in the packet set provokes stays unknown).
- **Recorded:** `[11-25-2026]` plan 069, `feat/feature-exploration-tribal-reputation`.
- `[11-29-2026]` The Natlan total reward claim is mapped (`TakeCityReputationTotalRewardReq`
  26462, `Rsp` 4144) with the city info it reads (`GetCityTribalReputationInfoReq` 5191, `Rsp`
  28423). Which retcodes official answers a claim not yet reached or already taken is a server
  rule too: watch 4144 after a claim of each kind beside 28423's taken list.
- `[11-29-2026]` Until that packet set, Open Shen answers a claim not reached with 7208, an
  already taken one with 7207, an unknown row or one of another city with -1 and a claim away
  from the player's own world with 512 (plan 069, `feat/feature-exploration-city-total-reward`).
- [11-30-2026] The three info fields, across all six tribes: the sub-message at 213 holds 1 at
  its field 12 on every tribe at level 1 or more and never at level 0, and 2 at its field 10 only
  on tribe 1 at levels 3 and 4; the info's 15 holds 3 or 0 at levels 0 and 1, and 0 above; the hunt
  info (1336) holds 3 or 0 at its 4 at levels 1 and 4, and 0 at the others. The data holds no 7210
  or 7203 refusal. The level rule for 213's 12 fits an open flag; 15 and 1336's 4 look like
  counts that need the week's bounties beside them. Not built (FEA-315): the fields have no
  protocol mapping yet.
- [11-30-2026] The info's uint32 at 15 is `total_accept_request_num` by its 7.2 name and is mapped
  (009, same date); what the server counts in it, and the member at 213 and the hunt info's 4, stay
  for the packet set.
- [12-05-2026] The city info for Natlan: what official answers `GetCityReputationInfoReq` (up,
  26100) for city 6 in `GetCityReputationInfoRsp` (down, 21262), sent when the reputation page
  opens in Natlan. Open Shen answers retcode 0 with every page info present and closed (plan 069,
  B-60); one recorded answer gives the retcode and the fields.

### Distance check const slot order

- **Plans:** `048_WORLD_GADGET.md` (`open-shen-world-gadget` `interact/check.rs`, the seam's
  `GadgetInteractReq` in `interact.rs`); `039_WORLD_SCENE_CORE.md` (the seam's `SpringUseReq` in
  `spring.rs`).
- **Missing:** which of the two `CONST_VALUE_DISTANCE_CHECK` slots (const id 145, `[50, 900]` in
  7.2) official `getDefaultCheckDistance` reads and which `getCheckDistanceAnticheatLogInterval`
  reads. Open Shen takes the first as the reject distance
  in metres and the second as the reject log interval in seconds, by their magnitudes.
- **Why server-side:** only the server's const loader gives the slots a meaning. The 3.4 source
  dump declares `ConstValueExcelConfigMgr::loadConfig` without a body and holds neither getter's
  body; `checkConfig` only requires the distance to be at least
  `CONST_VALUE_GADGET_INTERACT_CHECK_DISTANCE`, which both orders pass. No read of the row was
  found in the 7.2 client.
- **Packets:** `GadgetInteractReq` (up, 1891) and `GadgetInteractRsp` (down, 20297) for a gadget
  in view whose distance from the current avatar lies between 50 and 900 m, with the avatar's
  position from `SceneEntityMoveNotify` (down, 1647) or the recorder's own move reports.
- **Derivation:** a `DISTANCE_LONG` (520) answer means the first slot is the distance and the
  second the interval; an answer that goes on means the reverse. The interval itself only reaches
  the official anti-cheat log, so it is the other slot. One request settles both.
- **Recoverable:** unknown: an unmodified client offers an interaction only inside the gadget's
  trigger (50 m at most), so the request must be sent deliberately from farther away.
- **Recorded:** `[11-26-2026]` plan 048, `feat/world-gadget-init-tags-and-distance-consts`.
- `[11-30-2026]` 048 (`feat/world-gather-drops-misc`): settled by server-only data:
  `DISTANCE_LONG` (520) starts at 50 m; accepts past it come from a lagging avatar position. The
  first slot (50) is the reject distance and the second (900) the log interval, as built.

### Security channel decrypt tables

- **Plans:** `031_GAME_LOGIN_SAVE.md` (`open-shen-game` `login/ping.rs`, `login/enter.rs`).
- **Missing:** the white-box table official `SCSimpleWBDecrypt` reads, which
  `DecryptClientReport` needs to open a `PingReq.sc_data` report, and the server half of
  `InitChannelInfo` that seals the channel info sent as `PlayerLoginRsp.sc_info`. Without them
  the server never opens the channel (`is_sc_open` false, `sc_info` empty) and the security
  channel check of official `onPingReq` never runs.
- **Why server-side:** the table is static data compiled into the official server binary;
  hk4e-sources references it (`hk4e_common/src/envcheck/secChannelEncryption.cpp`) but holds no
  copy, and no client file carries the decrypt side.
- **Packets:** `PlayerLoginRsp` (down) with `is_sc_open` and `sc_info`, and the next `PingReq`
  (up) carrying `sc_data`, both at a normal login.
- **Derivation:** none from packets alone: a carried `sc_info` and `sc_data` pair is ciphertext
  under the table, so it can check a recovered table but not yield one.
- **Recoverable:** unknown: settled only if the 7.2 client's report cipher turns out to be a
  standard cipher under a fixed key, from which the server table would follow.
- **Recorded:** `[11-26-2026]` plan 031, `fix/world-scene-m6-leftovers`.
- `[11-30-2026]` `feat/account-items-mail`: still missing, and official 3.4 data does
  not hold the table, so ACC-17 stays unbuilt.
- [12-02-2026] Unobtainable: a server white-box key that no packet carries; ACC-17 stays `blocked:`
  with that reason.

### Forge and combine unlock methods

- **Plans:** `068_FEATURE_CRAFT.md` (`open-shen-feature-craft` `unlock.rs`), `018_RESOURCE_PACK.md`.
- **Missing:** nothing for the rows official 3.4 has: the pack tool seeds `unlockMethod` and
  `unlockParam` on every `ForgeExcelConfigData` and `CombineExcelConfigData` row from the official
  3.4 values (018, format 2.13), and 068 refuses a formula for a row whose method is not
  `FORMULA`, as official `unlockForgeByFormula` and `unlockCombineByFormula`. Still a stand-in:
  the 24 forge and 204 combine rows newer than 3.4 read `FORMULA` when a 7.2 material's
  `ITEM_USE_UNLOCK_FORGE` or `ITEM_USE_UNLOCK_COMBINE` names them, `NONE` otherwise, with no
  params, so a newer quest or activity unlock (combine 16008 beside the 3.4 quest rows 16003 to
  16007, the converts 51001 to 51005 and 51011) reads `NONE`. The seeded 3.4 quest rows unlock
  by their steps (068).
- **Why server-side:** server excel columns; the 7.2 `ForgeExcelConfigData` and
  `CombineExcelConfigData` carry no unlock method (3.4's formula rows, such as forge 13011 and
  combine 22001, have no field setting them apart, and the one obfuscated flag sits on others).
- **Packets:**
  - `UseItemRsp` (down, 24995) for a formula item, then `ForgeFormulaDataNotify` (down, 25150) or
    `CombineFormulaDataNotify` (down, 263) and `MarkNewNotify`, or none of them.
  - `ForgeDataNotify` (down, 27588) `forge_id_list` and `CombineDataNotify` (down, 24832)
    `combine_id_list` in the login burst, before and after finishing a quest, and the formula
    notifies (`is_locked` false) that arrive on a quest finish with no item used.
- **Derivation:** for a row newer than 3.4 only: a formula notify right after a used item confirms
  `FORMULA`; a used item answered without one marks the row not `FORMULA`. A row that appears
  unlocked after a quest finish with no item used is `QUEST` with that quest as param 1.
- **Recoverable:** partial (rows only a quest or an activity unlocks need that quest carried).
- **Recorded:** `[11-26-2026]` plan 068, `feat/feature-craft-unlocks-and-env-animal-codex`.
- `[11-26-2026]` Seeded from official 3.4 (resource pack branch
  `feat/feature-craft-formula-unlock-method`); 068 `feat/feature-craft-formula-unlock-method`.

### GCG PvE intentions

- **Plans:** `076_GCG_ENGINE.md` ("PvE intentions"), `037_MULTI_MATCH_MP.md` (`gcg/create.rs`),
  `017_RESOURCES_TABLES.md` (`Server/Gcg/PveRule.json`, `CharacterAi.json`).
- **Missing:** the rule by which each newer monster deck (`gameType` `PVE`) plans its rounds, and
  how many skills each newer monster character may plan per round. The engine plans as official
  `PVEIntentionMgr` does (076), with the commonest rule and 2 skills where a row is missing, so an
  opponent acts every round but may plan more or fewer skills than on the official server.
- **Why server-side:** the adventure rule id and table are server config; the 7.2 client only
  draws what `GCGMsgPVEIntentionInfo` gives it.
- **Packets:**
  - `GCGGameBriefDataNotify` (down, 8691) and `GCGAskDuelRsp` (down, 27205) at the duel start:
    `game_id`, and `GCGDuel.field_list` (the monster side's character zone, guids in slot order)
    with `card_list` (guid to card id).
  - `GCGMessagePackNotify` (down, 24089) through the whole duel: `GCGMsgDuelDataChange` (round),
    `GCGMsgPVEIntentionInfo` (`pve_intention_info`, GCGMessage case 1667: card guid to skill ids)
    and `GCGMsgPVEIntentionChange` (case 1569, `RM`), carried for any PvE activity level.
- **Derivation of a rule:** the rule is the one whose virtual dice give the deck's intentions in
  every round when the generator is run with it; rounds 1 to 5 with two or more living characters
  tell most rules apart.
- **Derivation of the rounds:** for each `GCGMsgPVEIntentionInfo`, the round is the last `DuelDataChange`
  round; each entry's guid maps to its slot in the monster side's character zone (`characterIndex`)
  and becomes the row `{gameId, round, characterIndex, skillIds}`. The first info of a round wins;
  a later one in the same round adds only slots the first lacked. Intentions depend on the
  monster's dice, so one packet set per game gives one plausible run; several fill rounds a short
  duel never reached.
- **Recoverable:** partial (the generator is built; several rules can fit the same rounds, so a
  deck's rule can stay a guess).
- **Recorded:** `[11-26-2026]` plans 076 and 037, `feat/feature-gcg-arena-pve-pick-design`.
- [12-01-2026] GCG-68: the pack's `Server/Gcg/PveIntention.json` holds rows for the world and
  tutorial PvE games 11001, 12306, 12309, 14201, 15302, 15303, 30101, 30102, 30104, 30105 and
  50101. The PvE activity levels still have none.
- [12-01-2026] GCG-68: the pack's `Server/Gcg/PveIntention.json` holds 55 rows for 11 world and
  tutorial PvE games (11001, 12306, 12309, 14201, 15302, 15303, 30101, 30102, 30104, 30105 and
  50101). The PvE activity levels still have none.
- [12-03-2026] GCG-16: a reserve card that joins a monster side (game 15302's deck holds two) has
  no starting slot, so no row can name its intentions; a row keyed by its reserve entry (the
  `GCGMsgAddCards` of the joining card gives its guid) would settle it. Until then the seat
  plays its deck's tree while such a card is active (074 "Endless Swarm duel rules").
- [12-29-2026] GCG-68: the engine plans intentions itself, joined reserve cards included, and no
  longer reads `Server/Gcg/PveIntention.json`. The pack needs `PveRule.json` (82 decks, 7 of them
  inferred: 12306, 15001, 15002, 15302, 15303, 50101 and 61041) and `CharacterAi.json` (19
  characters); the other monster decks play the default rule until their own is known.

### Hide and seek end transfer positions

- **Plans:** `051_WORLD_PLAY.md` ("Hide and seek skill pick, end team and client info",
  `multistage/hide_and_seek.rs`), `017_RESOURCES_TABLES.md` (`excel/hide_and_seek.rs`).
- **Missing:** official `ActivityHideAndSeekBasicConfig.transfer_list` (the detail config's
  `transfer_pos_vec`, more than three `"x,y,z"` positions per activity), where official
  `kickOrTransferPlayerOnEnd` moves each scene player in turn at the play's end, with
  `ENTER_REASON_HIDE_AND_SEEK` (69) and the current avatar's rotation. Without it no player is
  moved at the end; the players stay where the play left them (their teams are put back in place).
- **Why server-side:** the 7.2 `ActivityHideAndSeekBasicConfigData` rows carry no transfer
  column; official reads it from its own `txt` copy (hk4e-sources
  `rewriteActivityHideAndSeekBasicConfig`).
- **Packets:**
  - `PlayerEnterSceneNotify` (down, 27748) right after the settle's end
    (`MultistagePlayEndNotify` for the hide and seek play): `pos` and `enter_reason` 69, one per
    player, sent in the scene's player order (the owner's first).
- **Derivation:** the n-th player moved takes `transfer_list[n]`, so one round with four players
  gives the four positions in order; rounds with fewer players give a prefix each. Positions are
  per activity (5023, 5111), not per map.
- **Recoverable:** full with a four-player round per activity; partial (a prefix) with fewer.
- **Recorded:** `[11-26-2026]` plan 051, `feat/world-play-hide-and-seek-skill-pick`.
- [12-02-2026] Unobtainable: a limited event that never reruns; WLD-347 stays `blocked:` with that
  reason.

### Mp play and scene play invite countdown

- **Plans:** `071_FEATURE_MATCH.md` (`open-shen-feature-match`, `mp_play.rs` and
  `scene_play.rs`).
- **Missing:** official `ConstValueExcelConfigMgr::getInviteValidTimeSec`, the seconds an owner's
  mp play or scene play invite stays open (`startInviteFlow` keeps the invite until
  `now + cd + 5` s and sends `cd` in the invite notify). Today an mp play or scene play start with
  guests in the world answers `FAIL` and sends no invite.
- **Why server-side:** no generic invite row in the 7.2 client's `ConstValueExcelConfigData`
  (only the dungeon candidate, dungeon restart and card game ones); hk4e-sources shows only the
  getter, and its `checkConfig` names the backing row in a string the decompile leaves out.
- **Packets:**
  - `MpPlayOwnerInviteNotify` (down, 29602), `cd` at 4: sent to every player of the world when
    the host starts an open mp play with guests in the world (`MpPlayOwnerStartInviteReq`, 8549,
    `is_skip_match` false).
  - `ScenePlayOwnerInviteNotify` (down, 9925), `invite_cd` at 11: the same for a scene play's
    start with guests (`ScenePlayOwnerStartInviteReq`, 22320).
- **Derivation:** `cd` is the const in seconds, the same in both notifies; one packet set settles
  it. A guest's `MpPlayGuestReplyInviteRsp` answering `FAIL` just past `cd + 5` s confirms the
  grace.
- **Recoverable:** full, from one invite; no 7.2 mp play is current and scene plays open
  only inside activities, so the packet set waits on one that runs.
- **Recorded:** `[11-26-2026]` plan 071, `feat/feature-match-mp-play-owner-invite`;
  `[11-30-2026]` plan 071, `feat/activity-requests-misc` (the scene play start reads it too).

### Quest single-mode refresh flag

- **Plans:** `058_QUEST_CORE.md` (`open-shen-player-quest` `lifecycle.rs`'s login refresh,
  `Server/QuestAccept.json`'s `isRefreshSingleModeOnly`).
- **Missing:** official `QuestExcelConfig.is_refresh_single_mode_only` per sub quest. Official
  `internalRefreshQuestProgress` (the login refresh, `refreshAllQuestProgress`) leaves a marked
  step of a single-mode main alone while the player is in co-op mode. The pack seeds 4,694
  marked steps from older data; the packets below confirm or correct them.
- **Why server-side:** no 7.2 quest binout row has a key that matches it (every boolean key of
  the 7.2 sub quests is a named one or set on a single row); official reads it from its quest
  excel, which the client never receives.
- **Packets:**
  - `QuestListNotify` (down, 7876) in the login burst of a player entering another player's
    world (and of a host who logs in with the world still in co-op mode): each live step's
    `finish_progress_list` and state.
  - The same notify at the next solo login, and `QuestProgressUpdateNotify` (down, 4955) for the
    step in between.
- **Derivation:** take a single-mode step that is live with a state-driven content already met
  (an item count, a scene level tag, a quest global var) when the player logs into co-op. Marked:
  the co-op burst shows the old counters and the step unfinished, and the next solo login
  finishes it. Unmarked: the co-op burst already shows it moved or finished. One packet set per
  step, and only steps that meet those terms can be told apart.
- **Recoverable:** partial (steps with no state-driven content, or never live at a co-op login,
  stay a guess).
- **Recorded:** `[11-27-2026]` plan 058, `fix/player-core-depot-change-skill-reset`.

### Home group follow members

- **Plans:** `052_WORLD_HOME.md` (`open-shen-world-home` `groups.rs`, world-group's home group
  load).
- **Missing:** official `GroupScriptConfig::pos_follow_config_id_map` for the home groups (config
  id to the config id whose pose it takes when official `overrideGroupParam` moves a group), and
  the Lua key that fills it. Without it a following member keeps its own script pose, or the
  centre shift, when the group piece moves.
- **Why server-side:** the map is read from the server's group Lua; the 3.4 Lua loader
  (hk4e-sources `scene_script_config.cpp`) names no key for it, and the 7.2 client's
  `HomeworldGroup_*` binout carries no follow field (only `radius`, `height` and `groupUnits`).
  The pack's home group scripts (`scene<N>_group4200N000<k>`) carry `follow_entity = <config id>`
  on worktop gadgets (70360001) and reminder regions; that key is the candidate.
- **Packets:**
  - `SceneEntityAppearNotify` (down, 4469): entering the realm with a racing, seek or stake piece
    placed; every member of its group with its position and rotation.
  - `GroupSuiteNotify` (down, 22857): the same entry; the group id.
- **Derivation:** watch the entry twice with the group piece placed at two different poses. A
  member whose carried pose equals another member's pose both times (and differs from its own
  script pose moved by the centre shift) follows that member: one map entry, follower to leader.
  Compare with the candidate key's pairs. One pair of packet sets per group piece.
- **Recoverable:** partial (a follower whose leader sits at its own pose in both packet sets stays
  a guess).
- **Recorded:** `[11-27-2026]` plan 052, `feat/world-home-client-recovery`.
- [11-30-2026] Built on the candidate key (052 Home groups): `follow_entity` on a monster, gadget
  or region fills the map (racing group 420010001: worktop 1004 follows gadget 1001, region
  1005 gadget 1002), until a packet set confirms the key; a refuted pair or an unkeyed coinciding
  pair changes the loader's key.
- [12-25-2026] The key is confirmed for gadgets: in the groups 420010002, 420020001 and 420020002 the
  follower stands within 1 mm of the gadget `follow_entity` names, five times out of five, and no
  other pair of members coincides. A region that follows stays unseen.

### Home blueprint cooldown slots

- **Plans:** `075_FEATURE_HOME.md` (`open-shen-feature-home` `blueprint.rs`).
- **Missing:** which value of `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT` (7.2: 5, 10, 1, 3, then two
  empty slots) is the cooldown of the blueprint create, copy option, search and preview requests,
  and whether the save to slot cooldown (`HOME_BLUEPRINT_SAVE_TO_SLOT_CD`, 9818) reads one.
  Without it no blueprint cooldown is applied.
- **Why server-side:** official 3.4 reads the slots through `ConstValueExcelConfigMgr` getters
  (`getHomeBlueprintSearchCD`, `getHomeBlueprintPreviewCD`) whose bodies are not in hk4e-sources,
  and the 7.2 client never reads the constant for these requests: its search sender
  (0x14CB63A40, through 0x151B95060) and save sender (0x14F093BC0) send without a time check, and
  the home module, the blueprint manager and the share code dialog hold no read of const 307.
- **Packets:**
  - `HomeSearchBlueprintReq` (up, 1311) twice in a row with the same code, then again each second;
    `HomeSearchBlueprintRsp` (down, 7944) answers `HOME_BLUEPRINT_SEARCH_CD` (9813) until the
    cooldown ends.
  - The same for `HomePreviewBlueprintReq` (up, 21622) and `HomePreviewBlueprintRsp` (down, 27937,
    9814), `HomeCreateBlueprintReq` (up, 21734) and `HomeCreateBlueprintRsp` (down, 25045, 9808),
    `HomeSetBlueprintSlotOptionReq` (up, 4917) and `HomeSetBlueprintSlotOptionRsp` (down, 9185,
    9809), and `HomeSaveBlueprintToSlotReq` (up, 2900) and its reply (down, 22291, 9818).
- **Derivation:** the last refused second of each request names its slot, since the four values
  differ (5, 10, 1, 3 seconds, if the unit is seconds; the gaps confirm it). One run of each
  request settles it.
- **Recoverable:** full.
- **Recorded:** `[11-27-2026]` plan 075, `feat/world-home-client-recovery`.
- [11-30-2026] Built on the equal fallback (075 Handlers): create, slot option, search and
  preview each wait the smallest filled slot (1 s in 7.2), never longer than the slot official
  reads; the save to slot waits none, until a packet set names each request's slot. A named
  slot replaces the fallback for its request.

### GCG PvE affix skills

- **Plans:** `074_FEATURE_GCG.md` ("Activity duels from the 7.2 client", PvE activity affixes).
- **Missing:** the skills a `GCG_AFFIX_SKILL` affix of `ActivityGCGPVEAffixExcelConfigData` names
  in `param` (102001 to 102006 and 102008 to 102012). Their text reads "+1 HP" to "+30 HP"; which
  side's characters gain it, and whether every character or only some, is in no 7.2 table.
- **Why server-side:** no 7.2 excel row, `BinOutput/GCG` file or declared value set holds those
  skill ids; the client only shows the affix text and the resulting card HP.
- **Packets:** `GCGPVEStartGameReq` (up, 330) with its `affix_list`, then `GCGAskDuelRsp` (down,
  27205) for the started duel: each character card of both sides with its HP and maximum HP
  tokens. Record one start of a level with a skill affix and one without it, same level.
- **Derivation:** the HP and maximum HP difference per character card between the two starts is
  the skill's effect: the side, the characters touched and the amount. One pair of packet sets per
  skill id (eleven ids).
- **Recoverable:** full, while a card game PvE activity is open on the official server.
- **Recorded:** `[11-27-2026]` plan 074, `feat/feature-gcg-client-recovery`.
- `[11-30-2026]` `feat/gcg-modes-tavern`: built on the Fandom wiki ("the health of opponents")
  and an equal fallback: every AI character gains the affix text's amount on HP and max HP.
  Which characters and whether max HP rises stay to be confirmed.

### GCG arena match pool

- **Plans:** `074_FEATURE_GCG.md` ("Activity duels from the 7.2 client", Arena; `matching.rs`).
- **Missing:** the card game arena's match row: `GCGArenaValueExcelConfigData` names `matchId`
  201, which `GCGMatchExcelConfigData` lacks, so the arena pool's size, level band and punish
  times are unknown.
- **Why server-side:** the 7.2 client's match table holds rows 1, 101 and 102 with only `id`;
  the pool's rules only ever ran on the official server.
- **Packets:**
  - `GCGStartArenaChallengeReq` (up, 29268) and `GCGStartArenaChallengeRsp` (down, 27846): the
    start of a run, then the client's next match request.
  - `PlayerStartMatchReq` (up, 20106) and `PlayerStartMatchRsp` (down, 21663): whether the arena
    queues through the shared match request, and under which `match_id`.
  - `PlayerMatchInfoNotify` (down, 29576), `PlayerMatchSuccNotify` (down, 20579) and
    `PlayerGCGMatchConfirmNotify` (down, 37): the pool's estimate and the formed team's
    members.
  - `GCGGameBriefDataNotify` (down, 8691) and `GCGSettleNotify` (down, 2722): the opponent's
    Invokation level (through its profile) and the duel's `business_type`.
- **Derivation:** the match request names how a run queues; the opponents' Invokation levels
  across many matches bound the level band; the time from queueing to `PlayerMatchSuccNotify`
  only hints at the pool size. Dozens of matches at a few Invokation levels.
- **Recoverable:** partial: the request and business type are full, the level band and pool size
  stay a guess.
- **Recorded:** `[11-27-2026]` plan 074, `feat/feature-gcg-arena-duels`.
- `[11-30-2026]` `feat/gcg-modes-tavern`: built on the neutral fallback. Match 201 reads as an
  id-only match row and queues like any card game match (two players, no level band, the shared
  `game.gcg.match_punish_secs`, no AI fallback, so a lone player waits until multi's host
  timeout or cancels); the queueing request is assumed to be
  `PlayerStartMatchReq` naming 201. The in-game check keeps this entry as its blocker.

### Imaginarium Theater acts and scenes

- **Plans:** `082_FEATURE_ROLE_COMBAT.md` (`open-shen-feature-role-combat`, rounds 1 to 4 built).
- **Missing:** what an Imaginarium Theater act runs on the server: the block and group scripts of
  scenes 48001 to 48003 (dungeons 149 to 151; the pack holds only `scene4800N.lua`), which
  `RoleCombatFightRule` entry each act rolls from its pool and how the weights are drawn, which
  of the three dungeons each act enters (no table maps an act to one), the coin a run opens with
  and each act and card pays, and the reward items each round, medal and one-off row actually
  grants. A run starts on a cast pick with 0 coin, and a won act pays its row's `entries` coin
  (`LEVEL_REWARD`), 0 for a row without them. The act
  table is the server resource `Server/RoleCombatAct.json`, one row per act of a season and
  difficulty (`scheduleId`, `difficultyId`, `actIndex`, `levelId`, `sceneId`, `dungeonId`,
  `waves`, `entries`); the start fight request enters the row's dungeon, and a pack without the
  file, or without a row naming a dungeon for the run's act, refuses it.
- **Why server-side:** official 3.4 has no Theater; the 7.2 client holds the tables (schedule,
  difficulty, pools, rewards) but never the scene scripts or the server's rolls and payouts, which
  reach it only as results.
- **Packets** (7.2 cmd ids verified against the 7.2 client; the types are unnamed, so their 7.2
  type names stand in):
  - The data notify (down, 312, `RoleCombatDataNotify`) at login and on opening the Theater page, and the
    replies carrying the whole run (down, 7303 and 28867): the run state, level list, coin.
  - The cast pick (up, 5537, `RoleCombatSelectAvatarReq`: `difficulty_id` at 8, picks at 12) and the replies right after it
    (down, 7303 is the candidate): the levels the server rolled for the run.
  - The act team (up, 24372, reply 1375) and the start fight request (up, 29804, reply 3556),
    then the scene entry that follows: which dungeon and scene each act loads.
  - The run-end summary (down, 20120: levels at 7, `difficulty_id` at 10), shown on the
    surrender page: the levels and difficulty a finished or abandoned run reached. Round 6: the
    act end page's check end (up, 20463) right before it, and the scene entry after it: whether
    20463 ends the run and where official sends the player.
  - The run state at 5 of every 312 after a cast pick, a won act, a lost act and the last act,
    and the all-finish notify (down, 25787): the run's state machine (082 open questions 6 and
    9), which the 7.2 client only reads.
  - `SceneEntityAppearNotify` (down) in each act's dungeon scene: the monsters, levels and gadgets
    the act spawned, and the group ids they carry.
  - The coin change notify (down, 7853: reason at 2, the coin at 12) on every coin change: the
    opening coin (`INIT`) and each payout (`LEVEL_REWARD`, `CARD_COST`, `CHANCE_EFFECT`,
    `BONUS_REBATE`, `TAROT_LEVEL_REWARD`).
  - `DungeonSettleNotify` (down, 26907, field 677) at each act's end, and the act result notify
    (down, 25787).
  - `ItemAddHintNotify` (down) with `ACTION_REASON_ROLE_COMBAT_REWARD` (117),
    `_ONEOFF_REWARD` (118) and `_MEDAL_REWARD` (131) after taking a reward.
- **Derivation:** the scene entry after a successful start fight gives an act row's `sceneId` and
  `dungeonId`, the run's level list its `levelId` and `actIndex`, the settle info's entries its
  `entries`; the appear notifies per act against `RoleCombatLevel` and the difficulty's pool
  ids give the monster roll per act and difficulty, the row's `waves` (one packet set per act, per
  difficulty, per season); the scene scripts come from the group block entry
  (`079#server-group-block-and-scene-lua`); the 7853 sequence gives the opening coin and each
  payout; the hint items per reward row give the paid rewards (one take of each row).
- **Recoverable:** partial: the rolls' weights and the scripts' logic beyond what the notifies
  show stay a guess; the coin amounts and rewards are full.
- **Recorded:** `[11-28-2026]` plan 082, `docs/role-combat-recovery`.
- `[11-29-2026]` 082 (`feat/resources-theater-stygian-overlays`): the act roll is the server
  resource `Server/RoleCombatActRoll.json`, one row per act of a season and difficulty:
  `{"scheduleId", "difficultyId", "actIndex", "levels": [{"levelId", "weight"}]}` (absent:
  nothing rolled, each act enters its first row naming a dungeon). The rewards are not
  server-only, correcting "Missing" above: the 7.2 client's `RoleCombatReward`,
  `RoleCombatMedalReward` and `RoleCombatOneoffReward` point at `RewardExcelConfigData` rows,
  keyed by the season's reward group plus the round or medal count, not by difficulty, so they
  come from the client tables (082) and no reward overlay exists.
- **Recorded:** `[11-28-2026]` plan 082, `docs/role-combat-recovery`. `[11-29-2026]` round 6:
  the run state and run-end packets.
- `[11-29-2026]` 082 (`feat/feature-role-combat-entry-path`): also missing, the lounge's group
  248000001 (dungeon 156, scene 48000; the 7.2 `CONST_VALUE_ROLE_COMBAT_DUNGEON_PARAM` names it).
  The pack holds only `scene48000.lua`, so the lounge spawns none of its gadgets: the book
  70350506 whose interaction asks for the enter page (26752), the team editor 70350507, the
  fortune teller 70350505 and the phonograph 70350504, nor their positions, states and the
  group's triggers. Without it nothing in the lounge opens the Theater's enter page (082
  "Reaching the enter page").
- `[11-30-2026]` 082 round 8 (`feat/role-combat-theater`): the live pack holds the groups of scenes
  48000 to 48003 (248000001 with the book, 248001001 to 248003001), but each act group holds all
  its acts' monsters in its one suite, so the server spawns an act's monsters from its row's
  `waves` and removes the suite's. Still missing: each act's place in the run (`actIndex`) and
  its level (`levelId`). A wave's entry with group 0 is a summon and is not spawned.
- `[11-30-2026]` 082 q362 (`feat/endgame-runs-and-picks`): the cast pick now sends 7853 `INIT`
  as official does, carrying the run's opening coin, still 0: the amount per difficulty is server
  data (the `INIT` sequence above gives it), so the run's coin starts at 0 until it lands.
- [11-30-2026] FUT-11: the pack's `Server/RoleCombatAct.json` holds five act rows, each with its
  dungeon, waves and entries: acts 1 and 2 of season 31's difficulty 129, act 1 of the shared
  (season 0) difficulty 3, act 2 of the shared difficulty 9 and act 2 of season 4's difficulty 6.
  Still missing: every other act's place (`actIndex`) and level (`levelId`).
- [11-30-2026] FUT-11: the pack's `Server/RoleCombatAct.json` holds act rows, each with its
  dungeon, waves and entries: acts 1 and 2 of season 32's difficulty 134 and of season 31's 129,
  acts 1 and 2 of season 4's difficulty 7, act 2 of its difficulty 6, act 1 of the shared
  (season 0) difficulty 3 and act 2 of the shared difficulty 9; shared difficulty 3's act 1 and
  season 4 difficulty 6's act 2 have a row for each of two levels. `Server/RoleCombatActRoll.json`
  weights two levels for each of its acts. Still missing: every other act's place (`actIndex`)
  and level (`levelId`), and the coin a run opens with.
- [12-01-2026] FUT-11: the pack's `Server/RoleCombatAct.json` adds act 1 of
  season 4's difficulty 5 and acts 1 and 2 of the shared difficulty 8, each with its dungeon,
  waves and entries. Still missing: every other act's place (`actIndex`) and level (`levelId`),
  and the coin a run opens with.
- [12-01-2026] FUT-11: the pack's `Server/RoleCombatAct.json` adds act 1 of
  season 4's difficulty 6 with its dungeon, waves and entries. Still missing: every other act's
  place (`actIndex`) and level (`levelId`), and the coin a run opens with.
- [12-02-2026] Also the server's tally: whether the Moon and Star reactions count toward the
  Electro-Charged, Bloom, Crystallize, Superconduct and Swirl targets (QST-240, 082 open question
  33). Packets: the act's target progress the server sends after a Moon or Star reaction.
- [12-03-2026] 082 "The select and claim requests": also missing, what the server offers
  between acts and how each choice moves the run: the reward avatars offered after a won act
  (the run's `avatar_guid_list` at 11) and what a refresh draws, the events the event page lists
  and what an event detail decides, the cards each draw offers (the run's card block at 6), what
  a card, a draw again and a skip cost and change, how many refreshes and redraws a run has, and
  the state the run moves to after each. Until a packet set of these lands, 666, 25191, 6253 and
  26711 are refused (nothing offered) and 614 and 3156 answer
  `ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH`.
  Packets: each request with its reply and the 312 and 7853 (`CARD_COST`, `CHANCE_EFFECT`) that
  follow it: the reward avatar pick (up, 666; down, 23922) and refresh (up, 614; down, 8572),
  event select (up, 25191; down, 29439), event detail (up, 6253; down, 26084), the card pick
  (up, 26711; down, 1524, and 29415), draw again (up, 3156; down, 7019), the card skip (up,
  22557; down, 29717) and the chance effect results (down, 3590).
- [12-03-2026] FUT-11, QST-240: pack `7.2.0-wave98` holds act group 248001001 in its own scene
  48001 and that scene's block, so every act group of scenes 48001 to 48003 sits in its scene.
  No act row is added: still missing every other act's place and level, the coin a run opens
  with and what a run offers between acts.
- [12-23-2026] FUT-11 on `feat/theater-acts`: replaces "Missing" and every act row line above.
  `Server/RoleCombatAct.json` and `RoleCombatActRoll.json` are gone: the server rolls each round's
  level from the client's fight rules, and `Server/RoleCombatLevelFight.json` with
  `Server/RoleCombatRound.json` hold the opponents, stage and strength of every act of every
  difficulty, most rows inferred (`source` says which). The opening coin, the act coin and the
  states between acts come from the client. Still missing, each assumed in 082 "The run on 7.3":
  the true waves, places and countdowns of the inferred levels, the strength of the rounds without
  a known act, how often each kind of event and a round's elite act come up between acts,
  and the lounge's own block script (the pack loads the lounge's group through an inferred one).
- [12-24-2026] FUT-11 on `feat/theater-results`: season 32 is settled, all 24 levels of its five
  difficulties with their opponents, waves, strength and countdowns. Still missing: the 19 inferred
  levels of season 33, which cards an event lays out, and how often each kind of event comes up.

### Stygian Onslaught bosses and rewards

- **Plans:** `083_FEATURE_LEY_LINE.md` (`open-shen-feature-activity`, round 1 built).
- **Missing:** what a Stygian Onslaught fight runs on the server: the groups of scenes 30002 to
  30004 (dungeons 20000 to 20002; the pack's one group per scene holds positions only, no
  monsters, gadgets or triggers), which monsters and challenge each `LeyLineLevelConfig` boss
  spawns at each difficulty, how the clear time is measured (from which gallery or challenge
  event), the popular-character list each season shows, and the items an artifact claim grants
  from the picked domain. Round 1 enters dungeon 20000 on a team confirm and records a won
  fight's time, but no fight runs in it, so no clear happens today.
- **Why server-side:** official 3.4 has no Stygian Onslaught; the 7.2 client holds the tables
  (seasons, difficulties, levels, bosses, domains) but never the fight scripts, the drops or the
  popular list, which is drawn from every player's clears and reaches the client only as results.
- **Packets** (7.2 cmd ids verified against the 7.2 client; the types are unnamed, so their 7.2
  type names stand in):
  - `GetActivityInfoRsp` (down, 26746) and `ActivityInfoNotify` (down, 3191) for activity 5269:
    `ActivityInfo` field 90, the mode's detail, with its resident info (13): the popular
    characters per schedule and the characters each schedule qualified, and its uint32 at 14,
    which the 7.2 client compares with each difficulty's unlock value (083 open question 5):
    one packet set from a player with a clear only in a past season tells whether it counts that
    season.
  - The popular-character list notify (down, 8055, `LeyLineChallengePopularAvatarNotify`: the list at 6) at login and on
    opening the page.
  - The team confirm (up, 20391, `LeyLineChallengeConfirmTeamReq`: difficulty at 4, teams at 13) and the dungeon context notify
    (down, 21710, `KKMDHKONBFL`: stage at 4, gallery info at 9, difficulty at 12, owner at 13,
    player list at 15 per the dump, player state at 11) through the prepare and battle stages.
    The list the exit dialog counts for a solo run (instance 0x20) is likely field 7 and
    unproven, so the packet set keeps 7, 11 and 15. Round 6: the exit dialog's
    requests (up, 158 and 6042) and the reply after each, solo and in co-op: what each exit
    option does on the server (083 open question 14).
  - `SceneEntityAppearNotify` (down) in each boss's dungeon scene: the monsters, levels and
    gadgets the fight spawned, and the group ids they carry.
  - `GalleryStartNotify` (down, 21594) for galleries of type 178 and 179, and
    `DungeonChallengeFinishNotify` (down, 5786) at the fight's end: the timing the clear time
    is counted from.
  - The settle notify (down, 26544, `LeyLineChallengeSettleNotify`: `is_succ` 5, the team record 9 with its
    `cost_time`, difficulty 12) after each clear.
  - The artifact claim (up, 22026: resin cost type at 1) and its items reply (down, 9785:
    items at 13), with `ItemAddHintNotify` (down) under `ACTION_REASON_LEY_LINE_CHALLENGE` (1202)
    and `_EXTRA` (1203).
- **Derivation:** the appear notifies per boss and difficulty against `LeyLineLevel`'s level
  config ids and `reviseLevel` give the spawn per fight (one packet set per boss, per difficulty,
  per season); the scene scripts come from the group block entry
  (`079#server-group-block-and-scene-lua`); the gallery and challenge finish times against the
  settle's `cost_time` give the timing rule; the popular list is copied per season from 8055 and
  the detail; the claim replies per domain give the drop pool (many claims per domain for the
  weights).
- **Recoverable:** partial: the fight scripts' logic beyond what the notifies show and the drop
  weights stay a guess; the spawns, the timing rule, each season's popular list and the unlock
  value's rule are full.
- **Recorded:** `[11-28-2026]` plan 083, `docs/stygian-onslaught-recovery`. `[11-29-2026]`
  round 6: 21710's owner and player list and the exit dialog's requests.
- `[11-29-2026]` 083 (`feat/resources-theater-stygian-overlays`): three server resources, each
  absent meaning empty. `Server/LeyLineFight.json`, one row per boss of a season and difficulty,
  keyed by (`scheduleId`, `difficultyId`, `levelConfigId`): `{"scheduleId", "difficultyId",
  "levelId", "levelConfigId", "sceneId", "dungeonId", "monsters": [{"round", "wave", "groupId",
  "configId", "monsterId", "level", "affixIds"}], "challenges": [{"round", "challengeId",
  "groupId", "paramIds"}], "galleryIds"}`, `dungeonId` optional, `round` the team that met the
  monster or challenge (1 the first, optional, 0 when absent). `Server/LeyLinePopularAvatar.json`,
  one row per season: `{"scheduleId", "avatarIds"}`. `Server/LeyLineReliquaryDrop.json`, one row
  per artifact domain and resin cost type: `{"reliquaryId", "dungeonId", "costType", "claims",
  "items": [{"itemId", "count", "weight"}]}`, `costType` the 7.2 wire value, `weight` the claims
  that gave the item; its `reliquaryId` is the `LeyLineReliquary` id the domain pick (7624)
  carries.
- `[11-29-2026]` 083 (`feat/feature-activity-ley-line-domain-pick`): which artifact domains are
  open for the claim. Packets: the open domain list (down, 5027, `KCGMPOCIJEA`: retcode at 4, the
  `LeyLineReliquary` ids at 9) and the request sent right before it, from a player who has
  unlocked some domains and not others; the pick (up, 7624, `LeyLineChallengeSetReliquaryReq`:
  the id at 9) and its reply (down, 2624: retcode at 13), with an id outside the list. The list
  against the player's unlocked dungeons gives the open rule, and the refusal gives its retcode;
  until then every `LeyLineReliquary` row counts as open.
- `[11-29-2026]` 083 (`feat/feature-activity-ley-line-domain-pick`, claim round): the artifact
  claim reads `Server/LeyLineReliquaryDrop.json` by (`reliquaryId`, `costType`) and refuses with
  `NOT_FOUND_CONFIG` when the pack has no row for the picked domain and the request's cost type,
  so no claim pays on a pack without one. Packets: the claim (up, 22026: the resin cost type at
  1, a uint32 at 4) and its reply (down, 9785: retcode at 10, the `ItemParam` items at 13, two
  uint32s at 1 and 12), per picked domain and cost type; one reply is one claim, `claims` counts
  the replies and `weight` the replies that gave an item. The uint32 at 4 against the items gives
  whether one request pays several claims, and the refusals (14286 to 14288, 14290) give the
  claim's own rules.
- `[11-29-2026]` 083 (`feat/feature-activity-ley-line-claim-fallback`, q337 assumed): without a
  row the claim no longer refuses; it pays the picked domain's statue drop (`statueDrop`, a client
  dungeon column), as that statue's claim does. Only the drop id is client data: the tree it rolls
  is server data under [Drop trees](#drop-trees), which the pack lacks for `LeyLineReliquary` ids
  12 to 22. The rows above, which win when present, are server data too.
- `[11-29-2026]` 083 (`fix/feature-activity-ley-line-relic-group`, L28-6): when the detail's
  artifact claim switch (`LeyLineChallengeDetailInfo` bool at 4, `is_reliquary_reward_open`) is
  on. The 7.2 client only reads it (it shows the artifact domain group while true); this server
  sends it true while activity 5269 is opening. Packets: `GetActivityInfoRsp` (down, 26746) and
  `ActivityInfoNotify` (down, 3191) for 5269, field 90 then 4, from players below and above the
  claim's level (the client's red dot reads `LeyLineChallengeConst`'s level apart), before any
  clear and after one, and across a season handover; a 4 that is false on an open activity, set
  against what each player has, gives the rule.
- `[11-29-2026]` 083 (`feat/feature-activity-stygian-records`): which records the detail carries.
  The 7.2 client checks no season on the detail's 12 (one record per difficulty) or 2 (the
  medal record), so this server sends the current season's kept clears only. Packets:
  `GetActivityInfoRsp` (down, 26746) for 5269, field 90 then 2, 10 and 12 and each record's 6,
  7 and 14, from a player with clears this season and in a past one, and right after a clear:
  whether 12 and 2 keep a past season's records, what 10 holds, how many team records a clear
  carries, and when the record's bool at 14 (the second medal on difficulty 6) is set.
- `[11-29-2026]` 083 (`feat/feature-activity-stygian-unlock`): the unlock value (resident info
  14) is built as the hardest difficulty cleared this season (agent pick, one constant to flip to
  every season's) and a confirm below a difficulty's threshold is refused with 14273. Packets:
  `GetActivityInfoRsp` (down, 26746) for 5269, field 90 then 13 then 14, from a player whose only
  clears are in a past season (14 is 0 under this season's rule, their hardest under every
  season's) and right after a first clear of 3 this season (3 either way); a 20391 at a locked
  difficulty sent by hand and its 28510 retcode give the official refusal.
- `[11-30-2026]` 083 (`feat/stygian-onslaught`): official counts past seasons' hardest clear at
  14, so the unlock value counts past seasons, this season's clears from the next season. Whether
  this season's clears count at once is open. Packets: the same `GetActivityInfoRsp` and
  `ActivityInfoNotify` (field 90, 13, 14) plus the resident info notify (down, 28464, the resident
  info at 5), right after a first clear of 3 this season and again on the next login: 3 at once,
  after the login, or only next season gives the timing.
- `[11-30-2026]` 083 (`feat/stygian-onslaught`): the artifact claim now follows the Fandom
  wiki: open only through the season's outbreak (the client's `DIJKAKEPGPK`, 10 days), once per
  stage cleared on Hard or harder, from the const table's level (45). Still server-side: the
  extra artifact every 120 resin spent (its pool), what 22026's uint32 at 4 holds, the trial
  character refusal (14287) and which domains count as visited for 5027. Packets: 22026 and 9785
  with `ItemAddHintNotify` under 1202 and 1203 across a claim that crosses 120, and 5027 from a
  player who never entered some domains.
- [12-02-2026] FUT-12: the live pack's `Server/LeyLineFight.json` carries season 5269013's
  difficulties 4 to 6, one row per boss with its dungeon and monsters: 20000 on 4, 20002 on 6
  and for boss 1006063 on 5. Still missing: difficulties 1 to 3, the other seasons, the fights'
  challenges, the scene groups that run the fights, the popular lists and the claim drops
  (`docs/wave78-unblocks`).
- [12-02-2026] FUT-12: the live pack's `Server/LeyLineFight.json` adds difficulty 3 (dungeon
  20002 for its three bosses), and boss 1006053 of difficulty 4 runs in 20001, so the confirm
  enters 20001 on 4 and 20002 on 3, ahead of the difficulty row's 20005. Still missing:
  difficulties 1 and 2, the other seasons, the fights' challenges, the scene groups that run the
  fights, the popular lists and the claim drops (`docs/wave79-unblocks`).
- [12-02-2026] FUT-12: the live pack's `Server/LeyLineFight.json` adds difficulties 1 and 2
  (dungeon 20002, scene 30004, one monster per boss, no challenges) and moves some bosses'
  dungeons, so the confirm, which takes the lowest boss's row, enters 20002 on 1 and 2, 20001 on
  3 and 4, 20000 on 5 and 20002 on 6. Still missing: the other seasons, the fights' challenges, the
  scene groups that run the fights, the popular lists and the claim drops
  (`docs/wave80-unblocks`).
- `[12-23-2026]` 083 (`feat/stygian-fights`): the battles are built, so the entry narrows to what a
  derived row cannot give. The 7.3 pack has a boss row for every season, difficulty and
  battlefield, 234 of the 252 derived from the client tables (the resource pack's notes give the
  rule), and a script for the three arena groups. Still missing: the HP affixes Fearless and Dire
  add per boss over the shared ones, the stance of the bosses without an older row, whether the
  glacial wolf's ice half enters with it, the blossom's place, the popular list of each season, the
  Exalted Ones' boon and the artifact claim's own drops. The clear time is counted from the battle
  gallery's start to the boss's death, in whole seconds.
- `[12-24-2026]` 083 (`fix/stygian-unlock`): the unlock value is settled: every season's clears count,
  this one's at once.
- `[12-24-2026]` 083 (`fix/ley-line-arena`): settled for seasons 5269013 and 5269014: the HP affixes of
  Fearless and Dire, the popular characters, any of the three arenas for a run, and that the glacial
  wolf enters alone, its ice half some seconds after it. For every season: the blossom's place, the
  claim's rolls (the domain statue's, three for a stand-in) and the extra artifact per 120 resin.
  Still missing: the HP affixes and popular characters of the older seasons, the stance of their
  bosses and the Exalted Ones' boon.
### Hide and seek reply command ids

- **Plans:** `051_WORLD_PLAY.md` ("Hide and seek roles and single avatar",
  `multistage/hide_and_seek.rs`), `009_PROTO_V72.md` (v72 overrides).
- **Missing:** the 7.2 command ids of `HideAndSeekSelectAvatarRsp` (base `avatar_id` 1,
  `retcode` 2) and `HideAndSeekSetReadyRsp` (base `retcode` 1), and their 7.2 field numbers.
  The select avatar reply is one of 3599, 4006, 23009 and 26801, the ready reply one of 3978,
  7735, 20053 and 27487. Without them the server answers neither request and logs a refusal; the
  7.2 senders wait for no reply, so only a refusal's toast is lost.
- **Why server-side:** the 7.2 multistage dispatcher (0x153A07420) sends all eight candidates
  to the same nonzero-retcode toast, and the 7.0 and 7.1 clients' named copies only toast too,
  so no client file or behaviour tells them apart. Only the command the official server answers
  each request with does.
- **Packets:**
  - `HideAndSeekSelectAvatarReq` (up, 29019, `avatar_id` 14) on an avatar pick in the hide and
    seek pick stage, and the down message among the four select candidates that follows it.
  - `HideAndSeekSetReadyReq` (up, 9876, empty) on pressing ready, and the down message among the
    four ready candidates that follows it.
  - A refused pick (an avatar picked outside the pick stage, or one the player lacks) gives a
    nonzero retcode, which separates the retcode field from `avatar_id`.
- **Derivation:** the candidate seen after each request is its reply's command id; its varint
  equal to the picked avatar id is `avatar_id`, the other the retcode. One packet set of a pick
  and a ready settles both; a refused pick confirms the retcode field.
- **Recoverable:** full.
- **Recorded:** `[11-28-2026]` plan 051, `feat/feature-home-coop-client-recovery`.
- [12-02-2026] Not server data: the two replies' 7.2 command ids are client data, so WLD-347 waits
  on client recovery (009) instead.

### Summon drop and elite flags

- **Plans:** `048_WORLD_GADGET.md` (world-gadget `monster/summon.rs`), `017_RESOURCES_TABLES.md`
  (`SummonParams`).
- **Missing:** which of the 7.2 `Summon` action's unnamed bools are 3.4's `hasDrop` and
  `isElite`. Today every 7.2 summon is banned from drops and spawns not elite, which is what
  every official 3.4 `Summon` row gives (all 38 write `hasDrop` false, none sets `isElite`).
- **Why server-side:** official `summonHandler` alone reads both (the drop ban, the monster's
  elite flag); the 7.2 client's `Summon` class carries them but none of its methods reads them,
  so no client code names them. Of its twelve bools the 7.2 pack sets only five, all true:
  `PJEGBFJJDOB` (`aliveByOwner`), `sightGroupWithOwner`, `ODMJLJOHHCN` (155 rows), `EPHJMNGALHH`
  (133) and `KKIEMHEJMHG` (17: the moon slimes' and the gecko's summons). On the 38 summons whose
  monsters 3.4 already summoned, `ODMJLJOHHCN` is true on all and the other two never, so none
  of the three is `hasDrop`; `KKIEMHEJMHG`, on post-3.4 summons only, is the one candidate left
  for either flag, beside the bools no row sets.
- **Packets:**
  - `SceneEntityAppearNotify` (down) for each summoned monster (its `SceneMonsterInfo`
    `owner_entity_id` and `summoned_tag` set): `is_elite`. Record a moon slime summon
    (`ConfigAbility_Monster_Slime_Moon`, monster 20010102 and its siblings), the gecko's
    (26302103) and one 3.4-era summon (a Fatui cryo mage's cicin, 20011801) as the control.
  - After killing each of those summons: the drop `SceneEntityAppearNotify`s (down) that follow
    its `LifeStateChangeNotify` (down), and any HP drop as its HP falls.
- **Derivation:** a summon of a `KKIEMHEJMHG` row appearing elite, or dropping, names that key
  as `isElite` or `hasDrop`; the control row must show neither. One packet set per summon kind.
- **Recoverable:** full for the rows carried; a flag no 7.2 row sets stays unnamed, which
  changes nothing.
- **Recorded:** `[11-28-2026]` plan 048, `feat/world-ability-client-recovery`.
- `[11-30-2026]` Both flags are applied when read: `isElite` spawns the summon elite (its
  elite abilities included) and `hasDrop` false bans its HP drops. The pack names neither 7.2
  key, so the 3.4 fallback (no drops, not elite) stays; naming `KKIEMHEJMHG` as either one is a
  pack rename, no code change (WLD-265 built on it).
- [12-02-2026] Settled: 7.2 spawns the moon slimes', the gecko's and the cicin mages' summons not
  elite, and none of them drops, so `KKIEMHEJMHG` is neither `isElite` nor `hasDrop` and the 3.4
  fallback is the 7.2 behaviour (`docs/server-data-new-cases`).

### GCG pick draft rules

- **Plans:** `074_FEATURE_GCG.md` ("Activity duels from the 7.2 client", Pick duels).
- **Missing:** a card game pick draft's rules: how many rounds it runs, how many cards each round
  asks of whom (`GCGPickRoundInfo.cur_pick_num`, `cur_uid`), how long a round lasts
  (`expire_time`) and how the candidates are drawn from `GCGPickGroupExcelConfigData` (682 rows,
  weight 100 each) or the stage's four unnamed card id lists. No draft is built today.
  (Corrected 11-29-2026: the weights run from 100 to 1500 and the stage lists hold pick group
  ids, see the dated lines below.)
- **Why server-side:** the 7.2 client takes the round, the pick count and the candidate list from
  the draft's notifies and holds no rule of its own; no 7.2 table names a round or pick count.
- **Packets:** all down, while a pick draft runs on the official server:
  `GCGPickDetailNotify` (25716: `round_info` 3, `candidate_pick_list` 7, `player_info_list` 13,
  `game_id` 4, `match_id` 14, `first_hand_uid` 6, `business_type` 15) at the draft's start and
  on a rejoin; `GCGPickRoundInfoUpdateNotify` (23317: `round_info` 13 with `round` 10,
  `cur_uid` 12, `cur_pick_num` 14, `expire_time` 8, `cur_pick_list` 5,
  `player_pick_info_list` 9) at each round; `GCGPickSelectNotify` (5387) for each pick;
  `GCGPickFinishNotify` (25013) at the end.
- **Derivation:** the number of round updates before the finish is the round count; each
  update's `round`, `cur_uid` and `cur_pick_num` give the turn order and the pick numbers;
  `expire_time` against the update's arrival gives the round length; `candidate_pick_list`
  against `GCGPickGroupExcelConfigData` and the stage lists gives the candidate pool. A few drafts
  per stage settle the counts; the draw weights need many.
- **Recoverable:** partial: the round count, turn order, pick numbers and round length are full;
  the candidate draw stays a guess beyond the pool it draws from.
- **Recorded:** `[11-28-2026]` plan 074, `feat/gcg-engine-pick-and-pve-recovery`.
- `[11-29-2026]` 074 (`feat/feature-gcg-pick-draft`): the draft runs from the overlay
  `Server/GCGPickDraft.json`, one row per business type, game id and match id (Heated Battle
  Mode's Sprinting Stratagems and Tactical Formation by match id, a journey stage by game id):
  `{"businessType", "gameId", "matchId", "rounds": [{"round", "picker": "first" | "second" |
  "both", "pickNum", "durationS"}], "candidates": {"source": "pickGroup" | "unknown", "count",
  "seen": [{"id", "drafts"}]}, "drafts"}`, `durationS` left out when no round showed an expire
  time. Without a row a journey draft is closed (a match plays the wiki draft, next line). The
  pick groups' weights are not all 100: 196 of 682
  rows weigh 200 to 1500, and the ids fall in blocks by their thousands, so the candidate ids a
  packet set sees also say which blocks a draft draws from.
- `[11-30-2026]` 074 (`feat/gcg-modes-tavern`): the six random action cards per character are
  built as an agent pick, drawn from the seat's own groups' cards with no talent of a character
  outside the deck; a packet set's decks (the duel
  snapshot after a draft) would show the real pool.
- `[11-29-2026]` 074 (`feat/feature-gcg-pick-draft`): until a packet set lands, a Heated Battle
  Mode match without a row plays the Fandom wiki's draft (first 1, second 2, first 2, second 1,
  every group of the newest edition offered, no round time); the official round time, candidate
  count and the six random action cards per character are still wanted.
- `[11-29-2026]` 074 (`feat/feature-gcg-pick-draft`): a row whose rounds cannot finish (out of
  `round` order, a `pickNum` of 0, a seat ending with no pick or more than four, more picks than
  `count`) fails the load. The journey stage's candidates are client data, not server data:
  `ActivityJourneyGCGPickStageExcelConfigData`'s eight-id list `DKJKEBIACBM` holds pick group
  ids and a journey draft draws from it (agent); what its four-id and three-id lists mean is
  still wanted, and a packet set's `candidate_pick_list` against them settles it.

### Home blueprint save to slot

- **Plans:** `075_FEATURE_HOME.md` (`open-shen-feature-home` `blueprint.rs`, open question 1).
- **Missing:** which empty slot official's `HomeSaveBlueprintToSlotReq` fills, and what the saved
  slot holds: the searched share code itself or the layout published again under a new code, and
  the field 4 (`is_copy_need_approval`), `create_time`, `is_allow_copy`, realm, scene and block
  it answers.
  Built on the human's answer (the first empty slot in table order, the searched code kept) until
  a packet set confirms it.
- **Why server-side:** 3.4 has no such request, and the 7.2 client only stores the `slot_info`
  the reply names (075 "Client recovery"), so the choice lives on the official server.
- **Packets:**
  - `HomeGetBlueprintSlotInfoReq` (up, 1177) and `HomeGetBlueprintSlotInfoRsp` (down, 9551) on
    opening the blueprint page, with a gap below a filled slot (slots 1 and 3 filled, 2 empty).
  - `HomeSearchBlueprintReq` (up, 1311) and `HomeSearchBlueprintRsp` (down, 7944) for another
    player's code, then the save button: `HomeSaveBlueprintToSlotReq` (up, 2900, `share_code` 1)
    and `HomeSaveBlueprintToSlotRsp` (down, 22291, `slot_info` 8, `retcode` 13).
  - The slot list again, then `HomeDeleteBlueprintReq` (up, 3184) and `HomeDeleteBlueprintRsp`
    (down, 23779) on the saved slot, and a search of the author's code from a third account.
  - A save with every slot filled, for its retcode (9816 expected).
- **Derivation:** the reply's `slot_id` against the gap names the slot rule; its `share_code`
  equal to the searched code means the code is kept, a new ten-digit code a new publish; field 4,
  `create_time` and `is_allow_copy` as answered. The delete and the third account's search show
  whether deleting a saved slot touches the author's record. One packet set settles it.
- **Recoverable:** full.
- **Recorded:** `[11-28-2026]` plan 075, `feat/feature-home-answered-decisions`.

### Eye point region ids

- **Plans:** `040_WORLD_SCENE_AOI.md` (`open-shen-world-scene` `aoi/eye.rs`), `009_PROTO_V72.md`
  (the v72 map of `PlayerEyePointStateNotify`).
- **Missing:** which of `PlayerEyePointStateNotify`'s two unmapped 7.2 uint32s, 13 and 14, is
  `region_config_id` and which `region_group_id`. Open Shen leaves both out of the 7.2 notify.
- **Why server-side:** the 7.2 client stores both and never reads either (009, 11-27 and 11-29
  entries), so nothing in it orders them; only a notify the official server sent shows which
  number carries which id.
- **Packets:**
  - `PlayerEyePointStateNotify` (down, 28986): entering a group region whose script sets a player
    eye point (a camera-led puzzle), in a group whose id and region config id differ in value.
- **Derivation:** the value at 13 or 14 equal to the region's config id in the group's script is
  `region_config_id`, the one equal to the group id `region_group_id`; one packet set settles it.
- **Recoverable:** full.
- **Recorded:** `[11-29-2026]` plan 009, `docs/proto-v72-recovery-batch-11-29`.
- [11-30-2026] Built on an agent guess until a packet set: 13 is mapped as `region_config_id`, 14
  as `region_group_id` (009, same date); the packet set above settles or swaps them.
- [12-02-2026] Settled: 7.2 sends `region_group_id` at 13 and `region_config_id` at 14, the reverse
  of the guess above. The v72 map keeps the guess until its overrides swap the two, a protocol build
  (`docs/server-data-new-cases`).
- [12-02-2026] Built: the v72 map carries `region_group_id` at 13 and `region_config_id` at 14
  (009, same date, `fix/proto-v72-eye-point-region-fields`).

### GCG Heated Battle Mode rules

- **Plans:** `074_FEATURE_GCG.md` ("Heated Battle Mode"; `open-shen-feature-gcg` `festival.rs`),
  `076_GCG_ENGINE.md` (`DuelMode`), `037_MULTI_MATCH_MP.md` (multi's `gcg/create.rs`
  `duel_mode`).
- **Missing:**
  - `GCGMatchExcelConfigData`'s server columns for the festival match ids 101 to 125 (3.4 names
    `game_id`, `ai_game_id`, `punish_time_list`, the score columns): the 7.2 table holds 101 and
    102 with only their id and lacks 103 to 125, so `check_can_match` refuses those with `FAIL`,
    and Open Shen picks the game as the one whose `modeType` is the festival row's.
    `[11-29-2026]` Agent pick: every festival `matchId` the match table lacks reads as a row with
    only its id, as 101 and 102 are, so every festival match 103 to 125 queues: 103
    (Reinforcements), the reruns' 105 to 107, and 104 and 108 to 125 (the pick modes; 116 is also
    Automatic Artistry's, which stays closed as not built); a server-only row replaces it (074,
    `feat/gcg-engine-sprinting-stratagems`).
  - The AI fallback of a festival match: official forms a team with the AI seat once a unit has
    waited the rank config's `match_ai_time_limit` (or its lose streak reached
    `match_ai_lose_streak`) on the match row's `ai_game_id`; neither is in a 7.2 table, so no
    pick match (Tactical Formation, Sprinting Stratagems) forms against the AI, and their draft
    stays unreached (`[11-29-2026]` 074, `feat/feature-gcg-pick-draft`). Multi reads the row's
    `aiGameId` (`GcgMatchRow::ai_game_id`) for the fallback's game once a pack carries it
    (`[11-29-2026]` 037, `feat/feature-gcg-pick-replies`).
  - Which mode cards official puts in play at a festival duel's start, for whom, and what their
    skills do: `Card_Rule_5102011`, `5102021`, `5102031` (Practice), `5103011`, `5103012`,
    `5103021` (Reinforcements), `5104011`, and `Effect_Fix_Paimon_4`, `Effect_Fix_Paimon_8`,
    `Effect_Fix_Random_4`. Omnipotent Guide, Practice and Reinforcements are built from their
    cards' text: 510101 with `Effect_Fix_Paimon_8`, 510201 and 510202 (on every character) with
    `Card_Rule_5102011` and `5102021`, 510301 with `5103011` and `5103012`; the hidden 510203 and
    510302 are not placed, as no text says what they do. A revived character gets a fresh 510202
    (agent); whether official restores it, and through 510203 or otherwise, is not recovered.
    `[11-29-2026]` Sprinting Stratagems is built from its card text too: 510401 with
    `Card_Rule_5104011` (a card costs 2 less, once per round, as 5102011), Reinforcements'
    `5103011`, and `Effect_Fix_Paimon_4` and `Effect_Fix_Random_4` fixing the roll to 4 Omni and
    4 different random elements; how official places 510401 and its scripts' real triggers are
    not recovered (074, `feat/gcg-engine-sprinting-stratagems`).
- **Why server-side:** the client's match table carries only ids, and card scripts are the
  server's (`079#gcg-skill-configs`); the client shows whatever cards the duel snapshot holds.
- **Packets:**
  - `PlayerStartMatchReq` (up, 20106) and `PlayerStartMatchRsp` (down, 21663): queueing from the
    festival page, with the schedule's `match_id`; `PlayerMatchSuccNotify` (down, 20579) and
    `PlayerGCGMatchConfirmNotify` (down, 37) for the formed team.
  - `GCGGameBriefDataNotify` (down, 8691): the formed duel's game id and business type.
  - `GCGAskDuelRsp` (down, 27205): the duel snapshot, with each side's combat statuses and
    character statuses at the start (the mode cards, hidden ones included).
  - `GCGMessagePackNotify` (down, 24089): each round's rolls, cost revisions (`CostRevise`) and
    card plays under the mode, the turn after a defeat in Reinforcements, and in Practice the
    `ModifyAdd` of 510202 or 510203 (or none) when a defeated character is revived.
  - `PlayerGCGMatchDismissNotify` (down, 23926): a refused festival match, for its punish times.
  - A pick match queued alone: the time from `PlayerStartMatchRsp` to `PlayerMatchSuccNotify`
    whose second entry is the AI (uid 0) gives the AI wait; `GCGPickDetailNotify` (down, 25716)
    then names the draft's game and match.
- **Derivation:** the brief's game id per match id gives the match row's game; the snapshot names
  the cards each mode places and on whom; the packs around each mode's rule (the roll's faces,
  the revised costs once per round, the second action after a defeat) give the scripts' triggers
  and effects. One packet set per mode, a few duels each; the dismiss after refusals gives the
  punish times as `079#gcg-match-punish-times` does.
- **Recoverable:** partial: the game per match and the cards placed are full; the hidden cards'
  scripts only through their effects.
- **Recorded:** `[11-29-2026]` plan 074, `feat/feature-gcg-heated-battle-mode`.
- `[12-05-2026]` The AI seat's entry in a lone match's `PlayerMatchSuccNotify` (071): official
  names it from `GCGMatchNameExcelConfig` (a name list per internal or public server, shared by
  every match) and draws its profile picture from the match row's `ai_profile_pictrue_list`.
  Official 3.4 data holds the name list and match 1's pictures; the server reads them from the
  optional `Server/Gcg/MatchName.json` (`isInternalServer`, `name`) and the match row's
  `aiProfilePictrueList`, else sends no name and a fixed picture. Only the post-3.4 match rows,
  such as the Heated Battle Mode ones, lack pictures. Packet: the AI match's
  `PlayerMatchSuccNotify` (down, 20579), whose `gcg_match_info.player_list` second entry carries
  `profile_picture.avatar_id`; a few dozen AI matches per match id give each row's pictures
  (074, `fix/gcg-heated-battle-solo-match`).

### Irodori poetry inspiration

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Irodori poetry", `irodori.rs`, 017's
  `IrodoriPoetryRow::inspiration`).
- **Missing:** `minInspiration` and `inspirationLimit` of `IrodoriPoetryExcelConfigData`: the
  scans a poetry theme needs before its poem can be filled (and its quest step moves), and the
  most it takes. Official 3.4's rows hold 4 on every theme and limits 9, 17 and 8, each the
  theme's index count, so a row without the columns reads those; the next pack should carry the
  3.4 values.
- **Why server-side:** the 7.2 client's poetry rows drop both columns; only the server checks
  them.
- **Packets:** `ActivityInfoNotify` (down, mapped) or `GetActivityInfoRsp` for an Irodori
  activity: `irodori_info.poetry_data.theme_data_list[].min_progress` and `max_progress`, sent
  on login while the activity is open; `IrodoriScanEntityRsp` (down, unmapped) carries the same
  pair for the current theme.
- **Derivation:** `min_progress` to `minInspiration` and `max_progress` to `inspirationLimit` by
  `theme_id`; one packet set of an open Irodori covers every theme.
- **Recoverable:** full: official 3.4's rows already hold them; a packet set only confirms a later
  version kept them.
- **Recorded:** `[11-30-2026]` plan 062, FEA-358, `feat/activity-kinds-b`.
- [11-30-2026] The pack's poetry rows carry `minInspiration` 4 and `inspirationLimit` 9, 17 and 8.

### Slab buff ability names

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `slab_loop.rs`, the slab's
  buff schemes, not built).
- **Missing:** `ChannellerSlabBuffExcelConfig.ability_name`, the ability group a worn slab buff
  puts on the team at a loop challenge's begin (official `fillSchemeAbilityGroupVec` and
  `onChallengeBeginEvent`). The kind keeps the buffs a player gains but cannot wear them (no 7.2
  or base command for the wear requests), so nothing reads the names yet.
- **Why server-side:** the 7.2 `ChannellerSlabBuffExcelConfigData` carries `id`, `materialID`,
  `buffQualityType`, `descParam` and text hashes only. The official 3.4 server table holds the
  names (`ActivityAbility_EnergyDisk_*`) for its 22 rows, ids 38 to 59, the same ids as the 7.2
  table; buffs 1 to 37 have a row in neither. A pack seed from it fills them.
- **Packets:** none needed while the 3.4 table stands; a 7.2 packet set would be
  `AbilityChangeNotify` (down, 3232) on the team entity at a loop challenge's begin with buffs
  worn, which no 7.2 client can do (no slab activity runs).
- **Derivation:** seed `abilityName` on each buff row by id from the 3.4 table.
- **Recoverable:** full (from the 3.4 server table).
- **Recorded:** `[11-30-2026]` plan 062, `feat/activity-kinds-c` (FEA-248).
- `[11-30-2026]` The live pack's buff rows carry the names as `abilityName`, each a group of the
  7.2 activity ability groups; 062's `slab_buff.rs` wears the buffs and adds the names
  (`feat/activity-kinds-c-rest`, FEA-248).
- `[11-30-2026]` plan 074, `feat/gcg-modes-tavern`: the pick matches' AI fallback is built on an
  equal fallback, multi's `gcg_pick_ai_ms` defaulting to official 3.4's longest card game rank
  AI wait (120 s); the festival rows' own `match_ai_time_limit`, `ai_game_id` and AI decks are
  still wanted.
- `[11-30-2026]` plan 074, `feat/gcg-modes-tavern`: still missing. Omnipotent Guide, Practice and
  Reinforcements count as built on their card text, the equal fallback, with 510203 and 510302
  left out (neutral: no text says what they do); a packet set of each mode's start snapshot and
  packs replaces them.

### Crystal link level opens and difficulties

- **Plans:** `062_FEATURE_ACTIVITY.md` (`open-shen-feature-activity` `crystal_link.rs`, the
  crystal link kind).
- **Missing:** the `NEW_ACTIVITY_ACTION_OPEN_CRYSTAL_LINK_LEVEL` day execs of activities 5123 and
  5189 (official `execAction` opens a level by them), and the
  `ActivityCrystalLinkDifficultyExcelConfigData` rows of schedules 5067001 and 5123001 (official
  refuses an entry whose schedule has no row for the picked difficulty), and the ability groups of
  the V3 buffs, cond and effect buffs 37 to 54 (`ActivityAbility_CrystalLink_TriggerV3_Stage_*`,
  `ActivityAbility_CrystalLink_V3_Buff_Stage_*`), which levels 13 to 18 offer.
- **Why server-side:** the execs are server-only (`Server/NewActivityExec.json`); the official 3.4
  file lists 5067's six level opens, days 1 to 6, and nothing for the later schedules. The 7.2
  difficulty table carries schedule 5189001's three rows only; the official 3.4 table holds
  5067001's (dungeon levels 39, 69 and 89 at score ratios 1, 2 and 4), and no table holds
  5123001's. Official adds a buff's `abilityGroupName` from the server's group set; the 7.2
  client data holds the V3 names only as abilities, and the 3.4 set predates them.
- **Packets:** `ActivityInfoNotify` (down) of a crystal link at each daily refresh: a level's
  `is_open` turning true gives its exec's day. `CrystalLinkEnterDungeonRsp` (down, base 305) with
  `DungeonSettleNotify`'s `crystal_link_settle_info` and the scene's monster levels give a
  difficulty's dungeon level and score ratio. `AbilityChangeNotify` (down, 3232) on the team's
  avatars at a level 13 to 18 gallery start lists a V3 group's target abilities.
- **Derivation:** an exec row `{activityId, openDay, type, param: [levelId]}` per level; a
  difficulty row per schedule and difficulty id; an `AbilityGroup` entry per V3 name with the
  abilities its buff added.
- **Fallback:** a level no exec names opens from its row's `openDay`, which the 7.2 level table
  carries. A buff whose group the pack lacks adds its row's `abilityName` (the same name) as one
  ability on the copies, the equal fallback. The pack carries 5067001's rows from the 3.4 table
  and gives 5123001 rows equal to 5189001's.
- **Recoverable:** partial (the execs and 5123001's ratios need a packet set).
- **Recorded:** `[11-30-2026]` plan 062, `feat/activity-kinds-c-rest` (FEA-255).
- [12-02-2026] Unobtainable: activities 5123 and 5189 are a limited event that never rerunss;
  FEA-255 stays `blocked:` with that reason.

### World area ability groups

- **Plans:** `045_WORLD_ABILITY_ACTIONS.md` ("World area ability groups"; `open-shen-world-ability`
  `area.rs`), `044_WORLD_ABILITY_RUNTIME.md` (`group.rs`, the resources `AbilityGroupTable`).
- **Missing:** the `abilityGroupTargetType` and `targetAbilities` of
  `DynamicAbility_IceCreature_V7_2_Team`, which the 7.2 `WorldAreaConfigData` level 1 rows of
  Snezhnaya's areas 60 and 61 name in `teamAbilityGroupList`. The pack's `BinOutput/AbilityGroup`
  defines every other group the level 1 rows name, so the area hold warns once per world for this
  one and attaches the rest.
- **Why server-side:** official resolves each name through the server's ability group configs
  (`JsonConfigMgr::findAbilityGroupConfig` in hk4e-sources) and sends only the resulting
  abilities. AstaPS-Resource's `BinOutput/AbilityGroup` carries the other groups, which the pack
  imports; `DynamicAbility_IceCreature_V7_2_Team` has no source yet.
- **Packets:** `AbilityChangeNotify` (down, 3232): `entity_id` and `ability_control_block`
  (`ability_embryo_list` of `ability_name_hash`, `ability_override_name_hash`) on the team
  entity and each avatar, right after walking from area 59 into area 60 or 61 (the only change
  is `DynamicAbility_IceCreature_V7_2_Team`), and again on walking back.
- **Derivation:** the team entity's embryos added on entering 60 and removed on leaving it are
  the group's `targetAbilities`, its target type `ABILITY_GROUP_TARGET_TEAM`; resolve each
  `ability_name_hash` by hashing the 7.2 client's ability names. One crossing each way.
- **Recoverable:** full for the abilities; `targetTalents` leaves no trace, a guess (none).
- **Recorded:** `[11-30-2026]` plan 045, `feat/world-ability-frigid` (WLD-409, CMB-116).
- [11-30-2026] WLD-409, CMB-116: the pack's `BinOutput/AbilityGroup/AbilityGroup_WorldArea.json`
  defines the other 44 groups the area rows name, `DynamicAbility_IceCreature_V7_0_Team` among
  them, so the Snezhnaya frigid attaches in areas 55 to 61.
- [12-02-2026] WLD-409, WLD-417: a pack's `Server/TeamAbilityZone.json` may also place
  `V7_2_DynamicAbility_IceCreature_SkillDisable_Team` by zone; the team entity then holds it
  inside those outlines without the group, and never twice should the group give it too.
- [12-02-2026] Closed, nothing left to settle: the pack's `BinOutput/AbilityGroup` defines
  `DynamicAbility_IceCreature_V7_2_Team`, a team group of
  `V7_2_DynamicAbility_IceCreature_SkillDisable_Team`, so areas 60 and 61 hold every group their
  rows name (WLD-409, `docs/wave77-unblocks`).
- [12-30-2026] WLD-473: which groups a dungeon or a room lends is server data too, the
  `team_ability_group_list` and `ability_group_list` of its groups' regions. The pack's
  `Server/SceneAbilityGroup.json` carries them by scene. Still missing: the scenes without a row
  that should have one, and what a place alone does not settle:
  - groups a scene lends only from some step on: 20366's magnet and ice parts, 20373's train,
    51061's arc light, the train of 51350;
  - groups a scene takes back at a step, which its row keeps: 20278's four, 20366's Natlan part,
    20401's cold and warmth;
  - scenes that lend their group on some visits only: 1099 (phlogiston) and 20197 (the dive), whose
    rows always do;
  - 20175's `TMHY_SorushForbid_Controller`, which comes after entering and is in no ability group.

  Same packets and derivation, read after entering.

### Gacha activity targets

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Gacha activity"; resources `excel/gacha_activity.rs`,
  feature-activity `gacha_activity.rs`).
- **Missing:** `ActivityGachaTargetExcelConfig`: each target's type, id (a gathered item, an
  element type or a monster id), stage groups, robot trait and value, weight and progress
  scale. Without it no gather, element or monster counts toward a gacha activity stage, so the
  stages never finish and robots are never weighted.
- **Why server-side:** official `GachaActivity::checkAndUpdate` and `randWeightProduct` read it
  from the server's config (hk4e-sources); the 7.2 client carries only the base, robot, stage
  and stage text tables.
- **Packets:**
  - `ActivityInfoNotify` (down) of activity 5080 after each gather, element attunement or kill
    with the widget slotted: `gacha_info.gacha_stage_data_list[].target_num_map` (7.2 field 3)
    names the target id and its count.
  - `GachaActivityPercentNotify` (down, base 620, unmapped in 7.2) carries the same map for the
    current sub stage.
- **Derivation:** a target id appearing under a stage gives its type (the stage's) and a group
  of that stage; the count added per action gives the scale. Weight and trait need many robot
  creations and stay a guess.
- **Recoverable:** partial (ids, groups and scales; weights and traits stay a guess). Official
  3.4's table covers activity 5080 in full and is the source.
- **Recorded:** `[11-30-2026]` plan 062, `feat/feature-activity-gacha-robots` (FEA-346).
- [11-30-2026] The pack carries official 3.4's 77 target rows as
  `Server/ActivityGachaTarget.json` (`targetId`, `id`, `type`, `groupIdList`, `robotType`,
  `robotNum`, `weight`, `scale`); 7.2's activity 5080 uses the same stage and group ids.

### Irodori flower answers and chess level days

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Irodori chess cards, flower arranging and master
  levels", `irodori.rs`; 017's `IrodoriFlowerGroupRow`, `IrodoriFlowerThemeRow::group_id` and
  `IrodoriChessLevelRow::open_day`).
- **Missing:** `IrodoriFlowerGroupExcelConfigData.flowerList` (each slot's `slotIdentifier` and
  `configId`: the arrangement that satisfies a flower theme), `IrodoriFlowerThemeExcelConfigData`'s
  group id and `IrodoriChessLevelExcelConfigData.openDays`. Without the slot list no arrangement
  satisfies a theme through the edit request (the GM finish still does). A theme without a group
  id takes its own id and a level without `openDays` its level id, as every official 3.4 row has
  them. Official 3.4's four group rows hold eight slots each (`FrontScene`, `BehindScene` and
  `VitalFlower1` to `VitalFlower6`); the next pack should carry them.
- **Why server-side:** the 7.2 client's rows drop these columns; only the server compares an
  arrangement with its group and gates a chess level by day.
- **Packets:** `ActivityInfoNotify` (down, mapped) or `GetActivityInfoRsp` for an open Irodori:
  `irodori_info.chess_data.level_data_list[].open_time` per level. The flower answer never
  leaves the server; `IrodoriEditFlowerCombinationRsp` (down, unmapped) only says whether an
  arrangement satisfied its theme.
- **Derivation:** each level's `open_time` against the schedule's day starts and the chess open
  cond's day gives `openDays`; one packet set covers every level. The slot answers can only be
  confirmed one arrangement at a time from `is_can_take_reward`.
- **Recoverable:** full from official 3.4's rows for all three; a later version's changes to
  the flower answers are guess only.
- **Recorded:** `[11-30-2026]` plan 062, FEA-358, `feat/feature-activity-fungus-irodori-chess`.
- [12-02-2026] FEA-358's slot answers, group ids and open days come from official 3.4's rows, so its
  check waits on a pack carrying them, not on server data.
- [12-03-2026] FEA-358: pack `7.2.0-wave98` carries official 3.4's `flowerList` (eight slots on
  each of the four group rows), the theme rows' group ids 1 to 4 and the chess levels' `openDays`
  1 to 4. Nothing in this entry is missing any more.

### Spice stage opens

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Stubbed kinds, part 1"; `open-shen-feature-activity`
  `spice.rs`).
- **Missing:** the server conds of spice activity 5125 (cond group 512501): which cond opens each
  `ActivitySpiceStageDataExcelConfigData` stage through `NEW_ACTIVITY_ACTION_OPEN_SPICE_STAGE`, and
  what it waits on (a day, a quest). Without them the stand-in opens a stage on the row's
  `openDayIndex`, which ignores any quest gate.
- **Why server-side:** official opens a stage only from that cond exec (`SpiceActivity::execAction`
  in hk4e-sources); the conds' `meetExec` lives in the server cond table, which 7.2 strips. Official
  3.4 carries them for the earlier run, 5066 (5066003 to 5066009: day N and quest 7166302 finished).
- **Packets:** `ActivityInfoNotify` and `GetActivityInfoRsp` (down) for activity 5125:
  `spice_info.spice_stage_data_list` (`stage_id`, `is_open`), each time it changes, with the
  login's day index and the player's finished quests around the change.
- **Derivation:** the first info listing a stage open gives its cond: `DAYS_GREAT_EQUAL` the day
  index, plus `QUEST_FINISH` of a quest finished just before when the day alone came earlier; one
  cond row per stage with an `OPEN_SPICE_STAGE` exec naming it.
- **Recoverable:** full for the day; the quest gate only when a quest finish precedes the open.
- **Recorded:** `[11-30-2026]` plan 062, `feat/feature-activity-stub-kinds-1` (FEA-285).

### Bartender formula unlocks

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Stubbed kinds, part 4"; resources `excel/bartender.rs`,
  feature-activity `bartender.rs`).
- **Missing:** `BartenderFormulaExcelConfigData`'s `isDefaultUnlock` and `unlockQuest` for
  formulas 1023 and 1024, newer than 3.4: the formulas a bartender record holds from its start
  and at every login, and the formulas a sub quest's start unlocks. The pack carries official
  3.4's values for the other 22 formulas; the server reads both as optional columns and, without
  them, unlocks a formula only by completing an order with it, so 1023 and 1024 stay locked until
  then (equal fallback).
- **Why server-side:** official `BartenderActivity` reads both columns from the server's config
  (hk4e-sources); the 7.2 client's formula rows carry only the materials, affixes and texts.
- **Packets:** `ActivityInfoNotify` and `GetActivityInfoRsp` (down) for the bartender activity:
  `bartender_info.unlocked_formula_list` on the first login with the activity open, and again
  after each quest accepted while it is open.
- **Derivation:** for 1023 and 1024 only: listed on the first login, before any order, is a
  default unlock; first listed right after a sub quest's start, with no order completed between,
  gives that formula's `unlockQuest`.
- **Recoverable:** full for the default unlocks; the quest unlocks only for quests a given
  player accepts.
- **Recorded:** `[11-30-2026]` plan 062, `feat/feature-activity-stub-kinds-4` (FEA-285).
- [12-01-2026] `BartenderBasicExcelConfigData`'s `sceneId`, the bar's room that the content close
  locks, is absent from 7.2 as well. Official 3.4 data names scene 1068 for activity 5062; the
  server reads it as an optional column and, without it, locks no room (062 "Stubbed kinds,
  part 7").
- [12-01-2026] FEA-285: the pack's `BartenderBasicExcelConfigData` row for activity 5062 carries
  official 3.4's `sceneId` 1068, so the room lock no longer waits on server data. Formulas 1023
  and 1024 still have neither column (`docs/wave76-unblocks`).

### Aster ability groups

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Stubbed kinds, part 4"; feature-activity `aster.rs`),
  `044_WORLD_ABILITY_RUNTIME.md` (`open-shen-world-ability` `group.rs`).
- **Missing:** `ActivityAbilityGroupExcelConfigData`'s `abilityGroup` on activity 2001's rows,
  indexes 1 to 9 (avatars 10000031, 10000033, 10000006, 10000036, 10000024, 10000027,
  10000034, 10000023 and 10000041). Official 3.4 names
  `ActivityAbility_Aster_SpecialAvatarDamageUp_60` on each; the 7.2 rows carry only the
  activity, index, avatar and name. Without the column the Aster kind has no group to give its
  avatars at the start and login (official `initAbilityGroup`) nor to take back at the settle
  (`clearAbilityGroup`), so it builds none. The group itself is defined in the pack's
  `BinOutput/AbilityGroup/AbilityGroup_Activity_Aster.json`.
- **Why server-side:** official `AsterActivity::initAbilityGroup` reads the rule's `ability_group`
  from the server's config (hk4e-sources) and adds it through
  `addAvatarFilterAbilityGroup([avatar_id], [group])`; the client hears only the abilities.
- **Packets:** `AbilityChangeNotify` (down, 3232) for each of the nine avatars on the first login
  with the Aster activity open, and again when its settle takes them back.
- **Derivation:** the embryos each listed avatar gains are the group's target abilities; the
  name is the one group the pack defines with them. One login with the activity open.
- **Recoverable:** full, the official 3.4 value being the same name on all nine rows.
- **Recorded:** `[12-01-2026]` plan 062, `feat/feature-activity-aster-bartender-runtime` (FEA-285).
- [12-01-2026] Filled: the pack's `ActivityAbilityGroupExcelConfigData` rows 1 to 9 carry official
  3.4's `abilityGroup`, `ActivityAbility_Aster_SpecialAvatarDamageUp_60`, which FEA-369 gives
  their avatars.

### Aster mission rewards

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Stubbed kinds, part 4"; feature-activity `aster.rs`).
- **Missing:** the item lines of the first two slots of rewards 3000001 to 3000015, the Aster
  mission watchers' rewards, empty in the 7.2 rows ahead of their Primogems and Mora. No reward
  the Aster watchers pay carries Aster credit (109) or token (110), so the shop's currency has
  no source but a GM grant.
- **Why server-side:** official grants a watcher reward from the server's reward config
  (hk4e-sources); the 7.2 client's rows keep only the lines it shows.
- **Packets:** `ActivityTakeWatcherRewardRsp` (down) for an Aster mission watcher, with the
  activity info's `aster_info.aster_credit` and `aster_token` (`GetActivityInfoRsp`, down)
  before and after it.
- **Derivation:** the credit and token rise across one take are that reward's 109 and 110
  lines.
- **Recoverable:** only while an Aster activity runs; a packet set of one take per reward
  settles it.
- **Recorded:** `[12-01-2026]` plan 062, `feat/feature-activity-aster-bartender-runtime` (FEA-285).
- [12-02-2026] Unobtainable: Aster is a limited event that never reruns; FEA-285 stays `blocked:`
  with that reason.

### Activity ability group names

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Activity ability groups"; resources `excel/activity.rs`,
  feature-activity `ability_group.rs`), `044_WORLD_ABILITY_RUNTIME.md` (the avatar filter).
- **Missing:** the server column `abilityGroup` of `ActivityAbilityGroupExcelConfigData` rows for
  an activity after 3.4 (the 7.2 table adds none yet). Without it the activity's start and login
  attach nothing for the row's avatar (neutral fallback). Not here: activity 2001's rows 1 to 9
  (Aster, official 3.4 `ActivityAbility_Aster_SpecialAvatarDamageUp_60`) are official 3.4 values
  the next pack seeds like the other stripped 7.2 columns, a pack prerequisite for FEA-369.
- **Why server-side:** official reads the column from its own copy of the table
  (`ActivityAbilityGroupExcelConfigMgr` in hk4e-sources); the 7.2 client's rows keep only the
  index, activity, avatar or weapon and the name text.
- **Packets:** `AbilityChangeNotify` (down, 3232) for each of the player's avatars right after the
  activity's first login or start: `ability_embryo_list` gains the group's ability on the listed
  avatars only.
- **Derivation:** the added embryo's `ability_name_hash` against the hashes of every ability name
  in the 7.2 client's ability configs gives the ability, and the pack's group files the group
  naming it; one packet set per activity, with each listed avatar in the team at least once.
- **Recoverable:** partial: a post-3.4 activity's rows only as far as a packet set fields the
  listed avatars.
- **Recorded:** `[12-01-2026]` plan 062, `feat/world-ability-avatar-filter-groups` (FEA-369).
- [12-01-2026] The pack's rows 1 to 9 carry the Aster name and rows 10 to 12 (activity 3001,
  weapon 11413) official 3.4's `ActivityAbility_DragonSpine_WeaponLv01` to `Lv03`, so FEA-369's
  prerequisite is met; the names of activities after 3.4 are still missing.

### Automatic Artistry runs

- **Plans:** `076_GCG_ENGINE.md` "Automatic Artistry (7.2)", `074_FEATURE_GCG.md` "Heated Battle
  Mode" (`open-shen-gcg-engine`, `open-shen-multi`).
- **Missing:** the run around Automatic Artistry's battles: how many battles a run holds and when
  it ends (wins and remaining defeats), the reward offers before each battle (which characters,
  supports, equipment and events, from which pools, at which battle), the other players' lineups
  each battle is fought against, the battle's action cap and the discover refresh count, and the
  server's answer to the page's start and pick (`GCGAutoBattleCardChooseReq`, 7.2 7097): its
  reply's retcode on 26937 and what is sent after it before the run's first battle. Today one
  duel is one battle between the two seated decks, with one refresh a side and a 500 action cap,
  and 7097 is answered `FEATURE_CLOSED`.
- **Why server-side:** the 7.2 client holds `ActivityGCGPVPABCOverallExcelConfigData` and
  `ActivityGCGPVPABCResultConfigData` with unnamed columns; the pools, the lineup records
  (`RETCODE_GCG_AUTO_BATTLE_CARD_PLATFORM_RECORD_NOT_FIND`) and the run state live on the server.
- **Packets:** `GCGAutoBattleCardChooseReq` (up, 7097) with `GCGAutoBattleCardChooseRsp` (down,
  26937) and every packet down until the run's first battle starts; `GCGMessagePackNotify`
  (down, 24089) through an Automatic Artistry run: its
  `Discover` phase changes (the offer's guids, kind and effect), `discover_refresh_count` (1137),
  `change_character_index` (248), each phase change between `AUTO_BATTLE_CARD_START` (13),
  `_PRE_MAIN` (15) and `_MAIN` (14), and the `game_over`; the duel snapshot (`GCGDuel`, the
  player fields' 7.2 field 623) a client gets at each battle's start; the activity's detail
  (`GCGAutoBattleCardDetailInfo`, activity info oneof 1700) before and after a run.
- **Derivation:** the offers per battle index give the pools and their sizes; the opposing
  lineups per battle index give the record selection; the count on the player field gives the
  refresh count; the battle number at the run's end against wins and losses gives the run's
  length and its defeats; a battle's action count at a draw gives the cap.
- **Recoverable:** partial: pools and counts from enough runs; the lineup selection rule stays a
  guess.
- **Recorded:** `[12-01-2026]` 076, `feat/gcg-engine-automatic-artistry` (GCG-65, GCG-30).
- [12-01-2026] 074 "Heated Battle Mode", `feat/feature-activity-gcg-auto-battle` (GCG-65): which
  settles step activity 5230's round watchers (1523001 `_FINISH_ROUND_NUM_REACH`, 1523002
  `_ROUND_WIN_NUM_REACH`) and when its battle watcher (1523003
  `_FINISH_BATTLE_AND_ROUND_WIN_NUM_REACH`, param 0 `4`) finishes. Built: each settled duel is one
  round; the battle watcher is not built. `ActivityUpdateWatcherNotify` for the three watchers
  through a run, beside the run's phase changes and `game_over`s, settles both.
- [12-02-2026] Also server logic the client only shows: the phase changes between automatic turns,
  the first non-Burst skill pick and the 500 action cap (GCG-65). Packets: `GCGMessagePackNotify`
  (down, 24089) through a whole automatic battle.

### Co-op scaling row 1 attack

- **Plans:** `042_WORLD_COMBAT_PROPS.md` (world-combat `props/init.rs`, resources
  `excel/monster.rs`).
- **Missing:** the 7.2 server's `FIGHT_PROP_ATTACK_MP_PERCENT` values of
  `EntityMultiPlayerExcelConfigData` row 1, the row most open world monsters name. Official 3.4
  gives 0.1, 0.25 and 0.4; the 7.2 client table has 0. The live pack carries the 3.4 values.
- **Why server-side:** official reads its own copy of the table (`EntityMutiPlayerFixData` in
  hk4e-sources), which the client never receives.
- **Packets:** `SceneEntityAppearNotify` (down, 4469) of a row 1 monster (a hilichurl) while
  alone, then `EntityFightPropUpdateNotify` (down, 23211) for it as a second, third and fourth
  player join the world.
- **Derivation:** `FIGHT_PROP_CUR_ATTACK` after each join over the value alone, minus 1, is the
  row's ATK percent for that player count; one packet set per count from 2 to 4.
- **Recoverable:** full.
- **Recorded:** `[12-01-2026]` plan 042, `fix/world-ability-entity-multiplayer-scaling` (CMB-6).
- [12-01-2026] Closed, nothing left to settle: the pack's `EntityMultiPlayerExcelConfigData` row
  1 carries official 3.4's `FIGHT_PROP_ATTACK_MP_PERCENT` 0.1, 0.25 and 0.4 (CMB-6,
  `docs/wave76-unblocks`).

### Mechanicus rotation slots

- **Plans:** `051_WORLD_PLAY.md` "Foundations and `FoundationReq`" (world-play
  `multistage/foundation.rs`).
- **Missing:** which slots of `CONST_VALUE_MECHANICUS_ROTATION_PARAM` (`180`, `90`, `-180`, `90`)
  official's `getMechanicusRotation1Speed` and `getMechanicusRotation1Angle` read. Built on the
  guess slot 0 is the speed and slot 1 the angle: a tower's rotate turns it 90 degrees at 180
  degrees a second and refuses another rotate for half a second.
- **Why server-side:** the client holds the row, but the getters that pick its slots are server
  code the 3.4 sources do not include. The 7.2 client's const value lookups never ask for it
  (they ask for its neighbour, the card param), so the client settles nothing (009 12-01).
- **Packets:** `FoundationReq` (up, 21412) with op `ROTATE` on a built rotating tower (chess gear
  4 or 11, Irodori gear 4 or 11), then the `PlatformStartRouteNotify` (down) for the tower and the
  `FoundationRsp` (down, 20266); a second rotate sent at once.
- **Derivation:** the notify's lone route point: its `rotation_speed` `w` in degrees is the speed,
  its yaw less the tower's yaw before is the angle; the second rotate's retcode (9266 or 0)
  confirms the wait. One packet set settles it.
- **Recoverable:** full.
- **Recorded:** `[12-01-2026]` plan 051, `feat/world-play-foundation-rotate` (WLD-387).

### Avatar extra props

- **Plans:** `056_PLAYER_AVATAR.md` (player-core `avatar/extra_prop.rs`).
- **Missing:** `AvatarExtraPropExcelConfigData` rows 1002, 1003 and 1004, which the 7.2 items
  121273, 121274 and 121275 add (`ITEM_USE_ADD_AVATAR_EXTRA_PROPERTY` on the player's avatar).
  The 7.2 table holds only 1001 (3 base ATK, at most once), the one official 3.4 row. The three
  items are used on gain; gaining one today uses it up and adds nothing, as official does for an
  unknown id.
- **Why server-side:** unknown: the client table lacks the rows its own items name, so either the
  client table is trimmed or the rows live only in the server's excel. A 7.2 client file holding
  them would settle it.
- **Packets:** the packet that grants one of the three items (its `ItemAddHintNotify`, down, or
  the reward naming it), then the `AvatarFightPropUpdateNotify` (down) of the player's avatar that
  follows; the item gained again until the notify stops.
- **Derivation:** each fight prop the notify raises over its value before, divided by the gains so
  far and truncated as official, is a prop and its value per use; the use after which nothing
  rises gives `maxCount`. One packet set per item.
- **Recoverable:** full.
- **Recorded:** `[12-01-2026]` plan 056, `feat/player-core-main-prop-guarantee` (ACC-299).

### Spring const slots

- **Plans:** `039_WORLD_SCENE_CORE.md` "Statues, the safe point and the main scene" (world-scene
  `spring.rs`).
- **Missing:** which slots of `CONST_VALUE_SPRING_RECOVER_PARAM` (`1`, `10`, `0.3`, `0.1`)
  official's `getHpSpringRatio` and `getRecoverHpPercent` read, and of
  `CONST_VALUE_SPRING_RECOVER_TIME` (`1500`, `15`) its `getSpringFullRecoverTime` and
  `getSpringRecoverInterval`. Built on the guess slot 0 and slot 1 in that order: one HP per
  volume, a manual use heals a tenth of max HP, the pool refills in 1500 s in 15 s ticks.
- **Why server-side:** the client holds the rows, but the getters that pick their slots are server
  code the 3.4 sources inline away.
- **Packets:** `PlayerPropNotify` (down) with `CUR_SPRING_VOLUME` (10003) while the pool refills
  after a heal, timestamped; `EntityFightPropChangeReasonNotify` (down) with change HP reason
  `ADD_STATUE` and its `prop_delta`, next to the `CUR_SPRING_VOLUME` drop it costs, on walking a
  hurt avatar onto a Statue of The Seven; `SpringUseRsp` (down, 4882) after the statue's manual
  heal.
- **Derivation:** the HP delta over the volume drop is the HP per volume; a manual heal's delta
  over max HP is the percent; the interval between refill notifies is the tick and the step over
  the max volume times the tick gives the full refill time. One packet set of each settles it.
- **Recoverable:** full.
- **Recorded:** `[12-01-2026]` plan 039, `feat/world-scene-spring-safe-point` (CMB-170, CMB-171).

### Scene open areas

- **Plans:** `039_WORLD_SCENE_CORE.md` "Statues, the safe point and the main scene" (world-scene
  `unexpected_pos.rs`, resources `SceneOpenArea`).
- **Missing:** a current `Scripts/Scene/3/scene3_open_area.json`, the xz polygon official
  `checkUnexpectedPos` keeps players inside. The 7.2 pack holds the files of scenes 3 to 7, 9
  and 2001 to 2005, but scene 3's outline predates the regions added since 3.x, so turning
  `[game.world] check_unexpected_pos` on with this pack sends players in those regions to the
  safe point every 15 s. That is why the switch stays off by default. A scene without a file
  holds everything.
- **Why server-side:** a server scene script file; the client never loads it.
- **Packets:** none carries the polygon. A packet set only shows where official stops a player:
  `PlayerEnterSceneNotify` (down) with enter reason `GM` and the scene row's safe point position,
  right after the avatar's last `EntityMoveInfo` outside the explored map.
- **Derivation:** each drag gives one point outside the area; a polygon needs many, so
  only a rough outline follows.
- **Recoverable:** guess only.
- **Recorded:** `[12-01-2026]` plan 039, `feat/world-scene-spring-safe-point` (WLD-415).

### Spiral Abyss floor skip

- **Plans:** `070_FEATURE_TOWER.md` "First visit" (feature-tower `skip.rs`).
- **Missing:** whether the 7.2 server grants the skipped chambers' rewards. 7.2 answers list no
  items in `skip_floor_granted_reward_item_map`, the answer that skips included, so it is open
  whether 7.2 grants them, lists them elsewhere or grants nothing. Official 3.4
  `trySkipFloorAndGrantReward` keeps only the commemorative reward; its skip table is loaded and
  never read. Built on the 3.4 skeleton: the skipped floors' chambers not yet passed get three
  stars and their first pass reward under `TOWER_SKIP_FLOOR_REWARD`, listed in the map; passed
  chambers keep theirs, the star chests stay claimable and the running period's summary counts
  the skipped floors.
- **Settled (7.2 behaviour):** the last period's highest floor past the corridor at nine stars
  picks the `TowerSkipFloorExcelConfigData` row (floor 11 full: row 11; floor 12 full: row 12;
  floor 12 reached with floor 11 short of nine stars: no skip). `skip_to_floor_index` is the
  row's `cur_level_index` itself (row 11: 9, row 12: 10). `skip_floor_state` is `CAN_NOT_SKIP`
  for a period with no skip, `HAS_REWARD` on the answer that skips and `TAKEN_REWARD` on every
  later `TowerAllDataRsp` of that period, which still carries `skip_to_floor_index`. `NONE` is
  taken as never sent while the tower is open.
- **Open:** the 7.2 `TowerScheduleExcelConfigData` column `CACGKJMEHFE` is 1 from schedule 96
  on and absent before; it is read as the schedule's floor skip switch (`floor_skip`) and only
  such a schedule skips (inferred). Its meaning could also be a monthly cadence marker. The 7.2
  answer to a `TowerAllDataReq` without `is_interact` sent before the period's first visit,
  while a skip is pending, is unknown; it is built as `CAN_NOT_SKIP` with index 0.
- **Why server-side:** the rule is server code newer than the 3.4 sources; the client only shows
  what `TowerAllDataRsp` says.
- **Packets:** the first `TowerAllDataRsp` (down, 5207) of a period, sent when the Abyss menu is
  first opened at the teleporter (`TowerAllDataReq` with `is_interact`); the item notifies and
  mails around it; `TowerFloorRecordChangeNotify` for the skipped floors; and any
  `TowerAllDataRsp` of that period sent before it.
- **Derivation:** item notifies or mails with reason `TOWER_SKIP_FLOOR_REWARD` right after the
  skipping answer settle whether 7.2 grants the skipped chambers' rewards and which; their
  absence, with the skipped floors' records at three stars, means nothing is granted. The
  `skip_floor_state` (662) and `skip_to_floor_index` (1) of an answer before the skipping one
  settle the answer before the first visit.
- **Recoverable:** full.
- **Recorded:** `[12-01-2026]` plan 070, `feat/feature-tower-skip-floor` (DUN-115).
- `[12-02-2026]` plan 070, `fix/feature-tower-skip-answer` (DUN-115): the row pick,
  `skip_to_floor_index` and `skip_floor_state` settled as above; the reward map stays open.
- `[12-02-2026]` plan 070, `fix/feature-tower-skip-answer` (DUN-115): the answer before the
  period's first visit added to Open.

### Web event schedules

- **Plans:** `062_FEATURE_ACTIVITY.md` "Web events" (feature-activity `h5_activity.rs`),
  `018_RESOURCE_PACK.md`.
- **Missing:** the rows of official `t_h5_activity_schedule_config`: each web event schedule's
  id, `H5ActivityExcelConfigData` event id, begin, end and content close times, prefab path, the
  two links and the entrance flag. The pack's `Server/H5ActivitySchedule.json` is optional and
  ships absent, so no web event opens and no `H5ActivityWatcherExcelConfigData` watcher is added.
- **Why server-side:** an ops database table; the client gets only `GetAllH5ActivityInfoRsp`.
- **Packets:** `GetAllH5ActivityInfoRsp` (down, 20074), sent when the client asks for the web
  events, and `H5ActivityIdsNotify` (down, unmapped in 7.2) at login and on a schedule change.
- **Derivation:** each `H5ActivityInfo` gives `begin_time`, `end_time`, `content_close_time`,
  `prefab_path`, `url` and `is_entrance_open` directly; the 7.2 schema maps no schedule or event
  id in it, so `H5ActivityIdsNotify`'s map (schedule id to event id) or the client's tab for the
  link names them. One packet set per schedule while it runs; past schedules are out of reach.
- **Recoverable:** partial: the 7.2 command and field numbers for the ids are unrecovered, and
  a packet set gives only the link the region's server picked (official sends `url_cn` on an
  internal server, `url_os` otherwise).
- **Recorded:** `[12-01-2026]` plan 062, `feat/feature-activity-h5-events` (FEA-381).

### General match limit lists

- **Plans:** `071_FEATURE_MATCH.md` "Start and cancel" (game `seam/hide_and_seek.rs`
  `check_general_match`).
- **Missing:** `MatchExcelConfigData`'s `match_limit_list`, the limits (hide and seek maps) a
  general match's unit may be drawn on. Official `checkGeneralMatch` refuses a start meeting none
  (`MP_MATCH_LIMIT`) and `sendAddMatchUnitReq` sends the met ones as the unit's params. The 7.2
  rows carry no such column, so the hide and seek check reads the opening activity's
  `mapList` instead; for activity 5111 that is the official 3.4 list of match 1001.
- **Why server-side:** the client never checks a match's limits; only the server's start does.
- **Packets:** `PlayerMatchInfoNotify` (down, 29576) after `PlayerStartMatchReq` (up,
  20106) for match 1001 with a hide and seek activity open, from an account that meets every map
  cond, standing in the maps' scene; `PlayerMatchSuccNotify` (down, 20579) of a formed team.
- **Derivation:** the info notify's `match_param_list` is the unit's met limits, so an account
  meeting every cond lists the whole limit list; the success notify's
  `general_match_info.match_param` is one drawn limit. One packet set per activity schedule.
- **Recoverable:** full.
- **Recorded:** `[12-02-2026]` plan 071, `feat/feature-match-general-match-start` (FEA-382).

### Hide and seek play open and map unlock execs

- **Plans:** `071_FEATURE_MATCH.md` "Start and cancel", `062_FEATURE_ACTIVITY.md` (feature-activity
  `hide_and_seek.rs`).
- **Missing:** the hide and seek activities' `NewActivityExec` rows for
  `NEW_ACTIVITY_ACTION_OPEN_HIDE_AND_SEEK`, `CLOSE_HIDE_AND_SEEK` and
  `UNLOCK_HIDE_AND_SEEK_MAP`. Official `canStartHideAndSeek` refuses a general match start while
  the play is not opened (`MP_MATCH_PLAY_NOT_OPEN`) and `isMeetMatchLimit` skips a map no exec
  unlocked. Without the rows the play counts as open and every map of the activity as unlocked
  for as long as the activity is opening.
- **Why server-side:** activity execs live in the server's cond tables; the client only shows
  their effect.
- **Packets:** `GetActivityInfoRsp` (down, 26746) or `ActivityInfoNotify` (down, 3191) of the
  hide and seek activity, each day of its schedule; `PlayerStartMatchRsp` (down, 21663) to a start of match
  1001 before and after the play opens.
- **Derivation:** the detail's `unlock_map_list` (4) per day gives which cond unlocks which map;
  the start's retcode (1241 or 0) per day gives when the play opens and closes. One packet set per
  schedule day.
- **Recoverable:** full.
- **Recorded:** `[12-02-2026]` plan 071, `feat/feature-match-general-match-start` (FEA-382).

### Pari search hint gadgets

- **Plans:** `069_FEATURE_EXPLORATION.md` "`pari`" (feature-exploration `pari.rs`, game
  `seam/pari.rs`).
- **Missing:** the hint gadgets of the pari rows' `hintGroupIdList` groups, their block entries,
  and official's pari search rules. The pack's group scripts hold a `hintGadgetIdList` gadget in
  only 6 of offering 6's 36 hint groups (every group of offering 8 has one). The scene 3 blocks
  list only 10 of offering 6's hint groups (none of those 6) and 5 of offering 8's 22, so the
  other groups never load and their hint gadgets cannot be got: offering 6 has 6 points, none
  gettable, against an `openHintGadgetLimit` of 30, and offering 8 has 42, 6 gettable, against 40.
  Both searches stay `OFFERING_PARI_SEARCH_NOT_OPEN`, and offering 6's finish reward, which waits
  for a hint gadget in every hint group, is never paid. How official picks the hinted gadget,
  scatters the centre, treats a second search and counts a point got (kept for good here, though
  offering 8's gather points respawn) is built on the one-off gather point detector's rules (069)
  as a guess.
- **Why server-side:** the group scripts are server Lua (see "Server group, block and scene
  Lua"), and the search runs on the server: the client only sends the request and places the
  mark it is told.
- **Packets:**
  - `SceneEntityAppearNotify` (down, 4469): walking each hint group's area before and after its
    Plume is got; the group's gadgets with their `gadget_id`, `config_id` and `motion_info.pos`.
  - `SceneEntityDisappearNotify` (down, 1530) and `LifeStateChangeNotify` (down, 7450): getting a
    Plume; whether the hint gadget dies or only leaves its suite.
  - `OfferingPariSearchReq` (up, 4168), `OfferingPariSearchRsp` (down, 22277) and
    `OfferingPariSearchResultNotify` (down, 7387): pressing Reveal before and after 30 Plumes, twice
    in a row, and from two places; with `CombatInvocationsNotify` (up, 5791) for the avatar's
    position.
  - `OfferingPariSearchFinishNotify` (down, 21119): getting the hinted Plume, and getting another.
  - `PlayerOfferingDataNotify` (down, 8849) at login and `OfferingPariTakeFinishRewardRsp` (down,
    6529) after every Plume is got.
- **Derivation:** the appear notifies give each hint group's hint gadget and position, its script's
  missing member, and show the group loaded where no block lists it: its block entry follows as
  "Server group, block and scene Lua" derives one. A Reveal's notify gives the hinted `group_id` and
  `config_id` against the avatar's position (nearest or not), the distance from `hint_center_pos` to
  the gadget (`hintPositionOffset` or another reach) and `hint_radius`; the reply's retcode before
  30 Plumes and after all; the second Reveal whether the hint is kept; the order of the reply and
  the notify. The finish notify shows whether only the hinted gadget sends it.
  `OfferingPariDetailData` (571) at 13 against the Plumes got shows whether it is that count.
- **Recoverable:** partial (hint gadgets, positions and block entries full; the pick and scatter
  rules from enough Reveals; the got rule from the disappear notifies).
- **Recorded:** `[12-02-2026]` plan 069, `feat/feature-exploration-pari-search` (FEA-173).
- [12-02-2026] Partly settled: every hint group of both offerings is in a listed scene 3 block,
  loaded statically, so all 42 of offering 8's hint gathers can be got against its limit of 40
  and its search can open. Still missing: offering 6's hint gadgets (6 in its 36 groups against
  a limit of 30), and official's pick, scatter and got rules (`docs/wave78-unblocks`).

### Ranked match level scores

- **Plans:** `062_FEATURE_ACTIVITY.md` ("Activity play levels": `play_level.rs`, the game seam's
  `ranked_match.rs`).
- **Missing:** what a ranked match level's gallery (types `GALLERY_TYPE_RANKED_MATCH_SHOOTING`,
  `_PUZZLE`, `_SNOW_BALL` and `_TRAIN`, galleries 90401 to 90904) scores, and the group Lua of the
  levels' dungeon scenes that starts, scores and stops it. Without them the galleries never start,
  and a settle reports score 0, so the `ACTIVITY_PLAY_LEVEL_SUCC_SCORE_REACH` rows on the shooting,
  snowball and train plays never move; only `rankedmatch finish` (GM, ours) reaches them.
- **Why server-side:** the score comes from server Lua (`UpdatePlayerGalleryScore` or the gallery
  progress calls) in groups no client file carries; the 7.2 client's gallery info has no ranked
  match oneof.
- **Packets:**
  - `GalleryStartNotify` (down, 21594) and `SceneGalleryInfoNotify` (down, 8663): entering each
    level's dungeon (10931 to 10946, 9172 to 9175) and playing it; the gallery's progress entries
    and their values as targets are hit.
  - `DungeonSettleNotify` (down, 26907): the level's end; its ranked match settle info (7.0 names
    `ranked_match_shooting_settle_info`, `_puzzle_`, `_snow_ball_` and `_train_`) with `level_id`,
    `score`, `item_num` and `reason`. The maintainer-supplied 7.2 version dump names the shooting,
    puzzle and train settle messages, but its `DungeonSettleNotify` has no field for any of the four.
  - `BattlePassMissionUpdateNotify` (down, 9580) and `ActivityUpdateWatcherNotify` (down, 24207)
    after a finish: whether missions 40104, 40106, 40107 and watchers 12050201 to 12050412 move
    on the settle's score.
  - The levels' groups as "Server group, block and scene Lua" derives them.
- **Derivation:** the settle info's `score` against the progress values gives which key or
  progress Lua writes the score to; its `reason` gives the stop that counts as a success; the
  watcher updates confirm the score the threshold reads. One packet set per level of each play.
- **Recoverable:** no (activity 2050 is a limited 7.0 event; the packets above apply only to a
  rerun).
- **Recorded:** `[12-02-2026]` plan 062, `feat/world-play-ranked-match-level-watchers` (QST-145).
- [12-02-2026] Unobtainable: activity 2050 is a limited event that never reruns; QST-145's ranked
  match puzzle check stays `blocked:` with that reason.

### Avatar net reset and refusal

- **Plans:** `072_FEATURE_WIDGET.md` (feature-widget `avatar_net.rs`: `NetParam`, the week's
  reset), FEA-385.
- **Missing:** the limit itself is pack data (`CONST_VALUE_AVATAR_LINNEA_SKILL_CAPTURE_PARAM`:
  Linnea 10000130, five a week, and the three quest animals of 76189 to 76191). Missing is when
  the count resets, whether the listed quest animals count toward it, and the refusal past it.
  The server refills the nets at the Monday reset, lets the quest animals through for free (agent
  pick) and does nothing past the limit. Slot 2 of the const (200003) is in no refresh policy
  table, so it does not name the reset either; slot 3 (1004270000) is a `ReminderExcelConfigData`
  row, a client voice line.
- **Why server-side:** the server checks the count and answers each catch with it.
- **Packets:**
  - `AvatarLinneaSkillCaptureNotify` (down; unmapped in v72, 5923 per AstaPS; Starlight's 7.0
    numbering is 21488): taking an aimed shot as Linnea at a capturable animal, out of combat, six
    times in one week, then once more after the Monday reset, and once at a listed quest animal
    with the week spent; with its `retcode`, `cur_week_capture_num`, `entity_id` and `avatar_id`.
  - `PlayerLoginRsp` and the login burst: whatever carries the week's count at login, if anything.
- **Derivation:** the `retcode` past the limit is the refusal; the first count after the reset
  dates it; the quest animal's `retcode` and count say whether it is free. One week of catches
  and one catch after the reset settle it.
- **Recoverable:** full.
- **Recorded:** `[12-02-2026]` plan 072, `feat/feature-exploration-avatar-animal-capture` (FEA-385).
- [12-02-2026] The refusal's client half (009 12-02): past the limit the server now sends
  `AvatarLinneaSkillCaptureNotify` (5923) with retcode 14780 (`RET_SKILL_CAPTURE_OVER_LIMIT`), the
  one field the 7.2 client reads. Still missing: the reset day, whether the quest animals count,
  and whether official also sends the notify on a catch; the packets above settle them.
- [12-02-2026] Login: the 7.2 client reads only the notify's retcode, so a login send of the count
  would change nothing it shows; none is built until a packet set shows official sending one.

### On-gain chest drops

- **Plans:** `055_PLAYER_ITEM.md` (player-core `item/mod.rs` `classify`, `item/grant.rs`
  `open_chest`), ACC-303.
- **Missing:** the drop trees 31 `useOnGain` chest materials name (`ITEM_USE_OPEN_RANDOM_CHEST`,
  param 0), which neither `Server/DropTable.json` nor `Server/DropSubTable.json` has: 115044
  (23010110), 115048 (23020005), 121177 (1050431), 121303 (1050463), 121321 to 121324 (1050464
  to 1050467), 121362 (1050483), 121406 to 121408 (1050484 to 1050486), 121419 (1050488), 121420
  (1050487), 121427 to 121432 (212100501 to 212100506), 121441 (1050491), 121458 and 121459
  (1050505, 1050506), 121549 (1050511), 121681 to 121683 (1050575 to 1050577), 121705 and 121706
  (1050578, 1050579), 121742 and 121743 (1050596, 1050597). Without the row the chest does not
  classify, so a shop buy, reward claim or mail claim holding one refuses with `FAIL`, charging
  nothing and keeping the mail.
- **Why server-side:** drop trees live in the server's drop excel (`079#drop-trees`); the client
  holds only the drop id in the material's `itemUse`.
- **Packets:** obtainable whenever a player gains one of these chests, since official opens it
  on gain:
  - the gain itself: `BuyGoodsRsp` (down) for shop goods such as 103008 (shop 902) and 47001001
    to 47001006 (shop 63001), the reward or mail claim reply for the others.
  - `ItemAddHintNotify` (down, 5662) and `StoreItemChangeNotify` (down, 7608) right after it, with
    the rolled items and `reason`.
- **Derivation:** per gained chest, the items added beside the chest's own gain are one roll of
  its drop; the union over gains gives the leaf items, the count spread each `countRange`, the
  frequency each weight, as in [Drop trees](#drop-trees). One gain proves an item; tens per chest
  for weights.
- **Recoverable:** partial, as for [Drop trees](#drop-trees).
- **Recorded:** `[12-02-2026]` plan 055, `feat/player-core-gain-chest-phlogiston` (ACC-303).

### Hide and seek disappear punish

- **Plans:** `071_FEATURE_MATCH.md` (feature-activity `hide_and_seek.rs`'s `DISAPPEAR_RULES`,
  read by the game's `seam/hide_and_seek.rs` at a matched seek's settle).
- **Missing:** official `ActivityHideandSeekData`'s `is_punish_disappear`,
  `first_punish_disappear_time` and `repeat_punish_disappear_time` columns, which
  `doPlayerDisappearPunish` reads. Today the official 3.4 rows stand in as a code table (5111 on,
  180 s and 120 s; 5023 off), so any later hide and seek activity never bans a disappearance; a
  pack overlay replaces the table only if a later activity's rows differ.
- **Why server-side:** the 7.2 client's `ActivityHideAndSeekBasicConfigData` rows carry none of
  the three columns; only the server's activity table holds them.
- **Packets:** for a matched round of an activity with no 3.4 row:
  - `PlayerStartMatchRsp` (down, 21663) for a hide and seek matching start after the round, its
    `punish_end_time`, from a player who disconnected mid-seek for a measured time and came back
    before the settle, or one still disconnected at the settle.
  - `MultistagePlayInfoNotify` (down, 23302) with `hide_and_seek_info.stage_type` 4
    (`HIDE_AND_SEEK_STAGE_TYPE_SEEK`): the seek start time.
  - The disconnected player's own session: its last up packet before the drop (the disconnect
    time) and its next `PlayerLoginReq` (up, 23172) (the return time).
  - `HideAndSeekSettleNotify` (down, unmapped in 7.2) for the settle time the seek ended.
- **Derivation:** no ban for a player still disconnected at the settle means the activity's
  `is_punish_disappear` is off. Otherwise the ban count after a return (the
  `MatchPunishExcelConfigData` row whose `punishTime` the ban length matches) brackets the first
  threshold: the missed seconds are the return time minus the later of the disconnect and the seek
  start. Two or three rounds with different missed times settle the first and repeat thresholds.
- **Recoverable:** full for 5023 and 5111 (the 3.4 rows); full for a later activity, a few rounds
  each.
- **Recorded:** `[12-02-2026]` plan 071, `feat/feature-match-matched-starts`.

### Snezhnaya train calls

- **Plans:** `045_WORLD_ABILITY_ACTIONS.md` "Snezhnaya trains" (world-gadget `snezhnaya_train.rs`).
- **Missing:** how official answers a train call: where the called train starts, whether and when
  it starts moving, the clock its `start_time` counts on, and whether the call menu's request also
  counts as the quest's train call; and a station train's state when it spawns. Today a call
  places the caller's train at the call point, stopped, `start_time` the server's unix ms, and
  both call paths raise the quest's train call; with `[game.world] station_train_state` on (off
  by default) a station train stands stopped at its track's first route, else with no state.
- **Why server-side:** the answer is server behaviour; the 7.2 client only sends the call point's
  state and applies whatever state comes back.
- **Packets:** at a call point in Snezhnaya (scene 3):
  - `SnezhnayaTrainCallReq` (up, 24039) from the call menu, then the train's
    `SceneEntityAppearNotify` (down, 4469) with `SceneGadgetInfo.snezhnaya_train_state` (27) or
    its `SnezhnayaTrainStateNotify` (down, 27003) with the state and `entity_id`, each with the
    packet time.
  - The same after pressing the call trigger gadget 73154028, whose `AbilityInvocationsNotify`
    (up) carries argument 78 with the state.
  - Further 27003s while the called train runs, until it stops.
  - The appear of a station train gadget (73094006, 73144074, 73154183, 73154191).
- **Derivation:** the request's state against the answer's field by field gives the call rule:
  the route, point and progress it starts from, `is_started`, and `start_time` against the packet
  time (its clock). The later 27003s give when the train starts and stops. A station train's
  appear state against its `SnezhnayaTrainTrackExcelConfigData` row gives its start rule. A few
  calls from different call points settle it.
- **Recoverable:** full.
- **Recorded:** `[12-02-2026]` plan 045, `feat/world-gadget-snezhnaya-train` (CMB-173).

### Vehicle phlogiston start value

- **Plans:** `055_PLAYER_ITEM.md` (world-gadget `vehicle.rs`: `start_phlogiston`,
  `Vehicle::cur_phlogiston`), ACC-305.
- **Missing:** the phlogiston a Natlan saurian vehicle holds when it is made, and whether official
  refills it on its own. The limit is client data (`CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT`, 50);
  the start value and any refill are the server's. Today a vehicle whose config abilities hold an
  `Auto` or `Vehicle` target site starts at the limit, and those sites and the refill
  gadgets (ACC-397) move it.
- **Why server-side:** the server makes the vehicle and owns its value; the client only shows
  what the server sends.
- **Packets:** riding a collaboration drillhead saurian (gadget 45003012, 45003013 or 45003015):
  - `SceneEntityAppearNotify` (down, 4469) for the new vehicle: its
    `SceneGadgetInfo.vehicle_info.cur_phlogiston` (7.2 field 5).
  - `VehiclePhlogistonNotify` (down, 24894; `entity_id` 4, `cur_phlogiston` 5) after each spend
    of its elemental art, then while it stands idle and after its rider picks up a phlogiston ball
    (ability invoke argument 136, `AbilityMixinHumanDragonCollabPickPhlogistonBall`).
- **Derivation:** the appear's `cur_phlogiston` is the start value; notifies with no spend between
  them show a refill and its rate per second; one ride with a pause settles both.
- **Recoverable:** full.
- **Recorded:** `[12-02-2026]` plan 055, `feat/game-vehicle-phlogiston` (ACC-305).
- `[12-02-2026]` `feat/proto-v72-batch-r95`: the clock is no longer missing; the 7.2 client
  counts `start_time` on the scene time in ms (045 "Snezhnaya trains"), which calls now send.
  The rest stands.

### Start values of placed gadgets

- **Plans:** `046_WORLD_GROUP.md`, `100_EXPLORATION_SYSTEMS.md` (world-group `spawn.rs`), WLD-451.
- **Missing:** `server_global_value_config` on the gadget lines of the regions newer than official 4.0. About
  14,900 placed gadgets in 3,923 groups have abilities that read an `SGV_` value no line names. Fontaine's
  water wheels don't know how far they turn or which door they drive, and the nodes a player carries to nine
  of them are never handed out; the maglev points far from every known line don't know theirs; ice creatures
  and Nod-Krai's robots run on their defaults. The pack holds inferred values for 459 paint objects and says
  `persistent` for the 144 that stay painted; those of the scored matches are still missing.
- **Why server-side:** the values are a group script's, set as the server spawns the member.
- **Packets:** `SceneEntityAppearNotify` (down, 7.2 4469): each group member's ability sync state, its server
  global value map.
- **Derivation:** hash the `SGV_` names of the ability configs, match the keys, and write each value on the
  line of its group and config id. A value that differs between players is no start value. A paint puzzle's
  object wants "at least" (`SGV_ColorScore_CompareType` 1) of the color that hit it right before it went from
  state 0 to 201. That isn't red (0) for all: the Paint Seelie of vehicle 45004105 throws blue (4), and paint
  bombs color in orange (1). One that changed with no hit on it was changed by a script, a challenge or a
  quest step and tells no color. How much of a wall (`SplashDraw_01_*`) it takes
  (`SGV_ColorScore_CheckValue`) shows only in the packet.
- **Recoverable:** full, one sight of each member.
- **Recorded:** `[12-24-2026]` plan 100, `feat/maglev-lines` (WLD-451).

### Launcher cannon paths

- **Plans:** `100_EXPLORATION_SYSTEMS.md` (world-gadget `cannon.rs`), WLD-443.
- **Missing:** the flight of each of Fontaine's 231 launcher cannons (gadgets 70330512 and 70330768):
  the point array, its points and the speed the group's `SLC_ArkheCannon_Shoot` passes. The client's
  routes (`BinOutput/LevelDesign/Routes`) stop at the ones platforms take. Today the avatar follows
  the group's coins or flies 57 m along the barrel, at 15 m/s.
- **Why server-side:** the group script moves the avatar; the client only plays the launch.
- **Packets:** `AvatarFollowRouteNotify` (down, 7.2 cmd 7558, 7.3 cmd 28820): the route's points, their
  velocity and arrive range, `client_params` and `template_id`.
- **Derivation:** the cannon nearest to the first point owns the route.
- **Recoverable:** full, one shot per cannon.
- **Recorded:** `[12-23-2026]` plan 100, `feat/exploration-devices` (WLD-443).

### Human-dragon phlogiston ball pick

- **Plans:** `045_WORLD_ABILITY_ACTIONS.md` "Human-dragon phlogiston ball pick" (world-gadget
  `phlogiston_ball.rs`, ACC-306).
- **Missing:** what official does when a saurian of the human-dragon collaboration
  (`Vehicle_Natsaurus_Common_HumanDragonCollaboration`) draws in a phlogiston ball (gadget
  70331081, items 2030 and 2031) and the client sends ability invoke argument 136 naming the
  ball: which value it refills (the saurian's own, `VehicleInfo.cur_phlogiston`, or the player's
  prop 10054 and `SGV_PlayerTeam_Phlogiston`), by how much, and whether the ball's item is
  granted and hinted.
- **Why server-side:** the 7.2 client's pick (0x14C2EDCB0) only names the ball and changes no
  value; the refill is the server's answer.
- **Packets:** with a saurian of the collaboration picking up a ball dropped near it:
  - `AbilityInvocationsNotify` (up) with argument 136 and its `ball_entity_id`, and the entry's
    entity (the saurian).
  - Then, down: `VehiclePhlogistonNotify` (24894) naming the saurian, or `PlayerPropNotify` with
    prop 10054 and `ServerGlobalValueChangeNotify` on the team entity; the ball's
    `SceneEntityDisappearNotify`; any `ItemAddHintNotify` or `PlayerPropChangeReasonNotify`.
- **Derivation:** the value notify that follows says which value refills; its change against the
  ball item's `ITEM_USE_ADD_PHLOGISTON` param (20) gives the amount; the hint says whether the
  item counts as gained. Two picks, one with the value near its limit, settle the cap too.
- **Recoverable:** full.
- **Recorded:** `[12-02-2026]` plan 045, `feat/proto-v72-batch-r95` (ACC-306).

### Photo positions of later photo activities

- **Plans:** `062_FEATURE_ACTIVITY.md` "Login banner and the rerun kinds" (feature-activity
  `photo.rs`).
- **Missing:** how the photo positions of the photo activities newer than 3.4 (5201, 5205, 5279,
  5285, 5350) open, and whether those activities close their content and unload their bundles at
  settle as official 3.4's `PhotoActivity` does. Official 3.4 opens a position only through a
  cond's `NEW_ACTIVITY_ACTION_OPEN_PHOTO_POS_ID` meet exec. Today an activity none of whose conds
  carries that exec runs as the base: no positions, no `PhotoActivityDetailInfo`, nothing at
  settle.
- **Why server-side:** the cond execs and the activity's server code; the 7.2 client's
  `ActivityPhotographPosExcelConfigData` gives each position's bundle, `openDay` and watcher only.
- **Packets:** on each day of a given 5350 schedule (or another of the five):
  - `ActivityInfoNotify` (down, 3191) and `GetActivityInfoRsp` (down, 26746) for the activity:
    `ActivityInfo.photo_info` (7.2 field 40), `PhotoActivityDetailInfo.photo_pos_data_list`
    (field 9) entries' `pos_id` (13), `is_open` (4) and `open_time` (11), and
    `is_content_closed` (10).
  - `ActivityCondStateChangeNotify` (down, 26073): the conds met just before a position's
    `is_open` turns true.
  - `GroupLinkChangeNotify` (down, 22695) and `GroupLinkDeleteNotify` (down, 24562) around the
    schedule's end: whether the positions' bundles unload at settle.
- **Derivation:** no `photo_info` at all means the activity sends no photo detail. Otherwise the
  first notify with a position's `is_open` true, against the cond meets before it and its row's
  `openDay`, gives its opening (a cond exec, the open day, or open from the start). One login per
  day of a schedule.
- **Recoverable:** full for a schedule live in the packets; the others only by their shape.
- **Recorded:** `[12-02-2026]` plan 062, `feat/feature-activity-banner-and-reruns` (FEA-397).
- `[12-02-2026]` `feat/world-gadget-phlogiston-ball`: built on the assumed answer, which stays
  assumed until 7.2 behaviour confirms it: the ball item's `ITEM_USE_ADD_PHLOGISTON` param 0 (20)
  onto the saurian's own value, clamped to `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT` (50), told in
  `VehiclePhlogistonNotify`, and the ball taken as a picked trifle with no item granted or hinted.
  The rest stands.

### GCG PvE stage rule cards

- **Plans:** `074_FEATURE_GCG.md` ("Endless Swarm and puzzle stages"), `076_GCG_ENGINE.md`.
- **Missing:** which cards each Endless Swarm and puzzle stage puts in play at the start: its
  special rules (the level row's three rule texts) and a puzzle's own victory and defeat
  conditions (cards such as 423025 "Game of Wits: Enduring Victory"). No 7.2 game, deck or stage
  row links a stage to them. Today a stage duel starts with neither, and a puzzle is won or lost
  as a plain duel; the engine's `FinishDuel` effect can run such a card once its script is known.
- **Why server-side:** the server puts the stage's cards into the duel; the client only shows
  them. Their scripts are part of the "GCG skill configs" entry.
- **Packets:** `GCGAskDuelRsp` (down, 27205) or the first `GCGMessagePackNotify` of a started
  Endless Swarm or puzzle stage: the cards in each side's combat status and support zones before
  the first draw. One start per stage (44 Endless Swarm and 37 puzzle stage ids).
- **Derivation:** the card ids in play at the start, minus the decks' own characters, are the
  stage's rule cards; how a puzzle card ends the duel follows from a carried win and loss of it.
- **Recoverable:** partial: the card ids per stage are full; their effects need the skill configs.
- **Recorded:** `[12-02-2026]` plan 074, `feat/gcg-engine-pve-infinite-puzzle-rules` (GCG-103).

### Ops red points

- **Plans:** `062_FEATURE_ACTIVITY.md` "Web events" (feature-activity `red_point.rs`),
  `018_RESOURCE_PACK.md`.
- **Missing:** the rows of official `t_red_point_config`: each red point's id, red point type,
  content id, player level, trigger and expire times, daily refresh flag and daily refresh
  second. The pack's `Server/RedPointConfig.json` is optional and ships absent, so no red point
  is shown or hidden.
- **Why server-side:** an ops database table; the client gets only `UpdateRedPointNotify` for
  the points that change.
- **Packets:** `UpdateRedPointNotify` (down, 7692), sent at a point's trigger and expire time,
  at its daily refresh second, and at a level up reaching its level.
- **Derivation:** each `RedPointData` gives `red_point_type` and `content_id`; `is_show` true
  dates the trigger (or a daily refresh, or a level up), false the expire. The id is not sent, so
  a row per type and content id stands in for it; a notify at a level up bounds the level, and
  one at the same second each day gives the daily refresh second. One packet set across a point's
  window, plus a level up past it.
- **Recoverable:** partial: the ids and exact levels are not on the wire, and the times only to
  the second a notify arrives.
- **Recorded:** `[12-03-2026]` plan 062, `feat/world-dungeon-revive-refresh` (FEA-400).

### Rogue diary card abilities

- **Plans:** `062_FEATURE_ACTIVITY.md` "Rogue diary scene side" (resources'
  `excel/rogue_diary.rs`, feature-activity `rogue_diary_run.rs`).
- **Missing:** nothing: the pack's `RogueDiaryBuffDataExcelConfigData` carries official 3.4's
  ability group per card as `abilityGroup` (official `RogueDiaryBuffDataExcelConfig.ability_group`,
  which `addBuff` and `clearBuff` attach and detach for a held `ROGUE_DIARY_BUFF_EFFECT_ABILITY`
  card).
- **Why server-side:** the 7.2 client's buff rows carry the card's look and `effectType` only;
  its `BinOutput/AbilityGroup/AbilityGroup_Activity_Rogue_V2.json` defines the groups but nothing
  ties a card id to one. Official 3.4's rows tie every card to its group.
- **Packets:** `AbilityChangeNotify` (down, 3232): `entity_id` and `ability_control_block`, for
  the team entity and each avatar right after a diary dungeon loads with held cards and after a
  finished repair changes them. The diary's own messages are unmapped in 7.2.
- **Derivation:** the embryos a card adds on the team entity or the avatars match the
  `targetAbilities` of one group in the client's rogue V2 ability group file; that group is the
  card's. One packet set per card held alone.
- **Recoverable:** full from official 3.4's rows; filled. A later version's new or changed
  cards would need a packet set as above.
- **Recorded:** `[12-03-2026]` plan 062, `feat/feature-activity-rogue-diary-scene` (FEA-283).
- [12-03-2026] Filled: the pack carries official 3.4's ability group for every card.

### Instable spray stage opens

- **Plans:** `062_FEATURE_ACTIVITY.md` "Instable spray kind" (`open-shen-feature-activity`
  `instable_spray.rs`).
- **Missing:** the `NEW_ACTIVITY_ACTION_OPEN_INSTABLE_SPRAY_STAGE` day execs of activity 5129
  (official `execAction` opens a stage by them). Without them each stage opens from its row's
  `openDay`.
- **Why server-side:** the execs are server-only (`Server/NewActivityExec.json`); official 3.4's
  file lists activity 5087's four stage opens and nothing for 5129.
- **Packets:** none readable: `ActivityInfoNotify`'s stage list carries no open flag, and only an
  answered `InstableSprayEnterDungeonReq` would date an open, which the 7.2 client gives no
  command id.
- **Derivation:** an exec row `{activityId, openDay, type, param: [stageId]}` per stage.
- **Recoverable:** guess only (each row's `openDay`).
- **Recorded:** `[12-03-2026]` plan 062, `feat/feature-activity-instable-spray` (FEA-401).

### Kill-self creature flag

- **Plans:** `049_WORLD_MONSTER_NPC.md` (WLD-422), `045_WORLD_ABILITY_ACTIONS.md` (`KillSelf`).
- **Missing:** what the 7.2 `KillSelf` bool `KKIEMHEJMHG` does. 7.2 sets it on the creature kills
  (animals and monsters fleeing, elite affixes) where 3.4 set `banDrop`; it is built as a drop
  ban, which keeps 3.4's no-drop outcome.
- **Why server-side:** the 7.2 client's `KillSelf` class reads none of its bans; only the server
  acts on them.
- **Packets:** after a creature ends itself through a `KillSelf` holding the flag (the Magbeast
  gecko fleeing, `ConfigAbility_Monster_Magbeast_Gecko`): its `LifeStateChangeNotify` (down) and
  any drop `SceneEntityAppearNotify` (down) that follows it.
- **Derivation:** no drop after such a kill confirms the ban; a drop means the flag is something
  else and the ban falls back to `FEFHBHCKEPE` alone.
- **Recoverable:** full.
- **Recorded:** `[12-03-2026]` plan 049, `fix/world-combat-client-recovery` (WLD-422).

### Anecdote states and refresh

- **Plans:** `060_QUEST_TALK_TASKS.md` (`open-shen-player-quest` `talk.rs`, `exec_state.rs`).
- **Missing:** which anecdotes a player has open and in which state, and the rule that refreshes
  them (`CONST_VALUE_ANECDOTE_REFRESH_PARAM`, `AnecdoteConstExcelConfigData` and its wish
  cooldown name inputs, not the rule). Anecdote talks (talk 6980101 of anecdote 100001, its talk
  group 510000101, which has no quest row) begin on `QUEST_COND_ANECDOTE_STATE_EQUALS` with a
  state, and the anecdote's NPCs (9801, 1605) sit in no group: the 7.2 client draws them from the
  anecdote's state. Today the server sends none until guide parent quest 72738 is finished, then
  every row no started step's place holds, at state 2 or, once `FINISH_ANECDOTE` or the client's
  `AnecdoteFinishReq` finished it, at 3, and the areas holding one unlocked (agent fallbacks).
- **Why server-side:** official 3.4 has no anecdotes; the refresh and the state machine run on
  the later official server, and the 7.2 client holds only the rows, the constants and the state
  each talk waits for.
- **Packets:** `AnecdoteGetDataRsp` (down, unmapped; AstaPS gives 7.2 id 20976) answering
  `AnecdoteGetDataReq` (up, 29625) at login: `anecdote_info_list` (`id`, `state`,
  `finish_count`) and the area, reward and wish infos; `AnecdoteInfoUpdateNotify` (down,
  unmapped; AstaPS 7200) on each refresh and state change; `AnecdoteFinishNotify` (down, unmapped;
  AstaPS 28396) and `AnecdoteDelNotify` (down, unmapped; AstaPS 3545) when one finishes or goes.
- **Derivation:** the state values each anecdote passes through, from its update notifies against
  the talks finished in between (talk 6980102 waits for 100002 at 2 and finishes it, 6980103
  waits for it at 3); the refresh rule from which anecdotes appear per area and reset day across
  several accounts and days, set against the refresh constant's slots.
- **Recoverable:** partial: the states fully; the refresh rule a guess fitted to the packet sets.
- **Recorded:** `[12-03-2026]` plan 060, `feat/game-waiting-builds-a` (QST-102).
- [12-03-2026] `feat/player-quest-anecdotes` (QST-301, PRO-324): the five messages are mapped on
  their 7.2 ids (29625, 20976, 7200, 28396, 3545) and the server answers `AnecdoteGetDataReq` and
  sends `AnecdoteInfoUpdateNotify` on each `FINISH_ANECDOTE`. Until the refresh is recovered it
  uses an agent fallback: every `AnecdoteExcelConfigData` row is open at state 2 and every
  `AnecdoteAreaExcelConfigData` area unlocked, a finished one stays at 3 with a finish count of 1,
  and nothing refreshes or deletes one. Still missing: the refresh rule, which anecdotes official
  opens at once, the wish and reward progress, and any state an anecdote holds before 2.
- [12-04-2026] `fix/player-quest-anecdote-gating`: the 7.2 client's excel holds no quest
  prerequisite, so it cannot narrow the fallback. `FPGHOMOHHKF` lists `QuestPlaceConfigData`
  places (all 115 of its ids are place keys, only 21 are also step ids, and the anecdote conflict
  messages carry place lists); a quest holding one likely takes the anecdote away
  (`AnecdoteDeleteReason` `QuestOccupied`). `ECDIFCLEPAI` is the scene the anecdote stands in (3,
  or a room such as 1057), which the client resolves through the scene table for its position.
  `KDINMCEGPIN`, `COFJMMANOEA`, `FEONHPFBAKO` and `JIOELEABOCH` name other anecdotes, meaning
  unconfirmed. Which anecdotes a player gets, which areas unlock and when the feature opens (guide
  parent quest 72738 in `AnecdoteConstExcelConfigData`) stay server data: the packet sets above, by
  account progress, settle them. Agent fallbacks built in the same change: nothing before 72738 is
  finished, then every row whose places no started step holds (`QuestOccupied` read as a filter),
  the areas of the listed rows unlocked.
- [12-31-2026] `s27-tales`: the daily refresh is known in outline. At the reset official takes the
  untold anecdotes back (`AnecdoteDelNotify` `CYCLE_REFRESH`) and mostly opens one to three others; a
  quest step that needs the place of an open one takes it away at once (`QUEST_OCCUPIED`), and a told
  one is deleted (`REPEAT_ACCEPT`) before it opens again. Two open ones share no group
  (`BKKEKBHNMAM`), lead NPC (`PGAPDBFFKAA`) or place, and neither lists the other (`JIOELEABOCH`).
  `COFJMMANOEA` names the one told before; `FEONHPFBAKO` is read the same way (inferred). A row with
  `HFABDGALPNB` set has a story but no talk and never opens. The server draws by these rules, as many
  as slot 2 of `CONST_VALUE_ANECDOTE_REFRESH_PARAM` weighs (`2:30,3:60,4:10`), every fitting one as
  likely (agent fallback). Still missing: the odds, which favour the newest areas, when areas 7 and 8
  unlock, what opens an `ANECDOTE_TYPE_INSTANT_REFRESH` one during the day (ours draws them with the
  rest), how a wish raises the odds, and the constant's other slots.

### Quest check rolls

- **Plans:** `059_QUEST_HANDLERS.md` (`open-shen-player-quest` `check.rs`).
- **Missing:** how official rolls a 7.2 quest check: the die (today uniform over 1 to the row's
  `FLPBAICJCIB` column, read as the faces), which bonuses count (today each listed
  `QuestCheckBonusExcelConfigData` row whose conds hold, adding its `CNBKJGKCOPK` column, read as
  the points), the success rule (today the total reaching the row's `AECAABHGOAD` column, read
  as the target), and whether a check can be taken again (today the first result stands).
- **Why server-side:** official 3.4 has no quest check, and the 7.2 client only sends the check
  id and files the result the reply carries; the roll runs on the server.
- **Packets:** taking a quest check (check 1005 in main 19182):
  - `QuestCheckReq` (up, 1054) with the parent quest and check id, then `QuestCheckRsp` (down,
    22650) with the bonus list, total, success flag and retcode.
  - `QuestCheckDataNotify` (down, 20814) after a `CLEAR_QUEST_CHECK_DATA` exec, and the parent's
    records at 7 in `FinishedParentQuestNotify` (down, 897) at login.
  - The same check asked again, from a parent that already holds its record.
- **Derivation:** each reply's bonus list against the bonus rows' conds settles which bonuses
  count; the total minus their points is the die, and a spread of dice over several checks gives
  its range; success against total minus the target column settles the rule; a repeat's reply
  shows whether a record is kept or rolled again.
- **Recoverable:** partial: the bonus and success rules fully; the die's distribution a guess
  fitted to the packet sets.
- **Recorded:** `[12-03-2026]` plan 059, `feat/player-quest-check-and-rename` (QST-59, QST-286).

### GCG game opening setup

- **Plans:** `076_GCG_ENGINE.md` ("Phases and turns"), `074_FEATURE_GCG.md` (card game guide).
- **Missing:** official `GCGGameExcelConfigData`'s `initCardList` and `initEnemyCardList` (cards
  each side starts with on its field, official `initGround`) and `initOnstageCharacterIndex` and
  `enemyInitOnstageCharacterIndex` (a side's active character set at the start, 1-based, which
  takes that side out of the opening character choice). Neither the 3.4 nor the 7.2 client rows
  carry them; a game starts with empty fields and both sides choose their character unless the
  pack infers otherwise (dated lines below). The guide games 30101 to 30105 are the likeliest users.
- **Why server-side:** server-only columns of the game row; the client only sees their effect on
  the opening board.
- **Packets:** `GCGAskDuelRsp` (down, 27205) and the first `GCGMessagePackNotify` packs of a
  started game, for each of the guide games 30101, 30102, 30104 and 30105 and any other game id
  started: the cards in each side's summon, support and combat status zones before the first draw,
  each side's active character, and whether the `ON_STAGE` phase change allows that side.
- **Derivation:** field cards present before the draw, minus a mode's own statuses, are the
  side's init card list, in zone order; an active character set before `ON_STAGE`, with that
  side left out of the phase's allowed list, gives its index plus 1. One start per game id.
- **Recoverable:** full, one start per game id.
- **Recorded:** `[12-04-2026]` plan 076, `fix/feature-gcg-guide-redraw` (GCG-113).
- `[12-26-2026]` `fix/gcg-engine-preset-opening`: the player's index is inferred for two games from
  the client's tutorial scripts (`BinOutput/GCG/Gcg_Guide`), whose steps skip the opening choice and
  start on one character's skill: 30102 is 2 (Kaeya), 30104 is 1 (Diluc). The pack carries both as
  `initOnstageCharacterIndex`. The enemy's index and the starting field cards are still missing.
- `[12-28-2026]` `fix/gcg-starting-field`: starting Support Cards and Talents are inferred for 209
  levels (208 in 7.2.0) from the text in each level row's `levelDecTextMapHash` (GCG-116). Still
  missing: the skill scripts of the rule cards (ids 421001 to 423085), of which the texts name seven
  by a unique name (421013, 422002, 422012, 422070, 422072, 423005, 423012); which card stands for
  weather, starting Energy and Withering Corrosion; and the preset "Surprise Deck" lists.

### GCG tutorial dice

- **Plans:** `076_GCG_ENGINE.md` ("Phases and turns"), `074_FEATURE_GCG.md` (card game guide).
- **Missing:** the player's dice in guide games 30101, 30102 and 30104, per round, before and
  after the reroll. Today they are inferred from the client's tutorial scripts
  (`BinOutput/GCG/Gcg_Guide`), which name the dice to reroll and the dice each step spends.
  30104's final roll follows from its steps. The dice no step names are guesses: a Cryo and an
  Electro in 30101's first roll, the kept Pyro and one rerolled Cryo in its second round, the two
  kept Cryo and one rerolled Electro in 30102.
- **Why server-side:** the server rolls; the client only shows the dice it is sent.
- **Packets:** `GCGMessagePackNotify` (down) of rounds 1 and 2 in each of those games: the
  `dice_roll` and `dice_reroll` messages of controller 1.
- **Derivation:** read the faces off the messages; two plays of one level show whether any die is
  random.
- **Recoverable:** full, two plays per game.
- **Recorded:** `[12-27-2026]` plan 076, `fix/gcg-tutorial-guide` (GCG-113).

### Snezhnaya energy open state

- **Plans:** `045_WORLD_ABILITY_ACTIONS.md` ("Snezhnaya cold"), `054_PLAYER_BASIC.md` (player-core
  `basic/open_state.rs`).
- **Missing:** what opens open state 7001 `OPEN_STATE_SNEZHNAYA_ENERGY_UNLOCK`: its
  `OpenStateConfigData` conds, or the quest exec or other server action that sets it. The 7.2 row
  carries no cond, no `defaultState` and no `allowClientOpen`, and no 7.2 quest exec names it, so
  today only `openstate 7001 1` opens it. Until then the 7.2 client never shows the frigid bar
  (CMB-116), though the meter runs.
- **Why server-side:** the 7.2 client's open state table lists the row with its conds empty, and
  the client only reads the state the server sends.
- **Packets:**
  - `OpenStateUpdateNotify` (down, 5804): login; whether `open_state_map` holds 7001, on accounts
    before and after the Snezhnaya archon chapter's first steps.
  - `OpenStateChangeNotify` (down, 22263): the moment 7001 turns 1 on an account that lacked it.
  - `QuestListUpdateNotify` (down, 24303) and `FinishedParentQuestUpdateNotify` (down, 26691):
    the quests and parent quests finished in the same burst as that change.
  - `PlayerPropNotify` (down, 22660): the player level at that moment, in case the cond is a level.
- **Derivation:** the quest, parent quest or level that changes together with 7001 is its cond
  (`OPEN_STATE_COND_QUEST`, `OPEN_STATE_COND_PARENT_QUEST` or `OPEN_STATE_COND_PLAYER_LEVEL`);
  a change mid-quest with no finish beside it points to a quest exec setting it instead. One
  packet set from an account crossing the unlock.
- **Recoverable:** full, from one account crossing the unlock.
- **Recorded:** `[12-05-2026]` plan 045, `fix/game-frigid-bar-entry` (CMB-116).

### Offering gadget ids

- **Plans:** `048_WORLD_GADGET.md` (world-gadget `gadget.rs`, `Offering`), `069_FEATURE_EXPLORATION.md`
  (offerings).
- **Missing:** the group script key `offering_config = { offering_id = N }` on the offering
  gadgets of post-3.4 groups. Only four pack scripts carry it (offerings 1, 2, 4 and 5); the
  `OfferingGadget` members of groups 133116139, 133317140, 133402086, 133501230, 133602047,
  133606149, 133608022, 133610070, 133611447, 133706016, 133722211, 201159003, 201164001,
  610201004, 610227017 and 610301100 lack it, so they appear without `offering_info` and the 7.2
  client never plays their level cutscene nor redraws their open panel (FEA-140's Fountain of
  Lucine check).
- **Why server-side:** the key lives in the server's group scripts; the client only sees the
  `offering_info` the server builds from it.
- **Packets:** `SceneEntityAppearNotify` (down, 4469) as each of those groups loads: the gadget
  entity's `SceneGadgetInfo` with its `group_id`, `config_id` and `offering_info.offering_id`.
- **Derivation:** `group_id` and `config_id` name the script entry, `offering_info.offering_id`
  is its `offering_config.offering_id`. One appear per group.
- **Recoverable:** full, one appear per group.
- **Recorded:** `[12-05-2026]` plans 048 and 069, `fix/client-recovery-offering-bounty` (FEA-140).

### Phlogiston wind refill

- **Plans:** `055_PLAYER_ITEM.md` (world-ability `ChangePhlogistonMixin` executor, the game seam's
  `phlogiston.rs`), ACC-305.
- **Missing:** what official adds to `CurPhlogiston` (prop 10054) for a `ChangePhlogistonMixin`
  tick in `Add` mode, and what it sets in `Set` mode. Today an `Add` tick adds `interval * speed`
  (9 per 0.3 s tick for `PhlogistonwindChangePhlogiston_Team`) and a `Set` tick sets `speed`.
- **Why server-side:** the 7.2 client sends the tick (ability invoke argument 135, no payload)
  and pre-spends only under `Cost`; under `Add` and `Set` it applies nothing and shows what the
  server sends (055 12-02 static read), so the amount is the server's rule.
- **Packets:** standing in a Natlan phlogiston wind (gadget ability
  `PhlogistonwindChangePhlogiston_Team`) with the bar below 100:
  - `AbilityInvocationsNotify` (up) entries with argument 135 on the team entity, one per tick.
  - `PlayerPropNotify` (down) for prop 10054 and `ServerGlobalValueChangeNotify` (down) for
    `SGV_PlayerTeam_Phlogiston` on the team entity, after each tick.
- **Derivation:** the change in `SGV_PlayerTeam_Phlogiston` between two consecutive ticks, against
  the site's `interval` and `speed` (pack ability config), gives the `Add` rule; whether it is per
  tick or per second shows from two sites with different intervals. A `Set` site needs one tick.
- **Recoverable:** full, one session in a phlogiston wind.
- **Recorded:** `[12-06-2026]` plan 055, `docs/client-recovery-12-06-4` (ACC-305).

### 7.3 monster combat configs

- **Plans:** `099_CLIENT_7_3.md` (R2, R3; resources `binout/monster`, `binout/gadget`).
- **Missing:** the official contents of the combat config files of three monster kinds 7.3 adds and
  of one gadget config. The 7.3 `MonsterExcelConfigData` rows name the monster files by
  `combatConfigHash`: 5403679706069088335 is `ConfigMonster_Hili_None_02_MonsterChessPve` (monsters
  21010490 and 31010494), 6527576519162251873 `ConfigMonster_Hili_None_01_MonsterChessPve`
  (21011290 and 31011291) and 8095227720996875271 `ConfigMonster_Brute_Rock_None_MonsterChessPve`
  (21020591 and 31020591). The gadget is the same family's shield, 50004196
  (`MonEquip_Shield_01_Rock_MonsterChessPve`). The 7.3 pack carries inferred configs for all four,
  so the monsters have abilities, combat properties and hit boxes and the shield an attach point,
  but their values may differ from official.
- **Why server-side:** the client's assets likely hold these configs, but no file of the 7.3
  client data has these hashes, nor a gadget config named
  `MonEquip_Shield_01_Rock_MonsterChessPve`.
- **Recorded:** `[12-14-2026]` plan 099, R3 (`fix/resources-7-3-pack-keys`); `[12-23-2026]` narrowed
  to the contents (`fix/client-7-3-server`).

### 7.3 char master update rows

- **Plans:** `099_CLIENT_7_3.md` (R2).
- **Missing:** every row of `CharMasterUpdateExcelConfigData`. The 7.3 client data's table is
  empty; the 7.2 data held one row (id 10, `levelIdList` 25 and 24), so a 7.3 pack carries no char
  master level update at all.
- **Why server-side:** the 7.3 client data ships the table without rows.
- **Recorded:** `[12-14-2026]` plan 099, R3 (`fix/resources-7-3-pack-keys`).

### 7.3 gacha banners

- **Plans:** `099_CLIENT_7_3.md` (R2); feature-gacha (`Server/GachaScheduleConfig`,
  `Server/GachaPool`, `Server/GachaWishConfig`).
- **Missing:** the schedule and pool rows of 7.3's second phase, so a 7.3 server can't offer its
  banners. The first phase, rows 319 to 321, is in the 7.3 pack with inferred prefab numbers: a
  wrong one shows another banner's panel or fails to load.
- **Why server-side:** banner schedules and pools are server tables; the client data carries none.
- **Recorded:** `[12-14-2026]` plan 099, R3 (`fix/resources-7-3-pack-keys`); `[12-23-2026]` narrowed
  to the second phase (`fix/client-7-3-server`).

### 7.3 quest accept conditions

- **Plans:** `099_CLIENT_7_3.md` (R2); player-quest (`Server/QuestAccept`).
- **Missing:** the accept conditions of 62 of the 304 sub quests 7.3 adds, which the server
  therefore never accepts. The 7.3 pack has inferred rows for the other 242. The 62 are:
  - the first steps of 15 mains: 7006301, 7017101, 7469901, 7471801, 7711901, 7712401, 7733201,
    7768901, 7769001, 7769101, 7769201, 7769301, 7769401, 7770101 and 7770201;
  - the middle of 77260: 7726006, 7726008 and 7726010 to 7726013;
  - steps after a main's end and hidden helper steps: 703304, 703305, 703307, 703323, 703336,
    703338, 703340, 703341, 703343, 703346, 703348 to 703351, 703353 and 703356; 703403, 703412,
    703413, 703416, 703419 and 703425; 4025511, 4025512 and 4025604; 4025703, 4025727, 4025730 and
    4025731; 7017102 to 7017104; 7768904, 7768906, 7768908 and 7768912 to 7768914; 7769202, 7769203
    and 7769304.
- **Why server-side:** quest accept conditions are stripped from the client data.
- **Recorded:** `[12-14-2026]` plan 099, R3 (`fix/resources-7-3-pack-keys`); `[12-23-2026]` narrowed
  to the 62 (`fix/client-7-3-server`).

### 7.3 dungeon scenes

- **Plans:** `099_CLIENT_7_3.md` (R2); `Scripts/Scene`.
- **Missing:** the scene scripts of the 53 dungeons 7.3 adds: start position, bounds, blocks and
  groups. The pack has inferred stubs, with a start position and bounds only, for 15 of them and
  for `1357`, a 7.2 dungeon quest 7037 enters. Their entry steps can finish, but any step that
  waits for a group can't. The other 38 are refused with retcode 5, among them `177`, the final
  battle of 7037, whose start position is unknown. No quest data unlocks the entrance points 2252,
  2256 and 2282 to 2286 of scene 3 or 12 of scene 1162, which lead to dungeons of 40256, 40257 and
  7033 and to `177`.
- **Why server-side:** the client ships only a scene's points and quest targets. The scripts that
  place monsters, gadgets and regions and send the notifies quests wait for run on the server and
  are not in the client data.
- **Recorded:** `[12-23-2026]` plan 099, R2 (`fix/client-7-3-server`).

### 7.3 empty reward row

- **Plans:** `099_CLIENT_7_3.md` (R2); the excel patch rows of the 7.3 version.
- **Missing:** the items of `RewardExcelConfigData` reward 220443, the one reward 7.3 adds with an
  empty list; the version's patch rows carry none for it.
- **Why server-side:** the client data leaves the item list out; only the server reads it.
- **Recorded:** `[12-14-2026]` plan 099, R3 (`fix/resources-7-3-pack-keys`).

### Field Notes entries of the mines

- **Plans:** `102_PERMANENT_PAGE_REQUESTS.md` (`open-shen-player-quest` `pages/notebook.rs`).
- **Missing:** what writes 33 of the 47 `WorkerNotebookDataExcelConfigData` entries: 3010101 to 3011601 (the
  miners), 1020101 to 1030401, 2020101 to 2040101, 3020101, 4010101 to 4020601 and 5010102. Quest steps write
  the other 14.
- **Why server-side:** most likely group scripts of the mines, which the client does not ship.
- **Packets:** `WorkerNotebookDataNotify` (7.3 20738) with what the player did in the second before it.
- **Derivation:** entry to group: the gadget, monster or talk each player finished right before.
- **Recoverable:** yes.
- **Recorded:** `[12-23-2026]` plan 102 (QST-326).

### Schedule page odds

- **Plans:** `102_PERMANENT_PAGE_REQUESTS.md` (`open-shen-player-quest` `pages/schedule/`); no table.
- **Missing:** how often a training day of Odette's schedule goes perfectly, and how its event is drawn
  among those whose conditions fit. We take 20 in 100 and an even draw without repeats.
- **Why server-side:** the client is told the result (`QuestScheduleAdvanceRsp.result`) and the event
  (`QuestScheduleSelectRsp.event_id`); its tables hold only what each brings.
- **Packets:** both replies and `QuestScheduleInfoNotify` (7.3 28825) before them, for the energy, the
  buffs and the day.
- **Derivation:** the share of result 1 among days without a buff, and the events per schedule.
- **Recoverable:** yes, from a few hundred days.
- **Recorded:** `[12-23-2026]` plan 102, `feat/permanent-page-requests` (QST-323).

### Envisaged Echoes stage scenes

- **Plans:** `082_FEATURE_ROLE_COMBAT.md` ("Envisaged Echoes"); the pack's `CharMasterPhase` overlay.
- **Missing:** for the 25 stages (scenes 49001 to 49025): the monsters of stages 1, 2, 4 and 5, the
  official wave split of the others, time limits, the target to protect and the first phases'
  objectives. The overlay's waves are inferred from the group scripts' config ids.
- **Why server-side:** the client holds each stage's texts, trial team and reward; its scene script runs
  on the server.
- **Packets:** `SceneEntityAppearNotify` in those scenes (the monsters and when each comes),
  `DungeonChallengeBeginNotify` (time limit, objective ids) and `CharMasterStageNotify` (phase changes).
- **Derivation:** monsters appearing together form a wave; the challenge's param list gives the limit.
- **Recoverable:** fully, from one cleared run per stage.
- **Recorded:** `[12-23-2026]` plan 082, `feat/permanent-page-requests` (DUN-122).

### Dialogue group notifies

- **Plans:** `102_PERMANENT_PAGE_REQUESTS.md` (`open-shen-world-group` `event/packet.rs`); `Scripts/Scene`.
- **Missing:** the group scripts' triggers on event type 6307 and what they do with each param. The 7.3
  dialogue data holds 307 steps (`ConfigGroupNotifyInterAction`) that tell 125 groups a number, such as
  1 to 6 for group 133610086: most likely one group action each, a suite change, a gadget shown or a
  quest progress. The pack holds most of these groups, none with a trigger for it. 5802, 5801, 7003 and
  7005 are the same for client pages and puzzles.
- **Why server-side:** the client ships the dialogue step and the page, never the group's script.
- **Packets:** `ClientGroupEventNotify` (up, 7.3 27837, 7.2 90): `group_id`, `event_type`, `param1`,
  `source_name`; and what follows within a second in the same scene: `SceneEntityAppearNotify` and
  `SceneEntityDisappearNotify` of the group's members, `GadgetStateNotify`, `QuestProgressUpdateNotify`,
  `PlayerQuest` updates.
- **Derivation:** per group and param, the members that appear, leave or change state right after the
  event over several players name the suite or state the trigger sets.
- **Recoverable:** partial: the visible effect of each param; a variable only the script reads is not.
- **Recorded:** `[12-23-2026]` plan 102, `feat/permanent-page-requests` (WLD-440).

### Openers of the glasses' chat topics

- **Plans:** `102_PERMANENT_PAGE_REQUESTS.md` (`open-shen-player-quest` `pages/glasses_chat.rs`).
- **Missing:** what opens 15 of the 29 topics of the chat in play: 6, 7, 9, 13, 19, 23, 24, 28, 43 and 45 to
  50. Quest steps open the other 14; these stay out of the page.
- **Why server-side:** no quest, talk or client table names them, so most likely a group script, an open
  state or a rule of the page does.
- **Packets:** `TpsGlassesChatDataNotify` (7.3 29564) at the login and on each new topic, with what the
  player did in the second before it: `QuestListUpdateNotify`, `OpenStateChangeNotify`,
  `GadgetStateNotify`, `ScenePointUnlockNotify`.
- **Derivation:** a topic to what every player who got it had just finished; a topic a fresh login lists
  without a cause gives its open state or quest by comparing players who have it with those who don't.
- **Recoverable:** yes.
- **Recorded:** `[12-25-2026]` plan 102 (QST-330).

### Shadow Realm places of the Snezhnaya journal

- **Plans:** `102_PERMANENT_PAGE_REQUESTS.md` (game seam `exploration/snezhnaya/journal.rs`).
- **Missing:** what opens each of the eight places of the journal's Shadow Realm page, which Shadow Wingdrops
  each one counts, and the wingdrops of 1002, 1003 and 1005, which no group of the pack places. We open a place
  with the quest step or the point the page names, and count a wingdrop at the nearest place.
- **Why server-side:** the client is told both the flag and the two counts.
- **Packets:** `SnezhnayaBookGreyAreaNotify` (7.3 28637) at the login and on each change, with what the player
  did in the second before it: `ScenePointUnlockNotify`, `QuestListUpdateNotify`, `GadgetInteractRsp` on gadget
  73168009 or 73168017, entering an area. `SceneEntityAppearNotify` of those two gadgets gives the missing groups.
- **Derivation:** `max_num` is each place's whole count; `cur_num` going up by one right after a pick ties that
  wingdrop to its place; `is_unlocked` turning true right after an event names the event.
- **Recoverable:** full.
- **Recorded:** `[12-25-2026]` plan 102 (FEA-436).

### Weather area shapes

- **Plans:** `039_WORLD_SCENE_CORE.md` (`open-shen-world-scene` `weather/mod.rs`, `weather_area_at`).
- **Missing:** `Scripts/Scene/<N>/scene<N>_weather_areas.json`, the outline of each weather area on the ground,
  for most scenes newer than 3.4. The quests open and close areas of scenes 20238, 20321, 20343, 20348, 20374 and 20385,
  none of which has the file, so a player there stands in no weather area and the sky never changes.
- **Why server-side:** the server alone looks up which area a player is in and tells the client.
- **Packets:** `SceneAreaWeatherNotify` (down), sent each time the player's area changes: the weather area, its
  gadget and its climate. `EntityMoveInfo` and `PlayerEnterSceneNotify` give where the player was then.
- **Derivation:** the places a player stood in between two notifies lie in the first one's area. The outline of
  those places over many players is the area's shape, and an area a quest opens counts only from there on.
- **Recoverable:** partial: an edge nobody crossed stays a guess.
- **Recorded:** `[01-02-2027]` plan 059 (QST-73).
