# Index of `open-shen-feature-gcg/`

The card game, player side (plan 074): owned cards, decks and their packets, cards from items,
Invokation level and exp, level challenges and the settle, the duel link to multi.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_gcg`.
- `proto/save.proto`: Save messages `GcgDeckSystemCompBin`, `GcgProgressCompBin`,
  `GcgChallengeCompBin`, `GcgTavernCompBin`, `GcgActiveDuelCompBin`, `GcgArenaCompBin`,
  `GcgPveCompBin` and their parts; pinned by `proto/schema.lock`.
- `src/activity/auto_battle.rs`: `GCGAutoBattleCardChooseReq`, Automatic Artistry's runs not built:
  answered `FEATURE_CLOSED`, no run started.
- `src/activity/mod.rs`: Activity module list: Automatic Artistry, pick drafts and the PvE
  activity.
- `src/activity/pick.rs`: Pick drafts from the 7.2 client (journey stages, Heated Battle Mode) over
  resources' `gcg_pick` (rules, draw and `PickDraft`): `DraftKey`, `PickError` (a rule refusal, a
  business type with no duel kind, a running duel or draft, a seat's refusal), `open`,
  `on_match_formed` (a formed pick team's `PickStart`), `in_draft` (a new draft waits) and
  `drafting_here` (the duel starts here wait on a local draft only), the select and confirm requests
  with their replies (a refused select gets the requester's held list), the detail and give up
  handlers, the rejoin prompt at login, and the finish's duel with the AI's picks
  (`duel::start_picked`); a seat of multi's two-player draft (`GcgPickLink`) asks for the detail
  once linked, forwards its calls (`PickCall`) and is answered by multi's reply (`on_call_reply`),
  unlinked only for its own draft id (`on_remote_ended`); the link is saved, so a relog's login asks
  multi to rejoin (`Rejoin`) and prompts only on its success, a gone draft dropping the link.
- `src/activity/pve.rs`: `PveView` and `plan_start` for the 7.2 card game PvE activity start: the
  opening schedule's challenge (`ACTIVITY_CLOSE` without one), one of its levels' games and its
  offered affixes (0 for none), then the level start's duel and deck checks; a `PVE_ACTIVITY` duel
  carrying its `PveChoice`, its skill affixes' `ai_hp_bonus` (`SKILL_HP`) and its challenge affixes'
  challenge rows, shown in the duel (`DuelPlan.challenges`). `on_created` keeps the choice,
  `on_settle` scores a win (the level's base score, then each chosen affix's, a challenge affix only
  when its challenge is finished) and keeps the challenge's best (`is_new_record`), calling
  `GcgPveHooks::best_kept` on a new one, then reports the best to the score watchers; `level_data`
  lists the bests of a schedule's challenges as `GCGPVELevelDataInfo`. `PveStage` and `plan_stage`
  start an Endless Swarm or puzzle stage from the 7.2 stage pages' own starts
  (`duel::on_start_infinite`, `duel::on_start_puzzle`, unanswered) or `GCGStartChallengeReq`'s level
  types 12 and 13 (`GcgPveHooks::opening_schedule`); `on_infinite_settle` scores the defeated enemy
  cards and keeps the stage's best, `on_puzzle_settle` keeps a won stage.
- `src/challenge/guide.rs`: The card game guide (official `getGuideLevel`, `onGuideLevelSettle`):
  `group_of_quest` (a quest's `GCG_GUIDE_PROGRESS` group), `current_level` and `on_settle` over
  `GcgChallenges::guide_progress`.
- `src/challenge/mod.rs`: `Settle` and `DuelStats` (multi's settle as plain values), challenge
  judgement against the settle's counters, `settle` (a win finishes each challenge once and
  returns its reward, never a forbidden one; proficiency as official, a level kind only on its
  first win and never with a fixed deck), `proficiency` alone, `progress` (multi's per-challenge
  counter), `all_finished`, `unfinished_challenges` and `unfinished_rewards` (a
  level's challenges not yet done, and their rewards), `reward_limit` (official
  `isRepeatableLevel`'s pick: `GCG_REPEATABLE_CHALLENGE_REWARD` for a level a `GcgWeekLevel` row
  names, else `GCG_CHALLENGE_REWARD`),
  `is_unlocked` over a level's `condList` (`GCG_LEVEL`, `FINISH_LEVEL_CHALLENGE`).
- `src/challenge/unlock.rs`: Official `tryUnlockWorldChallenge`, `tryUnlockBossChallenge` and
  `tryUnlockBossLevel` over the world and boss level rows' `unlockCond` (`NONE`, `LEVEL`,
  `QUEST`) and the levels' `condList`: run at login, on a level-up, when 3307 or 3306 opens, when
  an unlock quest finishes, and after a win of a level a `FINISH_LEVEL_CHALLENGE` names;
  `GCGBossChallengeUpdateNotify` and `GCGWorldChallengeUnlockNotify` mid-session.
- `src/deck/gm.rs`: The console's `gcg deck` (no official twin): `build` (the named cards, then
  equipment and support fillers, owned ones first, to the deck size; a talent needs its
  character), `write` (the highest unlocked slot made current, the missing copies given) and
  `set_deck` (refused before 3304; the gifts, the save's watchers, `GCGDSDataNotify`,
  `GCGDSDeckUpdateNotify` and `GCGDSCurDeckChangeNotify`).
- `src/deck/items.rs`: The four `ITEM_USE_GAIN_GCG_*` ops on `ItemUsed`: card counts (capped at
  `GcgTables::card_limits` as official `addCard`, refused at the limit; a card without a row
  takes 1 as a character card and 2 as an action card), faces (as face
  types, `face_type`), backs and fields; `GCGDSCardNumChangeNotify`,
  `GCGDSCardFaceUnlockNotify`, `GCGDSCardBackUnlockNotify` and `GCGDSFieldUnlockNotify`; gained
  cards and faces report to the watchers.
- `src/deck/mod.rs`: `DeckLimits`, `is_valid`, `check_save`, `check_rename` (the rename cooldown),
  the initial deck, `try_unlock_slots`, `duel_deck` (a game's fixed deck or the valid current
  deck, dressed in the current deck's back, field and faces), `GCGDSDeckSaveReq` (refused before
  3304; a saved deck reports to the valid deck watchers; one millisecond save cooldown per
  session) and the rename, deck code (echoed), delete, current, back, field and face handlers.
- `src/duel.rs`: `StartError`, `DuelPlan`, `DuelProfile`, `start_by_console` (the console's
  `gcg duel`, a check reward start request from no client sequence), `boss_of_level`, `plan_start` (official
  `startWorldLevel` and `startBossLevel` first: 3307 or 3306 open, the world challenge or the
  boss's unlocked level by `config_id`; a quest start plays its quest's level while the quest
  runs, a character start needs the tavern invite, a const start its seated regular),
  `enter_deck`, `on_created` (answers the start request with its own reply; any duel but a
  tavern one dismisses the invite), `on_match_formed`
  (a formed random match's duel, on the game its brief names, else the default PvP game),
  `on_invite_formed` (an accepted invite's `Pvp` duel; a failed create drops the `Creating`
  link), `brief_running_duel` (the relog brief, sent on each scene entry outside the duel
  dungeon; a guide duel is given up instead), `GCGOperationReq` forwarding, `on_push` (the pushed
  packets, then multi's answer as the request's `GCGOperationRsp`, as official), `apply_settle`
  (a week duel settles through its guest; `GCGLevelChallengeFinishNotify` for the newly finished
  challenges; notifies the challenges forbidden at the start, which
  multi carries back, the winner's controller, an arena duel's `arena_settle` and a won PvE
  duel's `pve_activity_settle`, and ends only
  the matching duel, then reports
  the settle to the watchers and quests). A start forbids the unfinished challenges whose reward
  the bag refuses; a week start needs its guest (`tavern::week::start_params`);
  the start, init finish, the 7.2 duel prepare (answered at once while a duel is active, and
  forwarded as the duel init, since the 7.2 client sends init finish only after `START`), ask,
  back and settle option
  handlers (official `onGCGSettleOptionReq`: refused mid-duel and away from the duel table, which
  the seam names; exit leaves, restart creates the last started level again with no start
  request to answer, continue starts a guide group's next level and is unsupported otherwise),
  and the reward-checked start (refused at once when the bag cannot take an
  unfinished challenge's reward, the reply listing every such reward's exceeded items and stores;
  guide, break and quest levels unchecked), unmapped on 7.2.
  An ask or back with no duel is refused at once; a back is forwarded, and a decline gives the
  duel up, forgets it and is answered at once, as official. A start whose checks pass gives an
  active duel up first (official `startSingleGame`), riding on its create; one still being created refuses it. A
  forwarded ask is answered by multi's reply, a forwarded back by the game with multi's retcode
  (`on_back_reply` sets state). `start_pve`, the 7.2 PvE activity start the game seam calls with the opening activity's
  schedule (`pve::plan_start`, then created like a level start, recording no level to restart);
  unanswered, as no version maps `GCGPVEStartGameRsp`, a refusal only logged.
- `src/intent.rs`: `CreateDuel` (with the `DuelProfile` and the give up it waits on), `CreateInviteDuel` (both seats and the give ups it waits on),
  `ForwardDuelInit`, `AskDuel`,
  `ForwardDuelOperation`, `GiveUpDuel`, `BackToDuel` (with the request to answer; each with the
  verify code, executed by the game against multi), `ForwardPickCall` (a two-player draft seat's
  call), `LeaveDungeon`, and the tavern's `RefreshTavernCats`, `BroadcastTavernNpcs` and
  `BroadcastTavernInfo`, executed by the seam.
- `src/lib.rs`: `PLUGIN`, the deck system's open state (3304) with the initial deck it grants
  (reported to the card watchers), the level's (3300) with level 1, the deck slot unlocks, a
  finished level lock quest letting the held level go up, the weekly guests' open state (3308)
  and daily refresh, the world challenge and boss unlock triggers, and `GCGTCInviteReq`.
- `src/login.rs`: The login burst at rank 6800, after the open checks, slot unlocks and tavern
  character unlocks: basic,
  level challenge, deck system (the default back and field, id 0, listed after the owned ones,
  as official), tavern and weekly guests, then the arena's brief; no duel brief, as official.
- `src/model.rs`: Ids, `GcgDeckSystem`, `GcgProgress`, `GcgChallenges`, `GcgTavern` with its
  `WeekState` and `TavernScene`, the runtime `GcgTavernRefreshed` and `GcgTavernInvite`, `GcgActiveDuel`, the runtime `GcgDuelLink` with its
  `StartRequest`, the runtime `GcgPreLevel` (the last level started, for a restart),
  `GcgArena` with its `ArenaDeck`, `ArenaRun` and `ArenaHistory`, `GcgPve` (each challenge's `PveBest`,
  score, game and affixes, and the running `PveDuel`) with `PveChoice`, `BusinessType` (with `Arena`,
  `PveActivity` and `ActivityJourney`) and its proto number.
- `src/persist.rs`: The eight `feature-gcg/*` save parts with golden tests.
- `src/progress.rs`: `GcgLeveledUp` (official `GCGLevelUpEvent`, the levels before and after),
  raised by each level-up. Official `addExp` through the level table: none before the level's open
  state (3300) or at the max level, where no notify is sent either; exp capped at what the max
  level needs, a `GCGLevelLock` row holding its level until its main quest is finished and raising
  `GcgExpOverflowed` on reaching or filling it; a lock whose main's first step has no accept
  data is skipped (`held_locks`, logged once at start); `is_exp_overflow` (`exp_overflow` for the quest
  cond), exp from item 146, `GCGGrowthLevelNotify` after the level-up hooks, the
  `CondKind::GcgLevel` evaluator, and level rewards: `level_reward` (official `takeLevelReward`'s
  checks) and the `GCGGrowthLevelTakeRewardReq` handler (bag check, mark taken, grant,
  `GCGGrowthLevelRewardNotify`); official GM `onGMSetLevel` (`set_level`, `gm_set_level` for 034's
  `gcg level`).
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/pvp/arena.rs`: The card game arena from the 7.2 client (no official twin): `open_schedule`,
  `next_change`, `roll_over` (an ended schedule's runs to history, one entry per schedule, held
  while an arena duel has yet to settle), `set_deck` (a copy of a valid saved deck), `start`
  (refused in co-op), `cancel` (both refused during an arena duel and, `GCG_IN_MATCH`, while
  queued for match 201), `count` (the active arena
  duel's settle on its run, ended at `ArenaLimits`), `run_deck` (what an arena match seats),
  `history`, `deck_detail`, and the schedule
  info, set deck, start, cancel, history, history deck and honor (always empty) handlers;
  `GCGArenaScheduleBriefInfoNotify` at login, re-sent by a wall timer at each schedule edge and
  after an arena settle when the schedule changed. A part holding only its schedule is not saved.
- `src/pvp/festival.rs`: Heated Battle Mode (7.2 `GCG_FESTIVAL`): `GcgFestivalReads` (the open
  schedules, filled by the game seam) and `match_game`, the game a match plays: 0 unless a festival
  row names its id, else the first open schedule's built mode's game naming it or
  `GCG_FESTIVAL_MODE_NOT_OPEN`; `invite_game`, the game an invite naming an open mode plays (no
  pick mode); Automatic Artistry's
  game is the `PVE_ABC` one, as its row names no mode.
- `src/pvp/invite.rs`: PvP guest invites (official `GCGBasic::invite`): `PVP_OPEN_STATE` (3303),
  `GcgGuestInvite` on the host (runtime only), `GCGInviteGuestBattleReq` in official order (host
  open state, self, the festival mode's game, host enter checks, guest in the host's own world,
  guest open state, guest
  enter checks reworded by `transTargetRetcode`, with the host's and the guest's invite bans),
  then `GCGInviteBattleNotify` to the guest with the confirm end
  `CONST_VALUE_GCG_INVITE_TIME_EXPIRE` later. The guest's answer `GCGApplyInviteBattleReq`
  (official `inviteApply`: open state, ban with its end, the invite checked within its expiry plus
  2 s and cleared; an accept runs `startInviteDuel`'s enter checks, drops both players' active
  duels, host first, as `startMultiGame` and pushes `CreateInviteDuel` with their give ups), then
  `GCGApplyInviteBattleNotify` to the host. Enter checks are `duel::multi_enter_deck`: a duel
  being created or a non-player scene refuses, an active duel does not.
- `src/pvp/matching.rs`: Random PvP matching: `MatchSeat` (also an invite duel's seat), `check_can_match` (official `checkCanMatch`: 3302,
  the match ban, the match row, its punishment, the festival check, then no duel and the valid
  current deck as the seat multi keeps, with the match's game; the arena's match 201,
  `is_arena_match`, refused in co-op, seats the running run's deck), `QueuedMatch` (the game's
  hook naming the match a player is queued for), `refusal_end` (the ban or
  punishment end the start answer carries),
  `on_match_refused` and `refuse_match` (each refusal punishes by
  `MatchRules`, `game.gcg.match_punish_secs`, capped at the list's end; empty never punishes).
- `src/pvp/mod.rs`: PvP module list: the arena, Heated Battle Mode, guest invites and random
  matching.
- `src/tavern/mod.rs`: Tavern characters (official `GCGTavernChallenge`): free characters join
  once their pre quest is finished, a finished pre quest brings its characters, an invite is
  refused during a cond quest whose start dismisses the character, the owner leaving the
  tavern dismisses it (`on_owner_leave_tavern`), levels unlock at login, on a level-up and after a
  win a character level's
  `FINISH_LEVEL_CHALLENGE` names (`GCGTCTavernChallengeUpdateNotify` mid-session), and
  `GCGTCInviteReq` (3309 and 3301 open, the row, the paid unlock, the level, then no duel and a
  deck) setting `GcgTavernInvite` on the sit point (`sit_point`: the seating's for a pre-7.2
  `ProtocolVersion`, else 8); `GCGTCTavernInfoNotify` on tavern
  entry and broadcast when the character sits, stands after a tavern settle (`stand_point`) or
  leaves for another duel (`dismiss`), and with its duel flags (`is_owner_in_duel` from the
  owner's entry into the duel dungeon until they leave it, `is_last_duel_win` from the last
  tavern settle, kept by a new invite, cleared by `dismiss`).
- `src/tavern/scene.rs`: The tavern scene builder (official `GCGTavernSceneBuilder`): `TavernIds`,
  the seating pick (weighed by row id), the regulars' pick, `seat` (stand points to standing guests,
  then every point in list order), `refresh`, `seat_new_guests`, `npc_notify`
  (`GCGTavernNpcInfoNotify`, the invited character as `character_npc`), `const_start_params`
  (official `startConstLevel`), and
  `on_enter_tavern` (a lone entry reseats once 12 s passed, unless after a duel, during an invite
  or a duel; the player gets the notify), called by the seam. No game-time gate
  (`079#gcg-tavern-refresh-interval`), no `character_npc`.
- `src/tavern/week.rs`: Weekly guests (official `GCGWeekChallenge`, open state 3308): the weekly
  roll, the day each guest unlocks and at which level, the append on a level up, the refresh on a
  new week (dropping the finished guests' level challenges, then `GCGLevelChallengeDeleteNotify`
  with their levels, `delete_notify`), `GCGWeekChallengeInfoNotify` with each
  guest's finish, the week duel's start gate and params (official `startWeekLevel`) and its
  settle (official `onSettle`: this week's guest finishes once every challenge of its level is
  done, a past week's settle grants once and drops the level's challenges), and the console's
  pinned week (`pin`, `pin_guests`, `PinError`, no official twin). Each change seats
  the new unlocked guests (`tavern::scene::seat_new_guests`); the notifying ones also broadcast the
  tavern NPCs.
- `src/testing.rs`: Test-only `Harness`: one restored player over a hand-built card game pack,
  `CreateDuel`, `LeaveDungeon`, `BackToDuel`, `GiveUpDuel`, `ForwardPickCall`, `RefreshTavernCats`
  and the two tavern broadcasts captured, the tavern unlock item 107020, a tavern of three
  regulars on two seatings with their invite points, two arena schedules with 7.2's value row, and
  one PvE challenge playing game 1 with a challenge and a skill affix and the round limit
  challenge; `advance_to` moves the wall clock and fires the timers due.
- `src/watchers.rs`: The card game's leaf watchers: refreshes recounting owned cards, golden
  faces, proficient characters, valid decks, world challenge stars, hard character and boss
  levels (unlocked and won), the reports from items, decks, proficiency and the settle, and the
  settle's `GcgLevelSettle` quest trigger, a settled festival match or invite duel
  (`GCG_PLAY_FESTIVAL_MODE`), a settled Automatic Artistry duel as a round of its run
  (`GCG_AUTO_BATTLE_CARD_FINISH_ROUND_NUM_REACH`, and `_ROUND_WIN_NUM_REACH` when won), a
  finished week guest (`GCG_FINISH_WEEK_CHALLENGE`)
  and each settle's challenge progress from its stats (`GCG_CHALLENGE_PROGRESS`), and a PvE win's
  kept best against its challenge's score watchers (`GCG_PVE_MODE_SCROE_REACH`). Coin watchers
  are not raised, as official.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every 7.2 face row is one
  face type of its card (gold 1, platinum 2), the 20 deck slots' unlock rules, and the duel
  dungeon: `CONST_VALUE_GCG_DUNGEON_ID` lists the `DUNGEON_GCG`, replay and watch dungeons, and
  both arena tables load with rows, the value row with its fail and win limits (3, 5), and every
  PvE challenge offers three levels that are game rows and two affix lists, every level and
  offered affix scores above 0, every affix is a skill or names a challenge row, and
  `CONST_VALUE_GCG_TAVERN_POINT_ID` pairs the 7.2 client's tavern sit point 8 with a stand point;
  every quest level row is its quest's win step level, 7052604 resolving to 30111 while 7066511 and
  7066519 answer 12132.
