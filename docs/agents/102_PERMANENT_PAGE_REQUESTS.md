# Human

(Local paths in the brief below are elided.)

> An audit by agent "requests" found 802 client messages our protocol has no name for (7.2 cmd ids;
> find each 7.3 twin by structure and sender, as the names work did). Several belong to permanent
> features that therefore do nothing on our server. Agent "requests" builds artifacts, party setup
> and talents; you build these, most player-visible first:
> 1. Adventurer's Handbook character challenge panel (24677, 26567, 22777, 21911) and the training guide (262, 4228).
> 2. Anecdotes (4970, 26092, 20273, 5173) and quest focus (3122, 26809; docs/agents/090_QUEST_FOCUS_MODE.md).
> 3. Serenitea Pot building requests (3488, 5161, 6324, 24699, 27246).
> 4. Card game: replays (87, 360), watching a duel (6392), settings (1839, 6699).
>
> Then go through the rest of the table: classify each unnamed message as permanent feature,
> Miliastra Wonderland, ended event, or reply/notify; write the permanent ones into a plan file ranked
> by what a player notices, and continue down that ranking.
>
> For each feature: read the 7.3 client's sender and the reply's handler until you know the fields,
> what the client expects back and which excel tables drive it. [...] Costs, limits and rewards must
> come from tables, never from guesses; a reply that takes a player's items without giving the result
> is worse than no reply.

> Priority change from the human: Open Shen is "primarily an exploration and quest-based system,
> rather than just a sandbox". From your list keep anecdotes and quest focus, and finish the handbook
> challenge panel and level-up plan only as far as they are already written. Drop pot building and the
> card game items for now. Next, go through the table for requests sent by quest, dialogue, map, world
> gadget, puzzle, vehicle, widget and region mechanic pages; rank them by how many quests or places in
> the world need them, and build those.

---

# Agent

Addresses are image addresses in the 7.3 executable. (C) is read from the client, (D) from the
tables, (I) inferred.

## Classes of the 802 rows

By the page or module that sends each: 306 Miliastra Wonderland, 283 pages of ended events, 156
permanent, 12 replies the audit took for requests, 43 with no page and no telling field. The last
group is small messages of combat helpers, debug tools and event minigames; none is sent by a quest,
map or gadget page.

## Ranking: quests and the open world

| Rank | Request (7.3 cmd) | Needed by | State |
|---|---|---|---|
| 1 | Group event from a dialogue step or page (27837) | 307 dialogue steps of at least 79 quests, on 125 groups, and 44 senders in client puzzles and pages | built, WLD-440 |
| 2 | Treasure compass marks (8435, answered 8819) | every area of Nod-Krai, the Temple of Space and Snezhnaya | built, FEA-434 |
| 3 | Quest focus check and start (7568, 21496) | any quest waiting on an NPC or place another quest holds | built, QST-317 |
| 4 | Anecdote wish and reward (22080, 20634, 29442, 7284, refresh 20562) | every anecdote | built, QST-316 |
| 5 | Valiant Chronicles (7782, 23039, 20050, 3055) | the 16 Local Legends | built, QST-318 |
| 6 | Odette's schedule (4176, 22793, 23175, 22941) | the 17 mains of "Variations on Belyi and Chernyi" | built, QST-323 |
| 7 | Event quest overview, Begin (25525) | 3 archived event stories, 17 mains nothing else starts | built, QST-320 |
| 8 | Clue and evidence book (254, 3487) | 12 questions of the Fontaine Archon quests and one world quest, which can not go on without it | built, QST-321 |
| 9 | Scene variable from a dialogue step (1338) | 4 steps in scene 20352 | built with QST-319 |
| 10 | Sandrone's Tea Party (3372, 29752) | 14 invitations and 17 repeats, 31 mains nothing else starts | built, QST-322 |
| 11 | Lower Difficulty (20084, 26343) | 55 dungeons, most of them story bosses | built, DUN-123 |
| 12 | Field Notes of the mines (7874, notify 20738) | 14 steps of 6 mains | built, QST-326 |
| 13 | Travel to Target Station (7096) | the player's own train, 28 stations | built, CMB-181 |
| 14 | Battle report of the Abyss war (20755), quest review tip seen (20488), tracked quest (8304), navmesh links (2303) | no visible effect missing | open |

