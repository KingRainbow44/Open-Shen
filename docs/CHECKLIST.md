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
   obtainable and queued (a build, client recovery, a host, server data).

Upkeep: a change that opens or closes an item updates this file in the same change. Tick a line
here only when every ID on it is done in the catalogue (built, or every listed test ticked), then
delete it; add a line when a test fails or a feature is found missing. Order inside a section is
the suggested order of work, so put a new blocker where its fan-out puts it.

## 1. Blockers and bugs

- [ ] **L19-13** (rerun failed as L20-3, explained for rerun) The 7.2 realm map builds the merchant
  icon only from a `HomeMarkPointNotify`, never at the open; the check relogs inside the window.
  L20-3 saw no marks in the login burst, where official sends none inside a home either; they
  follow `HomeSceneInitFinishReq`, which a later owner relog inside the realm got. Tests: HOM-60.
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
- [ ] **B-13** The Anemoculus watcher event was never seen; the test now says to approach from out
  of sight, never by `tp` (the client reports it on sighting). Rerun QST-147.
- [ ] **CAT-2** Leave Domain in a 999 s quit countdown domain sends nothing. Reworded: the 7.2
  client sends no quit for console-entered char master 10001 (client side; the server follows
  official 3.4), so the 999 s check now runs on `DUNGEON_STAMINA_FIGHT` 4069 and the char
  master check waits on client recovery. Tests: DUN-85.
- [ ] **CAT-3** (reworded for rerun) The 2016 coin A checks need 32000 and 40000, but the three
  bargains pay 16000 and official's other coin A sources hang on store and delivery requests the
  7.2 client has no command for. No server change; the checks top coin A up with `give @<uid> 148`,
  which lands on the open vintage as official `addVirtualItem` does. Tests: FEA-356, FEA-336.

- [ ] **L13-3** Dungeon 3001 (scene 30001, the only foggy maze) dropped the team from its born
  point (-4.706, 0.016, 4.189) into the abyss until all four were down. Not a server bug: the
  born point is the scene Lua's `born_pos`, which official `enterDungeon` takes without an entry
  option, and the maze floor is the scene's own level (no gadget within 40 m of the born point).
  The 7.2 client draws only fog there, shows the open-world "Down" prompt and no Leave Domain
  icon, so 7.2 lacks the level. Its scene row's `NotUse` value does not mark it unused: released
  scenes such as 1004 carry it too. The drops end as official: a slip revive costs a tenth of max
  HP, the die prompt allows 10 revives and the 240 s limit fails the run. Both 3001 checks are
  blocked (050, 11-26 entry). Tests: DUN-89, DUN-91.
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
- [ ] **L23-5** (fixed for rerun) `quest accept @<uid> 7302525 force` left the Vanarana dream stone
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
- [ ] **L25-5** (not a code path, waits on the swap decision) On MAIN93 three co-op guest
  rejoins took the host world's `slow_inputs` from 21 to 68. Each slow input was a host packet
  queued behind the guest's `enter of` call (107 and 138 ms, about 7000 major faults each) or a
  162 ms leave (5096 faults); the warm rejoin took 37 ms with 494 faults and added none, and the
  queued invocations then ran at 0 faults (030, 11-28 entry). Same cause as L19-2's MAIN72 stall.
  Tests: ACC-42.
- [ ] **L28-3** (fixed for rerun) The Stygian Onslaught page lists (8055 and 5027) never reached
  the client at login: activity 5269's login hook sent them, a fresh login drops every login
  hook's sends, and a relog sent them before `PlayerDataNotify`, where the 7.2 client drops them.
  The login burst now sends both at rank 2300 after the schedule and the activity login hook sends
  nothing; the trial dungeon index notify moved to the burst the same way (083 and 062, 11-29
  entries). Tests: FUT-12, PRO-308.
- [ ] **L31-2** (fixed for rerun) After the Imaginarium Theater cast pick the event page read
  "Currently battling in Act 0" with no opponents: it shows the run's field 7 as the act and
  builds the opponents from the level at 2, neither of which 312 carried. 312 now carries the
  round at 7 and the current act's level at 2 (082 and 009, 11-29 L31-2 entries). Continue Combat
  and End Challenge did send 25643 and 8423; both are now handled as agent picks (082 open
  question 35): End Challenge sends 20120 with the run-end summary, drops the run and moves the
  player into the lounge, Continue Combat moves the player into the lounge or restarts the run's
  act. Tests: FUT-11.
- [ ] **L32-1** (fixed for rerun) On a new account that never picked a Stygian Onslaught
  artifact domain, the 7.2 client never sent 7624 by itself: every login sent 8055 and 5027 before
  the 5269 detail arrived in `GetActivityInfoRsp`, and its 5027 handler auto-picks only once it
  holds the detail. 5027 now also follows each `GetActivityInfoRsp` carrying activity 5269 (083,
  11-29 entry). Tests: FUT-12.
- [ ] **L33-2** In a rule 2 NPC duel the opponent's first action of a round waits 6.2 to 9.1 s
  whenever it is an attack, against official 3 to 5 s, and a few later actions take 4.2 to 8 s
  against 2 to 4 s (11-30 L33-2). Tests: GCG-67.
  Fixed for rerun on `fix/multi-gcg-ai-think-time`: the long spans held an elemental tuning
  (its own move) or the player's own choice; each think now starts when its wait opens, so no
  wait runs 0.2 s past its range.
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
- [ ] **AREA-PUSH** (fixed for rerun) Every account on client 4 was boxed into Aster's
  limit region 32001 (red minimap, pushback, HP drain): the client kept scene play 2's battle
  from a run the server lost to a restart. Its out-of-region report with no battle running now
  gets an interrupt and a lost result (051 "Scene play battles", 12-03 entry). Tests: WLD-352.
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
- [ ] **B8 fishing aid** (fixed for rerun) `fishing cast <player> <bait_id>` chooses a pool fish
  server-side (official GM `FISHING CAST`), so the catch checks can run. The 7.2 client bites only
  with a bobber out (A-33), so it now also chooses at once while the rod is cast. Tests: ACC-323,
  then FEA-177, WLD-290.
- [ ] **A-17** (fixed for rerun) The final `FungusFighterTrainingGallerySettleNotify` went out
  before `DungeonSettleNotify`; official settles the dungeon first, and now so do we. Tests: FEA-267.
- [ ] **D-21** (built) `dailytask claim <player>` takes the day's commission score reward as Katheryne's
  talk does, so PRO-239's `DailyTaskScoreRewardNotify` can be seen. Tests: QST-275, then PRO-239.
- [ ] **C-32** (fixed for rerun) Mavuika as the opening active character: the 7.2 client refused
  every action ("Character has insufficient Fighting Spirit") until her Fighting Spirit token was
  sent. Her row's starting tokens (Fighting Spirit 0, gauge 6) are now on her card from the duel
  start, and a burst short of it is listed usable for the client's own check, as energy is.
  Tests: GCG-80.
- [ ] **C-35** (fixed for rerun) Endless Swarm's give up showed a plain Defeat with no score: the
  7.2 settle page opens its score layout only when `win_controller_id` is the player's seat, so
  every Endless Swarm settle and game over now names the player there, `is_win` unchanged (074).
  Tests: GCG-103.
- [ ] **B-24** (fixed for rerun, no server change) The Enemies tab drew no claims-left line for
  Cryo Regisvine, whose chest has no weekly limit (`take_num` 100, sent as official); the check
  now claims Andrius's chest (`take_num` 1). Tests: FEA-153.
- [ ] **C-17** (fixed for rerun) `gcg dice` left the old dice on the 7.2 table: the GM change now
  names every slot as official `setDice` does, the emptied ones invalid. Tests: ACC-313.
- [ ] **C-20** (built) `gcg hand <player> <card_id>` puts an action card into the target's duel hand at once
  (official GM `HAND`), so a single-card check needs no drawing. Tests: ACC-313, then GCG-71,
  GCG-80.
- [ ] **C-15** (fixed for rerun) After finishing commission 10102 and a relog, group
  133001306 showed again and the camp 133001034 it replaced stayed away. The camp now returns as
  soon as 133001306 stops being an active replacer (046, 12-05 entries). 133001306 showing again
  is official: `relog` is a reconnect inside the grace, which keeps a finished task's groups until
  the 1800 s or a logout; QST-117's check now logs out from the Paimon menu (060 daily state).
  Tests: QST-117, then WLD-116.
- [ ] **B8** (not a server position bug) `tp @<uid> 494 613 -1601` inside dungeon 1139 (scene 20134)
  dropped the avatar to an `ABYSS` death, and so did revives at waypoint 7: the server sent the
  typed spot; the 7.2 client seems to draw no floor there (034, 12-04 entry). Rerun after a walk
  from the born point instead of `tp`. Tests: ACC-222, QST-108.
- [ ] **B-59** (fixed for rerun) After a relog the 7.2 client showed fed characters hungry and
  every dish for them answered 672: the login burst sent no `AvatarSatiationDataNotify`. It now
  follows the expeditions with an entry for every avatar, as official `notifyAllData`, and a
  loaded satiation decays from the load, as official `Avatar::init`. Tests: CMB-143, then QST-253.
- [ ] **C-38** (waiting: pack script) Lithic Spear's Shield absorbed nothing and showed 0: the
  pack's `Card_Weapon_3114021` puts Shield points on the weapon, where official creates status
  301101 on the holder. Tests: GCG-73 (Lithic Spear).
- [ ] **C-42** (fixed for rerun) After a Lepine-Pauline play the skill buttons stayed hidden and
  the hand raised: the play never reached the server. Two plays had filled the support zone, so
  the 7.2 client waited on its own pick of a support to replace. The check now starts with fewer
  than 4 supports out. Tests: GCG-71 (Lepine-Pauline).
- [ ] **C-45** (reworded for rerun) `quest accept @<uid> 102001 force` below Adventure Rank 28 began
  chapter 1103 instead of naming its level lock: the forced accept skips the chapter's level gate.
  The check now accepts without `force`. Tests: PRO-164.
- [ ] **C-46** (reworded for rerun) Group 133004163 (`dynamic_load` in block 3004) never loaded on
  a walk or a teleport onto it, so its `mark_flag` monster never appeared. No server change: such a
  group waits for a quest or script to register it, as official, and none does; the check now
  registers it with `dynamicgroup reg`. Tests: WLD-430.
- [ ] **C-47** (waiting: pack script) Eula gained no Energy from Icetide Vortex or her Normal
  Attack with no Lightfall Sword out, so her Burst never unlocked. The 7.2 rows of skills 11061
  and 11062 give no `energyRecharge`, so their scripts must charge her; the pack's
  `Char_Skill_11061` and `Char_Skill_11062` now charge 1 while no Lightfall Sword is out.
  Tests: GCG-74 (Eula).
