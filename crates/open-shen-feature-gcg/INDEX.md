# Index of `open-shen-feature-gcg/`

The card game, player side (plan 074): owned cards, decks and their packets, cards from items,
Invokation level and exp, level challenges and the settle, the duel link to multi.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_gcg`.
- `proto/save.proto`: Save messages `GcgDeckSystemCompBin`, `GcgProgressCompBin`,
  `GcgChallengeCompBin`, `GcgTavernCompBin`, `GcgActiveDuelCompBin` and their parts; pinned by
  `proto/schema.lock`.
- `src/challenge.rs`: `Settle` and `DuelStats` (multi's settle as plain values), challenge
  judgement against the settle's counters, `settle` (a win finishes each challenge once and
  returns its reward, never a forbidden one; proficiency as official, a level kind only on its
  first win and never with a fixed deck), `proficiency` alone, `progress` (multi's per-challenge
  counter), `all_finished`, `unfinished_challenges` and `unfinished_rewards` (a
  level's challenges not yet done, and their rewards),
  `is_unlocked` over a level's `condList` (`GCG_LEVEL`, `FINISH_LEVEL_CHALLENGE`).
  - [ ] **In-game:** after a win, open the challenge list; the level's challenges show as done and
    stay done after a relog.
  - [ ] **In-game:** win the same world NPC duel twice; the deck's character cards gain one
    proficiency after the first win and none after the second.
- `src/deck.rs`: `DeckLimits`, `is_valid`, `check_save`, `check_rename` (the rename cooldown),
  the initial deck, `try_unlock_slots`, `duel_deck` (a game's fixed deck or the valid current
  deck, dressed in the current deck's back, field and faces), `GCGDSDeckSaveReq` (refused before
  3304; a saved deck reports to the valid deck watchers) and the rename, delete, current, back,
  field and face handlers.
  - [ ] **In-game:** finish quest 7066510 of the card game's opening chain; the deck builder opens
    with the initial deck of three characters and 30 cards, marked valid, and slots 1 to 4 open.
  - [ ] **In-game:** reach Invokation level 3; the deck builder's slots for level 3 open without
    a relog.
  - [x] **In-game:** edit a deck, save it, relog; the deck and its name are as saved.
  - [ ] **In-game:** in the deck builder give a deck another card back and field, make another
    deck current and delete a third, then relog; every change is kept and the deleted deck's
    slot is empty.
  - [x] **In-game:** rename a deck (7.2: `GCGDSChangeDeckNameReq` 2004), relog; the new name
    shows at once and is kept.
  - [x] **In-game:** in a deck's design settings pick another card back, then another field; the
    tick moves to each at once (7.2: `GCGDSChangeCardBackRsp` 22760, `GCGDSChangeFieldRsp` 4848).
  - [x] **In-game:** switch an owned golden card face on and off in the collection; the card
    shows the chosen face, also after a relog.
- `src/duel.rs`: `StartError`, `DuelPlan`, `DuelProfile`, `plan_start` (official
  `startWorldLevel` and `startBossLevel` first: 3307 or 3306 open, the world challenge or the
  boss's unlocked level by `config_id`; a quest start plays its quest's level while the quest
  runs, a character start needs the tavern invite, a const start its seated regular),
  `enter_deck`, `on_created` (answers the start request with its own reply; any duel but a
  tavern one dismisses the invite), `on_match_formed`
  (a formed random match's duel, game 10), `brief_running_duel` (the relog brief, sent on each
  scene entry outside the duel dungeon), `GCGOperationReq` forwarding, `on_push` (the pushed
  packets, then multi's answer as the request's `GCGOperationRsp`, as official), `apply_settle`
  (a week duel settles through its guest; notifies the challenges forbidden at the start, which
  multi carries back, and the winner's controller and ends only the matching duel, then reports
  the settle to the watchers and quests). A start forbids the unfinished challenges whose reward
  the bag refuses; a week start needs its guest (`week::start_params`);
  the start, init finish, the 7.2 duel prepare (answered at once while a duel is active, and
  forwarded as the duel init, since the 7.2 client sends init finish only after `START`), ask,
  back and settle option
  (exit only) handlers, and the reward-checked start (refused at once when the bag cannot take an
  unfinished challenge's reward, the reply listing every such reward's exceeded items and stores;
  guide, break and quest levels unchecked), unmapped on 7.2.
  An ask or back with no duel is refused at once; a back is forwarded, and a decline gives the
  duel up, forgets it and is answered at once, as official. A start whose checks pass gives an
  active duel up first (official `startSingleGame`); one still being created refuses it. A
  forwarded ask is answered by multi's reply, a forwarded back by none yet (`on_back_reply` sets
  state).
  - [ ] **In-game:** relog in the middle of a world NPC duel, leave the duel table without going
    back, then challenge another world NPC; the new duel table loads, and after another relog
    the first duel is not offered again.
  - [ ] **In-game:** challenge a world card game NPC; the VS screen shows both players' avatars
    and names, not '?', leaves "Preparing..." and the table loads with both sides' characters
    and the first turn (7.2: `GCGGameBriefDataNotify` 8691, `GCGAskDuelRsp` 27205,
    `GCGDuelPrepareReq` 21398 answered on 838, then `GCGInitFinishReq` 28305).
  - [ ] **In-game:** challenge a world card game NPC; after "Preparing..." the table shows both
    sides' characters and the opening hand with the redraw choice, and the gate trace shows
    `GCGMessagePackNotify` before `GCGInitFinishReq` 28305.
  - [ ] **In-game:** challenge a world card game NPC and wait two minutes on the table, then
    relog; no "Failed to connect to match / ErrorCode-3004" dialog shows at any point.
  - [ ] **In-game:** start a world NPC duel; the start screen shows both players, the duel table
    loads, and a win shows the settle screen with the challenge rewards in the bag afterwards
    (7.2: `GCGStartChallengeByCheckRewardReq` 834, `GCGSettleNotify` 2722).
  - [ ] **In-game:** fill the material bag, then start and win a world NPC duel whose unfinished
    challenge rewards a material; the duel's challenge list marks that challenge as unreachable
    and the settle leaves it unfinished.
  - [ ] **In-game:** with the boss challenge state (3306) open and a boss unlocked, start its
    normal level from the boss challenge list; the duel table loads, so the 7.2 request carries
    the boss's `config_id`.
  - [ ] **In-game:** at a card game quest step that starts a quest duel, accept the duel; the
    table loads.
  - [ ] **In-game:** start a world NPC duel; the start screen shows both players, the duel table
    loads, and a win shows the settle screen with the newly finished challenges and their rewards,
    in the bag afterwards.
  - [ ] **In-game:** fill a material stack that a world NPC duel's unfinished challenge rewards,
    start the duel past the exceeded-items dialog and win it; the settle screen shows that
    challenge as not finishable, and it stays unfinished in the challenge list.
  - [ ] **In-game:** leave a running duel by relogging, then decline the prompt to go back; the
    client closes the prompt and stays in the world, and a new duel can be started.
  - [ ] **In-game:** leave a running duel by relogging, then accept the prompt to go back; the
    duel table loads again with the duel as it was.
  - [ ] **In-game:** start a world NPC duel and get past "Preparing..." (the client sends
    `GCGInitFinishReq` 28305), relog at the table, then relog again in the open world; after each
    loading screen the "unfinished round" prompt shows, and the gate trace has
    `GCGGameBriefDataNotify` 8691 after `PostEnterSceneReq`, not in the login burst.
  - [ ] **In-game:** start one duel of each kind (world, character, boss); each loads dungeon 2162
    at point 0 with the right table art.
  - [ ] **In-game:** challenge a tavern NPC; the card table loads and the first turn plays.
  - [ ] **In-game:** fill the material bag, then challenge a level whose unfinished challenge reward
    holds a new material; the exceeded-items prompt opens naming the material bag instead of the
    duel, and confirming it starts the duel.
  - [ ] **In-game:** after a win pick exit on the settle screen (`GCGSettleNotify` 2722,
    `GCGSettleOptionReq` 27669); the player leaves the duel table.
  - [ ] **In-game:** in a world NPC duel confirm the redraw, pick the starting character, reroll
    and use a character skill; each step shows at once, no step waits 15 s for a
    `GCGAskDuelReq`, and the skill is not refused with "This character cannot use this Skill
    now" (7.2: `GCGOperationRsp` 27313 right after each operation's packs).
- `src/intent.rs`: `CreateDuel` (with the `DuelProfile`), `ForwardDuelInit`, `AskDuel`,
  `ForwardDuelOperation`, `GiveUpDuel`, `BackToDuel` (each with the verify code, executed by the
  game against multi), `LeaveDungeon`, and the tavern's `RefreshTavernCats` and
  `BroadcastTavernNpcs`, executed by the seam.
- `src/invite.rs`: PvP guest invites (official `GCGBasic::invite`): `PVP_OPEN_STATE` (3303),
  `GcgGuestInvite` on the host (runtime only), `GCGInviteGuestBattleReq` in official order (host
  open state, self, host enter checks, guest in the host's own world, guest open state, guest
  enter checks reworded by `transTargetRetcode`), then `GCGInviteBattleNotify` to the guest with
  the confirm end `CONST_VALUE_GCG_INVITE_TIME_EXPIRE` later. The guest's answer
  (`GCGApplyInviteBattleReq`) has no 7.2 id, so no invite is accepted yet.
  - [ ] **In-game:** in co-op, both players past open state 3303 with a valid deck, the host
    sends the guest a card game duel invite; the guest gets the duel prompt with a 30 s countdown
    and the host sees no error toast.
- `src/items.rs`: The four `ITEM_USE_GAIN_GCG_*` ops on `ItemUsed`: card counts (capped at
  `GcgTables::card_limits` as official `addCard`, refused at the limit), faces (as face
  types, `face_type`), backs and fields; `GCGDSCardNumChangeNotify`,
  `GCGDSCardFaceUnlockNotify`, `GCGDSCardBackUnlockNotify` and `GCGDSFieldUnlockNotify`; gained
  cards and faces report to the watchers.
  - [ ] **In-game:** run `give 330019 1` from the console; the reply is not a refusal, and the
    Oceanid character card shows in the card collection without a relog.
  - [x] **In-game:** `give` a card face item of an owned card; the collection lists the face as
    unlocked at once, without a relog (7.2: `GCGDSCardFaceUnlockNotify` 25533).
  - [x] **In-game:** buy a card in the card shop; its count in the collection rises at once.
  - [ ] **In-game:** with `Server/Gcg/CardLimit.json` in the pack, `give` an action card's item
    until the card holds two copies, then once more; the collection still shows two.
  - [x] **In-game:** use a platinum card face item, then relog; the collection lists the
    platinum face as unlocked for its card.
  - [x] **In-game:** `give` a card back item and a field item, then open a deck's appearance
    page without a relog; both show unlocked (7.2: `GCGDSCardBackUnlockNotify` 8953,
    `GCGDSFieldUnlockNotify` 8809).
- `src/lib.rs`: `PLUGIN`, the deck system's open state (3304) with the initial deck it grants
  (reported to the card watchers), the level's (3300) with level 1, the deck slot unlocks, a
  finished level lock quest letting the held level go up, the weekly guests' open state (3308)
  and daily refresh, the world challenge and boss unlock triggers, and `GCGTCInviteReq`.
- `src/login.rs`: The login burst at rank 6800, after the open checks, slot unlocks and tavern
  character unlocks: basic,
  level challenge, deck system (the default back and field, id 0, listed after the owned ones,
  as official), tavern and weekly guests; no duel brief, as official.
  - [ ] **In-game:** log in fresh and watch the data burst; the collection, level and challenge
    screens show correct data without any client error.
  - [ ] **In-game:** unlock a golden card face, relog; the collection shows the face as unlocked.
  - [x] **In-game:** log in and open a deck's design settings; the default card back and field
    show as unlocked, with no lock.
- `src/matching.rs`: Random PvP matching: `check_can_match` (official `checkCanMatch`: 3302,
  the match ban, the match row, its punishment, then no duel and the valid current deck as the
  seat multi keeps), `refusal_end` (the ban or punishment end the start answer carries),
  `on_match_refused` and `refuse_match` (each refusal punishes by
  `MatchRules`, `game.gcg.match_punish_secs`, capped at the list's end; empty never punishes).
  - [ ] **In-game:** with two clients at Invokation level 2 or more, start a random card game
    match on both; both get the confirm prompt, accepting loads both into one duel.
  - [ ] **In-game:** with `game.gcg.match_punish_secs = [60]`, refuse a random match's confirm
    prompt, then start matching again at once; it is refused with the punishment's end shown
    and no matching banner, and a minute later it queues.
- `src/model.rs`: Ids, `GcgDeckSystem`, `GcgProgress`, `GcgChallenges`, `GcgTavern` with its
  `WeekState` and `TavernScene`, the runtime `GcgTavernRefreshed` and `GcgTavernInvite`, `GcgActiveDuel`, the runtime `GcgDuelLink` with its
  `StartRequest`, `BusinessType` and its proto number.
- `src/persist.rs`: The five `feature-gcg/*` save parts with a golden test.
- `src/progress.rs`: Official `addExp` through the level table: none before the level's open
  state (3300) or at the max level, where no notify is sent either; exp capped at what the max
  level needs, a `GCGLevelLock` row holding its level until its main quest is finished and raising
  `GcgExpOverflowed` on reaching or filling it; a lock whose main's first step has no accept
  data is skipped (`held_locks`, logged once at start); `is_exp_overflow` (`exp_overflow` for the quest
  cond), exp from item 146, `GCGGrowthLevelNotify` after the level-up hooks, the
  `CondKind::GcgLevel` evaluator, and level rewards: `level_reward` (official `takeLevelReward`'s
  checks) and the `GCGGrowthLevelTakeRewardReq` handler (bag check, mark taken, grant,
  `GCGGrowthLevelRewardNotify`).
  - [x] **In-game:** at Invokation level 1 or more, open the level screen and claim level 1's
    reward (7.2: `GCGGrowthLevelTakeRewardReq` 5850, `GCGGrowthLevelTakeRewardRsp` 25925); the
    reward lands in the bag, the level shows as claimed, and it stays claimed after a relog.
  - [ ] **In-game:** win a duel whose challenge reward carries Invokation exp; the level screen's
    exp bar rises by the reward's amount.
  - [ ] **In-game:** at the max Invokation level, win a duel whose reward carries Invokation exp;
    the level screen is unchanged and no level-up animation plays.
  - [x] **In-game:** on a pack without accept data for 70666's first step, gain Invokation exp
    past level 2's bar; the level goes up to 3 as before the lock rows, and the server log names
    the skipped locks once at start.
  - [ ] **In-game:** once 70666's first step has accept data, with main quest 70666 not finished
    gain Invokation exp past level 2's bar; the level stays 2 with a full bar and the step is
    offered.
  - [ ] **In-game:** once 70666's first step has accept data, finish main quest 70666 while level
    2's bar is full; the level goes up to 3 and the level screen shows it without a relog.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/scene.rs`: The tavern scene builder (official `GCGTavernSceneBuilder`): `TavernIds`, the
  seating pick (weighed by row id), the regulars' pick, `seat` (stand points to standing guests,
  then every point in list order), `refresh`, `seat_new_guests`, `npc_notify`
  (`GCGTavernNpcInfoNotify`), `const_start_params` (official `startConstLevel`), and
  `on_enter_tavern` (a lone entry reseats once 12 s passed, unless after a duel, during an invite
  or a duel; the player gets the notify), called by the seam. No game-time gate
  (`079#gcg-tavern-refresh-interval`), no `character_npc`.
  - [ ] **In-game:** with 3309 open, enter the Cat's Tail (scene 1076) alone; four regulars sit
    at their seats and the unlocked weekly guests sit or stand at theirs (7.2:
    `GCGTavernNpcInfoNotify` 28275).
  - [ ] **In-game:** in the tavern, talk to a seated regular and challenge it; the card table
    loads (a `CONST` start of its level, `config_id` the regular).
  - [ ] **In-game:** leave the tavern and enter it again after 15 s; the regulars and guests
    take the seats of another seating.
  - [ ] **In-game:** win a duel against a tavern guest and return to the tavern; everyone keeps
    their seat.
  - [ ] **In-game:** standing in the tavern, reach Invokation level 2 from level 1; the
    unlocked weekly guests appear at free seats without a relog.
- `src/tavern.rs`: Tavern characters (official `GCGTavernChallenge`): free characters join and
  levels unlock at login, on a level-up and after a win a character level's
  `FINISH_LEVEL_CHALLENGE` names (`GCGTCTavernChallengeUpdateNotify` mid-session), and
  `GCGTCInviteReq` (3309 and 3301 open, the row, the paid unlock, the level, then no duel and a
  deck) setting `GcgTavernInvite`. No sit point or `GCGTCTavernInfoNotify` yet.
  - [ ] **In-game:** with the tavern states (3301, 3309) open, log in; the tavern character list
    shows each character that needs no unlock item, with the levels of the reached Invokation
    level.
  - [ ] **In-game:** holding one unlock item 107020, invite a character that needs it; the item
    is spent once and the character's levels show, and a second invite spends nothing.
  - [ ] **In-game:** invite a tavern character, then start its level from the invite; the card
    table loads (7.2: `GCGTCInviteReq` 8457, `GCGStartChallengeByCheckRewardReq` 834).
- `src/testing.rs`: Test-only `Harness`: one restored player over a hand-built card game pack,
  `CreateDuel`, `LeaveDungeon`, `BackToDuel`, `GiveUpDuel` and `RefreshTavernCats` captured,
  the tavern unlock item 107020, and a tavern of three regulars on two seatings.
- `src/unlock.rs`: Official `tryUnlockWorldChallenge`, `tryUnlockBossChallenge` and
  `tryUnlockBossLevel` over the world and boss level rows' `unlockCond` (`NONE`, `LEVEL`,
  `QUEST`) and the levels' `condList`: run at login, on a level-up, when 3307 or 3306 opens, when
  an unlock quest finishes, and after a win of a level a `FINISH_LEVEL_CHALLENGE` names;
  `GCGBossChallengeUpdateNotify` mid-session (world unlocks have no notify command).
  - [ ] **In-game:** with the world challenge state (3307) open, log in; the world NPCs whose
    duels need no quest offer them, and a `GCG_WORLD_CHALLENGE_TOTAL_STAR_NUM` watcher counts the
    finished challenges of their levels after the next world duel win.
  - [x] **In-game:** with the boss challenge state (3306) open, reach Invokation level 3; the boss
    challenge list shows the first boss with its normal level, without a relog.
  - [ ] **In-game:** at Invokation level 7, finish three challenges of a boss's normal level, then
    win it again; the boss's hard level opens and `GCG_FINISH_HARD_BOSS_CHALLENGE` stays; win
    the hard level and it moves.
- `src/watchers.rs`: The card game's leaf watchers: refreshes recounting owned cards, golden
  faces, proficient characters, valid decks, world challenge stars, hard character and boss
  levels (unlocked and won), the reports from items, decks, proficiency and the settle, and the
  settle's `GcgLevelSettle` quest trigger, a finished week guest (`GCG_FINISH_WEEK_CHALLENGE`)
  and each settle's challenge progress from its stats (`GCG_CHALLENGE_PROGRESS`). Coin watchers
  are not raised, as official.
  - [ ] **In-game:** `give` a character card item with a `GCG_OBTAIN_CHARACTER_CARD` watcher
    open; it moves.
  - [ ] **In-game:** win and lose a duel of a quest step that waits on
    `QUEST_CONTENT_GCG_LEVEL_WIN`; a win finishes the step and a loss fails it where the quest fails
    on one.
  - [ ] **In-game:** with a `GCG_CHALLENGE_PROGRESS` achievement on elemental reactions open,
    trigger reactions in a duel and win; the achievement moves by the reactions made.
- `src/week.rs`: Weekly guests (official `GCGWeekChallenge`, open state 3308): the weekly roll,
  the day each guest unlocks and at which level, the append on a level up, the refresh on a new
  week (dropping the finished guests' level challenges), `GCGWeekChallengeInfoNotify` with each
  guest's finish, the week duel's start gate and params (official `startWeekLevel`) and its
  settle (official `onSettle`: this week's guest finishes once every challenge of its level is
  done, a past week's settle grants once and drops the level's challenges). Each change seats
  the new unlocked guests (`scene::seat_new_guests`); the notifying ones also broadcast the
  tavern NPCs.
  - [ ] **In-game:** at Invokation level 2 or more, relog and open the weekly guest list; it
    lists four guests, those of past days unlocked and the others with their unlock day.
  - [ ] **In-game:** reach Invokation level 2 from level 1; the weekly guest list fills without
    a relog.
  - [x] **In-game:** reach Invokation level 4 mid-week; all four guests show unlocked at once.
  - [ ] **In-game:** stay logged in across the Monday reset; the list shows a new week's guests.
  - [ ] **In-game:** beat an unlocked week guest in the tavern until each of
    its challenges is done; the weekly guest list marks it finished at once and after a relog,
    and the `GCG_FINISH_WEEK_CHALLENGE` achievement moves.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every 7.2 face row is one
  face type of its card (gold 1, platinum 2), the 20 deck slots' unlock rules, and the duel
  dungeon: `CONST_VALUE_GCG_DUNGEON_ID` lists the `DUNGEON_GCG`, replay and watch dungeons.