Outside quests and the world, left for later by the human's order: Serenitea Pot building (22596,
4195, 21132, 168, 563, 9227), card game replays, watching and settings, the level-up plan (23884,
5373, 4539).

## 1. Group event

(C) `ConfigGroupNotifyInterAction` (0x147B54D30) and 44 other senders fill one message: the group's
id, a script event type, a source name and up to four numbers. The types are the script's own
numbers, counted by version as 3300 is: 6307 from dialogue, 5802 and 5801 from pages, 7003 from the
broken ice tiles. The client holds no names for them, so the Lua names are ours:
`EVENT_GROUP_NOTIFY`, `EVENT_CLIENT_NOTIFY`, `EVENT_CLIENT_ACTION`, `EVENT_BROKEN_ICE_TILE`. 7005 has
one sender, not understood, and stays dropped.

`world-group` raises the event on the named group when it is loaded in the player's scene. What the
group does then is its script's: no group in the pack listens yet, 079 "Dialogue group notifies".

## 2. Treasure compass

(D) `ConfigWidgetNew` rows 220123, 220130 and 220136 hold, per area, the offering whose level opens a
search, the search type and the target kinds (`WidgetNewSeekerExcelConfigData`). (C) The quick use
sends the area and search type; the client expects the marks (2081) before the use's reply, looks for
the nearest one and shows "did not detect" when it has none (0x14905DE00). It drops a mark itself when
the row's remove conditions hold and reports the keys; each key we send back is dropped.

Assumptions (I):
- `HGAOBPNDMLE` and `PGIMIDAHHHL` are the reaches in metres of a single and a range search (both 200,
  260 in Snezhnaya); `BJGOLGOIDPJ` (10) and `BGODBLEGPDJ` (50) the most marks of a range and a whole
  area search.
- A `VIRTUAL_MARK` row without gadgets stands for the row before it: 3 for the chests of 2, 9 for the
  Shadow Wingdrops of 8.
- A whole-area search ends at the area's border, the other two do not.
- A use in another player's world is refused, as other detectors are.

## 3. Quest focus

See 090. (C) The switch asks first (7568): success opens the dialog, which lists the quests we name
as paused; Enable sends the start (21496). A quest focused already loses the focus, as the dialog
says. (I) While a main is focused its steps start whoever holds their NPCs and places. The other
quest keeps its step and its hold: official pauses it. A quick launch with focus now starts a step
that waits on a held NPC.

## 4. Anecdotes

(D) `AnecdoteConstExcelConfigData`: a wish every 48 hours, a reward (245990) per 10 stamps.
(C) `last_wish_time` is in seconds and the client adds the cooldown. The conflict lists name quests,
their NPCs and places; any listed quest means the wish is unavailable. A stamp is an anecdote's first
finish, a repeat pays none.

Assumptions (I): official raises the odds of meeting the wished NPC; our anecdotes have no odds, every
one is open, so a wish brings back the NPC's finished anecdote seen the fewest times. A wish ends when
one of the NPC's anecdotes finishes, and its cooldown runs from when it was made.

## 5. Valiant Chronicles

(D) A legend's three goals are world watchers (QST-291); a group's rewards ask for a number of finished
ones (7, 14, 22, 30). Rewards 107 and 108 carry no number and no open flag, and are refused.
(C) The page state is four lists: met, rewards taken, legends and rewards already shown. The first
time the client meets a legend's monster it asks (23039) and shows its banner on success.
(I) Positions come from the group scripts: a standing monster before a beaten one. The refresh time
stays 0, as no table names it.