- [ ] **C-48** (reworded for rerun, no server change) Against Maruf the Abyss Lector healed to 4
  but no Aegis of Abyssal Flame was added. That is the card text: Fiery Rebirth alone heals and
  adds 1 Pyro DMG, and only Embers Rekindled, which Maruf had not equipped, adds the Aegis. The
  Aegis checks now equip the talent on the player's own Lector. Tests: GCG-78 (Maruf).
- [ ] **B-57** (fixed for rerun) The music game book coin (207) and the pose shop coin (206)
  could not be held, so their shops were unbuyable. Both are now currencies on their 7.2 props
  (ACC-337), 206 on 10053, which the Theater's run coin no longer writes. Tests: ACC-337, FEA-40,
  FUT-11.
- [ ] **B-63** (reworded for rerun) A co-op guest whose whole team died beside the host's statue
  was revived in place, with no "Down" screen and no waypoint load. That is official 3.4: the
  statue revives all but the current avatar each second, so the die animation's end fields a
  living one; MP-24's feature and check now say so. Tests: MP-24.
- [ ] **B-64** (fixed for rerun) The placed "On the Pulse" board showed no interact prompt from
  1.1 to 2.4 m away. No server change: its appear matches D-6's, whose prompt showed at 0.8 m,
  and the board's 7.2 intee reaches only 1 m; the checks now stand within 1 m. Tests: WLD-427,
  WLD-333, WLD-174, PRO-138.
- [ ] **A-11** (reworded for rerun) Expedition 5017 showed closed content, no paths and no
  challenge group on day 1. No server change: the account already held schedule 5017001 closed,
  and setting a held schedule again keeps its record, as official; the checks now name a schedule
  id the account never held, on which A28 and A29 saw the paths and the group. Tests: FEA-258,
  FEA-259.
- [ ] **D-35** (reworded for rerun) `fungus capture @<uid> 1` and `fungus cultivate @<uid> 1 1` left 4008116 in
  progress. Fixed for rerun: no server change; the cultivation counts 4008120 as official
  `cultivateByGm`, but the world still read multiplayer from hosting co-op and main 40081 is
  `PLAY_MODE_SINGLE`, whose contents official skips in multiplayer. The check now names a
  single-player world and a uid that never cultivated fungus 1 (062 12-06). Tests: FEA-266.
- [ ] **B-66** (reworded for rerun) Group 133107087's load trigger asked `RefreshGroup` for suite
  1, but the group stayed on its `ban_refresh` suite 2. Fixed for rerun: no server change, as
  official 3.4 only keeps suite 1 as the target on the first ask and moves on the second ask or an
  expired refresh on load; the check now reloads the group twice. Tests: WLD-187.
- [ ] **B-67** (reworded for rerun) Dungeon 1001 swapped the player's own level 36 Amber for trial
  Amber. Fixed for rerun: no server change, as official 3.4 keeps a fielded formal avatar only
  when it weighs at least the trial's combat force, and on world level 3 trial 1 is level 34 with
  template gear; the check now runs on world level 0, where the trial stays at level 5. Tests:
  ACC-169.
- [ ] **B-69** (reworded for rerun) A host whose guests all left, still in its co-op world, saw a
  working Revive button on its Down screen. Fixed for rerun: no server change; the 7.2
  `InLevelReviveMPDialog` offers it and official `onWorldPlayerReviveReq` revives in any world
  mode, as ours does; MP-24's feature and check now expect the button. Tests: MP-24.
- [ ] **B-70** (rerun) After co-op deaths, Return to Single-Player reconnected but never sent
  `PostEnterSceneReq`, hanging on "Team disbanded. Restoring your world.", and loaded about 90 m
  away. Fixed for rerun: no server change found; the spot is quest 351's rewind point, which
  official's login rollback applies too, and the server's replies match the reconnects that
  posted. Rerun, and on a hang read the client's loading state. Tests: MP-29.
- [ ] **C-27** (reworded for rerun) The sandworm worktop 102001 (gadget 70350082) shows no
  prompt even within 1 m. No server change: the 7.2 client builds no interaction component for
  that gadget from its own data (not the appear, not the 0x68 row flag), so the checks start the
  challenge with `worktop @<uid> 102001 177` (ACC-328); the client read stays in section 4 and a
  known issue covers players. Tests: DUN-14, DUN-15.
