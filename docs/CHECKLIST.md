# Open Shen checklist

Everything still open, in the order to work on it. Each line names the feature IDs (and through
them the in-game tests) in `docs/CATALOGUE.md`, which holds the details and the state.

1. **Blockers and bugs**: every open `FAIL` and the tests or features each one holds up. Fix
   these first; most block more than their own test.
2. **Unbuilt work** in roadmap order: M8 first, then what earlier milestones left (M1 up), then
   the message catalogue and after the roadmap. Features already blocked or waiting are in
   section 4; an unbuilt feature's tests ride with its line here.
3. **Test batches**: the unticked in-game tests that can run today, grouped by the setup they
   share (a second client, a fresh account, a pack edit, a time shift, one place in the world),
   then by sub-area. A line lists the features whose tests the batch runs; a batch runs only the
   unticked tests of each feature that match its setup.
4. **Blocked and waiting**: blocked is what we cannot obtain (a path 7.2 lacks, server data no
   packet carries or a limited event that never reruns, a human decision); waiting is what is
   obtainable and queued (a build, client recovery, server data).

Upkeep: a change that opens or closes an item updates this file in the same change. Tick a line
here only when every ID on it is done in the catalogue (built, or every listed test ticked), then
delete it; add a line when a test fails or a feature is found missing. Order inside a section is
the suggested order of work, so put a new blocker where its fan-out puts it.

## 1. Blockers and bugs

- [ ] **L19-13** (rerun failed as L20-3) The 7.2 realm map builds the merchant icon only on entering
  the realm, never at the open; the check now relogs inside the window. Tests: HOM-60.
- [ ] **L15-3** (fixed for rerun) A card game skill that draws (Xilonen's Burst, High-Speed Leap)
  froze the 7.2 table at the state before the skill: its draws went out as their own `DRAW` packs
  carrying the skill's `use_skill_end`. Official 3.4 draws an effect's cards into the pack of the
  action running it; the engine now does too (GCG-95). The Technique button showed only after a
  relog because a live new card carried no `skill_id_list`; new and updated cards now list their
  skills as the snapshot does (076 and 037, 11-26 entries). Tests: GCG-80, GCG-95, GCG-29.
- [ ] **L10-5** Npc 30249 is sent once cond 2016020 meets, but the 7.2 client never draws it, so
  talk 7368201 cannot start. Tests: FEA-348. Reworded to the server side: the packets match
  official 3.4, and npc 30249 is not drawn on 7.2 (1250 and 1251 are invisible readable NPCs that never draw). The 7.2
  client's NPC appear branch only forwards to its hotfix patch layer, and the int motion at 25
  (PRO-304) is not read on any appear, so its fill changes nothing here.
  The 7.2 client draws group NPCs from its own born data, gated by `GroupSuiteNotify` and
  `GroupUnloadNotify` and its daily-disable and ban lists; it reads no `SceneNpcInfo` field.
  The 11-27 client probe found 30249's suite applied, its born position enabled, it on neither
  list, and the client's born spawn run for it; the server appear never reaches the client's NPC
  module. Not caused by sending group NPCs: 30064 is sent the same way (official 3.4 creates suite
  NPCs as server entities) and is drawn, and 30249 stays undrawn after a relog's MEET appear too,
  so no server change. Next: probe whether the born spawn returns an entity and actor for 30249.
- [ ] **L16-4** (fixed for rerun) A ridden Waverider was sent `SceneEntityDisappearNotify` MISS
  to its own rider about 200 m from the boarding point: the 7.2 client moves only the boat, and
  the rider's sight centre stayed on the seated avatar's last own position. Each applied vehicle
  move now carries its riders' current avatars (official `processVehicleExtraMove`). Tests:
  WLD-400, WLD-291, WLD-295, QST-171 (81075, then 81078's dash, which was not judged).
- [ ] **H26-2 / L18-2** (fixed for rerun, partly blocked) Hide and seek players keep their own
  team and abilities, and neither client opens the skill pick page or draws its countdowns
  (reported by the human 2026-11-26; L18-2 from the in-game lead). Cause: the single avatar scene
  team was not built (now as official 3.4, 051 "Hide and seek roles and single avatar"), and the
  7.2 page reads only the v4 info under play type 16 with the v4 stage types, while the play sent
  the 3.4 info; it now sends the v4 info and serves the page's avatar pick and ready (051, "Hide
  and seek v4 info and the pick page"), the skill pick on the v4 table (assumption q207), and
  gives back at the end the co-op team an avatar pick replaced (051, "Hide and seek skill pick,
  end team and client info"). Still blocked: the skills' ability groups (079's gallery indexes).
  Tests: WLD-347, WLD-386.
- [ ] **H26-3** Hide and seek shows no explicit hider and hunter assignment
  (reported by the human 2026-11-26). Cause: the hunter was always the lowest uid; official 3.4
  picks the player with the most plays as a hider (lowest uid on a tie) and counts each player's
  identity on its first entry, which ours now does. The client is told the roles as official:
  `hunter_uid` and `hider_uid_list` in each stage info and the group's role banners at the hide;
  the 7.2 pick page that lists them before the hide reads them from the v4 info the play now
  sends (L18-2). Rerun L19-3: the roles swap and the pick page names them, but the 7.2 client
  shows no banner for `NormalUidOpNotify` 16 and 17 at the hide. Tests: WLD-347.
- [ ] **H29-1** (fixed for rerun) In a duel against weekly guest Chasca her drawn shell showed
  as a blank card face in her hand (reported by the human 2026-11-29). Cause: the engine redacted
  the opponent's hidden cards in `NewCard` and `CardUpdate` but not in `CardHenshin`, so the
  shell's change to its element went out with its id and `is_show` to the opponent. A henshin of a
  hidden hand or deck card now renders as a card back. Tests: GCG-57.
- [ ] **B-13** The Anemoculus watcher event was never seen; the test now says to approach from out
  of sight, never by `tp` (the client reports it on sighting). Rerun QST-147.
- [ ] **R04-2** Every avatar's `weapon_ability_info` goes out empty on scene entry. Fixed for
  rerun: field weapons hold their gadget config abilities and both enter infos carry the weapon
  entity's ability state, and so does an avatar's appear in its `SceneWeaponInfo` (WLD-395);
  monster and equip part weapons hold theirs and the monster appear carries them (WLD-396). No `PlayerEnterSceneInfoNotify` on a same-scene teleport is
  official 3.4 (`Scene::playerEnter` sends it only on a scene change, a relogin or
  `ENTER_GOTO_RECREATE`), so PRO-27's check teleports to another scene and WLD-5 checks the
  same-scene case. MAIN62's home entry still showed empty weapon blocks and `is_inited` unset;
  both are official 3.4 (`toClient` lists a weapon's abilities only with an override, and the
  client inits the new avatars and weapons after `EnterSceneDoneReq`), so PRO-27's check now
  expects them. Tests: WLD-5, WLD-395, WLD-396.
- [ ] **CAT-2** Leave Domain in a 999 s quit countdown domain sends nothing. Reworded: the 7.2
  client sends no quit for console-entered char master 10001 (client side; the server follows
  official 3.4), so the 999 s check now runs on `DUNGEON_STAMINA_FIGHT` 4069 and the char
  master check waits on client recovery. Tests: DUN-85.

- [ ] **L12-6** (MAIN27, minor: ACC-288 itself passed; fixed for rerun) After the refine page's Auto Add prompt is confirmed, `SetEquipLockStateBatchRsp`
  answered retcode 0 and the refine slots stayed empty until Auto Add was pressed again. The 7.2
  refine page refills them only on the reply to 26018 it waits for, 8244; Open Shen answered on
  26917, whose handler only shows a toast. The reply now goes out on 8244 with `retcode` 9 and
  `is_locked` 6, read from the client's parser (009, 11-27 entry). Tests: ACC-288.
- [ ] **L12-2** The 7.2 client logged repeated `EnetPingTimeout` delayed reconnects while every
  `PingReq` was answered. Not a server bug: the 3 s and 6 s ones come from the client's window
  focus handler, which sends a `PingReq` (answered within milliseconds) and keeps the session;
  every immediate one is the client's handler for `ClientReconnectNotify`, sent by a console
  `relog` the moment before. `PingRsp` echoes `seq` and `client_time` as official 3.4. Rerun the
  idle check to close it. Tests: PRO-19.
- [ ] **L13-3** Dungeon 3001 (scene 30001, the only foggy maze) dropped the team from its born
  point (-4.706, 0.016, 4.189) into the abyss until all four were down. Not a server bug: the
  born point is the scene Lua's `born_pos`, which official `enterDungeon` takes without an entry
  option, and the maze floor is the scene's own level (no gadget within 40 m of the born point).
  The 7.2 client draws only fog there, shows the open-world "Down" prompt and no Leave Domain
  icon, and its scene row marks 30001 (comment "test") as not used, so 7.2 lacks the level. The
  drops end as official: a slip revive costs a tenth of max HP, the die prompt allows 10 revives
  and the 240 s limit fails the run. Both 3001 checks are blocked (050, 11-26 entry). Tests:
  DUN-89, DUN-91.
- [ ] **GCG-95** (official shape untried) The redraw's drawn cards go out in a `DRAW` pack of
  their own, seen working in-game; official 3.4 sends them inside the `REDRAW` pack. An in-game
  run can try the official shape (076, Output). Tests: GCG-95.

- [ ] **L19-2** (fixed for rerun) Three co-op guest leave/rejoin cycles still make slow inputs.
  On the L21-2 rerun the host world's `slow_inputs` rose from 0 to 1 (`TowerAllDataReq`, which
  waited behind an untimed wake: ticks and timer wakes now warn with their own time) and the
  guest's own world logged a 107 ms return login; its quest round now updates only the steps a
  quest state or quest var change can move (030, 11-27 entry). The slow warning is throttled to
  powers of two, so the counter is the evidence. On MAIN72 the remaining stall (106 ms, the first
  leave after a long stay) is the server's own memory coming back from swap on this host, not a
  code path: every leave phase is slower by the same factor and the timing lines now log major
  page faults (030, 11-27 entry). Waits on a human decision about keeping the test server out of
  swap. Tests: ACC-42.
- [ ] **L19-3** Hide and seek's role banners never show: each player gets `NormalUidOpNotify`
  (8577) with `param_index` 16 or 17 at the hide, but both clients draw only a small "Adventure
  Rank 40" line. The 7.2 handler reads the index as sent and maps 16 and 17 to the hunter and
  rebel lines of `UidOpNotifyExcelConfigData`, shown as a Banner notice for `duration` seconds,
  so no server change. Tests: WLD-347.
  - Next: a live probe at the hide on both clients: trace the handler and every Banner call, read
    the tips page, find the drawn line's owner (051, "Hide and seek gallery", "Next for L19-3").
- [ ] **MAIN71** (fixed for rerun, needs setup) No heavy rain at group 133212022: the host stood
  in weather area 3151 (cloudy), which hide and seek galleries open at their load and close only
  on a hunter or hider win, so the console-ended plays left it open; cleanup group 133212610's
  one enter fire was spent within its 24 h refresh. Both match official 3.4. A same-scene goto
  now leaves and enters regions again, as official (046, 11-27 entry). Rerun with 3151 closed
  and the spot in rain area 3017. Tests: WLD-173, WLD-136.
- [ ] **CAT-3** (MAIN73) Only four crabs came out of crab zone 260 (cap 5, a pass every 6 s) and none
  after, also none on the return with the zone count below its cap. Read statically, every ring
  point lies inside the zone and the draw always yields a crab (snow excluded), so a fifth should
  follow; cause not found. The admit and draw now log the zone count (049, 11-28 entry); the
  first pass after each teleport showed no crab, so one admit may count without a visible crab.
  The none on the return, after the check's relog, matches V9-1's cause (no area until a report),
  fixed for rerun by WLD-407.
  Next: rerun WLD-288's +1d crab check and grep server.log for "env animal zone 260" from the
  teleport on. Tests: WLD-288, WLD-407.
- [ ] **V9-1** (MAIN78, fixed for rerun) No env animal zone line after `time reset`, a relog and
  the return to crab zone 260. Not a timer stall: the reset's wake moved every wall timer back with
  the clock, and the pass and the group unload pass kept firing on the moved phase. The relog's
  scene entry dropped the player's level 1 area, and the 7.2 client sent no `EnterWorldAreaReq`
  after it, as after most relogs to a held player, so every pass found no zone and spawned
  nothing silently. A login's scene entry now restores the area from the spot's polygon, else the
  held one of the same scene, until the client reports (WLD-407; official 3.4 clears it and waits
  for the report). Tests: WLD-288, WLD-407.
- [ ] **L23-4** (fixed for rerun) After `irodori flowerfinish 1` finished 7268702, 7268703 was
  refused and main 72687 ended. The check was wrong: 7268702 finishes its parent in official 3.4
  and the 7.2 data, and 7268703 accepts only on the never-existing quest 99902, so official never
  starts it either. The check now expects the main to finish. Tests: QST-58.
- [ ] **L23-5** (fixed for rerun) `quest accept 7302525 --force` left the Vanarana dream stone
  locked: group 133301306's `EVENT_QUEST_START` trigger on 7302525 never ran. The check was wrong:
  official 3.4 raises quest start and finish on a group only through a `NOTIFY_GROUP_LUA` exec,
  and 7302525 has none on that group (official and the 7.2 data alike), while 7302506 does. The
  check now accepts 7302506. The MAIN121 rerun unlocked the stone through 7302506 but found no use
  prompt: the stone has no interaction in official 3.4 or 7.2 and answers only the lyre (220066)
  playing music riddle 1, which the account lacked. The check now gives the lyre and the song
  (quest 7300309, push tip 12001). Tests: WLD-179.
- [ ] **L24-1** (fixed for rerun in part, needs a pack build) Main 76085's step 7608502 stuck at
  [1,0] after talk 7608502: its finish talks 7608502 and 7608511 are exclusive by quest global
  vars 7605202 to 7605204 (any at 0 under `LOGIC_A_AND_ETCOR`, all at 1), which plan 080's B7 rule
  missed as it read begin conds only under AND and one var at a time. The rule now runs as shape
  kind D12 and 13 steps, 7608502 among them, take `LOGIC_OR` in the resource pack's
  `fix/quest-finish-comb-var-branches` (080, 11-28 entry). Still open: the drink plot
  (`FINISH_PLOT` 7608504) comes during talk 7608502, before 7608504 to 7608506 are accepted, and
  official 3.4 drops such progress as the server does, so their accept waits on server-only data
  (079); 7608503's finish list still reads AND. Tests: QST-94.
- [ ] **L25-1** (fixed for rerun) Main 6008 never started after 600713 finished: the gate refused
  its exec `SET_OPEN_STATE_V2` (600802, open state 6001 to 1), which had no handler. It and
  `BATCH_SET_OPEN_STATE` are now recovered (059, 11-28 entry), so 6008 is startable. On 600713,
  `UNLOCK_MIRROR_AVATAR_TEAM` and `DEL_SCENE_TEMP_RES` are built on assumed readings (QST-76,
  QST-77, 079).
  Tests: QST-280, QST-217.
- [ ] **L25-2** (MAIN89, fixed for rerun in part, needs a pack build) Stygian Onslaught 5269:
  its cond group 526901 had no row, so 5269001 to 5269005 never met and intro quest 71670's talks
  took the not-met branch; the resource pack's 7.2.0 overlay now infers it and the other 163
  missing 7.x groups (079, 11-28 line). A teleport out of the domain sent `DungeonSettleNotify`
  but no 26544: the settle event ran after the scene had despawned, so the seam now keeps the
  fight at the despawn (083, 11-28 entry). The five-item dropdown is the client hiding Dire until
  a Fearless clear (read from the table); the check now expects five. Still open: the domain's
  exit button sends nothing. Client side: the 7.2 exit path hands a Stygian Onslaught domain to
  the mode, which returns at once without the fight context 21710 this server never sends. With
  one, the owner in `BATTLE` gets a dialog sending 158 (and 6042 solo), anyone else a
  `DungeonDieOptionReq` quit while activity 5701 is missing or flagged, else a text dialog; what
  158 and 6042 mean and which replies answer them wait on a live trace (083 open question 14).
  Tests: FUT-12.
- [ ] **L25-3** (fixed for rerun on 7.2.0-wave54) Main 24007 finished, then 2400702 was accepted
  again 2 ms later and the main was open again after a relog. Official 3.4 does the same with
  these rows: ending a repeatable parent removes its steps, each removal runs its post quests, and
  2400702's seed row (`STATE_EQUAL [2400701, 3]` alone) still holds on the parent's child record.
  Official keeps a commission shut through its rows instead: each of its 1,757 rows of a
  commission step also needs that commission's `DAILY_TASK_START`, false once the task is
  finished, and the seed's 329 rows over 44 post-3.4 commission mains lacked it. The resource
  pack's commission rule gives it to them from 7.2.0-wave54 on (058 and 080, 11-28 entries).
  Rerun on that pack, starting with `dailytask set 43150 @<uid>` instead of the forced accept,
  which leaves the main at 2400701 as official does. Tests: QST-284.
- [ ] **L25-5** (not a code path, waits on the swap decision) On MAIN93 three co-op guest
  rejoins took the host world's `slow_inputs` from 21 to 68. Each slow input was a host packet
  queued behind the guest's `enter of` call (107 and 138 ms, about 7000 major faults each) or a
  162 ms leave (5096 faults); the warm rejoin took 37 ms with 494 faults and added none, and the
  queued invocations then ran at 0 faults (030, 11-28 entry). Same cause as L19-2's MAIN72 stall.
  Tests: ACC-42.
- [ ] **L25-4** (fixed for rerun) After a co-op team wipe the revive fielded the first avatars of
  each player's selected team instead of its co-op share (guest Zhongli + Kaeya came back as
  Zhongli + Bennett). Every co-op entry rebuilt the field from the team; official 3.4's
  `initEnterSceneAvatar` reads the player's avatars in the world's scene team first, which keeps
  the share over a revive, a teleport and a domain round trip. The entry now keeps the share held
  in the scene, or the one held in the last world scene left (041, 11-28 entry). Tests: MP-24.
- [ ] **L26-2** (fixed for rerun) A Bloom core's burst under recompute logged "its caster does not
  resolve" instead of reaching the level element check: our `KillSelf` despawned the client-made
  core earlier in the same union. Official 3.4's `killSelfHandler` skips a client gadget, which
  stays until its creator's `EvtDestroyGadgetNotify`; world-gadget's `kill_self` now does too
  (044, 11-28 entry). Tests: CMB-165, WLD-266.
- [ ] **L27-3** (fixed for rerun) A global mail reached an online player only as the badge: the
  7.2 client lists a mail only once `MailChangeNotify` or a full list carries it, and keeps its
  cached list on reopening. The refetch a global mail triggers now sends the mails it adds in
  `MailChangeNotify`, then the badge (065, 11-29 entry). Tests: FEA-74.
- [ ] **L28-3** (fixed for rerun) The Stygian Onslaught page lists (8055 and 5027) never reached
  the client at login: activity 5269's login hook sent them, a fresh login drops every login
  hook's sends, and a relog sent them before `PlayerDataNotify`, where the 7.2 client drops them.
  The login burst now sends both at rank 2300 after the schedule and the activity login hook sends
  nothing; the trial dungeon index notify moved to the burst the same way (083 and 062, 11-29
  entries). Tests: FUT-12, PRO-308.
- [ ] **L28-4** (reworded for rerun) Entering another scene with a Geoculus Resonance Stone hint
  shown sent no `WidgetReportReq` (5815). The 7.2 client sends `is_clear_hint` only when the
  hinted point's own gadget map mark is added, as the Geoculus loads near the player, never on a
  scene change; the server's hint resend at every scene entry is official 3.4 and suppresses
  nothing. No server change; the check now walks up to the hinted Geoculus (072, 11-29 L28-4
  entry). Tests: FEA-196.
- [ ] **L28-5** (fixed for rerun) The card game arena page said "This event has finished": its
  schedule request is 28600, not 26854 (the replay list request), so the server never decoded it
  and no 27786 reply filled the page. v72 now maps `GCGGetArenaScheduleInfoReq` to 28600 (009,
  074, 11-29 L28-5 entries). Tests: GCG-102.
- [ ] **L29-6** (fixed for rerun) No butterfly came back within 3 minutes of `weather clear` in zone
  165. Official 3.4 does the same: each rain pass's empty draw counts against the zone's cap and a
  weather escape gives no slot back, so the zone refills only at its 600 s refresh. The check now
  waits up to 10 minutes after the clear (049, 11-29 L29-6 entry). Tests: WLD-286.
- [ ] **H29-2** (reworded for rerun) No turn countdown in card game duels (reported by the human
  2026-11-29). Every duel played was against an NPC, whose games use rule 2: official 3.4 gives
  rule 2 no operation times and starts no timer at 0, and the 7.2 client's rule 2 row carries none
  of the countdown keys either, so no countdown is official there. Rule 1 (player duels) times
  each turn by its row; no duel against another player has run since that was built. No server
  change (074, 11-29 H29-2 entry). Tests: GCG-54.
- [ ] **L29-3** (fixed for rerun) The Imaginarium Theater enter page read "This event has
  finished": it counts down to the season detail's end (28867's 11, field 15), which the server
  never sent. 28867 now carries the detail with the season at 1 and its end at 15 (082 and 009,
  11-29 L29-3 entries). Tests: FUT-11.
- [ ] **L30-1** (fixed for rerun) On the Imaginarium Theater enter page, Performance Prep,
  Supporting Cast, Reward Preview and the close did nothing after Performance Prep: it sent 29957,
  which the server could not decode, and every button and the close wait on the Theater's request
  lock until its answer. 29957 is answered by 25789 and Supporting Cast's 21938 by 3785 (082 and
  009, 11-29 L30-1 entries). Tests: FUT-11.