## 6. Event quests of the Quest Overview

(D) An archive row lists its mains in story order, the quests before it and its open states. The first
step of the first main has no accept conds, and every later main waits for the last step of the one
before, so only this request starts a story. (C) The dialog warns that starting turns focus mode on.
(I) A story reads running from its first step until its last main is finished, also between two mains.
`BDJKIECEIPH` names another archive on two rows, and `MBJBPMBHKHB` is set on one; neither is read.

## 7. Clue and evidence book

(C) The client offers an entry only when the server's list holds both the entry and the giving
(0x14C9C29E0), so with no list a question can not be answered at all. The reply decides the talk that
follows: retcode 0 the giving's `KMBGCFBJLNP`, anything else its `ILAEKPELLAA` (0x148C63670).
(C) `QUEST_COND_EVENT_ITEM_SUBMIT_STATE_EQUAL` reads 2 for an answered giving and 1 for an open one, which takes
every entry of `JPBNJGGPLBO` to be unlocked (0x14AA4B4D0). Talks 400105 and 400204 wait on it.
(D) `OHDKLGLKHJJ` holds the right entries of a giving.
(I) Any one of several right entries finishes a giving, since the client goes on after the first.

## 8. Sandrone's Tea Party

(D) A row is a first invitation or, with `NGLPMDCNFMO`, the repeat of another; `cdTime` is 20 hours.
(C) The client sends the repeat's own id, shows the wait's end from the info, and warns that cancelling
keeps it. (I) The wait starts when the letter is sent. A repeat's main is dropped before it starts, as it
is not marked repeatable. Which quest opens the notes as a whole (7621803, by the overall row) is left to
the client. The table (item 220132, gadget 73177007 by the overall row) is a widget class of its own,
`IGNGDDODCAN`, and placing it sends `creator_info` as the teapot does. (D) Only Sandrone (10000133) begins a
party, by sitting down: the step's progress guide says so ("Use Sandrone to take a seat and begin the tea
party"), and the client then reports the plot. The table goes when its player leaves the scene, so at a
relog too (`isLeaveSceneDestroy` of its row). It also goes about a second after the party has begun. The
client asks for nothing, and its code never reads the overall row's `ODJACJPEAGN`, the seating step of each
party, so (I) that list is what the server goes by.

## 9. Odette's schedule

(C) The page walks nine stages: pick, quest pending, quest active, event, event answered, result, story
pending, story active, day settled. Every button names the stage it leaves (23175); the picks (4176) and
the event answers (22793) have their own requests. Result 1 doubles an event's gains and drops its
losses, 3 the reverse (0x14AEC2D75). The page projects a day's change from the buffs: always perfect,
always failed, no energy, double energy (0x14A0B5F20), and warns that too little energy fails the day.
(D) All changes, buffs, events, stories and endings come from the nine tables. An ending names quest
variable 7701301 and its value; the talks of steps 7701302 to 7701306 tell which is which.

Assumptions (I):
- `HIIKFOKCNLC` [0, 40, 0] is where the attributes start, as it has the shape of a change.
- A buff replaces another one for the same schedule. `COGDJLAMDGH`, `CNMFDMBIJHC` and `DADJKKOFBAP` of the
  overall row are unread.
- A perfect day has 20 chances in 100, 079 "Schedule page odds"; an event comes once a run, and the
  rows with `PGCCDIBCLDN` only when nothing else fits.
- A skipped story brings its own row's change, a played one that of its finished steps
  (`QuestScheduleStoryEffect`).
- The incentive mode opens with the first ending. "No big success" is met while it is off.
- After day 14 the next run starts at once, as the album asks for more endings.

Step 7700003 ends on its own scene: its other four contents want main 77001 to 77004 in state 0, under
way, and none is before the first pick. A perfect day costs no energy, as `LHCJCGIKDPB` of its row says.

## 10. Field Notes