- [ ] **D-37** (fixed for rerun) The slab camp's reward gadget (70210114) was born without its
  qualified takers; only a later MEET appear carried `general_reward`. The general reward
  creators now spawn the gadget with its reward, so the BORN appear carries it, and refuse a
  gadget already standing, as official. Tests: FEA-256, WLD-242 (both camp take checks
  unticked: the gadget's create path changed).
- [ ] **D-38** (reworded for rerun) The balloon board hides its options while its game runs, so
  its start could not be pressed twice. No server change; the check now starts a second home
  device's board (376171) while the balloon game runs. Tests: WLD-174.
- [ ] **D-39** (reworded for rerun) No 3001 drop from 16 tagged kills: every 3001 row also needs
  climate area 1, which camp 133104674 and spawned monsters lack, as official 3.4 reads it from
  the group script. No server change; the check now kills in Dragonspine. Tests: WLD-425.
- [ ] **D-40** (reworded for rerun) The Misty Dungeon (5022) Party Setup offered no characters
  and Start sent nothing. No server change: 5022001's levels list no trial lineup in the 7.2
  client's data or official 3.4's, and the detail carries none; the check now picks the player's
  own Xingqiu in 5114001's Howling Trial. Tests: ACC-173.
- [ ] **D-42** (rerun of D-40 failed) On 5114001 level 14 Party Setup's Trial Character tab was
  empty and My Characters read "No selectable characters", so own Xingqiu could not be picked.
  Read on the 7.3 client: the page builds its characters from the level's `trialAvatarIdList` and
  its own trial tables, with no field of the activity detail, and those rows are in its data. Next:
  a live read of the page's id list on a 7.3 client, to see whether it or the team page behind it is
  empty. Tests: ACC-173.
- [ ] **B-65** (reworded for rerun) No result screen after "Abandon Challenge" on the balloon
  gallery. No server change: `HomeBalloonGallerySettleNotify` (`CLIENT_INTERRUPT`) is sent before
  the stop notify, as official 3.4; the check now names that settle. Tests: WLD-327.
- [ ] **D-36** (fixed for rerun) `vintage hunt @<uid> 1` answered -1 with hunting stage 1 open, alone in
  the own world in scene 3. Fixed for rerun: the jump looked the stage's point 75028 up in scene
  3's point table; official reads it from the stage row's group script, and so do we now, and each
  refusal logs its reason at debug (062 12-06). Tests: FEA-340.
- [ ] **A-46** (reworded for rerun) After `expedition start @<uid> 8 10000014 10000007` the 7.2
  character list marked Barbara "/Exploring" and would not select her, so no
  `AvatarExpeditionStartReq` was sent and its retcode could not be seen. No server change: official
  3.4 answers -1 to that request too (unit-tested); the check now names the page's own refusal.
  Tests: FEA-259.
- [ ] **CAT-6** (fixed for rerun) A visitor relogging inside another player's realm sent no
  `HomeSceneInitFinishReq`, so it got no realm marks. Its relog was entered as `ENTER_OTHER_HOME`;
  official picks `ENTER_SELF_HOME` for any relog into a home, and so do we now, mid-entry too.
  Tests: HOM-16.
- [ ] **MP-18** (open, not seen failing) A guest's relog inside the host's big world is entered as
  `ENTER_OTHER`, where official `beginEnterScene` sends `ENTER_SELF` for any big world relogin.
  Kept until the 7.2 client is seen taking `ENTER_SELF` for a guest (033 12-06). Tests: MP-18.
- [ ] **CAT-7** (explained for rerun) The 5017 expedition tab opened a blank page while its info
  carried the paths. No server change: the 7.2 page returns before reading any info when its
  prefab lacks the view, and reads nothing the reply misses; the rerun reads that view by script.
  Tests: FEA-259.
- [ ] **C21-GCG-67** (fixed for rerun) Marjorie's first duel (game 1021) could not be met at
  Invokation level 5 or more, as her week level follows the player's level and no GM lowered it.
  `gcg level <player> <invokation_level>` (ACC-345) now sets it as official GM `GCG_GROWTH LEVEL`; the
  checks run `gcg level @<uid> 1` before `gcg week @<uid> 102` and restore the noted level after, its exp at 0.
  Tests: ACC-345, GCG-67.
- [ ] **B-71** (fixed for rerun) A slab camp's reward gadget left untaken came back without its
  takers after its group reloaded or a relog, so every take answered 829 and the round's next camp
  never loaded. Fixed for rerun: a persistent gadget's general reward is saved with its group and
  restored at load, as official `GroupGadgetBin.general_reward`; a camp saved before the fix heals
  at its next load, its reward-less reward point left for the group's load trigger to make again.
  Tests: FEA-256, WLD-242.
- [ ] **D19 Lantern Rite coin** (fixed for rerun) Bundle 20104102 rolled item 138, which no
  storage took, so the bag refused the whole reward and paid nothing. Fixed for rerun: 138 is
  Lantern Rite coin B and is kept with coins A and C (137, 139), as official grants it to the
  open Lantern Rite; official refuses a whole batch holding an item it cannot add, as ours does.
  Tests: ACC-337.
- [ ] **D19 coin collect** (reworded for rerun) Leaving the course left the gallery running, and
  a console start showed no coin counter and picked no coin. No server change: the course's leave
  handler only resets it, so the gallery ends at its time up; the console start skips official's
  coin collect play, which no 7.2 request starts, so the pick check now registers the course group
  first. Tests: WLD-381, WLD-339.
- [ ] **D-41** (rerun of D19 failed, waiting: client recovery) With the course group registered
  and the gallery started by console, no coin counter showed and no coin was picked. Tests:
  WLD-339.
- [ ] **A-49** (reworded for rerun) A banner title changed by `gacha reload` never showed: the 7.2
  wish panel's title is the client's own text for the wish type. The check now changes the prefab
  paths. Tests: FEA-13.
- [ ] **B-72** (fixed for rerun) A finished battle pass mission kept counting past its total:
  72004 read 200/150 after a relog. Fixed for rerun: a mission is sent at most at its total; the
  watcher still stores the full count, as every watcher kind does. Tests: FEA-399.
- [ ] **A-50** (rerun of A-47 failed) With 7367701 and 4007813 finished, 133002146 sets `start`,
  boars spawn and die and the gallery times up with stage 1 `is_finish`, but 133002146's variable
  change never runs after 18 brutal or elite boar deaths, so no score reaches the gallery and no
  `record_value` shows. Tests: FEA-340.
- [ ] **H10-1** (fixed for rerun) Natlan investigation points and crude chests could not be opened
  (reported by the human 2026-12-10): in scene 3 group 133508409 (near -746 242 9593), search point
  409001 (gadget 70210101) and Nata crude chest 409003 (gadget 73003003) answered the finish with
  -1, as the pack names no drop for them (079 "Chest drop tags"). A group chest or search point
  whose drop is missing now opens with a fallback drop chosen by its kind and rarity (WLD-224),
  and so do the boss chests of world and weekly bosses newer than 3.4, for their resin. Tests: WLD-224, WLD-230,
  DUN-44.
- [ ] **H10-2** Post-4.0 quest steps never run their begin execs or group logic (reported by the
  human 2026-12-10). 600404 ("Defeat the Secret Source Automatons") never spawns dynamic group
  133507034 by its guide point, and even loaded, the group has no trigger to send its "600404" Lua
  notify; at 600406, Ineffa sits on nothing, as the prop groups 133504652, 133504653, 133504654 and
  133504657 around her are never registered; 600407 never switches the team to Ineffa (trial avatar
  10513, avatar 10000903, alone in the scene team) for the workshop clean up. Cause: those steps'
  begin execs (`REGISTER_DYNAMIC_GROUP`, the trial avatar team) are missing (079 "Quest accept
  data"), and the pack's groups newer than official 4.0 data carry members only, no triggers (079
  "Server group, block and scene Lua"). Workaround: `dynamicgroup reg`, then `quest finish` for a
  step a group would finish. The pack now carries 600404's register of 133507034 and the group's
  monster death trigger (QST-71, run 2026-12-11); 600406 and 600407 still lack theirs.
- [ ] **C-55** Main 5000 stops at 500013: no group Lua in the pack sends its "500013" Lua notify
  (079 "Server group, block and scene Lua"). Past it, by console, the main completes. Tests:
  QST-91.
- [ ] **C-56** Main 6002 stops at 600230 and 600207: no scene 20276 group calls
  `AddQuestProgress`, so none of its six Lua notify keys there has a sender (079 "Server group,
  block and scene Lua"). Bug beside it: a `PRESENT_AT_SPECIFIC_SCENE` step (600244) started while
  a same-scene teleport is still unanswered never finishes, as the start check reads no location
  then and a same-scene entry raises no scene entered event (the player-quest side is fixed and
  passes in-game 12-11). Tests: QST-91, QST-214.
- [ ] **C-57** Main 75197's 7519703 giving NPC 21814 sits in dynamic group 133008043, which no
  step registers (079 "Quest accept data"); with `dynamicgroup reg` the main completes. Tests:
  QST-94.
- [ ] **C-58** Main 8011 accepted outside scene 20180 locks up the session: 801101's
  `LEAVE_SCENE` 20180 fail cond is set by the accept refresh, its `ROLLBACK_QUEST` re-accepts it,
  and fail and rollback repeat until the quest ops guard drops them and the gate closes the
  session; it repeats at the next login. Only 8010, 8011, 8012 (801205 to 801210) and 7026's
  702616 loop this way; 5028, 6015, 6019, 6028, 7028, 7005, 8009, 8016 and 8017 pair the two too
  but never could, as their accept cond is the rollback target finishing. 4006814 and 7310205 to
  7310211 have the finish-exec form (finished at start, then rolled back). Tests: QST-87.
  - 12-11: fixed: a step whose start refresh ends it into its own rollback is not accepted again
    by its conds in that drain, and is tried again at the next scene entry. Passes in-game for
    8010, 8011 (also across a relog) and 8012 outside 20180; 7026's 702616 not run.
- [ ] **C-59** Main 77115 stops at 7711505: no group Lua in the pack sends its "Q7711505" Lua
  notify (079 "Server group, block and scene Lua"). Tests: QST-94.
- [ ] **C-60** Main 74131 stops at 7413116: no group Lua in the pack sends its "Q7413116" Lua
  notify, and its group 133402126 has monsters but no triggers (079 "Server group, block and
  scene Lua"). Tests: QST-94.

## 2. Unbuilt work

- [ ] **FUT 16.1** Roadmap milestones (M0-M8, Final): FUT-9, FUT-15, FUT-16, FUT-17, FUT-18, FUT-19, FUT-20, FUT-21, FUT-22, FUT-23, FUT-24, FUT-25

- [ ] **PRO 15.22** The message catalogue: PRO-148 (no field audit re-runs since `scripts/v72/` was removed), PRO-149 (a shared enum number 7.2 lacks is no longer reported apart as additive), PRO-327 (36 requests the grown base added answer nothing, 13 of them sendable by a 7.2 client)

- [ ] **QST 9.25** Watcher kinds reported by other features (M8): QST-181 (every owner on main reports as official, the mp play settles of WLD-352, the fleur fair dungeon mission count with FEA-281's section watchers and the miracle ring kinds of FEA-372 and the roguelike team size, spring and shikigami kinds of FEA-283 included; the kinds left wait on 073's custom dungeons, a play that adds activity score (the GM add of ACC-300 already moves `ACTIVITY_SCORE_EXCEED_VALUE`) and the 062 plays, or the parts of them main lacks, of the other 19 battle pass kinds)

- [ ] **PLT 14.23** Server plugins: PLT-326 (while a plugin listens, `entity.spawned` and `entity.despawned` build each entity's whole scene info only to read its type id)

## 3. Test batches

Setup batches first, then the rest by sub-area.

- [ ] **Batch 1** Co-op / second client (188 tests): ACC-20, ACC-250, ACC-44, ACC-69, ACC-186, WLD-78, WLD-110, WLD-173, WLD-187, WLD-213, WLD-238, WLD-242, WLD-263, WLD-264, WLD-265, WLD-266, WLD-276, WLD-308, CMB-77, CMB-104, CMB-168, DUN-84, QST-84, QST-129, QST-130, QST-168, QST-171, FEA-47, FEA-135, FEA-161, FEA-165, FEA-219, HOM-23, HOM-43, HOM-55, HOM-61, HOM-64, HOM-66, HOM-69, HOM-82, GCG-42, PLT-93, PLT-131, PLT-187, PLT-191, PLT-229, PRO-49, PRO-111, PRO-262, ACC-271, CMB-163, DUN-111, WLD-261, ACC-42, GCG-41, QST-16, WLD-406, MP-63, MP-17, MP-22, MP-24, MP-71, MP-37, MP-38, MP-39, MP-42, PLT-153, WLD-70, GCG-102, HOM-42, CMB-166, HOM-77, WLD-49, WLD-72, WLD-258, GCG-106, QST-222, FEA-174, FEA-176, GCG-104, QST-190, FEA-173, FEA-279, FEA-334, WLD-352, MP-7, FEA-358, FEA-340, WLD-302, FEA-285, WLD-326, WLD-413, PRO-81, FEA-380, PRO-261, FEA-382, FEA-383, DUN-116, FEA-216, FEA-328, FEA-388, FEA-389, FEA-390, FEA-393, FEA-394, DUN-45, FEA-391, WLD-418, HOM-109, WLD-291, WLD-102, FEA-171, FEA-275, GCG-46, PLT-103, WLD-347, ACC-305, ACC-306, WLD-420, ACC-310, MP-73, MP-74, MP-12, MP-10, GCG-44, WLD-47, MP-75, MP-76, CMB-177, WLD-404, QST-113, ACC-159, ACC-325 (its two checks need three clients), ACC-350, WLD-385, DUN-24, DUN-82, ACC-222 (its two checks with a second online player), PLT-334 (its two checks with a second account), PLT-337 (its check with a second account), PLT-350 (its check with a second account), PLT-353 (its check with a second account), HOM-73 (its check with a second account)
- [ ] **Batch 2** Fresh account (18 tests): ACC-221, ACC-89, ACC-169, WLD-95, QST-2, QST-315, FEA-10, FEA-116, FEA-141, FEA-152, PLT-133, PLT-141, PLT-224, FEA-174, QST-281, QST-294, CMB-172, WLD-291, FEA-176, FEA-398, FEA-403, ACC-70, ACC-324, ACC-195, WLD-118
- [ ] **Batch 3** Needs a pack edit (51 tests): WLD-87, WLD-117, WLD-190, QST-66, FEA-13, FEA-25, FEA-30, FEA-62, FEA-175, HOM-28, PLT-162, ACC-124, QST-216, WLD-351, QST-272, QST-90, QST-222, FEA-243, FEA-364, DUN-21, ACC-101, QST-240, QST-269, FEA-176, QST-181, QST-237, WLD-113, WLD-221, WLD-222, WLD-254, WLD-305, DUN-94, QST-39, QST-253, QST-236, QST-246, FEA-137, FEA-138, FEA-220, HOM-108, GCG-104, FEA-234, QST-160, QST-167, FEA-381, FEA-318, WLD-62, WLD-324, QST-231, FEA-51, ACC-121, FEA-398, DUN-119, GCG-22, FEA-349, PLT-351 (its check with a scene group edit)
- [ ] **Batch 4** Needs time shift / reset (33 tests): ACC-86, ACC-205, WLD-173, WLD-177, WLD-178, WLD-238, WLD-289, DUN-59, QST-113, QST-126, QST-162, FEA-46, FEA-129, FEA-152, FEA-309, FEA-311, FEA-166, FEA-170, FEA-191, FEA-237, FEA-258, FEA-260, FEA-269, HOM-47, HOM-60, GCG-42, GCG-102, FEA-364, FUT-11, FUT-12, ACC-101, FEA-173, QST-114, FEA-266, FEA-77, FEA-57, PLT-354 (its hourly mail check)
- [ ] **Batch 5** Activity calendar entries (open-shen-cli activity calendar set, one per check) (122 tests): DUN-8, FEA-9, FEA-248, FEA-259, WLD-242, FEA-10, FEA-41, FEA-354, FEA-264, FEA-265, FEA-269, FEA-356, PRO-302, FEA-272, FEA-263, PRO-185, DUN-113, PRO-131, QST-277, FEA-345, FEA-363, WLD-341, FEA-365, PRO-308, FUT-12, FEA-336, FEA-337, PLT-175, GCG-103, ACC-101, GCG-106, FEA-287, FEA-288, FEA-289, FEA-253, FEA-286, FEA-340, FEA-173, FEA-358, FEA-279, FEA-280, FEA-342, FEA-284, FEA-334, FEA-255, WLD-343, WLD-388, WLD-389, FEA-346, FEA-283, PRO-159, PRO-320, FEA-369, GCG-65, FEA-267, FEA-343, FEA-285, ACC-173, QST-235, QST-236, QST-270, QST-263, QST-181, QST-271, FEA-367, FEA-368, WLD-325, WLD-326, WLD-329, PRO-173, FEA-228, FEA-234, FEA-380, FEA-382, FEA-216, FEA-328, FEA-388, FEA-393, FEA-394, WLD-110, FEA-391, FEA-392, FEA-395, FEA-396, FEA-397, WLD-349, WLD-331, FEA-172, FEA-235, FEA-246, FEA-249, FEA-256, FEA-266, FEA-401, WLD-425, PRO-182, FEA-403, FEA-337, FEA-349, FEA-415, PRO-335, PRO-319, FEA-357, WLD-342, WLD-345, WLD-346, QST-58, QST-273, FEA-245, FEA-247, FEA-254
- [ ] **Batch 6** Serenitea Pot (own realm) (18 tests): WLD-333, WLD-174, WLD-77, HOM-28, HOM-46, HOM-47, HOM-55, HOM-56, HOM-58, HOM-98, HOM-61, HOM-64, HOM-66, HOM-83, HOM-84, PRO-138, PRO-139, HOM-77, HOM-57, HOM-21, HOM-80 (one of its checks needs a realm saved by a build before its virtual pieces were mapped), WLD-427, PRO-133, HOM-72
- [ ] **Batch 7** Card game outside duels (tavern, deck builder, shop) (4 tests): GCG-5, GCG-10, GCG-13, GCG-41 (two of its checks need a pre-7.2 client), PRO-140, PRO-141, FEA-38, PRO-297
- [ ] **Batch 8** Fishing (pool 1002, tp @<uid> 1850 196 -1271 3) (2 tests): WLD-259, WLD-289, PLT-187, PRO-151, QST-244, WLD-290, QST-46, FEA-177, QST-191
- [ ] **Batch 9** Reputation, bounties, requests (Mondstadt, openstate @<uid> 800 1) (6 tests): FEA-148, FEA-155, FEA-156, FEA-157, FEA-308, FEA-310, FEA-161, FEA-311, FEA-312, FEA-164, FEA-165, PRO-95, PRO-96, PRO-240, PRO-241, PRO-97, FEA-160, FEA-162
- [ ] **Batch 10** Open-world exploration (statues, blossoms, Archive, handbook) (13 tests): ACC-149, QST-158, QST-167, QST-175, FEA-123, FEA-124, FEA-141, FEA-143, FEA-148, FEA-152, FEA-153, PRO-95, PRO-98
- [ ] **Batch 11** Achievements and watchers (open world) (26 tests): QST-148, QST-150, QST-151, QST-162, QST-171, QST-175, QST-176, QST-178, QST-179, QST-186, QST-245, QST-246, QST-250, QST-235, QST-253, QST-256, QST-255, FEA-252, FEA-282, PRO-82, PRO-129, QST-270, FEA-195, QST-292
- [ ] **Batch 12** Galleries, event dungeons, mist trial (11 tests): WLD-173, WLD-184, WLD-327, WLD-330, WLD-339, WLD-381, WLD-382, QST-148, FEA-222, FEA-252, PRO-115
- [ ] **Batch 13** Gadgets and widgets (11 tests): WLD-154, WLD-169, WLD-179, WLD-182, WLD-187, WLD-188, QST-148, FEA-194, FEA-385, FEA-196, FEA-198, FEA-199, FEA-222, FEA-269, PRO-80, QST-244, FEA-197, WLD-410, FEA-372
- [ ] **Batch 14** Shop, gacha, battle pass (8 tests): FEA-10, FEA-38, FEA-40, FEA-355, PRO-140, QST-255, FEA-376, FEA-378, FEA-379, QST-145, FEA-399, FEA-377, FEA-404, FEA-50, FEA-407, FEA-430
- [ ] **Batch 15** Open-world group scripts (scene 3 at the named tp) (12 tests): WLD-162, WLD-169, WLD-173, WLD-178, WLD-179, WLD-182, WLD-184, WLD-188, WLD-167, WLD-321, FEA-287, FEA-176, WLD-340, WLD-239, WLD-255, WLD-435, ACC-393
- [ ] **Batch 16** Other (47 tests): FUT-11, FUT-12, QST-59, QST-148, QST-160, FEA-146, FEA-196, FEA-199, FEA-200, FEA-333, FEA-229, FEA-335, FEA-238, FEA-242, FEA-252, PRO-83, PRO-132, PRO-140, ACC-290, QST-129, CMB-132, ACC-390 (its check runs on the ja-JP machine draft)
- [ ] **Batch 17** Card game duels (139 tests): FEA-212, GCG-17, GCG-18, GCG-19, GCG-20, GCG-89, GCG-32, PRO-142, QST-37, GCG-2, GCG-16, GCG-29, GCG-30, GCG-35, GCG-42, GCG-50, GCG-105, GCG-53, GCG-55, GCG-56, GCG-58, GCG-60, GCG-62, GCG-63, GCG-87, GCG-64, GCG-68, GCG-70, GCG-71, GCG-72, GCG-73, GCG-74, GCG-75, GCG-76, GCG-77, GCG-78, GCG-79, GCG-80, GCG-83, GCG-84, PRO-140, PRO-143, PRO-292, GCG-100, GCG-101, GCG-49, GCG-67, GCG-81, GCG-113
- [ ] **Batch 18** Server config and restarts (58 tests): ACC-10, FEA-13, ACC-86, ACC-95, ACC-213, WLD-52, WLD-190, WLD-193, WLD-210, WLD-214, WLD-228, WLD-229, WLD-276, CMB-5, CMB-27, CMB-126, CMB-132, CMB-133, CMB-143, CMB-30, CMB-65, CMB-88, DUN-28, DUN-87, DUN-51, QST-246, FEA-81, GCG-53, PLT-9, PLT-23, PLT-41, PLT-42, PLT-43, PLT-48, PLT-52, PLT-54, PLT-250, PLT-95, PLT-262, PLT-132, PLT-143, PLT-200, PLT-226, PRO-88, PRO-275, PLT-114, PLT-124, CMB-109, CMB-131, PLT-68, PLT-142, PLT-59, CMB-169, HOM-14, HOM-15, PLT-312, PLT-108, CMB-175, PLT-361, PLT-363, PLT-364, PLT-365, PLT-366, PLT-367, PLT-372, ACC-391 (its check needs the leaf layout of 096)
- [ ] **Batch 19** Packet checks (read the gate trace) (78 tests): ACC-263, WLD-50, WLD-412, DUN-89, QST-81, QST-147, FEA-91, FEA-297, FEA-105, FEA-136, FEA-339, PLT-53, PLT-55, PLT-84, PLT-88, PLT-96, PLT-190, PLT-191, PLT-215, PLT-308, PRO-33, PRO-40, PRO-193, PRO-196, PRO-200, PRO-47, PRO-48, PRO-56, PRO-57, PRO-59, PRO-211, PRO-83, PRO-85, PRO-87, PRO-88, PRO-229, PRO-231, PRO-232, PRO-233, PRO-235, PRO-100, PRO-101, PRO-190, PRO-207, PRO-239, PRO-248, PRO-250, PRO-252, PRO-253, PRO-254, PRO-255, PRO-108, PRO-112, PRO-259, PRO-118, PRO-186, PRO-273, PRO-274, PRO-276, PRO-279, PRO-285, QST-238, FEA-25, HOM-77, PRO-105, WLD-65, PRO-163, PRO-165, QST-233, PRO-166, QST-122, PRO-167, PRO-309, PRO-314, PRO-26, CMB-52, CMB-71, QST-291, PRO-322, FEA-243, CMB-164, WLD-105, PRO-127, CMB-38, ACC-333, PRO-326, ACC-360, ACC-361, FEA-423, FEA-414, FEA-416
- [ ] **ACC 1.1** Logging in and the login burst (4 tests): ACC-248, ACC-12, ACC-18, ACC-15
- [ ] **ACC 1.2** The born screen (2 tests): ACC-23, ACC-24
- [ ] **ACC 1.3** Leaving, saving and offline grants (3 tests): ACC-37, ACC-39, ACC-40
- [ ] **ACC 1.5** Game server startup and configuration (1 test): ACC-52
- [ ] **ACC 1.6** Profile: nickname, signature, birthday, name cards and pictures (1 test): ACC-57
- [ ] **ACC 1.8** Player props, stamina and open states (4 tests): ACC-66, ACC-67, ACC-69
- [ ] **ACC 1.9** Adventure rank and world level (1 test): ACC-75
- [ ] **ACC 1.12** The bag: granting items (1 test): ACC-337, ACC-344
- [ ] **ACC 1.13** Bag limits and overflow (6 tests): ACC-95, ACC-97, ACC-98, ACC-99, ACC-101
- [ ] **ACC 1.14** Bag notifies and payments (2 tests): ACC-103, ACC-104
- [ ] **ACC 1.16** Item use and cooldowns (8 tests): ACC-114, ACC-299, ACC-304, ACC-305, ACC-308, ACC-310, ACC-342, ACC-380
- [ ] **ACC 1.17** Weapons (1 test): ACC-341
- [ ] **ACC 1.19** Destroying, converting and expiring items (1 test): ACC-264
- [ ] **ACC 1.20** Obtaining characters (1 test): ACC-126
- [ ] **ACC 1.21** Character level, ascension and levels 95 to 100 (1 test): ACC-307
- [ ] **ACC 1.22** Talents and constellations (1 test): ACC-137, ACC-138
- [ ] **ACC 1.24** Character stats and the character screen (4 tests): ACC-146, ACC-296
- [ ] **ACC 1.26** Outfits, gliders, weapon skins and trace effects (4 tests): ACC-156, ACC-158, ACC-265, ACC-285
- [ ] **ACC 1.27** Friendship (1 test): ACC-160, ACC-336
- [ ] **ACC 1.28** Expeditions (3 tests): ACC-162, ACC-166, ACC-168
- [ ] **ACC 1.29** Trial and mirror characters (2 tests): ACC-169, ACC-171, ACC-172
- [ ] **ACC 1.30** Renames and recommendations (3 tests): ACC-174, ACC-176, ACC-177
- [ ] **ACC 1.31** Party setup (2 tests): ACC-178, ACC-179
- [ ] **ACC 1.34** Elemental resonance and team counters (6 tests): ACC-190, ACC-191, ACC-298
- [ ] **ACC 1.35** Waypoints, areas, world scenes and forces (7 tests): ACC-193, ACC-195, ACC-392
- [ ] **ACC 1.36** Map pins and map areas (2 tests): ACC-290, ACC-293
- [ ] **ACC 1.39** Consoles, targets and permissions (9 tests): ACC-208, ACC-209, ACC-210, ACC-211, ACC-212, ACC-214, ACC-347, ACC-349, ACC-350, ACC-351, ACC-363, ACC-386
- [ ] **ACC 1.40** Item, prop and character commands (5 tests): ACC-216, ACC-217, ACC-218, ACC-219, ACC-220, ACC-272, ACC-326, ACC-346
- [ ] **ACC 1.41** World and combat commands (24 tests): ACC-222, ACC-223, ACC-224, ACC-225, ACC-226, ACC-227, ACC-229, ACC-230, ACC-231, ACC-232, ACC-233, ACC-291, ACC-301, ACC-302, ACC-314, ACC-315, ACC-316, ACC-321, ACC-322, ACC-327, ACC-328, ACC-343, ACC-389
- [ ] **ACC 1.42** Quest commands (17 tests): ACC-234, ACC-235, ACC-273, ACC-274, ACC-329, ACC-348, ACC-387, ACC-388
- [ ] **ACC 1.43** Session, server and clock commands (9 tests): ACC-236, ACC-237, ACC-238, ACC-239, ACC-240, ACC-275, ACC-294, ACC-325
- [ ] **ACC 1.44** Feature commands (28 tests): ACC-241, ACC-242, ACC-243, ACC-244, ACC-276, ACC-277, ACC-289, ACC-311, ACC-312, ACC-313, ACC-317, ACC-318, ACC-319, ACC-320, ACC-323, ACC-345, ACC-278, ACC-300
- [ ] **ACC 1.45** The seam: routes, facts and intents (1 test): ACC-283
- [ ] **WLD 2.1** Scene entry and login placement (6 tests): WLD-3, WLD-4, WLD-5, WLD-12, WLD-10
- [ ] **WLD 2.2** Teleports, waypoints and revive points (7 tests): WLD-13, WLD-353, WLD-354, WLD-15, WLD-16, WLD-21, WLD-432
- [ ] **WLD 2.3** World and scene membership (2 tests): WLD-23, WLD-28, WLD-414
- [ ] **WLD 2.4** Scene team and field avatars (3 tests): WLD-32, WLD-33
- [ ] **WLD 2.5** Entity ids and the scene entity (3 tests): WLD-39, WLD-401, WLD-356
- [ ] **WLD 2.6** Movement, position and the speed check (5 tests): WLD-47, WLD-48, WLD-51, WLD-54, WLD-415
- [ ] **WLD 2.7** Sight: appear and disappear (4 tests): WLD-55, WLD-59, WLD-62
- [ ] **WLD 2.8** Sight: rooms, eye points and group vision types (2 tests): WLD-66, WLD-67
- [ ] **WLD 2.9** Entity authority and combat invocation forwarding (1 test): WLD-72
- [ ] **WLD 2.10** Areas, scene unlocks and forces (8 tests): WLD-74, WLD-78, WLD-409, WLD-417
- [ ] **WLD 2.11** Weather and climate (7 tests): WLD-80, WLD-81, WLD-398, WLD-86, WLD-423
- [ ] **WLD 2.12** Game time (2 tests): WLD-92, WLD-94
- [ ] **WLD 2.13** Scene tags, level tags and terrain reloads (2 tests): WLD-96, WLD-97
- [ ] **WLD 2.14** Cutscenes and avatar routes (2 tests): WLD-101, WLD-103
- [ ] **WLD 3.1** Group loading and unloading (12 tests): WLD-107, WLD-109, WLD-111, WLD-112, WLD-114, WLD-116, WLD-119, WLD-120, WLD-121, WLD-122, WLD-108, WLD-106
- [ ] **WLD 3.2** Suites and flow groups (6 tests): WLD-124, WLD-125, WLD-126, WLD-128, WLD-129
- [ ] **WLD 3.3** Triggers, events, variables and timers (3 tests): WLD-130, WLD-134, WLD-135
- [ ] **WLD 3.4** Regions (4 tests): WLD-136, WLD-137, WLD-140, WLD-138
- [ ] **WLD 3.5** Group members, tides and pool tides (6 tests): WLD-141, WLD-142, WLD-143, WLD-145
- [ ] **WLD 3.6** Group persistence and dead groups (4 tests): WLD-146, WLD-147, WLD-148, WLD-149
- [ ] **WLD 3.7** Pattern groups (1 test): WLD-150
- [ ] **WLD 3.8** Client-driven group events (3 tests): WLD-151, WLD-152, WLD-153
- [ ] **WLD 3.9** ScriptLib core (1 test): WLD-158
- [ ] **WLD 3.10** ScriptLib: groups, variables and suites (1 test): WLD-164
- [ ] **WLD 3.13** ScriptLib: scene, weather, time and cutscenes (1 test): WLD-175
- [ ] **WLD 3.14** ScriptLib: players, chains and challenges (1 test): WLD-186
- [ ] **WLD 3.15** ScriptLib: gadgets and gadget controllers (9 tests): WLD-190, WLD-191, WLD-192, WLD-197, WLD-198, WLD-199, WLD-200, WLD-201, WLD-195
- [ ] **WLD 3.16** ScriptLib: monsters and tides (3 tests): WLD-207, WLD-208
- [ ] **WLD 4.1** Gadget spawn, state and interaction (8 tests): WLD-209, WLD-211, WLD-212, WLD-216, WLD-370, WLD-219
- [ ] **WLD 4.2** Chests and search points (15 tests): WLD-222, WLD-223, WLD-224, WLD-225, WLD-226, WLD-227, WLD-229, WLD-230
- [ ] **WLD 4.3** Ley line blossoms, boss chests and general rewards (5 tests): WLD-234, WLD-236
- [ ] **WLD 4.4** Gathering, trees and ore (5 tests): WLD-244, WLD-416, WLD-247, WLD-249, WLD-250
- [ ] **WLD 4.5** Ground drops and energy particles (6 tests): WLD-253, WLD-254, WLD-255, WLD-256, WLD-257, WLD-252
- [ ] **WLD 4.6** Client gadgets, ability gadgets and weapons (8 tests): WLD-261, WLD-264, WLD-265, WLD-266, WLD-371, WLD-267
- [ ] **WLD 4.7** Platforms, routes and seelies (11 tests): WLD-271, WLD-272, WLD-273, WLD-274, WLD-277, WLD-278, WLD-275
- [ ] **WLD 4.8** Worktops (3 tests): WLD-280, WLD-282
- [ ] **WLD 4.9** Gadget persistence (1 test): WLD-283
- [ ] **WLD 4.10** Env animals (13 tests): WLD-284, WLD-285, WLD-286
- [ ] **WLD 4.12** Vehicles (5 tests): WLD-291, WLD-294, WLD-295, WLD-424, WLD-400
- [ ] **WLD 5.1** Monster spawn, names and levels (7 tests): WLD-298, WLD-372, WLD-373, WLD-301, WLD-304, WLD-429, WLD-430, WLD-431, WLD-306
- [ ] **WLD 5.3** Monster death and drops (9 tests): WLD-311, WLD-312, WLD-314, WLD-317, WLD-318, WLD-319, WLD-411, WLD-315, WLD-433
- [ ] **WLD 5.5** NPCs (1 test): WLD-322
- [ ] **WLD 6.1** Galleries (timed minigames) (2 tests): WLD-328, WLD-334, WLD-418
- [ ] **WLD 6.3** Multistage plays (10 tests): WLD-345, WLD-387, WLD-419, WLD-383
- [ ] **WLD 6.4** Seal battles (1 test): WLD-392
- [ ] **WLD 6.5** Scene play battles (9 tests): WLD-352, WLD-413, WLD-420
- [ ] **CMB 7.1** Fight properties and the attributes page (2 tests): CMB-1, CMB-3, CMB-7
- [ ] **CMB 7.2** HP changes, healing, guards and godmode (3 tests): CMB-13, CMB-14, CMB-174
- [ ] **CMB 7.4** Server damage recompute (2 tests): CMB-26, CMB-30
- [ ] **CMB 7.5** Kills, deaths and life state (2 tests): CMB-36, CMB-40, CMB-176
- [ ] **CMB 7.7** Fall damage (1 test): CMB-46, CMB-47
- [ ] **CMB 7.9** Stamina (3 tests): CMB-57, CMB-59, CMB-60
- [ ] **CMB 7.11** HP debts (Bond of Life) (3 tests): CMB-69, CMB-70, CMB-72
- [ ] **CMB 7.12** Elemental auras and reactions (1 test): CMB-74
- [ ] **CMB 7.15** Skill cooldowns and share cooldowns (7 tests): CMB-82, CMB-83, CMB-84, CMB-153
- [ ] **CMB 7.16** Fight statistics (3 tests): CMB-85, CMB-86
- [ ] **CMB 7.17** Ability runtime: instances, grants and embryos (9 tests): CMB-88, CMB-91, CMB-95, CMB-166, CMB-169, CMB-97, CMB-98, CMB-178
- [ ] **CMB 7.18** Ability actions and values (8 tests): CMB-104, CMB-105, CMB-111, CMB-112, CMB-173
- [ ] **CMB 7.19** Climate meters, weather and Snezhnaya frigid (6 tests): CMB-114, CMB-115, CMB-116
- [ ] **CMB 7.20** Ability ScriptLib bindings (2 tests): CMB-117, CMB-118, CMB-119
- [ ] **DUN 8.1** Group challenges: start, banners, timers and view (2 tests): DUN-1, DUN-3, DUN-5
- [ ] **DUN 8.2** Group challenge conditions (5 tests): DUN-7, DUN-9, DUN-10, DUN-11, DUN-12, DUN-77, DUN-78
- [ ] **DUN 8.3** Father and child challenges (3 tests): DUN-13, DUN-14, DUN-15, DUN-111
- [ ] **DUN 8.4** Challenge records (1 test): DUN-16
- [ ] **DUN 8.5** Domain entrances and the entry panel (1 test): DUN-17, DUN-18
- [ ] **DUN 8.8** Dungeon instances, levels and pass rules (1 test): DUN-31, DUN-32, DUN-89, DUN-114
- [ ] **DUN 8.11** Reward tree (statue) claims (2 tests): DUN-44
- [ ] **DUN 8.12** Co-op domains: candidate teams (4 tests): DUN-46, DUN-49, DUN-50
- [ ] **DUN 8.13** Persistent dungeons (1 test): DUN-51
- [ ] **DUN 8.14** Spiral Abyss: schedule, menu and records (13 tests): DUN-53, DUN-54, DUN-102, DUN-55, DUN-115
- [ ] **DUN 8.15** Spiral Abyss: teams, entry and blessings (1 test): DUN-59, DUN-60
- [ ] **DUN 8.16** Spiral Abyss: chamber runtime (1 test): DUN-62, DUN-63, DUN-64, DUN-66
- [ ] **DUN 8.17** Spiral Abyss: settle, stars and rewards (3 tests): DUN-68, DUN-70, DUN-107
- [ ] **QST 9.1** The quest lifecycle: accept, start, finish, fail, cancel, rollback (15 tests): QST-3, QST-9, QST-10, QST-314, QST-13, QST-18, QST-16, QST-297, QST-5
- [ ] **QST 9.2** The quest log, variables and quest notifies (12 tests): QST-20, QST-22, QST-296, QST-27, QST-28, QST-29, QST-311, QST-312
- [ ] **QST 9.3** Accept conditions (1 test): QST-32, QST-261
- [ ] **QST 9.4** Quest objectives (contents) (6 tests): QST-42, QST-44, QST-47, QST-50, QST-212, QST-54, QST-55, QST-248, QST-216
- [ ] **QST 9.5** Quest effects (execs) (15 tests): QST-217, QST-62, QST-219, QST-64, QST-68, QST-69, QST-70, QST-74, QST-75, QST-222, QST-77, QST-71
- [ ] **QST 9.6** Quest entities, quest teleports and world routes (6 tests): QST-79, QST-81, QST-82, QST-84
- [ ] **QST 9.7** The startability gate and quest accept data (96 tests): QST-87, QST-88, QST-224, QST-225, QST-286, QST-91, QST-92, QST-93, QST-94, QST-276, QST-278, QST-280, QST-284, QST-285, QST-299
- [ ] **QST 9.8** NPC talks (4 tests): QST-97, QST-99, QST-100, QST-257, QST-294
- [ ] **QST 9.9** Bargains (3 tests): QST-103, QST-104, QST-105
- [ ] **QST 9.10** Item giving (4 tests): QST-106, QST-107, QST-108
- [ ] **QST 9.11** Sumeru deduction pages (2 tests): QST-110, QST-111
- [ ] **QST 9.12** Quest renames (1 test): QST-112
- [ ] **QST 9.13** Daily commissions (3 tests): QST-117, QST-120, QST-275
- [ ] **QST 9.16** Story co-op (hangouts) (7 tests): QST-130, QST-135, QST-232, QST-134, QST-298
- [ ] **QST 9.14** Encounter points (4 tests): QST-123, QST-125, QST-231
- [ ] **QST 9.15** Random tasks (2 tests): QST-128
- [ ] **QST 9.17** Story quests and story keys (1 test): QST-136
- [ ] **QST 9.19** Client-reported watchers (1 test): QST-147
- [ ] **QST 9.22** Watcher triggers: items, logins, world level and quests (2 tests): QST-165, QST-239
- [ ] **QST 9.27** The Archive (codex) (4 tests): QST-190, QST-194, QST-268, QST-293
- [ ] **FEA 10.1** Wishes (7 tests): FEA-15, FEA-17, FEA-19
- [ ] **FEA 10.4** Top-up and recharge (1 test): FEA-295
- [ ] **FEA 10.5** Mail (4 tests): FEA-71, FEA-74, FEA-76, FEA-77
- [ ] **FEA 10.6** Friends, profiles and private chat (9 tests): FEA-82, FEA-84, FEA-91, FEA-93, FEA-96, FEA-95
- [ ] **FEA 10.7** Cooking, processing, forging and crafting (5 tests): FEA-100, FEA-101, FEA-300, FEA-302, FEA-119, FEA-405
- [ ] **FEA 10.8** Statues of the Seven (2 tests): FEA-122, FEA-127
- [ ] **FEA 10.9** Ley line blossoms (2 tests): FEA-129, FEA-134, FEA-132
- [ ] **FEA 10.11** Exploration progress and the Adventurer's Handbook (5 tests): FEA-149, FEA-304, FEA-370
- [ ] **FEA 10.12** City reputation, requests and bounties (Natlan and Inazuma bounties) (4 tests): FEA-167, FEA-162, FEA-353
- [ ] **FEA 10.13** Tribal reputation (Natlan) (6 tests): FEA-169, FEA-315, PRO-97
- [ ] **FEA 10.14** Aranara, group link bundles, region search and death zones (5 tests): FEA-176, FEA-172, FEA-173
- [ ] **FEA 10.16** Gadgets (widgets) (21 tests): FEA-183, FEA-185, FEA-191, FEA-196, FEA-201, FEA-204, FEA-205, FEA-321, FEA-322, FEA-372, FEA-385
- [ ] **FEA 10.17** Matching and drafts (13 tests): FEA-218, FEA-330, FEA-215, FEA-380, FEA-386
- [ ] **FEA 10.19** The activity calendar and the events menu (1 test): FEA-240
- [ ] **FEA 10.21** Activity domains: effigy, slab loop, char amusement and mist trial (5 tests): FEA-250, FEA-254, FEA-367, FEA-368
- [ ] **FEA 10.22** Open-world activities (29 tests): FEA-257, FEA-265, FEA-273, FEA-281, FEA-356, FEA-359, FEA-362, FEA-365, FEA-285
- [ ] **HOM 11.1** Unlocking the pot and choosing the first realm (1 test): HOM-110
- [ ] **HOM 11.3** Realm layouts, rooms and scenes (1 test): HOM-20
- [ ] **HOM 11.7** Companions, animals and the teapot spirit (1 test): HOM-109
- [ ] **HOM 11.8** Gardening (1 test): HOM-46
- [ ] **HOM 11.10** Picture frames and custom furniture (1 test): HOM-111
- [ ] **HOM 11.12** Visitors (1 test): HOM-90
- [ ] **HOM 11.15** Home galleries and group records (8 tests): HOM-81
- [ ] **HOM 11.16** Home achievements and handbook targets (1 test): HOM-97
- [ ] **GCG 12.1** Unlocking the card game and Invokation level (2 tests): GCG-3
- [ ] **GCG 12.4** Starting a duel (7 tests): GCG-102, GCG-103, GCG-106
- [ ] **GCG 12.10** Duel rules engine (3 tests): GCG-57
- [ ] **MP 13.1** Co-op availability and the co-op screen (9 tests): MP-1, MP-2, MP-6
- [ ] **MP 13.2** Applying, accepting and joining a world (8 tests): MP-10, MP-12, MP-14, MP-18, MP-59, MP-73, MP-74
- [ ] **MP 13.4** Leaving, kicking and the dissolve (3 tests): MP-27, MP-28, MP-32
- [ ] **MP 13.6** Co-op matching (2 tests): MP-41
- [ ] **MP 13.7** Region services in multi (6 tests): MP-43, MP-45, MP-46, MP-47, MP-48, MP-49, MP-50, MP-51, MP-52, MP-53, MP-54, MP-55, MP-56, MP-57, MP-68, MP-69
- [ ] **PLT 14.1** The client patch (48 tests): PLT-1, PLT-238, PLT-3, PLT-4, PLT-5, PLT-6, PLT-7, PLT-8, PLT-9, PLT-10, PLT-11, PLT-320, PLT-322, PLT-325
- [ ] **PLT 14.2** Keys and crypto (2 tests): PLT-14, PLT-18
- [ ] **PLT 14.3** Accounts and the account login (10 tests): PLT-239, PLT-240, PLT-22, PLT-24, PLT-26, PLT-27, PLT-28, PLT-241, PLT-30, PLT-31, PLT-34, PLT-38, PLT-323, PLT-324, PLT-331
- [ ] **PLT 14.4** SDK web endpoints (7 tests): PLT-40, PLT-247, PLT-248, PLT-249, PLT-45, PLT-46, PLT-47, PLT-316, PLT-361
- [ ] **PLT 14.6** KCP (6 tests): PLT-62, PLT-64, PLT-65, PLT-66, PLT-251, PLT-254
- [ ] **PLT 14.7** Gate sessions: frames, keys, version and limits (3 tests): PLT-73, PLT-75, PLT-83, PLT-84, PLT-313
- [ ] **PLT 14.8** Gate login, routing and kicks (4 tests): PLT-87, PLT-255, PLT-256, PLT-257, PLT-258, PLT-90, PLT-95, PLT-97
- [ ] **PLT 14.9** Node: the region registry and login arbitration (12 tests): PLT-100, PLT-102, PLT-107, PLT-109, PLT-317, PLT-364, PLT-367
- [ ] **PLT 14.10** Dbgate: the region's database door (5 tests): PLT-111, PLT-116, PLT-117, PLT-118, PLT-119
- [ ] **PLT 14.11** Storage backends and the save blob (3 tests): PLT-125
- [ ] **PLT 14.13** The gate to game tunnel (2 tests): PLT-143
- [ ] **PLT 14.14** Game engine core: ECS, signals, timers and persistence (2 tests): PLT-151, PLT-263
- [ ] **PLT 14.15** The Lua VM (4 tests): PLT-157, PLT-161, PLT-160, PLT-164
- [ ] **PLT 14.16** The resource pack (4 tests): PLT-165, PLT-167, PLT-176
- [ ] **PLT 14.17** The protocol toolchain and client versions (4 tests): PLT-188, PLT-190, PLT-191, PLT-371
- [ ] **PLT 14.18** Shared types (1 test): PLT-196
- [ ] **PLT 14.19** Operator tools: admin API and CLI (7 tests): PLT-201, PLT-204, PLT-291, PLT-295, PLT-206, PLT-318, PLT-319, PLT-214, PLT-215, PLT-216, PLT-368 (its checks need the leaf layout of 096)
- [ ] **PLT 14.20** Server bootstrap: config, logging, metrics and shutdown (3 tests): PLT-217, PLT-218, PLT-220
- [ ] **PLT 14.21** The all-in-one binary and the plugin facade (4 tests): PLT-225, PLT-226, PLT-227
- [ ] **PLT 14.22** Containers, deployment and CI (17 tests): PLT-228, PLT-229, PLT-230, PLT-231, PLT-232, PLT-307, PLT-233, PLT-234, PLT-236, PLT-237, PLT-315, PLT-362
- [ ] **PLT 14.23** Server plugins (35 tests): PLT-332, PLT-333, PLT-339, PLT-326, PLT-327, PLT-328, PLT-330, PLT-334, PLT-335, PLT-336, PLT-337, PLT-340, PLT-341, PLT-343, PLT-344, PLT-345, PLT-346, PLT-347, PLT-350, PLT-351, PLT-352, PLT-353, PLT-354, PLT-355, PLT-359 (its check in a terminal), PLT-360 (its check in a terminal)
- [ ] **PRO 15.1** Codec crate and generator (3 tests): PRO-8, PRO-15
- [ ] **PRO 15.2** Session and login (1 test): PRO-18
- [ ] **PRO 15.3** Scene entry and transfer (1 test): PRO-26
- [ ] **PRO 15.4** Entities, AI and movement (2 tests): PRO-36, PRO-37
- [ ] **PRO 15.7** Party and avatars (1 test): PRO-56
- [ ] **PRO 15.12** Quests, talks, watchers and the codex (7 tests): PRO-87, PRO-89, PRO-92, PRO-164, PRO-324, PRO-330, PRO-331
- [ ] **PRO 15.13** Map, exploration, reputation and commissions (2 tests): PRO-168, PRO-167
- [ ] **PRO 15.14** Gadget wheel and portable waypoints (2 tests): PRO-104
- [ ] **PRO 15.15** Dungeons, tower and matching (5 tests): PRO-113
- [ ] **PRO 15.17** Shops, wishes, battle pass and top-up (1 test): PRO-122

## 4. Blocked and waiting

Bugs are in section 1. Blocked is data or a path we cannot obtain, with the reason: human
decisions, prerequisites, then server data (079 entry titles). Waiting is obtainable and
queued: builds, client recovery by method, hosts, then server data.

### Blocked

- [ ] human decision (007 open question 2's undecided parts: an `optional` selector, the oneof shapes, a non-bytes payload, a second payload's origin number, a command's undeliverable raw payload): PLT-185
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
- [ ] prerequisite (Miliastra Wonderland pages need `GetBeyond*InfoReq`, PRO-327): ACC-362 (test), FEA-421 (test), FEA-422 (test), FEA-424 (test)
- [ ] prerequisite (no Wonderland lobby is served: Beyond halls unanswered, PRO-327): FEA-413 (test)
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
- [ ] prerequisite (Theater Mechanicus domain 7001 is a limited event play whose waves need route-bound pool tides, not built for a one-off event): WLD-348 (test), WLD-387 (test)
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
- [ ] prerequisite (no tower defense level opens: PRO-335 refuses the entry): PRO-336 (test)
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
- [ ] build (a server debug log of each hit's client number beside both creatures' fight props, levels and attack site, which only the server holds; then record a 7.2 session of hits for the golden test, 043 12-06): CMB-31
- [ ] build (the run the `ABC` page's start and pick ask for with `GCGAutoBattleCardChooseReq`, 7.2 7097, refused `FEATURE_CLOSED` until then; what follows it is server data, 079 "Automatic Artistry runs", 074 12-09): GCG-65 (test), PRO-319 (test)
- [ ] build (a live pack with `BinOutput/Scene/LevelLayout` from the 7.2 client data, block `min` and `max` renamed from `cityDeltaOffset` and `cityDeltaRotation`: one is built and goes live with the next pack swap, 045 12-06): CMB-109 (test)

- [ ] client recovery (IDA: the 7.2 artifact set entry's list at 14; the weapon entry's availability rule, sent as `NONE`; which screen sends the 1901/989 weapon variants, 056 12-06): ACC-177 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the enter step runs on a console-spawned `AirflowField` and passes every 2 s, but sends `WatcherEventTypeNotify` type 5 only while the watcher trigger table holds type 5; read that table's keys (+0x38 of the global at +0xA9C0) while 1026 is listed, 009 12-06, request noted for lane B 12-06): QST-151 (test)
- [ ] client recovery (a runtime read of the 7.2 client in scene 9: at the Golden Apple spot after 4006809 sets scene tag 1015, list the loaded scenes and root objects named `DreamIsland*`; none for the `PP02` quadrant means 7.2 lacks its block. Tags 1036 to 1043 are client-computed from the `DI_` tags and need no server, 009 12-04; request noted for lane D 12-06): WLD-179 (test)
- [ ] client recovery (a runtime read of the 7.2 client in dungeon 1139, scene 20134 (`Level_DreamIsland_Mona01`): trace RVA 0x15A268890 (`SceneManager.LoadSceneAsyncNameIndexInternal`) during the entry and, standing at the born point, list `SceneManager.GetSceneAt` (0x15A268830) up to `sceneCount` (0x15A2687F0) with their root objects, and read the game log for a failed level load; then the same in dungeon 1140, scene 20136 (`Level_DreamIsland_Mona02`, default tag 1065 `DI_Mona01`), for comparison. The server owes nothing: 20134 has no scene tag in 3.4 or 7.2, no level config but its own, no map layer row, and the enter notify carries what official sets. No level loaded means the 7.2 install lacks it and the dungeon is blocked, 034 12-04; trace the three by address, they are not RVAs; request noted for lane D 12-06): ACC-222 (test), QST-108 (test)
- [ ] client recovery (a runtime read of the 7.2 client: after finishing main 10005 and a relog, open the Archive's story list and the quest review, tracing RVAs 0x75B44C0 and 0x75BACC0 (codex quest page setup and update), 0xE587500 (review V2 setup), 0x77216F0 and 0x7722F80 (review setup and update); read which list holds 10005, 058 12-04; noted for lane B 12-06): QST-21 (test)
- [ ] client recovery (IDA: the listeners of the 7.2 client's area level change event; the getter, its refresh triggers and the reaction level owner rule are read, 045 12-06): CMB-33 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 cmd ids of the other UGC dungeon editor requests and replies, whose shapes a static read cannot tell apart, 009 12-03; noted for lane C 12-06): FEA-222 (test)
- [ ] client recovery (a runtime read of the 7.2 client: a gate trace of an invoke on one of the 7.2 ability types 044 Progress 12-06 leaves to a guess: 22 with no unique class and the plain lists of five reworked 3.4 classes; 116 types recovered from the client's member visitors): CMB-101 (test)
- [ ] client recovery (IDA: the post-3.4 exec states: the 7.2 scenery notify is cmd 7226 with the state at 12, but which of the entry's uint32s at 5 and 3 is the scenery is unread; the weapon mode is likely the 7.2-only bool of `Weapon` at 5 and `SceneWeaponInfo` at 10, unconfirmed; holy soil and events items have no matched message, 059 12-06): QST-77 (test), QST-102 (test)
- [ ] client recovery (a runtime read of the 7.2 client: what Frostbite's shown token `ABC_ATK_DOWN` should hold while its stacks sit in `LIFE`; the card info proxy reads only 1003, 076 12-03): GCG-65 (test)

- [ ] client recovery (a runtime read of the 7.2 client: the arguments and result of the override row lookup 0x1476FD920 at the Eye of the Storm of 133002114, which gets the named bar, and of 133001112, which does not; the boss flag has no other writer, 049 Progress 12-06, noted for lane C 12-06): WLD-300
- [ ] client recovery (IDA: the Wonderland play messages main lacks, with those plays): QST-145 (test)
- [ ] client recovery (a runtime read of the 7.2 client: walking, sprinting, a party swap and a co-op domain send no `AvatarChangeAnimHashReq` (12-06 trace); its move step sender runs only while its component's mode flag +0x224 is set, so trace the builder, RVA 0xBDB6C30, during an avatar route (`MoveAvatarByPointArray`, WLD-183's region), 009 12-06; request noted for lane B 12-06): ACC-297 (test)
- [ ] client recovery (a runtime read of the 7.2 client: what sends `EntityChangeAnimHashReq` 7280, the entity id form of ACC-297's request, 089 12-09): ACC-354 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which page plays a video through `MonoCriwareNetworkStreamingVideoUIPlayer` and sends `GetStreamingVideoUrlReq` 27510, 089 12-09): ACC-385 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which of its own gadget data leaves gadget 70350082 without an interaction component; lane A24's read found none on any 70350082 gadget, while chests carrying the same 0x68 row flag build one; read which components the client builds for 70350092 (same gadget config, other prefab hash) and for an operator sharing 70350082's prefab hash, such as flight gear operator 70291141, C-27, 047 12-06; the checks run meanwhile through `worktop @<uid> 102001 177`): DUN-14 (test), DUN-15 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the challenge side panel (`MonoLevelChallengeSide`) is built through the HUD context's prefab plugin (`DBNPCIDONFA`+0x298), null in A-38's run though the child text resolves and the side module holds root 666; only the context's `SetupView` (RVA 0x1365EA00) sets it, from its view (+0x10), so during a sandworm run trace `SetupView` and read the context's +0x10, +0x290 and +0x298, 047 12-06; request noted for lane A 12-06): DUN-14 (test)
- [ ] client recovery (a runtime read of the 7.2 client: trace RVAs 0x12BF8040 (the Leave Domain handler) and 0x13A39630 (the dungeon quit; in domain 5008 one call per press, 009 12-06) while picking Leave Domain in dungeon 10001, and read the quit's first test (0x8287380, hot, so from inside the quit); a char master row sends `PlayerQuitDungeonReq` once the quit runs, so no call means the pause menu never reaches it; request noted for lane C 12-06): DUN-85 (test)
- [ ] client recovery (a runtime read of the 7.2 client: how the duel page shows a side's reserve from `GCGPlayerField.waiting_list`, an entry, a defeated character leaving the zone and a side with no character on stage until its pick; the duel's PVE info panel carries a reinforcement tip, `MonoGcgUIActiveProxyPveInfo.PveTipsReinforce`, the read noted for lane C 12-06): GCG-16 (test), GCG-103 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the page that sends `ActivityTakeWatcherRewardBatchReq` (24101), R12-1; 5177's page claims its one watcher alone, FEA-337): FEA-338 (test)
- [ ] client recovery (a runtime read of the 7.2 client: each Mitya and five-star weapon prefab from `GachaShowPanel_A309` rendered in the 7.2 client; noted for lane A 12-06): FEA-7
- [ ] client recovery (static: the 7.3 cmd ids of the retcode-only replies and same-shaped pairs on the login path, among them `SetPlayerBornDataRsp`, `DoSetPlayerBornDataNotify` and the avatar fight prop pair): PLT-371
- [ ] client recovery (static: the page that sends `GetShopBatchReq`): FEA-420 (test)
- [ ] client recovery (static: which 7.2 quest's client Lua calls `ActorUtils.FinishQuestWithParam`, the 4942 sender): QST-310 (test)
- [ ] client recovery (static: which 7.2 talk carries a change scene tag action, the only 9987 sender): WLD-434 (test)
- [ ] client recovery (a runtime read of the 7.2 client: quest 7030's talk action 535 carries sceneTagId 2143, which must sit at config +0x60 for field 6 to be the tag): WLD-434 (test)
- [ ] client recovery (static: which of the quest module's six retcode-only replies is SceneChangeTagRsp): WLD-434 (test)
- [ ] client recovery (static: which 7.2 avatar or gadget drives the scan manager that sends 8727): FEA-431 (test)
- [ ] client recovery (static: which 7.2 UI sends 5776): PRO-332 (test)
- [ ] client recovery (static: which 7.2 UI sends 24777): PRO-333 (test)
- [ ] client recovery (static: which 7.2 UI sends 7120): PRO-334 (test)
- [ ] client recovery (IDA: 7.2 name map keys the values cannot place, 018's "Entries server plans need"; the dump's shared member names place none of them, 018 Progress 12-06): PLT-287
- [ ] client recovery (a runtime read of the 7.2 client: the command a running hide and seek play's leave flow sends, `PlayerGetForceQuitBanInfoReq`; no static candidate is left, 009 12-03; noted for lane C 12-06, needs a second player): FEA-331 (test)
- [ ] client recovery (a runtime read of the 7.2 client: Imaginarium Theater, live traces in 082: whether 20463 (check end) ends the run with 20120, what the run fields 8, 446 and 555 mean, what official does on the event page's Continue Combat (25643) and End Challenge (8423), built as agent picks, what official ends `WAIT_ALL_FINISH` on, whether the run's field 1 is the rounds won or a difficulty id, and the reward dialog's row ids, claimable rows and taken lists, 082 open questions 4, 9, 10 and 35; noted for lane C 12-06): FUT-11
- [ ] client recovery (a runtime read of the 7.2 client: Stygian Onslaught request-reply pairs and the exit dialog's 158 and 6042 behind the fight context 21710, 083 open questions 2, 9 and 14 with the live trace in 14; the detail's records are sent since the records round, the unlock value's timing within a season is server data; noted for lane C 12-06): FUT-12
- [ ] client recovery (a runtime read of the 7.2 client: Stygian Onslaught request-reply pairs, the boss's dungeon, and the exit dialog's 158 and 6042 behind the fight context 21710, 083 open questions 2, 9 and 14 with the live trace in 14; the detail's records are sent since the records round, the unlock value since the unlock round, counting past seasons' clears since wave 2, this season's from the next (whether they count at once is still server data); noted for lane C 12-06): FUT-12
- [ ] client recovery (a runtime read of the 7.2 client: what `GCGSettleNotify`'s Automatic Artistry detail, 7.2 1843, holds in its two uint32s at 1 and 3, read only by the client's scripts; the settle carries none): GCG-65 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which brief fields the V2 page the 7.2 Reunion icon opens reads (the 3.4 page opens only from the events overview's entry, 084 12-06), whether a Reunion Gifts task's button claims its EXP and 7064 answers 6352, and the V2 request ids other than Reunion Gifts' (first gift, privilege info, video, 29902), 084): FUT-13
- [ ] client recovery (a runtime read of the 7.2 client: which brief fields the V2 page the 7.2 Reunion icon opens reads (the 3.4 page opens only from the events overview's entry, 084 12-06), 084 open question 1): DUN-96 (test), WLD-397 (test)
- [ ] client recovery (a runtime read of the 7.2 client: where the V2 page the icon opens (Region, Quest, Avatar and Beyond tabs) reads the V2 watchers' progress from, 084 12-06 and open question 2): QST-145 (test)
- [ ] client recovery (a runtime read of the 7.2 client: whether it boards a saurian through the vehicle interact world-gadget hears; request noted for lane D 12-06): QST-59 (test), QST-286 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which of `EvtBeingHealedNotify`'s floats at 9 and 12 the heal number shows; both reach the healed and caster events unchanged and no direct caller reads either getter, 043 12-06; heal a full HP teammate, where ours sends 0 at 9 and the amount at 12; request noted for lane B 12-06): CMB-174 (test)
- [ ] client recovery (a runtime read of the 7.2 client: only the client's scripts reach the getters of `GetCityReputationMapInfoRsp` bools 2, 3 and 10, 009 12-04; live trace 11-28: the map does not call them; the page trace noted for lane D 12-06): PRO-97
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 tank config of 373604: its capacity is the wiki's three, `Fishtank.json` unreadable in the dump; asked of lane D 12-06): HOM-56 (test)
- [ ] client recovery (a runtime read of the 7.2 client: the 7.2 tank config of 373604: its born map, water height, fish scale and pose, `Fishtank.json` unreadable in the dump; asked of lane D 12-06): HOM-56 (test)
- [ ] client recovery (a runtime read of the 7.2 client: when it sends a vehicle move in `MOTION_DESTROY_VEHICLE`, 048 12-03; asked of lane B 12-06): WLD-421 (test)
- [ ] client recovery (a runtime read of the 7.2 client: which bar a saurian's `Auto` `ChangePhlogiston` spend lowers, the rider's or its own, 045 12-03; asked of lane B 12-06): ACC-305
- [ ] client recovery (the Snezhnaya train curves, which no pack carries yet: the 7.2 client's LevelDesign curves written to `BinOutput/LevelDesign/SnezhnayaTrainCurves.json`, which the server reads; statically still unread: what a route line holds and which overall column is the called train, 045 "Snezhnaya trains"; the curve dump asked of lane B 12-06): CMB-173 (test)
- [ ] client recovery (the 7.2 client's `Quest/Share/Q75145ShareConfig.lua`, which the live pack lacks: 7514502's transmit point 1, 059 12-04; whether the client loads it at all asked of lane C 12-06): QST-82 (test)
- [ ] client recovery (IDA: the name and reply of 7.2 cmd 4804, which the gate drops as
  undecodable; the event page sends it on opening the banner tabs of 5353, 5354, 5356 and 5099,
  a schedule id at 4, a `uint32` at 10 and a `uint64` at 15, 081 "Activities" 30, 12-06): PRO-131
- [ ] host (a Windows machine or VM): ACC-363 (test)
- [ ] prerequisite (no 3.4 or 7.2 schedule row sets a commemorative reward): DUN-115 (test)
- [ ] server data (079 "Access card upgrades"): ACC-200 (test)
- [ ] server data (079 "Activity schedules and conditions", all but the pack's 14 schedules and 1,147 conds): QST-35 (test), QST-65 (test), FEA-224, PLT-271, PLT-288, PRO-127, WLD-408 (test)
- [ ] server data (079 "Anecdote states and refresh"): QST-102 (test), QST-301 (test)
- [ ] server data (079 "Artifact stat weights"): ACC-121, PLT-273
- [ ] server data (079 "Avatar rename mails"): ACC-175
- [ ] server data (079 "Avatar extra props"): ACC-299 (test)
- [ ] server data (079 "Automatic Artistry runs"): GCG-30 (test), GCG-65 (test), PRO-319 (test)
- [ ] server data (079 "Battle pass reward plans", all but schedule 7200's plan): FEA-51, FEA-53 (test), PLT-267
- [ ] server data (079 "Battle pass seasons"): FEA-43, FEA-46
- [ ] server data (079 "Boss and blossom chests": the drop rows): WLD-233, WLD-239, DUN-44 (the weekly bosses newer than 3.4), FEA-132
- [ ] server data (079 "Card game card count limits": the rows of cards newer than the table): PLT-279 (test)
- [ ] server data (079 "Chest drop fields in group scripts", all but the pack's 1,175 fixed chests): WLD-224
- [ ] server data (079 "Chest drop tags", official rows for the seed's tags and the tags newer than official 4.0 data): WLD-222
- [ ] server data (079 "Codex capture and fish counts"): QST-241 (test)
- [ ] server data (079 "Coop point ends and quest coop points", the quests' `coopPointList` of the hangouts newer than 3.4 but 19058, 19075, 19093, 19152, 19153, 19158, 19180 and 19184, and the ends of 26 of the 114 points newer than 3.4, 12-04): QST-232, QST-134
- [ ] server data (079 "Daily commission pools", the tags and conds of the 165 tasks newer than 3.4 and the weights of four, 12-04): QST-114, PLT-270
- [ ] server data (079 "Death zone and regional play configs"): FEA-176
- [ ] server data (079 "Drop landing and spread constants"): WLD-252
- [ ] server data (079 "Drop trees", the trees newer than official 4.0 data): WLD-222
- [ ] server data (079 "Drop trees"), server data (079 "Chest drop tags"), server data (079 "Monster drop tags"), server data (079 "Subfield drops"): PLT-264
- [ ] server data (079 "Dungeon first pass rewards", 7.2-only dungeons 7201 to 7203): ACC-204
- [ ] server data (079 "Dungeon strengthen points", for dungeons newer than 3.4 but 148, 152, 155, 162, 168, 172, 175, 2017, 3665, 3666, 3668, 3670, 3689 to 3694, 4457, 4487, 4493, 4513, 4662, 4667, 4668, 4686, 4690, 4691, 4694, 4697, 4698, 4702, 4705, 4706, 4718, 5021 and 5025, 12-04): DUN-41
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
- [ ] server data (079 "Gadget and monster controllers"): WLD-195, CMB-112, PLT-276, CMB-162, QST-286 (test)
- [ ] server data (079 "Gadget play configs"): WLD-202 (test)
- [ ] server data (079 "Gallery and activity ability groups", the 335 of the 575 gallery names the pack does not define): WLD-331
- [ ] server data (079 "Gameplay recommendation config": the skill orders, the artifact sets and the weapons of 55 of the 124 avatars, 12-05): ACC-177 (test)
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
- [ ] server data (079 "Offering gadget ids"): FEA-140 (test)
- [ ] server data (079 "Pari search hint gadgets"): FEA-173 (test)
- [ ] server data (079 "Phlogiston wind refill": the 7.2 client applies none of an `Add` tick): ACC-305 (test)
- [ ] server data (079 "Photo positions of later photo activities"): FEA-397
- [ ] server data (079 "Platform exclusive gliders", gliders newer than 3.4): ACC-285
- [ ] server data (079 "Platform exclusive weapon affixes", weapons newer than 3.4): CMB-153
- [ ] server data (079 "Post-3.4 ScriptLib and region behaviour"): WLD-138, WLD-159 (test), WLD-364
- [ ] server data (079 "Post-3.4 quest, talk and watcher server types"): QST-39 (test), QST-59 (test), QST-76 (test), QST-221 (test), QST-77 (test), QST-102 (test), QST-145 (test), QST-286 (test), QST-71
- [ ] server data (079 "Quest accept data"): QST-36 (test), QST-40, QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87 (test), QST-95, QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), PLT-174, PRO-96 (test)
- [ ] server data (079 "Quest accept data"): WLD-334, QST-36 (test), QST-40 (test), QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87 (test), QST-95, QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), PLT-174, PRO-96 (test)
- [ ] server data (079 "Quest accept data"): WLD-334, QST-36 (test), QST-40, QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87 (test), QST-91 (test), QST-92 (test), QST-93 (test), QST-94 (test), QST-278 (test), QST-280 (test), QST-281 (test), QST-284 (test), QST-285 (test), QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), PLT-174, PRO-96 (test)
- [ ] server data (079 "Quest accept data"), server data (079 "Server group, block and scene Lua"): QST-93 (test)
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