- [ ] **L31-2** (fixed for rerun) After the Imaginarium Theater cast pick the event page read
  "Currently battling in Act 0" with no opponents: it shows the run's field 7 as the act and
  builds the opponents from the level at 2, neither of which 312 carried. 312 now carries the
  round at 7 and the current act's level at 2 (082 and 009, 11-29 L31-2 entries). Continue Combat
  and End Challenge did send 25643 and 8423; both are now handled as agent picks (082 open
  question 35): End Challenge sends 20120 with the run-end summary, drops the run and moves the
  player into the lounge, Continue Combat moves the player into the lounge or restarts the run's
  act. Tests: FUT-11.
- [ ] **L30-4** (rerun, no server change) After `time shift +1d` the card game arena sent no 545
  and a relog still named schedule 90. The region zone is `Etc/GMT+5`, so schedule 90 closes at
  2026-12-01 09:00Z and the shifted clock (2026-11-30 20:29Z) had not reached it; a shift past
  that in the same log sent 545 naming 91 at once. Rerun with the region clock past 09:00Z on the
  1st (074, 11-29 L30-4 entry). Tests: GCG-102.
- [ ] **L29-7** (fixed for rerun) The card game arena page kept "This event has finished": it
  counts down to the detail's `schedule_end_time` (7.2 12), sent as 0. The server fills it from
  the schedule row and v72 maps it at 12 (074 and 009, 11-29 L29-7 entries). Tests: GCG-102.
- [ ] **L32-3** (fixed for rerun) In co-op a monster kill moved the `BATTLE_FOR_MONSTER_DIE`
  achievements (82056, 82057) only for the killer, or for the world owner on a console kill, never
  for every player in the world (11-30 L32-3). Official 3.4 credits only the killer, the players on
  the monster's alert set and those it killed, and the run never showed the second player on that
  set; the check now has both players fight the monster first. Tests: QST-166.
- [ ] **L32-1** (fixed for rerun) On a new account that never picked a Stygian Onslaught
  artifact domain, the 7.2 client never sent 7624 by itself: every login sent 8055 and 5027 before
  the 5269 detail arrived in `GetActivityInfoRsp`, and its 5027 handler auto-picks only once it
  holds the detail. 5027 now also follows each `GetActivityInfoRsp` carrying activity 5269 (083,
  11-29 entry). Tests: FUT-12.
- [ ] **L33-1** (fixed for rerun) A random card game match never reached the duel table: on
  accepting, both 7.2 clients answered `PlayerMatchAgreedResultNotify` (both naming one player as
  target) with `JoinPlayerSceneReq`, which moved both out of the duel scene (11-30 L33-1). Official
  3.4 sends a card game team no agreed result, only the `PLAYER_CONFIRM` stop; the server now does
  the same, and a join naming the sender itself fails without moving it. The "Network error" on
  the VS screen after both went back was the start packs pushed after the asker's own snapshot; a
  back before the start now leaves the seat loading (071, 037 and 033, 11-29 entries). Tests:
  GCG-45, GCG-26.
- [ ] **L33-2** In a rule 2 NPC duel the opponent's first action of a round waits 6.2 to 9.1 s
  whenever it is an attack, against official 3 to 5 s, and a few later actions take 4.2 to 8 s
  against 2 to 4 s (11-30 L33-2). Tests: GCG-67.
  Fixed for rerun on `fix/multi-gcg-ai-think-time`: the long spans held an elemental tuning
  (its own move) or the player's own choice; each think now starts when its wait opens, so no
  wait runs 0.2 s past its range.
- [ ] **L34-1** Leaving a domain from the all-dead prompt settles it as cancelled: with the
  strengthen advice the 7.2 prompt's "Leave Domain?" sends `PlayerQuitDungeonReq` with
  `is_quit_immediately`, which the server settles as result 3, not failed (11-30 L34-1). Official
  3.4 settles that quit as a cancel too, so the check is reworded for rerun. Tests: DUN-35.
- [ ] **L34-2** (fixed for rerun) A failed Abyss chamber's retry offers the blessings again with
  the old pick still selected and no Confirm for it, while the server has removed that buff; the
  same blessing cannot be picked again (11-30 L34-2). A retry now enters a fresh dungeon scene
  (`ENTER_DUNGEON`, a new transaction), as a fresh entry was seen to fix it (050 and 070, 11-30
  01:52 entries). Tests: DUN-59, DUN-62.
- [ ] **L34-3** (fixed for rerun) The Imaginarium Theater act team page showed no Principal
  Cast: it lists the run's field 12, which 312 did not carry. 312 now lists each own cast member
  there by its own guid; a trial guest stays off the page until 082 open question 37 is answered
  (082, 11-30 L34-3 entries). Tests: FUT-11.
- [ ] **A-2** (fixed for rerun) Spiral Abyss floor 5 chamber 1 showed no monsters and `killall`
  found none: the start device's action refreshes group 233401003 to suite 2, then starts its
  monster tide, and the refresh asked from Lua ran only after the action, removing the tide's first
  six monsters. A Lua refresh now switches at once, as official `setSuite` (046). Tests: WLD-133,
  DUN-62.
- [ ] **D-9 / D-10 / D-11** (reworded for rerun) Abyss war and quest check steps failed or never
  moved: the runs were in the Serenitea Pot, where official single-mode steps do not move and
  501105's and 501124's `LEAVE_SCENE` 20238 fail cond holds at accept; `quest finish 1918215`
  needs the step live. The server matches official 3.4; the checks now set up scene 20238, the
  big world and the live step. Tests: QST-286, QST-59.