(C) The first notify after the login is the baseline and shows no toast, so an empty one goes out too
(0x147A4B0F0). An entry is 1 once written, 2 once read; the page sends the 2 itself (0x1476B97F0).

## 11. Lower Difficulty

(D) 55 dungeons carry `DUNGEON_DIFFICULTY_TYPE_REDUCE_1`. (C) The die prompt sends the request and leaves the
dungeon by itself; the text says the next attempt starts lowered, for good. A fight's own entry dialog asks for
the type first (20084). `PlayerEnterSceneNotify` names the type. (D) What it changes is in the bosses' own
abilities: 22 read `SGV_DungeonDifficulty` on themselves, some on the team, and take a modifier at 1.
The ordinary foes of 39 of them carry affix `1061`, whose modifier takes its ratios from two specials that
are 0 in the ability and -0.4 (attack) and -0.3 (max HP) in `AbilityOverrideExcelConfigData` 700021.
(I) The run goes by the player who opened it.

## 12. Travel to Target Station

(C) The train map finds the path itself and sends the ride: curves per line, the stations picked, the target
and the start. The reply (4128) echoes them or names the quest that holds the tracks.

## Quests only a page starts

The first steps of the archived event stories, the tea parties and the schedule's quests have no accept row
in the client data. The server counts such a step as startable, and a relog's rollback puts it back without
its conds (`QuestTables::page_start_skips_conds`). A tea party's, a schedule's or a character topic's is
never started by its conds or by the step before it, even when the pack holds a row for it
(`starts_only_from_page`). A character topic's menu still checks its accept conds, so without a row it is
blocked. The first archived story may follow from main 15046 too.

## Envisaged Echoes and the level-up plan

