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
| 1 | Party Setup: reordering the saved teams does nothing | 21709 {`uint32`, `uint32`} | two team positions from the team list side dialog; which is the old one is not read |
| 2 | Party Setup: two more team changes do nothing | 1385 and 26915 {team guids, current guid} | sent as some team pages close; which pages is not read |
| 3 | Talent upgrade by several levels at once does nothing | 3727 {avatar guid, proud skill id, `uint32`} | the talent upgrade dialog; the last field is likely the target or old level. Likely official 3.4's `ProudSkillUpgradeReq` with a new field |
| 4 | Artifact Salvage does nothing | 26572 {guid list}, reply 6041 {items, three `uint32`, retcode} | unenhanced, unlocked, unworn artifacts give their food exp; each 10,000 makes a Sanctifying Essence, each 2,500 an Unction; the rest is kept on prop 10055 (`PROP_RELIQUARY_TEMPORARY_EXP`). Constant `CONST_VALUE_RELIQUARY_TRANSFER_MATERIALS_V2`, action reason 126, item limit 5005 |
| 5 | Lock Assistance: settings are not kept and nothing locks by itself | 685 {on} (prop 10052), 5963 {on, option}, 27611 {on, set}, 28064 {plan, set}, 6026 {list of plan and set}, 26978 and 22447 (read them), 29390 {guids, lock} | replies: 27325 to 26978, 8955 to 22447, 23408 to 28064, 2084 to 29390. Four retcode-only replies (25547, 25810, 21304, 2635) are not told apart |
| 6 | Character page | 20011 {avatar guid} | sent from the level and ascension page's own code; not read |
| 7 | Spiral Abyss end page | `TowerLevelEndChoiceReq` 7643 | the client does not wait for an answer (070, open question 1) |
| 8 | Miliastra Wonderland pages | the eight `Beyond*` requests of PRO-327 and most unnamed ones | nothing is built behind them |
| 9 | Ended events | `ActivityClientPlayStartReq`, `AquariumDivingBagUpdateReq`, `MonsterSnapSettleReq`, `StartBladeHeartGalleryReq`, the `LanV6Card*` requests | last or never |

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