- [ ] **D-12** (reworded for rerun) FEA-267's runtime check named two notifies with no 7.2 command
  id; it now reads the training info in `SceneGalleryInfoNotify`. Tests: FEA-267.
- [ ] **AREA-PUSH** (fixed for rerun) Every account on client 4 was boxed into Aster's
  limit region 32001 (red minimap, pushback, HP drain): the client kept scene play 2's battle
  from a run the server lost to a restart. Its out-of-region report with no battle running now
  gets an interrupt and a lost result (051 "Scene play battles", 12-03 entry). Tests: WLD-352.
- [ ] **GFX-HEAT** (fixed for rerun) Every client in scene 3 showed the Snezhnaya frigid bar at all
  times: some of the pack's frigid zone outlines reach into Mondstadt, Liyue, Fontaine and
  Natlan. A zone now holds nothing inside a level 1 area whose team groups give no zone ability
  (045 "Team ability zones", 12-03 entry). Tests: WLD-417.
- [ ] **D-18** (fixed for rerun) A same-scene quest teleport (200908) left the player stuck in
  transfer (170) until relog: the 7.2 client never answered the `PlayerEnterSceneNotify`. A quest
  transmit and a console `tp` now replace an entry the client never answered, as official
  `jumpToScene` never checks `isInTransfer`. Tests: QST-82, ACC-222.
- [ ] **R-6** (fixed for rerun) A console `tp` in the same scene went unanswered for 76 s while a
  panel held the 7.2 client's `PlayerEnterSceneNotify`, and `NpcTalkReq` answered -1 meanwhile.
  As official, an unanswered entry now keeps the player in its old scene for the talk, giving and
  current-avatar checks (041, 12-04 entry). Tests: WLD-428.
- [ ] **D-19** (fixed for rerun) Balloon gallery 1001's record board started nothing: the board's
  `SceneGadgetInfo` lacked the script's `draft_id`, which official sends. Whether the console
  start's missing HUD also clears is part of the rerun. Tests: FEA-218, WLD-325, WLD-326, WLD-329.
- [ ] **FEA-267 progress** (built for rerun) The 7.2 fungus training progress list stayed empty
  in 8101 (D2 00:44 read): the running run is now listed in `fungus_fighter_info` and the info
  resent on every runtime change. Tests: FEA-267.
- [ ] **B8 fishing aid** (built) `fishing cast <bait_id>` chooses a pool fish server-side for a
  client that cannot aim (official GM `FISHING CAST`), so the catch checks can run. Tests: ACC-323,
  then FEA-177, WLD-290.
- [ ] **A-17** (fixed for rerun) The final `FungusFighterTrainingGallerySettleNotify` went out
  before `DungeonSettleNotify`; official settles the dungeon first, and now so do we. Tests: FEA-267.
- [ ] **D-21** (built) `dailytask claim` takes the day's commission score reward as Katheryne's
  talk does, so PRO-239's `DailyTaskScoreRewardNotify` can be seen. Tests: QST-275, then PRO-239.
- [ ] **C-9** (fixed for rerun) After Seats Sacred and Secular the table kept drawing Furina's
  summon as Salon Members: the 7.2 client draws a henshin card by its `GCG_TOKEN_HENSHIN_CARD_ID`
  token (18) and ignores the id in `GCGMsgCardHenshin`. Every henshin now sets that token to the
  new id (076, 12-04 entry). Tests: GCG-80.
- [ ] **C-12** (fixed for rerun) Lepine-Pauline's Select offer never closed on the 7.2 table: the
  client finishes an offer on `GCGMsgDiscoverEnd` (`GCGMessage` case 230), which nothing sent. The
  pick's pack now opens with it, naming the picker and the picked card (076, 12-04 entries).
  Tests: GCG-71.
- [ ] **R-6** (rerun with the setup reworded) Katheryne offered no daily reward talk: Windtrace's
  step 7066001 held her, and its talk was refused while a same-scene `ENTER_GOTO` the client never
  answered left the player entering. The daily data matches what the 7.2 client reads (060,
  12-04 entry); the check now finishes any quest talk holding her first. Tests: QST-118.
- [ ] **C-21** (fixed for rerun) After the C-12 fix Lepine-Pauline's picked card stayed in the
  middle of the 7.2 table and the turn hung: the pick was placed as a new guid. The picked offer
  card itself now goes to the effect's place, the unpicked ones dropped (076, 12-04 entry).
  Tests: GCG-71.
- [ ] **C-17** (fixed for rerun) `gcg dice` left the old dice on the 7.2 table: the GM change now
  names every slot as official `setDice` does, the emptied ones invalid. Tests: ACC-313.
- [ ] **C-20** (built) `gcg hand <card_id>` puts an action card into the target's duel hand at once
  (official GM `HAND`), so a single-card check needs no drawing. Tests: ACC-313, then GCG-71,
  GCG-80.

## 2. Unbuilt work

- [ ] **FUT 16.1** Roadmap milestones (M0-M8, Final): FUT-9, FUT-15, FUT-16, FUT-17, FUT-18, FUT-19, FUT-20, FUT-21, FUT-22, FUT-23, FUT-24, FUT-25

- [ ] **QST 9.25** Watcher kinds reported by other features (M8): QST-181 (every owner on main reports as official, the mp play settles of WLD-352, the fleur fair dungeon mission count with FEA-281's section watchers and the miracle ring kinds of FEA-372 and the roguelike team size, spring and shikigami kinds of FEA-283 included; the kinds left wait on 073's custom dungeons, a play that adds activity score (the GM add of ACC-300 already moves `ACTIVITY_SCORE_EXCEED_VALUE`) and the 062 plays, or the parts of them main lacks, of the other 19 battle pass kinds)

## 3. Test batches

Setup batches first, then the rest by sub-area.