Echoes are in 082 "Envisaged Echoes". The level-up plan (player-core `avatar/training.rs`, ACC-408)
is a plan per character (character level, weapon level, talent levels where 0 is automatic), at most 4
(`TrainingGuideGlobalExcelConfigData` `CBMPPPNEOPF`, 7.2's `ONPEHLJONLC`, 2 without the row), sent whole at login and on
each change. (C) The page keeps nothing itself: only `AvatarTrainingPlanNotify` fills its list, and
the replies are not read. The skill list may stay empty, the page then takes the character's own.

## Tests

Unit tests cover the searches, the conflict lists, the cooldown, stamps and stars, the focus rules, the
dispatch of a group event and the save round trips. The pages themselves, the marks on the map and the
toasts are in-game checks in the catalogue.

## Progress

- [12-23-2026] (19:20:00) 802 rows classed; group event, compasses, focus, anecdotes, legends, event
  stories, scene variable, evidence book, tea party and schedule page written with
  their tests. Names given to the protocol; every in-game check unticked.
- [12-23-2026] (19:20:00) `AnecdoteTakeRewardRsp` and the reply to `QuestEventArchiveStartReq` can not be
  told from the other plain replies of their module, so 7.3 has no name for either and neither is sent. Left open: ranks 11 to 14, and everything outside quests and the
  world.
- [12-24-2026] (05:20:00) Both replies have their 7.3 names now, the story start's by elimination, and both
  are sent. Fixed after the first play: the archived stories' start, the tea table's kind, and step 7700003
  with the days it started by itself (059, 12-24 05:15).
- [12-25-2026] (05:55:00) The chat of the glasses' page on `feat/glasses-and-journal` (QST-330).
  - (C) `TpsGlassesChatDataNotify` (7.3 29564) replaces every topic the client holds, so it always goes out
    whole. A topic is new while `viewed_progress` is under `progress`. As a topic is left the page sends
    `TpsGlassesChatUpdateReq` (8814) with the step it got to, that step again as the viewed one, and
    the answers given; the reply only carries an error.
  - (D) `progress` is a step of `TpsGlassesChatMessageExcelConfigData`, and an answer belongs to the step
    that asks for it. `SET_TPS_GLASSES_CHAT_PROGRESS` names a topic and a step: 1 on 13 of its 15
    steps, 32 and 34 on 7724307 and 7724308, whose topics 3 and 4 end at 18 and 20.
  - (I) A step past the end shows the whole talk. An exec never takes messages back, as two quests open
    topic 5. `update_time` is when the messages last moved on.
  - Design: `pages/glasses_chat.rs` holds the topics in its own save part, sends them in the burst and
    on each change, and refuses a topic that is not open, a step past its end and an answer of another
    topic. A login runs the exec again for steps finished before it had a handler, and a main that
    finishes for the steps it skipped, as 77243 skips 7724307 and 7724308. Unit tests: opening,
    the capped step, reading, the refusals, a page left late, the save and the login; the page itself
    is an in-game check.
  - Open: 15 topics with messages (6, 7, 9, 13, 19, 23, 24, 28, 43 and 45 to 50) that no quest step opens, 079
    "Openers of the glasses' chat topics". Topics 1 and 2 have no message, 1001 and 1002 are the tables' own
    test talks.
- [12-25-2026] (06:11:00) The Shadow Realm page of the Snezhnaya Adventure Journal (FEA-436).
  - (C) `SnezhnayaBookGreyAreaNotify` (7.3 28637) lists the places. A place left out reads as locked. An open
    one shows `max_num - cur_num` as "Remaining Shadow Wingdrop", and "All Shadow Wingdrops collected" at 0.
    "Explore" leads to the place's waypoint once that is unlocked, else to the region's statue. The client
    works out the ninth place, the Edge of Survival, from the shooting range's own state.
  - (D) `SnezBookTheGreyExcelConfigData` names a quest step for two places (2001: 7711317, 2003: 7719213),
    a waypoint for seven and a statue for all eight. 7719213 is also the step that unlocks 2003's
    waypoint. `SnezBookOverallExcelConfigData` names the wingdrop gadgets, 73168009 and 73168017.
  - (I) A place opens with its quest step, else with its waypoint, and the Ice Quarry (1001), which has
    neither, with its statue. A wingdrop belongs to the nearest place at most 1000 m from it. In the
    7.3 pack this gives 13 to 1001, 6 to 1004, 6 to 2001, 3 to 2002 and 6 to 2003, each group whole at one place;
    15 of the 49 lie farther than 1300 m from every place and count nowhere.
  - Design: the game's seam counts (`exploration/snezhnaya/journal.rs`), as only it sees scripts, points and
    quests together. It sends the page in the burst, on a wingdrop picked, a point unlocked and a step
    finished, and only in the player's own world. Unit tests: which places open and where a wingdrop
    counts; the page is an in-game check.
  - Open: 1002, 1003 and 1005 have no wingdrop in the pack, so an open one reads "all collected", 079 "Shadow
    Realm places of the Snezhnaya journal".
- [12-30-2026] (07:35:00) Lower Difficulty left the ordinary foes as strong as before: the server read affix `1061`'s two
  specials without their row in `AbilityOverrideExcelConfigData`, which it looked at only under
  `use_server_override_map`. A special the client sent no value for holds its row now (world-ability
  `exec/mod.rs`, CMB-169), for every ability with such a row, on a held instance or a config only named. Its
  entry in 079 is gone. A fight lowered as it goes also marks the foes in sight, which kept their strength
  while its team was already told. Tests, each seen failing first:
  `a_special_the_client_sent_nothing_for_holds_its_override_row`,
  `a_modifier_change_without_an_instance_reads_the_named_config_with_its_override_row`,
  `a_fight_lowered_as_it_goes_weakens_the_foes_in_sight`; on the real pack
  `the_real_affixes_change_a_foe_by_their_override_rows_and_leave_its_bar_full`. Not run in the game
  (DUN-123, CMB-169).
- [12-27-2026] `fix/player-quest-avatar-topic-start`: `QuestTables::starts_from_page` is now
  `page_start_skips_conds`, as a character topic starts from a page but still checks its conds.
