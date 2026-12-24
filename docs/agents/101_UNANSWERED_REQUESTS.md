# Human - Requests the server ignores

The agent was given these instructions. Local paths and names that tracked files may not carry are
replaced by bracketed placeholders; nothing else is changed.

"Find and build what the server silently ignores."

"1. docs/CATALOGUE.md PRO-327: 36 requests answer nothing, 13 of them sendable by a 7.2 client.
Extend that audit to 7.3 with the new protocol names (branch base): list every client request v72
and v73 name that has no handler, and every request type seen undecodable or unhandled in the live
logs of [local test servers] (read only). Rank by what a player notices: a page that hangs, a
button that does nothing, a reward that cannot be claimed."

"2. Build them in that order, each with the behaviour of the 3.4 server or the client's own
expectation. Requests of ended limited events come last or not at all [...]."

"3. Then take docs/CHECKLIST.md section 1 (blockers and bugs) in combat, items, shop, battle pass,
watchers (QST-181) and activities that need no recorded data and aren't being fixed by others:
stygian, theater, profile/map/friends, quest dungeon entry and exploration have their own agents."

"4. GitHub issue 12 (read only): the chariot of a finished event quest stands in Dihua Marsh; check
whether branch fix/world-group-past-event-content already covers it and, if not, fix the rule that
decides which past event groups load."

Later, relaying the human: "7.3 is the only version we target; 7.2 is backwards compatibility
only." Then: "quests and world features first. Finish what is already written: artifact
definition, extraction, reshaping, then batch wear 737 with the equip plans. After that stop [...]
and leave party setup, talents and the rest as a ranked plan file."

---

# Agent - Requests the server ignores

## What was found

Read from the 7.3 client: every message class with a command id that code outside the class
creates, tied to the page that calls it. Nothing here was seen in-game unless it says so.

- Named by the protocol and without a handler, with a 7.3 command: 26. Four have no sender in the
  client (`AvatarCardChangeReq`, `BigTalentPointConvertReq`, `PlayerRandomCookReq`,
  `SetSceneWeatherAreaReq`), so nothing is lost there.
- Without a name: about 800 messages, some of them replies or notifies. Most belong to Miliastra
  Wonderland or ended events. The ones below belong to permanent features.

## Built

| Feature | 7.3 requests | Catalogue |
|---|---|---|
| Card game deck import by sharing code | 6474 | GCG-114 |
| Artifact Transmuter, definition and extraction | 23804, 27350 | ACC-398, ACC-399 |
| Artifact reshaping | 27753, 28859 | ACC-400 |
| Fast Equip | 25860, 333, 1496, 1613, 737 | ACC-401 |

## Left, in order

Each row names the 7.3 command and what its fields hold. "Reading" is what static analysis
settled; a guess says so.

| # | What the player sees | 7.3 request | Reading |
|---|---|---|---|
| 1 | Party Setup: dragging a team in the list does nothing | 21709 {from, to team id} | built, ACC-403. The client maps both rows to team ids, and shifts the teams between |
| 2 | The team page at a dungeon's checkpoint does nothing | 1385 and 26915 {team guids, current guid} | built, ACC-404. 26915 is `PersistentDungeonSwitchAvatarReq` (Dreamland dungeons), 1385 the same for quest dungeons, the Effigy and arena challenges |
| 3 | Nothing: the row was a wrong reading | 3727 {avatar guid, proud skill id, `uint32`} | `ProudSkillUpgradeReq`, which raises a passive talent. No character's passive in the 7.3 pack has a second level or a cost, so no player can send it. The talent button itself sends `AvatarSkillUpgradeReq`, which works |
| 4 | Artifact Salvage does nothing | 26572 {guid list}, reply 6041 {items, three `uint32`, retcode} | built, ACC-405. The game's own rules: not enhanced, not locked, not worn; their food exp and the saved rest make Sanctifying Essence (10,000) first, then Unction (2,500), and what is left is saved on prop 10055 (`PROP_RELIQUARY_TEMPORARY_EXP`). Constant `CONST_VALUE_RELIQUARY_TRANSFER_MATERIALS`, action reason 126 |
| 5 | Lock Assistance: settings are not kept and nothing locks by itself | 685 {on} (prop 10052), 5963 {on, option}, 27611 {on, set}, 28064 {plan, set}, 6026 {list of plan and set}, 26978 and 22447 (read them), 29390 {guids, lock} | built, ACC-406. Replies: 27325 to 26978 (options on, sets whose recommended plan is off), 8955 to 22447 (custom and recommended plans per set), 23408 to 28064, 2084 to 29390. Three retcode-only replies (25547, 25810, 21304) belong to three of 685, 5963, 27611 and 6026 and only show an error, so those four get no reply. The recommended plans come from player statistics only the official server has |
| 6 | Nothing for most: ascending a character by the Miliastra Wonderland level | 20011 {avatar guid} | the level page sends it where a character needs that level (`UI_BEYOND_CHAR_CONDNOTMET`); goes with row 8 |
| 7 | Spiral Abyss end page | `TowerLevelEndChoiceReq` 7643 | the client does not wait for an answer (070, open question 1) |
| 8 | Miliastra Wonderland pages | the eight `Beyond*` requests of PRO-327 and most unnamed ones | nothing is built behind them |
| 9 | Ended events | `ActivityClientPlayStartReq`, `AquariumDivingBagUpdateReq`, `MonsterSnapSettleReq`, `StartBladeHeartGalleryReq`, the `LanV6Card*` requests | last or never |
| 10 | The setting "Allow Auto Adding of 5-Star Artifacts as Enhancement Materials" does nothing | 23411 {on}, reply 3956 | prop 10051, which adds the 5-star line to the Auto Add list of the artifact page |

Quest, dialogue, map, gadget, anecdote, friend, profile, Theater and Stygian Onslaught requests from
the same audit are with other plans.

Sent at every login or scene entry, empty and with nothing waiting on them: 35, 984, 4936, 21761,
28903 and 29365. They can wait.

## Not started

- Checklist section 1 in combat, items, shop, battle pass, watchers and activities.

## The chariot in Dihua Marsh

`fix/world-group-past-event-content` does not cover it. That rule closes groups numbered after an
activity; these groups are numbered after their area.

- The one reported is group 133102307, 139 m south of the Bishui Plain statue (point 72). It holds
  a bronze carriage (gadget 73112073) and a seat (73128010).
- Six more scene 3 groups are built the same way: 133101327, 133102308, 133104854, 133106436,
  133107286 and 133115272. None is `dynamic_load`, each starts at suite 1 without a trigger, and no
  quest, server table or excel names them. By their scripts they always load, so the server
  follows its data.
- Four of the seven stand exactly where quest 71162 (White Horse's Leisurely Journey) puts its own
  carriage while it runs: 133101327 with 133101332, 133102307 with 133102306, 133102308 with
  133102305 and 133115272 with 133115264. The quest unregisters its own groups as it goes on. If
  the standing ones always loaded, a player on the quest would see two carriages in one place, so
  something on the official server likely holds them back. What does is unknown.
- Options: leave them, load them once 71162 is finished, or never load them. No code was changed;
  this waits on a decision.

## Progress

- [12-23-2026] Audit made for 7.2, then again for 7.3. Deck import, artifact definition,
  extraction, reshaping and Fast Equip built. In-game checks not run.