- [ ] **Batch 1** Co-op / second client (269 tests): ACC-11, ACC-20, ACC-250, ACC-44, ACC-69, ACC-186, WLD-78, WLD-110, WLD-173, WLD-187, WLD-213, WLD-238, WLD-242, WLD-263, WLD-264, WLD-265, WLD-266, WLD-276, WLD-308, CMB-77, CMB-104, DUN-84, QST-84, QST-129, QST-130, QST-168, QST-171, FEA-47, FEA-135, FEA-161, FEA-165, FEA-219, HOM-23, HOM-43, HOM-55, HOM-61, HOM-64, HOM-66, HOM-69, HOM-82, GCG-42, PLT-93, PLT-131, PLT-187, PLT-191, PLT-229, PRO-49, PRO-111, PRO-262, ACC-271, CMB-163, DUN-111, WLD-261, ACC-42, GCG-41, QST-16, WLD-406, MP-63, MP-17, MP-22, MP-24, MP-71, MP-37, MP-38, MP-39, MP-42, PLT-153, WLD-70, GCG-102, HOM-42, CMB-166, HOM-77, WLD-49, WLD-72, WLD-258, GCG-106, QST-166, QST-222, FEA-174, FEA-176, GCG-104, QST-190, FEA-173, FEA-279, FEA-334, WLD-352, MP-7, FEA-358, FEA-340, CMB-6, WLD-302, WLD-303, FEA-285, WLD-326, WLD-413, PRO-81, FEA-380, PRO-261, FEA-382, FEA-383, DUN-116, FEA-216, FEA-328, FEA-388, FEA-389, FEA-390, FEA-393, FEA-394, DUN-45, FEA-391, WLD-418, HOM-109, WLD-291, WLD-102, FEA-171, FEA-275, GCG-46, PLT-103, WLD-347, ACC-305, ACC-306, WLD-420, ACC-310, MP-73, MP-74, MP-12, MP-10, GCG-44, WLD-47, MP-75, CMB-177, WLD-404 (its two checks need three clients)
- [ ] **Batch 2** Fresh account (29 tests): ACC-89, ACC-169, WLD-95, CMB-87, DUN-109, DUN-110, QST-2, FEA-10, FEA-116, FEA-141, FEA-152, PLT-246, PLT-133, PLT-141, PLT-224, FEA-174, QST-281, QST-294, CMB-172, WLD-291, FEA-176, FEA-398, FEA-403
- [ ] **Batch 3** Needs a pack edit (94 tests): WLD-87, WLD-117, WLD-118, WLD-190, QST-66, FEA-13, FEA-25, FEA-30, FEA-62, FEA-175, HOM-28, PLT-162, PLT-288, ACC-124, QST-216, WLD-351, QST-272, QST-90, QST-222, FEA-243, FEA-364, PRO-128, QST-287, QST-288, DUN-21, ACC-101, QST-240, QST-269, FEA-176, QST-181, QST-237, WLD-113, WLD-221, WLD-222, WLD-254, WLD-305, DUN-94, QST-39, QST-253, QST-254, QST-236, QST-246, FEA-137, FEA-138, FEA-220, HOM-108, GCG-104, FEA-234, QST-160, QST-167, FEA-381, FEA-318, WLD-62, WLD-324, QST-231, FEA-51, ACC-121, FEA-398, DUN-119, FEA-400, GCG-22
- [ ] **Batch 4** Needs time shift / reset (49 tests): ACC-86, ACC-205, WLD-173, WLD-177, WLD-178, WLD-238, WLD-289, DUN-59, QST-113, QST-126, QST-162, FEA-46, FEA-57, FEA-128, FEA-129, FEA-152, FEA-309, FEA-311, FEA-166, FEA-170, FEA-191, FEA-237, FEA-258, FEA-260, FEA-269, HOM-47, HOM-60, GCG-42, ACC-62, GCG-102, FEA-364, PLT-138, PLT-35, FUT-11, FUT-12, ACC-101, FEA-173, QST-114, FEA-266
- [ ] **Batch 5** Activity calendar entries (open-shen-cli activity calendar set, one per check) (199 tests): DUN-8, FEA-8, FEA-248, FEA-259, WLD-242, FEA-10, FEA-41, FEA-354, FEA-236, FEA-264, FEA-265, FEA-269, FEA-356, PRO-302, FEA-272, FEA-344, FEA-263, PRO-185, DUN-113, PRO-131, QST-277, FEA-345, FEA-363, WLD-341, FEA-365, PRO-308, FUT-12, FEA-336, FEA-337, PLT-175, GCG-103, ACC-101, GCG-106, FEA-287, FEA-288, FEA-289, FEA-253, FEA-286, FEA-340, FEA-173, FEA-358, FEA-279, FEA-280, FEA-342, FEA-284, FEA-334, FEA-255, WLD-343, WLD-388, WLD-389, FEA-346, FEA-283, PRO-159, PRO-320, FEA-369, GCG-65, FEA-267, FEA-343, FEA-285, ACC-173, QST-235, QST-236, QST-270, QST-263, QST-181, QST-271, FEA-367, FEA-368, WLD-325, WLD-326, WLD-329, PRO-173, FEA-228, FEA-234, FEA-380, FEA-382, FEA-384, FEA-216, FEA-328, FEA-388, FEA-393, FEA-394, WLD-110, FEA-391, FEA-392, FEA-395, FEA-396, FEA-397, WLD-349, WLD-331, FEA-172, FEA-224, FEA-235, FEA-246, FEA-249, FEA-256, FEA-266, FEA-401, WLD-425, PRO-182, FEA-403
- [ ] **Batch 6** Serenitea Pot (own realm) (32 tests): WLD-333, WLD-174, WLD-77, HOM-8, HOM-28, HOM-46, HOM-47, HOM-55, HOM-56, HOM-58, HOM-98, HOM-61, HOM-64, HOM-66, HOM-83, HOM-84, PRO-135, PRO-138, PRO-139, HOM-77, HOM-57, HOM-21, HOM-80 (one of its checks needs a realm saved by a build before its virtual pieces were mapped), WLD-427
- [ ] **Batch 7** Card game outside duels (tavern, deck builder, shop) (15 tests): GCG-5, GCG-6, GCG-7, GCG-10, GCG-13, GCG-40, GCG-41 (two of its checks need a pre-7.2 client), GCG-82, PRO-140, PRO-141, FEA-38, PRO-297
- [ ] **Batch 8** Fishing (pool 1002, tp 1850 196 -1271 3) (11 tests): WLD-259, WLD-289, PLT-187, PRO-151, QST-244, WLD-290, QST-46, FEA-177, QST-191
- [ ] **Batch 9** Reputation, bounties, requests (Mondstadt, openstate 800 1) (20 tests): FEA-148, FEA-155, FEA-156, FEA-157, FEA-308, FEA-310, FEA-161, FEA-311, FEA-312, FEA-164, FEA-165, PRO-95, PRO-96, PRO-240, PRO-241, PRO-97, FEA-160, FEA-162
- [ ] **Batch 10** Open-world exploration (statues, blossoms, Archive, handbook) (23 tests): ACC-149, QST-158, QST-167, QST-175, FEA-123, FEA-124, FEA-125, FEA-141, FEA-142, FEA-143, FEA-144, FEA-148, FEA-151, FEA-152, FEA-153, PRO-95, PRO-98
- [ ] **Batch 11** Achievements and watchers (open world) (50 tests): WLD-171, QST-148, QST-149, QST-150, QST-151, QST-152, QST-162, QST-164, QST-171, QST-175, QST-176, QST-178, QST-179, QST-186, QST-245, QST-246, QST-250, QST-251, QST-235, QST-253, QST-256, QST-255, FEA-252, FEA-282, PRO-82, PRO-129, QST-270, QST-166, FEA-195, QST-292
- [ ] **Batch 12** Galleries, event dungeons, mist trial (12 tests): WLD-170, WLD-173, WLD-184, WLD-327, WLD-330, WLD-339, WLD-381, WLD-382, QST-148, FEA-222, FEA-252, PRO-115
- [ ] **Batch 13** Gadgets and widgets (31 tests): WLD-154, WLD-169, WLD-172, WLD-179, WLD-182, WLD-187, WLD-188, QST-148, FEA-194, FEA-385, FEA-196, FEA-198, FEA-199, FEA-222, FEA-269, PRO-80, PRO-103, QST-244, FEA-197, WLD-410, FEA-372, ACC-321
- [ ] **Batch 14** Shop, gacha, battle pass (16 tests): FEA-10, FEA-36, FEA-38, FEA-40, FEA-355, PRO-140, QST-255, FEA-375, FEA-376, FEA-378, FEA-379, QST-145, FEA-399, FEA-377
- [ ] **Batch 15** Open-world group scripts (scene 3 at the named tp) (34 tests): WLD-162, WLD-169, WLD-170, WLD-172, WLD-173, WLD-176, WLD-178, WLD-179, WLD-182, WLD-184, WLD-188, WLD-167, WLD-321, FEA-287, FEA-176, WLD-203, WLD-364, WLD-340
- [ ] **Batch 16** Other (54 tests): FUT-11, FUT-12, QST-59, QST-148, QST-160, FEA-146, FEA-196, FEA-199, FEA-200, FEA-333, FEA-229, FEA-335, FEA-238, FEA-242, FEA-252, PRO-83, PRO-132, PRO-140, ACC-290, QST-129, PRO-60, CMB-132
- [ ] **Batch 17** Card game duels (214 tests): FEA-212, GCG-17, GCG-18, GCG-19, GCG-20, GCG-21, GCG-89, GCG-32, GCG-92, GCG-59, PRO-142, PRO-150, QST-37, GCG-2, GCG-16, GCG-29, GCG-30, GCG-35, GCG-42, GCG-50, GCG-105, GCG-53, GCG-55, GCG-56, GCG-58, GCG-60, GCG-62, GCG-63, GCG-87, GCG-64, GCG-68, GCG-70, GCG-71, GCG-72, GCG-73, GCG-74, GCG-75, GCG-76, GCG-77, GCG-78, GCG-79, GCG-80, GCG-83, GCG-84, PRO-140, PRO-143, PRO-292, GCG-97, GCG-100, GCG-101, GCG-49, GCG-67, GCG-81, GCG-113
- [ ] **Batch 18** Server config and restarts (94 tests): ACC-10, ACC-16, ACC-28, ACC-86, ACC-95, WLD-52, WLD-358, WLD-75, WLD-190, WLD-193, WLD-210, WLD-214, WLD-228, WLD-229, WLD-276, CMB-5, CMB-27, CMB-126, CMB-28, CMB-132, CMB-133, CMB-30, CMB-65, CMB-88, DUN-19, DUN-28, DUN-87, DUN-51, QST-246, FEA-35, FEA-81, GCG-53, PLT-9, PLT-23, PLT-41, PLT-42, PLT-43, PLT-48, PLT-52, PLT-54, PLT-58, PLT-250, PLT-95, PLT-262, PLT-132, PLT-143, PLT-200, PLT-296, PLT-226, PRO-88, PRO-275, PLT-76, PLT-114, PLT-124, CMB-109, CMB-131, CMB-32, DUN-79, PLT-68, PLT-142, PLT-59, WLD-76, CMB-169, HOM-14, HOM-15, PLT-312, PLT-108, CMB-175
- [ ] **Batch 19** Packet checks (read the gate trace) (125 tests): ACC-263, ACC-283, WLD-50, WLD-412, DUN-89, QST-81, QST-147, FEA-91, FEA-297, FEA-105, FEA-136, FEA-339, PLT-53, PLT-55, PLT-84, PLT-88, PLT-96, PLT-190, PLT-191, PLT-215, PLT-308, PRO-33, PRO-40, PRO-193, PRO-196, PRO-43, PRO-199, PRO-200, PRO-47, PRO-48, PRO-56, PRO-57, PRO-59, PRO-211, PRO-83, PRO-85, PRO-87, PRO-88, PRO-229, PRO-231, PRO-232, PRO-233, PRO-235, PRO-100, PRO-101, PRO-190, PRO-207, PRO-239, PRO-246, PRO-247, PRO-248, PRO-250, PRO-252, PRO-253, PRO-254, PRO-255, PRO-108, PRO-112, PRO-259, PRO-118, PRO-186, PRO-273, PRO-274, PRO-276, PRO-279, PRO-285, QST-238, FEA-25, HOM-77, PRO-105, DUN-65, WLD-65, PRO-163, PRO-165, QST-233, PRO-166, QST-122, PRO-167, PRO-309, PRO-314, PRO-26, PRO-34, CMB-52, CMB-71, PRO-321, QST-291, FEA-371, PRO-322, PRO-323, FEA-243, CMB-164, QST-295, ACC-288, WLD-105, PRO-127, CMB-38
- [ ] **ACC 1.1** Logging in and the login burst (5 tests): ACC-248, ACC-11, ACC-12, ACC-18
- [ ] **ACC 1.2** The born screen (2 tests): ACC-23, ACC-24
- [ ] **ACC 1.3** Leaving, saving and offline grants (4 tests): ACC-34, ACC-37, ACC-39, ACC-40
- [ ] **ACC 1.5** Game server startup and configuration (1 test): ACC-52
- [ ] **ACC 1.6** Profile: nickname, signature, birthday, name cards and pictures (1 test): ACC-57
- [ ] **ACC 1.8** Player props, stamina and open states (4 tests): ACC-66, ACC-67, ACC-69
- [ ] **ACC 1.9** Adventure rank and world level (1 test): ACC-75
- [ ] **ACC 1.13** Bag limits and overflow (19 tests): ACC-95, ACC-97, ACC-98, ACC-99, ACC-101
- [ ] **ACC 1.14** Bag notifies and payments (2 tests): ACC-103, ACC-104
- [ ] **ACC 1.16** Item use and cooldowns (14 tests): ACC-107, ACC-114, ACC-299, ACC-303, ACC-304, ACC-305, ACC-308, ACC-309, ACC-310
- [ ] **ACC 1.18** Artifacts (1 test): ACC-121
- [ ] **ACC 1.19** Destroying, converting and expiring items (1 test): ACC-264
- [ ] **ACC 1.21** Character level, ascension and levels 95 to 100 (1 test): ACC-307
- [ ] **ACC 1.22** Talents and constellations (2 tests): ACC-137, ACC-138
- [ ] **ACC 1.24** Character stats and the character screen (3 tests): ACC-146
- [ ] **ACC 1.26** Outfits, gliders, weapon skins and trace effects (3 tests): ACC-156, ACC-158, ACC-285
- [ ] **ACC 1.27** Friendship (1 test): ACC-160
- [ ] **ACC 1.28** Expeditions (3 tests): ACC-162, ACC-166, ACC-168
- [ ] **ACC 1.29** Trial and mirror characters (4 tests): ACC-169, ACC-171, ACC-172
- [ ] **ACC 1.30** Renames and recommendations (4 tests): ACC-174, ACC-176, ACC-177
- [ ] **ACC 1.31** Party setup (2 tests): ACC-178, ACC-179
- [ ] **ACC 1.33** Quest team locks and scene teams (2 tests): ACC-187
- [ ] **ACC 1.34** Elemental resonance and team counters (6 tests): ACC-190, ACC-191, ACC-298
- [ ] **ACC 1.35** Waypoints, areas, world scenes and forces (2 tests): ACC-193, ACC-195
- [ ] **ACC 1.36** Map pins and map areas (4 tests): ACC-290, ACC-293, ACC-295
- [ ] **ACC 1.38** Domain records and the weekly boss discount (4 tests): ACC-204, ACC-205
- [ ] **ACC 1.40** Item, prop and character commands (1 test): ACC-220
- [ ] **ACC 1.41** World and combat commands (8 tests): ACC-222, ACC-230, ACC-301, ACC-302, ACC-314, ACC-315, ACC-316, ACC-322
- [ ] **ACC 1.42** Quest commands (3 tests): ACC-234, ACC-274
- [ ] **ACC 1.43** Session, server and clock commands (1 test): ACC-239
- [ ] **ACC 1.44** Feature commands (11 tests): ACC-244, ACC-276, ACC-311, ACC-312, ACC-313, ACC-317, ACC-318, ACC-319, ACC-320, ACC-323
- [ ] **WLD 2.1** Scene entry and login placement (5 tests): WLD-3, WLD-4, WLD-5, WLD-12
- [ ] **WLD 2.2** Teleports, waypoints and revive points (6 tests): WLD-13, WLD-353, WLD-354, WLD-15, WLD-16, WLD-21
- [ ] **WLD 2.3** World and scene membership (3 tests): WLD-23, WLD-28, WLD-414
- [ ] **WLD 2.4** Scene team and field avatars (3 tests): WLD-32, WLD-33
- [ ] **WLD 2.5** Entity ids and the scene entity (3 tests): WLD-39, WLD-401, WLD-356
- [ ] **WLD 2.6** Movement, position and the speed check (5 tests): WLD-47, WLD-51, WLD-54, WLD-415
- [ ] **WLD 2.7** Sight: appear and disappear (5 tests): WLD-55, WLD-59, WLD-62
- [ ] **WLD 2.8** Sight: rooms, eye points and group vision types (2 tests): WLD-66, WLD-67
- [ ] **WLD 2.9** Entity authority and combat invocation forwarding (1 test): WLD-72
- [ ] **WLD 2.10** Areas, scene unlocks and forces (10 tests): WLD-74, WLD-78, WLD-409, WLD-417
- [ ] **WLD 2.11** Weather and climate (9 tests): WLD-81, WLD-398, WLD-86, WLD-423
- [ ] **WLD 2.12** Game time (2 tests): WLD-92, WLD-94
- [ ] **WLD 2.13** Scene tags, level tags and terrain reloads (3 tests): WLD-96, WLD-97, WLD-98
- [ ] **WLD 2.14** Cutscenes and avatar routes (3 tests): WLD-100, WLD-101, WLD-103
- [ ] **WLD 3.1** Group loading and unloading (16 tests): WLD-107, WLD-109, WLD-111, WLD-112, WLD-114, WLD-116, WLD-119, WLD-120, WLD-121, WLD-122, WLD-108, WLD-106
- [ ] **WLD 3.2** Suites and flow groups (8 tests): WLD-124, WLD-125, WLD-126, WLD-128, WLD-129
- [ ] **WLD 3.3** Triggers, events, variables and timers (3 tests): WLD-130, WLD-134, WLD-135
- [ ] **WLD 3.4** Regions (7 tests): WLD-136, WLD-137, WLD-140, WLD-138
- [ ] **WLD 3.5** Group members, tides and pool tides (6 tests): WLD-141, WLD-142, WLD-143, WLD-145
- [ ] **WLD 3.6** Group persistence and dead groups (4 tests): WLD-146, WLD-147, WLD-148, WLD-149
- [ ] **WLD 3.7** Pattern groups (1 test): WLD-150
- [ ] **WLD 3.8** Client-driven group events (3 tests): WLD-151, WLD-152, WLD-153
- [ ] **WLD 3.9** ScriptLib core (1 test): WLD-158
- [ ] **WLD 3.10** ScriptLib: groups, variables and suites (1 test): WLD-164
- [ ] **WLD 3.13** ScriptLib: scene, weather, time and cutscenes (1 test): WLD-175
- [ ] **WLD 3.14** ScriptLib: players, chains and challenges (1 test): WLD-186
- [ ] **WLD 3.15** ScriptLib: gadgets and gadget controllers (10 tests): WLD-190, WLD-191, WLD-192, WLD-197, WLD-198, WLD-199, WLD-200, WLD-201, WLD-195
- [ ] **WLD 3.16** ScriptLib: monsters and tides (5 tests): WLD-207, WLD-208
- [ ] **WLD 4.1** Gadget spawn, state and interaction (8 tests): WLD-209, WLD-211, WLD-212, WLD-216, WLD-370, WLD-219
- [ ] **WLD 4.2** Chests and search points (7 tests): WLD-225, WLD-226, WLD-227, WLD-229, WLD-230
- [ ] **WLD 4.3** Ley line blossoms, boss chests and general rewards (10 tests): WLD-234, WLD-235, WLD-236, WLD-240, WLD-241, WLD-233
- [ ] **WLD 4.4** Gathering, trees and ore (7 tests): WLD-244, WLD-416, WLD-247, WLD-249, WLD-250
- [ ] **WLD 4.5** Ground drops and energy particles (9 tests): WLD-253, WLD-254, WLD-255, WLD-256, WLD-257, WLD-252
- [ ] **WLD 4.6** Client gadgets, ability gadgets and weapons (7 tests): WLD-261, WLD-264, WLD-265, WLD-266, WLD-371
- [ ] **WLD 4.7** Platforms, routes and seelies (11 tests): WLD-271, WLD-272, WLD-273, WLD-274, WLD-277, WLD-278, WLD-275
- [ ] **WLD 4.8** Worktops (3 tests): WLD-280, WLD-282
- [ ] **WLD 4.9** Gadget persistence (1 test): WLD-283
- [ ] **WLD 4.10** Env animals (15 tests): WLD-284, WLD-285, WLD-286
- [ ] **WLD 4.12** Vehicles (5 tests): WLD-291, WLD-294, WLD-295, WLD-424, WLD-400
- [ ] **WLD 5.1** Monster spawn, names and levels (5 tests): WLD-298, WLD-372, WLD-373, WLD-301, WLD-304
- [ ] **WLD 5.2** Alert and engaged players (1 test): WLD-307
- [ ] **WLD 5.3** Monster death and drops (15 tests): WLD-311, WLD-312, WLD-313, WLD-314, WLD-317, WLD-318, WLD-319, WLD-411, WLD-315
- [ ] **WLD 5.5** NPCs (1 test): WLD-322
- [ ] **WLD 6.1** Galleries (timed minigames) (3 tests): WLD-328, WLD-334, WLD-418
- [ ] **WLD 6.3** Multistage plays (11 tests): WLD-345, WLD-387, WLD-419
- [ ] **WLD 6.4** Seal battles (1 test): WLD-392
- [ ] **WLD 6.5** Scene play battles (18 tests): WLD-352, WLD-413, WLD-420
- [ ] **CMB 7.1** Fight properties and the attributes page (3 tests): CMB-1, CMB-3, CMB-7
- [ ] **CMB 7.2** HP changes, healing, guards and godmode (5 tests): CMB-13, CMB-14, CMB-174
- [ ] **CMB 7.4** Server damage recompute (2 tests): CMB-26, CMB-30
- [ ] **CMB 7.5** Kills, deaths and life state (4 tests): CMB-36, CMB-40, CMB-176
- [ ] **CMB 7.6** Team death, revive and drowning (8 tests): CMB-41, CMB-42, CMB-170, CMB-172, CMB-134
- [ ] **CMB 7.7** Fall damage (2 tests): CMB-46, CMB-47
- [ ] **CMB 7.8** Elemental energy and special gauges (1 test): CMB-53
- [ ] **CMB 7.9** Stamina (3 tests): CMB-57, CMB-59, CMB-60
- [ ] **CMB 7.10** Server buffs and satiation (4 tests): CMB-141, CMB-142, CMB-143
- [ ] **CMB 7.11** HP debts (Bond of Life) (3 tests): CMB-69, CMB-70, CMB-72
- [ ] **CMB 7.12** Elemental auras and reactions (3 tests): CMB-74
- [ ] **CMB 7.15** Skill cooldowns and share cooldowns (8 tests): CMB-82, CMB-83, CMB-84, CMB-153
- [ ] **CMB 7.16** Fight statistics (3 tests): CMB-85, CMB-86
- [ ] **CMB 7.17** Ability runtime: instances, grants and embryos (10 tests): CMB-88, CMB-90, CMB-91, CMB-95, CMB-166, CMB-169, CMB-97, CMB-98
- [ ] **CMB 7.18** Ability actions and values (6 tests): CMB-104, CMB-105, CMB-168, CMB-111, CMB-173
- [ ] **CMB 7.19** Climate meters, weather and Snezhnaya frigid (5 tests): CMB-114, CMB-115, CMB-116
- [ ] **CMB 7.20** Ability ScriptLib bindings (4 tests): CMB-117, CMB-118, CMB-119
- [ ] **DUN 8.1** Group challenges: start, banners, timers and view (5 tests): DUN-1, DUN-2, DUN-3, DUN-5
- [ ] **DUN 8.2** Group challenge conditions (13 tests): DUN-6, DUN-7, DUN-9, DUN-10, DUN-11, DUN-12, DUN-77, DUN-78
- [ ] **DUN 8.3** Father and child challenges (5 tests): DUN-13, DUN-14, DUN-15, DUN-111
- [ ] **DUN 8.4** Challenge records (1 test): DUN-16
- [ ] **DUN 8.5** Domain entrances and the entry panel (7 tests): DUN-17, DUN-18, DUN-19, DUN-20, DUN-109, DUN-110
- [ ] **DUN 8.8** Dungeon instances, levels and pass rules (9 tests): DUN-30, DUN-31, DUN-32, DUN-89, DUN-92, DUN-114
- [ ] **DUN 8.9** Death, revive and way points in dungeons (5 tests): DUN-34, DUN-36, DUN-37, DUN-38, DUN-118
- [ ] **DUN 8.10** Settle and the result screen (1 test): DUN-41
- [ ] **DUN 8.11** Reward tree (statue) claims (2 tests): DUN-42, DUN-44
- [ ] **DUN 8.12** Co-op domains: candidate teams (4 tests): DUN-46, DUN-49, DUN-50
- [ ] **DUN 8.13** Persistent dungeons (1 test): DUN-51
- [ ] **DUN 8.14** Spiral Abyss: schedule, menu and records (13 tests): DUN-52, DUN-53, DUN-54, DUN-102, DUN-55, DUN-56, DUN-115
- [ ] **DUN 8.15** Spiral Abyss: teams, entry and blessings (8 tests): DUN-57, DUN-58, DUN-59, DUN-60
- [ ] **DUN 8.16** Spiral Abyss: chamber runtime (8 tests): DUN-62, DUN-63, DUN-64, DUN-66, DUN-117
- [ ] **DUN 8.17** Spiral Abyss: settle, stars and rewards (3 tests): DUN-68, DUN-69, DUN-70
- [ ] **QST 9.1** The quest lifecycle: accept, start, finish, fail, cancel, rollback (14 tests): QST-3, QST-4, QST-8, QST-9, QST-10, QST-13, QST-18, QST-16
- [ ] **QST 9.2** The quest log, variables and quest notifies (11 tests): QST-20, QST-22, QST-25, QST-296, QST-27, QST-28, QST-29
- [ ] **QST 9.3** Accept conditions (2 tests): QST-32, QST-261
- [ ] **QST 9.4** Quest objectives (contents) (12 tests): QST-42, QST-44, QST-47, QST-50, QST-212, QST-54, QST-55, QST-248, QST-216
- [ ] **QST 9.5** Quest effects (execs) (25 tests): QST-61, QST-62, QST-217, QST-219, QST-64, QST-68, QST-69, QST-70, QST-73, QST-74, QST-75, QST-222, QST-77, QST-71
- [ ] **QST 9.6** Quest entities, quest teleports and world routes (6 tests): QST-79, QST-81, QST-82, QST-84
- [ ] **QST 9.7** The startability gate and quest accept data (134 tests): QST-85, QST-87, QST-88, QST-224, QST-225, QST-286, QST-91, QST-92, QST-93, QST-94, QST-276, QST-278, QST-280, QST-284, QST-285, QST-299
- [ ] **QST 9.8** NPC talks (5 tests): QST-97, QST-99, QST-100, QST-257, QST-294
- [ ] **QST 9.9** Bargains (3 tests): QST-103, QST-104, QST-105
- [ ] **QST 9.10** Item giving (5 tests): QST-106, QST-107, QST-108
- [ ] **QST 9.11** Sumeru deduction pages (2 tests): QST-110, QST-111
- [ ] **QST 9.12** Quest renames (1 test): QST-112
- [ ] **QST 9.13** Daily commissions (6 tests): QST-115, QST-116, QST-117, QST-118, QST-120, QST-275
- [ ] **QST 9.16** Story co-op (hangouts) (6 tests): QST-130, QST-135, QST-232, QST-134, QST-298
- [ ] **QST 9.14** Encounter points (3 tests): QST-123, QST-125, QST-231
- [ ] **QST 9.15** Random tasks (2 tests): QST-128
- [ ] **QST 9.17** Story quests and story keys (1 test): QST-136
- [ ] **QST 9.19** Client-reported watchers (1 test): QST-147
- [ ] **QST 9.22** Watcher triggers: items, logins, world level and quests (2 tests): QST-165, QST-239
- [ ] **QST 9.27** The Archive (codex) (6 tests): QST-190, QST-194, QST-268, QST-293
- [ ] **FEA 10.1** Wishes (4 tests): FEA-14, FEA-15, FEA-17, FEA-19
- [ ] **FEA 10.3** Battle pass (1 test): FEA-45
- [ ] **FEA 10.4** Top-up and recharge (1 test): FEA-295
- [ ] **FEA 10.5** Mail (5 tests): FEA-72, FEA-76, FEA-77
- [ ] **FEA 10.6** Friends, profiles and private chat (4 tests): FEA-82, FEA-91, FEA-96
- [ ] **FEA 10.7** Cooking, processing, forging and crafting (15 tests): FEA-100, FEA-101, FEA-102, FEA-103, FEA-296, FEA-298, FEA-104, FEA-111, FEA-300, FEA-302, FEA-117, FEA-303, FEA-119
- [ ] **FEA 10.8** Statues of the Seven (2 tests): FEA-122, FEA-127
- [ ] **FEA 10.9** Ley line blossoms (3 tests): FEA-129, FEA-134, FEA-132
- [ ] **FEA 10.11** Exploration progress and the Adventurer's Handbook (6 tests): FEA-149, FEA-151, FEA-304, FEA-370
- [ ] **FEA 10.12** City reputation, requests and bounties (Natlan and Inazuma bounties) (5 tests): FEA-167, FEA-162
- [ ] **FEA 10.13** Tribal reputation (Natlan) (6 tests): FEA-169, FEA-315, PRO-97
- [ ] **FEA 10.14** Aranara, group link bundles, region search and death zones (10 tests): FEA-176, FEA-173
- [ ] **FEA 10.16** Gadgets (widgets) (21 tests): FEA-191, FEA-196, FEA-204, FEA-205, FEA-321, FEA-372
- [ ] **FEA 10.17** Matching and drafts (12 tests): FEA-218, FEA-330, FEA-215, FEA-380, FEA-386
- [ ] **FEA 10.19** The activity calendar and the events menu (1 test): FEA-240
- [ ] **FEA 10.21** Activity domains: effigy, slab loop, char amusement and mist trial (8 tests): FEA-250, FEA-254, FEA-367, FEA-368
- [ ] **FEA 10.22** Open-world activities (31 tests): FEA-257, FEA-265, FEA-273, FEA-281, FEA-348, FEA-356, FEA-359, FEA-362, FEA-365, FEA-285
- [ ] **HOM 11.1** Unlocking the pot and choosing the first realm (1 test): HOM-110
- [ ] **HOM 11.3** Realm layouts, rooms and scenes (1 test): HOM-20
- [ ] **HOM 11.7** Companions, animals and the teapot spirit (1 test): HOM-109
- [ ] **HOM 11.8** Gardening (1 test): HOM-46
- [ ] **HOM 11.10** Picture frames and custom furniture (1 test): HOM-111
- [ ] **HOM 11.12** Visitors (1 test): HOM-90
- [ ] **HOM 11.15** Home galleries and group records (8 tests): HOM-81
- [ ] **HOM 11.16** Home achievements and handbook targets (1 test): HOM-97
- [ ] **GCG 12.4** Starting a duel (14 tests): GCG-102, GCG-103, GCG-106
- [ ] **GCG 12.8** The Cat's Tail tavern (1 test): GCG-40
- [ ] **GCG 12.10** Duel rules engine (3 tests): GCG-92, GCG-57
- [ ] **MP 13.1** Co-op availability and the co-op screen (9 tests): MP-1, MP-2, MP-6
- [ ] **MP 13.2** Applying, accepting and joining a world (10 tests): MP-10, MP-12, MP-14, MP-18, MP-59, MP-73, MP-74
- [ ] **MP 13.4** Leaving, kicking and the dissolve (1 test): MP-32
- [ ] **MP 13.6** Co-op matching (2 tests): MP-41
- [ ] **MP 13.7** Region services in multi (18 tests): MP-43, MP-45, MP-46, MP-47, MP-48, MP-49, MP-50, MP-51, MP-52, MP-53, MP-54, MP-55, MP-56, MP-57, MP-68, MP-69
- [ ] **PLT 14.1** The client patch (13 tests): PLT-1, PLT-238, PLT-3, PLT-4, PLT-5, PLT-6, PLT-8, PLT-9, PLT-10, PLT-11
- [ ] **PLT 14.2** Keys and crypto (2 tests): PLT-14, PLT-18
- [ ] **PLT 14.3** Accounts and the account login (12 tests): PLT-239, PLT-240, PLT-22, PLT-24, PLT-26, PLT-27, PLT-28, PLT-241, PLT-30, PLT-31, PLT-34, PLT-38
- [ ] **PLT 14.4** SDK web endpoints (10 tests): PLT-40, PLT-247, PLT-248, PLT-249, PLT-45, PLT-46, PLT-47
- [ ] **PLT 14.5** Region list and dispatch (4 tests): PLT-56, PLT-57, PLT-60, PLT-61
- [ ] **PLT 14.6** KCP (6 tests): PLT-62, PLT-64, PLT-65, PLT-66, PLT-251, PLT-254
- [ ] **PLT 14.7** Gate sessions: frames, keys, version and limits (9 tests): PLT-73, PLT-75, PLT-83, PLT-84, PLT-313
- [ ] **PLT 14.8** Gate login, routing and kicks (10 tests): PLT-87, PLT-255, PLT-256, PLT-257, PLT-258, PLT-90, PLT-95, PLT-97
- [ ] **PLT 14.9** Node: the region registry and login arbitration (5 tests): PLT-100, PLT-102, PLT-107, PLT-109
- [ ] **PLT 14.10** Dbgate: the region's database door (5 tests): PLT-111, PLT-116, PLT-117, PLT-118, PLT-119
- [ ] **PLT 14.11** Storage backends and the save blob (3 tests): PLT-125
- [ ] **PLT 14.12** The broker: in-process, hub and NATS (1 test): PLT-131
- [ ] **PLT 14.13** The gate to game tunnel (1 test): PLT-143
- [ ] **PLT 14.14** Game engine core: ECS, signals, timers and persistence (2 tests): PLT-151, PLT-263
- [ ] **PLT 14.15** The Lua VM (4 tests): PLT-157, PLT-161, PLT-160, PLT-164
- [ ] **PLT 14.16** The resource pack (4 tests): PLT-165, PLT-167, PLT-176
- [ ] **PLT 14.17** The protocol toolchain and client versions (4 tests): PLT-188, PLT-190, PLT-191
- [ ] **PLT 14.18** Shared types (1 test): PLT-196
- [ ] **PLT 14.19** Operator tools: admin API and CLI (15 tests): PLT-201, PLT-203, PLT-291, PLT-298, PLT-299, PLT-208, PLT-210, PLT-212, PLT-214, PLT-216
- [ ] **PLT 14.20** Server bootstrap: config, logging, metrics and shutdown (3 tests): PLT-217, PLT-218, PLT-220
- [ ] **PLT 14.21** The all-in-one binary and the plugin facade (4 tests): PLT-225, PLT-226, PLT-227
- [ ] **PLT 14.22** Containers, deployment and CI (14 tests): PLT-228, PLT-229, PLT-230, PLT-231, PLT-232, PLT-307, PLT-233, PLT-234, PLT-236, PLT-237, PLT-315
- [ ] **PRO 15.1** Codec crate and generator (3 tests): PRO-8, PRO-15
- [ ] **PRO 15.2** Session and login (1 test): PRO-18
- [ ] **PRO 15.3** Scene entry and transfer (1 test): PRO-26
- [ ] **PRO 15.4** Entities, AI and movement (2 tests): PRO-36
- [ ] **PRO 15.5** Game time, camera and reminders (2 tests): PRO-43, PRO-44
- [ ] **PRO 15.7** Party and avatars (1 test): PRO-56
- [ ] **PRO 15.12** Quests, talks, watchers and the codex (6 tests): PRO-87, PRO-89, PRO-92, PRO-164, PRO-324
- [ ] **PRO 15.13** Map, exploration, reputation and commissions (2 tests): PRO-168, PRO-167
- [ ] **PRO 15.14** Gadget wheel and portable waypoints (2 tests): PRO-104
- [ ] **PRO 15.15** Dungeons, tower and matching (5 tests): PRO-113
- [ ] **PRO 15.16** Crafting and fishing (2 tests): PRO-118, PRO-321
- [ ] **PRO 15.17** Shops, wishes, battle pass and top-up (1 test): PRO-122

## 4. Blocked and waiting

Bugs are in section 1. Blocked is data or a path we cannot obtain, with the reason: human
decisions, prerequisites, then server data (079 entry titles). Waiting is obtainable and
queued: builds, client recovery by method, then server data.

### Blocked

- [ ] human decision (007 open question 2's undecided parts: an `optional` selector, the oneof shapes, a non-bytes payload, a second payload's origin number, a command's undeliverable raw payload): PLT-185
- [ ] human decision (008 open question 4, re-asked: contested same-label claims): PLT-194
- [ ] human decision (010 open question: renumber `AuditKind` behind an `AUDIT_KIND_NONE = 0` or record an exception): PLT-136
- [ ] human decision (018 open question: where the maintainer-supplied map data set comes from and which overlay tables it seeds): PLT-180
- [ ] human decision (028 open question 4: restore a pending relogin's previous entry when its target game is purged; asked again): PLT-103
- [ ] human decision (051 "Hide and seek skill pick, end team and client info": assumptions q207, the v4 skill table, and q208, the 3.4 info to other clients, to confirm): WLD-347, WLD-386 (test)
- [ ] human decision (053 open question: bind `StopReminder` and `SetLimitOptimization` with nothing sent, no 7.2 command reaching either): WLD-160 (test), WLD-365 (test)
- [ ] human decision (061 open question 3, assumed: world watcher `condId` gates nothing server-side): QST-291 (test)
- [ ] human decision (066 open question 1: retire FEA-92): FEA-92
- [ ] human decision (068 Q3): FEA-106
- [ ] human decision (071 open question 2: load the Crucible's head group 305001001, which official 3.4 never registers; built on the assumed answer behind `[game.groups] mp_play_head_groups`, off by default): FEA-386 (test), FEA-387 (test)
- [ ] human decision (074 open question 2: count each week's card game reward items for 7.2's weekly cap): GCG-42 (test)
- [ ] human decision (074 open questions 5 and 6: which 7.2 request opens a journey draft, as the client has neither `JourneyStartPickGameReq` nor `JourneyInvitePickGameReq`; what becomes of a lone draft with no round time whose player never returns; the two-player rejoin built on q364): GCG-104 (test)
- [ ] human decision (082 open question 9, q362 assumed: the Theater run's state machine as official): FUT-11
- [ ] human decision (082 open question 37: which guid a trial guest's team page entry carries): FUT-11
- [ ] human decision (080 B15's seventh row, assumed: R9 adds its begin exec to 7417902's `Recorded` row): QST-299 (test)
- [ ] human decision (080 open question q253: a finish list of one dialog's branch talks reads `LOGIC_OR`, B8 built on that assumption), and server data (079 "Quest accept data"): QST-276 (test)
- [ ] shelved (human, 2026-11-17: "No guard"; revived when a new client build is added, `scan` shows different instruction lengths at the site, or a run crashes at the server key site): FUT-14
- [ ] prerequisite (the 7.2 client has no `RogueCellUpdateNotify`, 009 12-02): FEA-283 (test)
- [ ] prerequisite (no 7.2 code reads the roguelike detail or runs the shikigami page: the detail's and its stages' unnamed fields cannot be named from the client, and nothing sends `UpgradeRoguelikeShikigamiReq`, 062 12-03): FEA-283 (test)
- [ ] prerequisite (the 7.2 client has no `EchoShellTakeRewardReq`, `AsterMiscInfoNotify` or `BartenderStartLevelReq`, 009 12-02): FEA-285 (test)
- [ ] prerequisite (the 7.2 client sends no `TakeAsterSpecialRewardReq`, 009 12-01 third pass): FEA-285 (test)
- [ ] prerequisite (the 7.2 client builds neither `PSPlayerApplyEnterMpReq` nor `PlayerSetOnlyMPWithPSPlayerReq`, 009 12-03): PRO-81 (test)
- [ ] prerequisite (the gear plays: the 7.2 client has neither start request nor the gear finish, 009 12-02): FEA-286 (test)
- [ ] prerequisite (a 7.2 session that sends a raw `GenerateElemBall` body): CMB-54
- [ ] prerequisite (a foggy maze the 7.2 client draws; 3001 is the only one, L13-3): DUN-89 (test), DUN-91 (test)
- [ ] prerequisite (a handler: `RoguelikeTakeStageFirstPassRewardReq`, `RoguelikeGiveUpReq` and `RogueResumeDungeonReq` have no 7.2 command id and no base one): FEA-283 (test)
- [ ] prerequisite (a handler: `RefreshRoguelikeDungeonCardReq` has no 7.2 command id and no base one): FEA-283 (test)
- [ ] prerequisite (a handler: `RogueHealAvatarsReq` has no 7.2 command id and no base one): FEA-283 (test), QST-181 (test)
- [ ] prerequisite (no 7.2 group or console command removes a seal mid-battle outside Lua): WLD-391 (test)
- [ ] prerequisite (no live 7.2 scene places a projector: 70360275's only placement is test scene 1, where the 7.2 client draws a white cube with no prompt, 12-03 D-3): WLD-410 (test)
- [ ] prerequisite (no 7.2 reader tells `AddNoGachaAvatarCardNotify` 12 and 2 apart, and the 7.2 new character card shows no level, 009 12-01): PRO-60, ACC-129 (test)
- [ ] prerequisite (no seen 7.2 `ToTheMoonQueryPathReq` is option 2; every one is `NORMAL`): PRO-32 (test)
- [ ] prerequisite (no seen 7.2 path query uses option 3): PRO-32 (test)
- [ ] prerequisite (the 7.2 client lacks `ChannellerSlabSaveAssistInfoReq` and the loop dungeon requests): FEA-247, FEA-248
- [ ] prerequisite (the 7.2 client lacks `EffigyChallengeV2ChooseSkillReq`, `ExpeditionChallengeEnterRegionNotify` and a brick breaker start: it never sends 5980, 009 12-01 second pass): FEA-246 (test), PRO-160 (test), PRO-182 (test), FEA-374
- [ ] prerequisite (nothing on main sends `DigActivityMarkPointChangeNotify`): PRO-183
- [ ] prerequisite (no 7.2 client starts a coin collect play, the only starter of a transfer guard: its requests have no command id, 009 12-03): WLD-426 (test), MP-7 (test)
- [ ] prerequisite (the 7.2 client lacks `BartenderCompleteOrderReq` as a command, 1054 being the quest check request, 009 12-03; and `StartBuoyantCombatGalleryReq`, 009 12-01 batch A): FEA-285 (test)
- [ ] prerequisite (the 7.2 client lacks `EnterChessDungeonReq` and the chess play requests and notifies as commands, 009 12-01): FEA-345 (test), WLD-388 (test)
- [ ] prerequisite (the 7.2 client lacks `EnterIrodoriChessDungeonReq` and `IrodoriChessEquipCardReq` as commands, 009 12-01): WLD-389 (test), FEA-358 (test)
- [ ] prerequisite (the 7.2 client lacks `EnterRoguelikeDungeonNotify`, `RoguelikeCardGachaNotify`, `RoguelikeEffectDataNotify`, `StartRogueDiaryPlayReq` and every message holding `RogueDiaryAvatar`, 009 12-01): FEA-283 (test), PRO-178 (test)
- [ ] prerequisite (the 7.2 client lacks `EquipRoguelikeRuneReq`, `TriggerRoguelikeRuneReq` and `RogueDungeonPlayerCellChangeNotify` as commands, 009 11-27 third pass and 12-01): FEA-283 (test)
- [ ] prerequisite (the 7.2 client lacks `GachaActivityPercentNotify` and the take reward pair as commands, 009 11-27 census and 12-01): FEA-346 (test)
- [ ] prerequisite (the 7.2 client lacks `InBattleMechanicusBuildingPointsNotify`): WLD-348
- [ ] prerequisite (the 7.2 client lacks `IrodoriEditFlowerCombinationReq`, `IrodoriScanEntityReq` and `IrodoriFillPoetryReq`): QST-58 (test), FEA-358 (test), QST-286 (test)
- [ ] prerequisite (the 7.2 client sends no `ActivitySelectAvatarCardReq` for the roguelike activity 2008: the activity page builds no sub page for its type and no compiled page drives its invite dialog, 062 "Handlers" 12-03): FEA-339 (test)
- [ ] prerequisite (the 7.2 client sends no `RoguelikeSelectAvatarAndEnterDungeonReq`, `SetH5ActivityRedDotTimestampReq` or `WinterCampEditSnowmanCombinationReq`, 009 12-01): FEA-283 (test), PRO-178 (test), QST-260 (test), QST-286 (test), FEA-373 (test), FEA-343 (test)
- [ ] prerequisite (the 7.2 client lacks `IrodoriMasterGalleryCgEndNotify` and `IrodoriMasterGallerySettleNotify` as commands, 009 12-01): FEA-358 (test)
- [ ] prerequisite (the 7.2 client lacks `VintageDecorateBoothReq`): FEA-263 (test)
- [ ] prerequisite (the 7.2 client lacks `VintageMarketDeliverItemReq` as a command, 009 12-01): FEA-341 (test)
- [ ] prerequisite (the 7.2 client lacks seven one-request activity requests): FEA-285 (test)
- [ ] prerequisite (the 7.2 client names `InstableSprayEnterDungeonReq` but gives it, its reply and `InstableSprayLevelFinishNotify` no command id): FEA-401 (test)
- [ ] prerequisite (the 7.2 client lacks as commands `StartEffigyChallengeReq`, `SelectEffigyChallengeConditionReq`, `TakeEffigyFirstPassRewardReq`, `CrystalLinkEnterDungeonReq`, the Fleur Fair music and replay requests, `LanternRiteDoFireworksReformReq`, `ElectroherculesBattleSelectDifficultyReq`, `CoinCollectChooseSkillReq`, `SelectAsterMidDifficultyReq`, `AsterMidCampInfoNotify`, `BuoyantCombatSettleNotify`, `BartenderGetFormulaReq`, `BartenderCancelOrderReq` and `BartenderLevelProgressNotify`, and has no Aster little, mid or large info notify, 009 11-27 census and 12-01): FEA-245, FEA-255, FEA-279 (test), FEA-285 (test), FEA-367 (test)
- [ ] prerequisite (the 7.2 client lacks as commands the Channeller Slab loop dungeon and assist requests, `FungusRenameReq`, `GalleryBalloonShootNotify`, `GalleryBulletHitNotify`, `GalleryFlowerCatchNotify` and `GalleryFallCatchNotify`, `SelectEffigyChallengeConditionReq`, `TakeEffigyFirstPassRewardReq`, `SeaLampContributeItemReq`, `SeaLampTakeContributionRewardReq`, `LanternRiteDoFireworksReformReq`, the Fleur Fair requests, `CoinCollectChooseSkillReq` and `VintageMarketDeliverItemReq`, 009 11-27 census and 12-01): PRO-160 (test), PRO-161 (test), PRO-174 (test), PRO-175 (test), PRO-176 (test), PRO-177 (test), PRO-179 (test), PRO-180 (test), WLD-344 (test)
- [ ] prerequisite (the 7.2 client has no counterpart of the custom dungeon list, enter and save requests, 073 Progress 11-28 11:10): FEA-223
- [ ] prerequisite (no handler answers `AkaFesRhythmFinishPlayReq`, which official 3.4 handles nowhere, or `SumoSwitchTeamReq`): PRO-181
- [ ] prerequisite (the 7.2 client lacks the Fungus Fighters requests): FEA-267 (test), FEA-347 (test)
- [ ] prerequisite (the 7.2 client lacks the expedition requests): FEA-259
- [ ] prerequisite (the 7.2 client lacks the gallery score notifies; it has no class for `GalleryBalloonScoreNotify`, `GalleryFallScoreNotify` and `GalleryBrokenFloorFallNotify`, 009 12-03): WLD-335, WLD-336, WLD-337, WLD-338, PRO-184 (test), WLD-344 (test)
- [ ] prerequisite (the 7.2 client has no winter camp explore or battle reward request and no `WinterCampTriathlonRestartReq`: no client code reads the winter camp detail, 009 12-03): FEA-343
- [ ] prerequisite (official 3.4 has no logic for the three Sea Lamp requests): PRO-174
- [ ] prerequisite (the 7.2 client sends neither `GetActivityScheduleReq` nor `GetOpActivityInfoReq`, 062's live trace 11-29): FEA-228 (test)
- [ ] prerequisite (the 7.2 client never sent 6391 in any session): PRO-50 (test)
- [ ] prerequisite (the 7.2 client never sends `EvtBeingHitsCombineNotify` or `EvtFaceToDirNotify` standalone, only as `CombatInvocationsNotify` entries): PRO-202 (test)
- [ ] prerequisite (the end of the project: nothing is published before then, so the pack repository has no remote to release from): PLT-281
- [ ] prerequisite (PLT-281: a released 7.2.0 pack for the job to download and validate): PLT-178
- [ ] prerequisite (PRO-159: the 7.2 client starts an arena level with `CheckArenaChallengeLevelReq` and `EnterArenaChallengeLevelReq`, not `StartArenaChallengeLevelReq`, DUN-113): FEA-285 (test)
- [ ] prerequisite (the 7.2 client's arena page reads only a `NEW_ACTIVITY_ARENA_CHALLENGE_V5` activity, 047 12-04): DUN-8 (test), DUN-113 (test)
- [ ] prerequisite (the 7.2 client has no winter camp gift, wish or accept request, 009 12-02): FEA-343
- [ ] prerequisite (tower defense V4 activity 5313 is a limited one-off 6.4 event with no 7.2 schedule, and only it sets the towers' element level global value): CMB-128 (test)
- [ ] prerequisite (no 7.2 code drives the roguelike pages: the 7.2 client has no `RogueSwitchAvatarReq` or its reply (1365 is `UgcSetUpAvatarTeamReq`), no `SelectRoguelikeDungeonCardReq` or its reply, and nothing shows coins A and B, 009 12-04): FEA-283 (test), PRO-178 (test)
- [ ] prerequisite (no 7.2 code drives the vintage pages: the 7.2 client lacks the camp notifies, `VintageHuntingStartGalleryReq`, the Vintage Market store requests and the market's store fields, 009 12-04): FEA-263 (test), FEA-340 (test), FEA-341 (test), PRO-175 (test)
- [ ] prerequisite (no 7.2 code drives the fungus training pages: the 7.2 client lacks the training runtime's three requests and `FungusCultivateReq`, 009 12-04): FEA-267 (test), PRO-176 (test)
- [ ] prerequisite (the 7.2 client lacks the gacha activity's create robot, reset, next stage and element messages as commands, 009 12-04): FEA-346 (test)
- [ ] prerequisite (the 7.2 client lacks the summer time float signal notifies as commands, 009 12-04): FEA-268 (test)
- [ ] prerequisite (the 7.2 client lacks the effigy V2 entry request as a command: its class has no cmd id, 009 12-04; built on the base schema, q369 assumed): FEA-246
- [ ] prerequisite (the 7.2 client lacks `RemoveCustomDungeonReq`, `CheckUgcStateReq` and `PublishUgcReq` as commands, 009 12-04): FEA-223
- [ ] prerequisite (no 7.2 code reads `TrialAvatarActivityRewardDetailInfo`'s bools at 13, 4 and 10, so which is `passed_dungeon` cannot be told, 009 12-04): PRO-308 (test)
- [ ] prerequisite (no 7.2 code reads the skill results' seq and source fields apart: their 2 and 12 or 7 have no reader, their 7 or 5 only a script getter, 009 12-04): PRO-143
- [ ] prerequisite (the 7.2 client has no stop reminder notify: no 7.2 handler stops a reminder, 009 11-29 and 12-04): PRO-45
- [ ] prerequisite (no 7.2 code waits on `GCGPVEStartGameRsp`: its sender expects no reply and every retcode-only candidate only toasts, so the client cannot tell its command id, 009 12-04): GCG-103 (test)
- [ ] prerequisite (no 7.2 code reads `GetPlayerTokenRsp`'s unnamed bools 646, 11, 1352, 74 and 1: both reply handlers hand the reply to virtualized code, so the white list flag names stay guesses, 009 12-04): PLT-92, PRO-13
- [ ] server data (079 "Activity group loading execs": a limited event that never reruns): WLD-331, FEA-256
- [ ] server data (079 "Aster mission rewards": a limited event that never reruns): FEA-285 (test)
- [ ] server data (079 "Char amusement overall server fields": a limited event that never reruns): WLD-346, FEA-249
- [ ] server data (079 "Crystal link level opens and difficulties": a limited event that never reruns): FEA-255
- [ ] server data (079 "Custom dungeon tables and stages": no 7.2 packet carries them): FEA-223
- [ ] server data (079 "Exhibition keys, series and displays": a limited event that never reruns): FEA-345 (test)
- [ ] server data (079 "Fungus fighter opening execs": a limited event that never reruns): FEA-266
- [ ] server data (079 "Gallery transfer points and timeout": a limited event that never reruns): FEA-220, MP-7
- [ ] server data (079 "Instable spray stage opens": no 7.2 packet dates the official opens): FEA-401 (test)
- [ ] server data (079 "Gate per-command frequency limits": no packet carries them; empty by default): PLT-77
- [ ] server data (079 "Hide and seek end transfer positions": a limited event that never reruns): WLD-347
- [ ] server data (079 "Hide and seek reply command ids": no client read tells the eight candidates apart; a limited event that never reruns, 009 12-03): WLD-347
- [ ] server data (079 "Hide and seek skill gallery indexes", the six v4-only skill ids; a limited event that never reruns): WLD-386 (test), FEA-275, WLD-347
- [ ] server data (079 "Mechanicus rotation slots": a limited event that never reruns): WLD-387 (test)
- [ ] server data (079 "Mist trial exhibition server keys": a limited event that never reruns): FEA-253 (the rows of mist trials after 3.4)
- [ ] server data (079 "Mist trial level execs": a limited event that never reruns): FEA-250
- [ ] server data (079 "Ranked match level scores": a limited event that never reruns): QST-145 (test)
- [ ] server data (079 "Security channel decrypt tables": a server white-box key no packet carries): ACC-17
- [ ] server data (079 "Server group, block and scene Lua": the Electrohercules battle and Aster camp groups, a limited event that never reruns): FEA-285 (test)
- [ ] server data (079 "Spice stage opens"), with no 7.2 `SpiceActivityFinishMakeSpiceReq` to reach it (PRO-181): FEA-285 (test)
### Waiting
- [ ] build (a Wonderland play that reports its finishes): QST-145 (test)
- [ ] build (pack `7.2.0-wave99` carries the floor 9 to 12 chamber scripts, check pending): DUN-117 (test)

- [ ] client recovery (IDA: the 7.2 artifact set entry's lists and maps and the reliquary responses' two-uint32 pairs, read by untraced pages; 9326's set lists at 2 and 8; the weapon entry's availability rule, sent as `NONE`; which screen sends the 1901/989 weapon variants, 009 12-01): ACC-177 (test)
- [ ] client recovery (the 7.2 schema does not list `RoguelikeGadgetInfo`'s fields, so the operators' room info goes out at the base numbers): FEA-283 (test)
- [ ] client recovery (a runtime read of the 7.2 client: after finishing main 10005 and a relog, open the Archive's story list and the quest review, tracing RVAs 0x75B44C0 and 0x75BACC0 (codex quest page setup and update), 0xE587500 (review V2 setup), 0x77216F0 and 0x7722F80 (review setup and update); read which list holds 10005, 058 12-04): QST-21 (test)
- [ ] client recovery (a runtime read of the 7.2 client: whether a console-spawned `AirflowField` runs the avatar's airflow enter step, which sends `WatcherEventTypeNotify` type 5 while a type 5 watcher is armed, 12-03 B-11): QST-151 (test)
- [ ] client recovery (a runtime read of the 7.2 client in scene 9: at the Golden Apple spot after 4006809 sets scene tag 1015, list the loaded scenes and root objects named `DreamIsland*`; none for the `PP02` quadrant means 7.2 lacks its block. Tags 1036 to 1043 are client-computed from the `DI_` tags and need no server, 009 12-04): WLD-179 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 cmd ids of the other UGC dungeon editor requests and replies, whose shapes a static read cannot tell apart, 009 12-03): FEA-222 (test)
- [ ] client recovery (IDA: the field order of the 7.2 config types the 3.4 table lacks): CMB-101 (test)
- [ ] client recovery (IDA: the post-3.4 exec states have no base message: sceneries, holy soil, events items, weapon modes): QST-77 (test), QST-102 (test)
- [ ] client recovery (a runtime read of the 7.2 client: what Frostbite's shown token `ABC_ATK_DOWN` should hold while its stacks sit in `LIFE`; the card info proxy reads only 1003, 076 12-03): GCG-65 (test)

- [ ] client recovery (IDA: what makes the 7.2 client give a monster its named top bar; live trace 11-28: no server field or entity flag separates them; live trace 11-28 20:35: a client-side boss flag set before monster ready decides it, not the per-group override table): WLD-300
- [ ] client recovery (IDA: the Wonderland play messages main lacks, with those plays): QST-145 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 widget config of 220133, which the pack's `ConfigWidgetNew` lacks, 059 12-03): QST-59 (test)
- [ ] client recovery (the version dump, then IDA: 7.2 name map keys the values cannot place, 018's "Entries server plans need"): PLT-287
- [ ] client recovery (a runtime read of the 7.2 client: trace RVA 0xBDB6C30, the `AvatarChangeAnimHashReq` builder, with its caller while switching avatars and walking, sprinting and standing; caller 0xA9B2FA0 is an animator state event, 0x10FF4490 the humanoid move tick, 009 12-04): ACC-297 (test)
- [ ] client recovery (a runtime read of the 7.2 client: trace RVAs 0x13A39630 (the dungeon quit) and 0x8287380 (its dialog test, read the return) while picking Leave Domain in dungeon 10001; a char master row sends `PlayerQuitDungeonReq` once the quit runs, so no call means the pause menu never reaches it, 009 12-04): DUN-85 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the command a running hide and seek play's leave flow sends, `PlayerGetForceQuitBanInfoReq`; no static candidate is left, 009 12-03): FEA-331 (test)
- [ ] client recovery (a runtime read of the 7.2 client: how the duel page shows a side's reserve from `GCGPlayerField.waiting_list`, an entry, a defeated character leaving the zone and a side with no character on stage until its pick): GCG-16 (test), GCG-103 (test)
- [ ] client recovery (a runtime read of the 7.2 client: Imaginarium Theater, live traces in 082: whether 20463 (check end) ends the run with 20120, what the run fields 8, 446 and 555 mean, what official does on the event page's Continue Combat (25643) and End Challenge (8423), built as agent picks, what official ends `WAIT_ALL_FINISH` on, whether the run's field 1 is the rounds won or a difficulty id, and the reward dialog's row ids, claimable rows and taken lists, 082 open questions 4, 9, 10 and 35): FUT-11
- [ ] client recovery (a runtime read of the 7.2 client: R12-1: no 7.2 event page is yet seen with a claim button; 5099's and 5114's draw, 5107's waits on its client view component (runtime read requested), and 2005, 2009, 2016, 2017 and 5024 have none): FEA-337 (test), FEA-338 (test)
- [ ] client recovery (a runtime read of the 7.2 client: Stygian Onslaught request-reply pairs and the exit dialog's 158 and 6042 behind the fight context 21710, 083 open questions 2, 9 and 14 with the live trace in 14; the detail's records are sent since the records round, the unlock value's timing within a season is server data): FUT-12
- [ ] client recovery (a runtime read of the 7.2 client: Stygian Onslaught request-reply pairs, the boss's dungeon, and the exit dialog's 158 and 6042 behind the fight context 21710, 083 open questions 2, 9 and 14 with the live trace in 14; the detail's records are sent since the records round, the unlock value since the unlock round, counting past seasons' clears since wave 2, this season's from the next (whether they count at once is still server data)): FUT-12
- [ ] client recovery (a runtime read of the 7.2 client: each Mitya and five-star weapon prefab from `GachaShowPanel_A309` rendered in the 7.2 client): FEA-7
- [ ] client recovery (a runtime read of the 7.2 client: our gate trace of a 7.2 session of hits with their client numbers): CMB-31
- [ ] client recovery (a runtime read of the 7.2 client: activity 5230's detail at 1700 maps only its mode open flag, and what the `ABC` page sends to start): GCG-65 (test), PRO-319 (test)
- [ ] client recovery (a runtime read of the 7.2 client: what `GCGSettleNotify`'s Automatic Artistry detail, 7.2 1843, holds in its two uint32s at 1 and 3, read only by the client's scripts; the settle carries none): GCG-65 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which table set the 7.2 Stellar Reunion page reads, whether a Reunion Gifts task's button claims its EXP and 7064 answers 6352, and the V2 request ids other than Reunion Gifts' (first gift, privilege info, video, 29902), 084): FUT-13
- [ ] client recovery (a runtime read of the 7.2 client: which table set the 7.2 Reunion page reads, 084 open question 1): DUN-96 (test), WLD-397 (test)
- [ ] client recovery (a runtime read of the 7.2 client: whether the 7.2 page shows the V2 watchers' progress, 084 open question 2): QST-145 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 tank config of 373604: its capacity is the wiki's three, `Fishtank.json` unreadable in the dump): HOM-56 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 tank config of 373604: its born map, water height, fish scale and pose, `Fishtank.json` unreadable in the dump): HOM-56 (test)
- [ ] client recovery (a runtime read of the 7.2 client: whether it boards a saurian through the vehicle interact world-gadget hears): QST-59 (test), QST-286 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the scene level layout areas official `Scene::getAreaLevel` reads, which the pack lacks; a monster's own level stands in, other targets get none, 045): CMB-109 (test)
- [ ] client recovery (a runtime read of the 7.2 client: where the 7.2 client offers the main house entry; the teapot's F enters the realm directly): PRO-133 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which of `EvtBeingHealedNotify`'s floats at 9 and 12 the heal number shows; its heal tag and its bool at 13 are read, 043 12-03): CMB-174 (test)
- [ ] client recovery (a runtime read of the 7.2 client: whether a vehicle landing's x and z are 0; 20 and 7.2's `MOTION_VEHICLE_FALL_ON_GROUND` 84 both keep them, 048 12-03): WLD-400 (test)
- [ ] client recovery (a runtime read of the 7.2 client: when it sends a vehicle move in `MOTION_DESTROY_VEHICLE`, 048 12-03): WLD-421 (test)
- [ ] client recovery (a runtime read of the 7.2 client: whether the server adds `ChangePhlogistonMixin`'s `Add` mode `interval * speed` per tick, 045 12-03): ACC-305 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which bar a saurian's `Auto` `ChangePhlogiston` spend lowers, the rider's or its own, 045 12-03): ACC-305
- [ ] client recovery (a runtime read of the 7.2 client: the overridden area level's readers left untraced, the reaction level coefficient's owner rule and the area level refresh's listeners, 045 12-03): CMB-33 (test)
- [ ] client recovery (a runtime read of the 7.2 client: only the client's scripts reach the getters of `GetCityReputationMapInfoRsp` bools 2, 3 and 10, 009 12-04; live trace 11-28: the map does not call them): PRO-97
- [ ] client recovery (the scene NPC born files, which the live pack lacks: the 7.2 client's `BinOutput/Scene/SceneNpcBorn`, each entry's NPC, room and position, read for a daily NPC's born positions): QST-297 (test)
- [ ] client recovery (the Snezhnaya train curves, which no pack carries yet: the 7.2 client's LevelDesign curves written to `BinOutput/LevelDesign/SnezhnayaTrainCurves.json`, which the server reads; statically still unread: what a route line holds and which overall column is the called train, 045 "Snezhnaya trains"): CMB-173 (test)
- [ ] prerequisite (no 3.4 or 7.2 schedule row sets a commemorative reward): DUN-115 (test)
- [ ] server data (079 "Access card upgrades"): ACC-200 (test)
- [ ] server data (079 "Activity schedules and conditions", all but the pack's 14 schedules and 1,147 conds): QST-35 (test), QST-65 (test), FEA-224, PLT-271, PLT-288, PRO-127, WLD-408 (test)
- [ ] server data (079 "Anecdote states and refresh"): QST-102 (test), QST-301 (test)
- [ ] server data (079 "Artifact stat weights"): ACC-121, PLT-273
- [ ] server data (079 "Avatar rename mails"): ACC-175
- [ ] server data (079 "Avatar extra props"): ACC-299 (test)
- [ ] server data (079 "Automatic Artistry runs"): GCG-30 (test), GCG-65 (test)
- [ ] server data (079 "Battle pass reward plans", all but schedule 7200's plan): FEA-51, FEA-53 (test), PLT-267
- [ ] server data (079 "Battle pass seasons"): FEA-43, FEA-46
- [ ] server data (079 "Boss and blossom chests": the drop rows): WLD-233, WLD-239, DUN-44 (the weekly bosses newer than 3.4), FEA-132
- [ ] server data (079 "Card game card count limits": the rows of cards newer than the table): PLT-279 (test)
- [ ] server data (079 "Chest drop fields in group scripts", all but the pack's 1,175 fixed chests): WLD-224
- [ ] server data (079 "Chest drop tags", official rows for the seed's tags and the tags newer than official 4.0 data): WLD-222
- [ ] server data (079 "Codex capture and fish counts"): QST-241 (test)
- [ ] server data (079 "Coop point ends and quest coop points", the quests' `coopPointList` of the hangouts newer than 3.4 but 19058, 19075, 19093, 19152, 19153, 19158, 19180 and 19184, and the ends of 28 of the 114 points newer than 3.4): QST-232, QST-134
- [ ] server data (079 "Daily commission pools", the tags and conds of the 165 tasks newer than 3.4 and the weights of five): QST-114, PLT-270
- [ ] server data (079 "Death zone and regional play configs"): FEA-176
- [ ] server data (079 "Drop landing and spread constants"): WLD-252
- [ ] server data (079 "Drop trees", the trees newer than official 4.0 data): WLD-222
- [ ] server data (079 "Drop trees"), server data (079 "Chest drop tags"), server data (079 "Monster drop tags"), server data (079 "Subfield drops"): PLT-264
- [ ] server data (079 "Dungeon first pass rewards", 7.2-only dungeons 7201 to 7203): ACC-204
- [ ] server data (079 "Dungeon strengthen points", for dungeons newer than 3.4 but 152, 155, 162, 168, 172, 2017, 3665, 3666, 3668, 3689 to 3694, 4457, 4513, 4662, 4667, 4668, 4686, 4690, 4691, 4694, 4697, 4698, 4702, 4705, 4706, 4718, 5021 and 5025): DUN-41
- [ ] server data (079 "Duplicate character conversion": the rows of characters newer than the table): ACC-127 (test), FEA-19 (test)
- [ ] server data (079 "Encounter point amounts", the quest types but `WQ` and `IQ`, the collected object and event sources, the reward row and the long-term reset): QST-231, PLT-269
- [ ] server data (079 "Escoffier cook drops", tree 21600018 and the weekly cap, 12-04): FEA-106
- [ ] server data (079 "Expiring material delete rows", materials newer than 3.4 but 108900 to 108904, 108930, 108966, 132026 and 220139): ACC-124
- [ ] server data (079 "Fish catch drops", the fish newer than 3.4): FEA-318
- [ ] server data (079 "General match limit lists", 079 "Hide and seek play open and map unlock execs"): FEA-382
- [ ] server data (079 "GCG AI trees and timing", for decks newer than 3.4, which play the `default` tree): GCG-67
- [ ] server data (079 "GCG arena match pool"): GCG-102 (test)
- [ ] server data (079 "GCG match punish times"): GCG-46
- [ ] server data (079 "GCG Heated Battle Mode rules"): GCG-104 (test), GCG-107 (test), GCG-108 (test), GCG-111 (test)
- [ ] server data (079 "GCG pick draft rules"): GCG-104 (test)
- [ ] server data (079 "GCG PvE affix skills"): GCG-103 (test)
- [ ] server data (079 "GCG PvE stage rule cards"): GCG-103 (test)
- [ ] server data (079 "GCG skill configs"): GCG-65 (test)
- [ ] server data (079 "GCG tavern character quests"): GCG-41 (test)
- [ ] server data (079 "GCG week guest open conditions"): GCG-43 (test)
- [ ] server data (079 "Gacha banners and pools", all but banners 316 to 318 and their pools): FEA-2, FEA-18, FEA-23, FEA-31 (test), PLT-265
- [ ] server data (079 "Gadget chain event groups"): WLD-369 (test)
- [ ] server data (079 "Gadget and monster controllers"): WLD-195, CMB-112, PLT-276, CMB-162
- [ ] server data (079 "Gadget play configs"): WLD-202 (test)
- [ ] server data (079 "Gallery and activity ability groups", the 335 of the 575 gallery names the pack does not define): WLD-331
- [ ] server data (079 "Gameplay recommendation config": the skill orders, the artifact sets and the weapons of 63 of the 124 avatars, 12-04): ACC-177 (test)
- [ ] server data (079 "Gather respawn and gather point lists"): WLD-247
- [ ] server data (079 "Gear start and stop values"): WLD-215
- [ ] server data (079 "Group link bundle server fields", all but the 219 bundle defaults the pack holds): FEA-171, FEA-172
- [ ] server data (079 "Home blueprint cooldown slots"): HOM-77 (test)
- [ ] server data (079 "Home furniture group configs"): PLT-268
- [ ] server data (079 "Home group follow members"): HOM-100 (test)
- [ ] server data (079 "Home reward event conditions"): HOM-45, HOM-92
- [ ] server data (079 "Human-dragon phlogiston ball pick"): ACC-306 (test)
- [ ] server data (079 "Hunting bounty finish type and associated group"): FEA-160, FEA-162, FEA-163
- [ ] server data (079 "Imaginarium Theater acts and scenes", the acts' places and levels beyond the pack's rows, with the avatars and cards a run offers between acts, which keep 312 sending the pick states as `READY_ENTER_FIGHT`): FUT-11, QST-240
- [ ] server data (079 "Item output limits", the world watcher limit types): QST-292 (the item limits)
- [ ] server data (079 "Kill-self creature flag"): WLD-422 (test)
- [ ] server data (079 "Level tag series beyond the client table": the series of the other tags outside the client table, and the initial tags and change cooldowns of the 23 series the live pack carries): WLD-99
- [ ] server data (079 "Match punish daily recover"): FEA-216, PRO-110
- [ ] server data (079 "Monster drop tags"): WLD-315
- [ ] server data (079 "Mp play and scene play invite countdown"): FEA-215, FEA-330 (test)
- [ ] server data (079 "Natlan bounty fights and rewards"): FEA-352 (test)
- [ ] server data (079 "On-gain chest drops"): ACC-303
- [ ] server data (079 "Pari search hint gadgets"): FEA-173 (test)
- [ ] server data (079 "Photo positions of later photo activities"): FEA-397
- [ ] server data (079 "Platform exclusive gliders", gliders newer than 3.4): ACC-285
- [ ] server data (079 "Platform exclusive weapon affixes", weapons newer than 3.4): CMB-153
- [ ] server data (079 "Post-3.4 ScriptLib and region behaviour"): WLD-138, WLD-159 (test), WLD-364
- [ ] server data (079 "Post-3.4 quest, talk and watcher server types"): QST-39 (test), QST-59 (test), QST-76 (test), QST-221 (test), QST-77 (test), QST-102 (test), QST-145 (test), QST-286 (test), QST-71
- [ ] server data (079 "Quest accept data"): QST-36 (test), QST-40, QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-52 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87 (test), QST-95, QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), GCG-3, PLT-174, PRO-96 (test)
- [ ] server data (079 "Quest accept data"): WLD-334, QST-36 (test), QST-40 (test), QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-52 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87 (test), QST-95, QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), GCG-3, PLT-174, PRO-96 (test)
- [ ] server data (079 "Quest accept data"): WLD-334, QST-36 (test), QST-40, QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-52 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87 (test), QST-91 (test), QST-92 (test), QST-93 (test), QST-94 (test), QST-278 (test), QST-280 (test), QST-281 (test), QST-284 (test), QST-285 (test), QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), GCG-3, PLT-174, PRO-96 (test)
- [ ] server data (079 "Quest accept data"), server data (079 "Server group, block and scene Lua"): QST-93 (test)
- [ ] server data (079 "Quest accept data", the sub quests' exclusive NPC and place lists): QST-297 (test)
- [ ] server data (079 "Quest check rolls"): QST-59 (test), QST-286 (test)
- [ ] server data (079 "Random tasks and encounter quests", the steps' exclusive and shared NPC lists): QST-297 (test)
- [ ] server data (079 "Scene climate areas": official shapes and ids for the fitted areas, and the areas of every scene the pack lacks): WLD-86
- [ ] server data (079 "Scene open areas"): WLD-415
- [ ] server data (079 "Scene environment zones": the animal zones of scene 3's level-1 areas with none in the pack, official shapes for the fitted ones, and every scene but 3, 4 and 9): WLD-286
- [ ] server data (079 "Scene nav data"): WLD-105
- [ ] server data (079 "Scene point arrays"): WLD-102, WLD-103, WLD-275
- [ ] server data (079 "Server group, block and scene Lua"): WLD-106, WLD-118, WLD-324, QST-205, PLT-164 (test), CMB-83 (test), DUN-12 (test), FEA-377 (test), FEA-402 (test)
- [ ] server data (079 "Sign-in, bonus and op activity schedules", every window but bonus activities 50001 to 50003): FEA-243, FEA-364, WLD-397 (test), PRO-128
- [ ] server data (079 "Snezhnaya frigid"): CMB-116 (test), WLD-417 (test)
- [ ] server data (079 "Snezhnaya train calls"): CMB-173 (test)
- [ ] server data (079 "Spring const slots"): CMB-170 (test), CMB-171 (test)
- [ ] server data (079 "Strongbox output pools", recipes 16, 17, 20, 22, 25 to 29 and 34): ACC-264
- [ ] server data (079 "Subfield drops"): ACC-101
- [ ] server data (079 "Stygian Onslaught bosses and rewards"): FUT-12
- [ ] server data (079 "Traveler Pyro, Hydro and Cryo ability groups"): ACC-150 (test), CMB-99 (test)
- [ ] server data (079 "Trial avatar combat force": a grant while a fielded owned copy outweighs the trial): ACC-147
- [ ] server data (079 "Trial avatar loadouts", trial ids newer than 3.4): ACC-172
- [ ] server data (079 "Tribal chapter states"): QST-26
- [ ] server data (079 "Tribal reputation refusals and info extras"): FEA-169, FEA-315 (test)
- [ ] server data (079 "Vehicle const slot order"): WLD-294 (test)
- [ ] server data (079 "Vehicle phlogiston start value"): ACC-305 (test)
- [ ] server data (079 "Web event schedules"): FEA-381
