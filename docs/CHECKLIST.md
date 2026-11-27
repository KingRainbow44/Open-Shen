# Open Shen checklist

Everything still open, in the order to work on it. Each line names the feature IDs (and through
them the in-game tests) in `docs/CATALOGUE.md`, which holds the details and the state.

1. **Blockers and bugs**: every open `FAIL` and the tests or features each one holds up. Fix
   these first; most block more than their own test.
2. **Unbuilt work** in roadmap order: M8 first, then what earlier milestones left (M1 up), then
   the message catalogue and after the roadmap. Features already blocked are in section 4; an
   unbuilt feature's tests ride with its line here.
3. **Test batches**: the unticked in-game tests that can run today, grouped by the setup they
   share (a second client, a fresh account, a pack edit, a time shift, one place in the world),
   then by sub-area. A line lists the features whose tests the batch runs; a batch runs only the
   unticked tests of each feature that match its setup.
4. **Blocked**: features and tests waiting on server data, client recovery, a human decision or
   a prerequisite (another feature, or content 7.2 lacks).

Upkeep: a change that opens or closes an item updates this file in the same change. Tick a line
here only when every ID on it is done in the catalogue (built, or every listed test ticked), then
delete it; add a line when a test fails or a feature is found missing. Order inside a section is
the suggested order of work, so put a new blocker where its fan-out puts it.

## 1. Blockers and bugs

- [ ] **V1-2** `JoinPlayerSceneRsp` (5538) never reaches the joining client: the transfer starts
  at the owner's agree, so the guest's `JoinPlayerSceneReq` lands in a world it has already left
  and goes unanswered. Tests: PRO-226.
- [ ] **V1-1** Hilichurls 21010901 of group 133002425 draw an `AbilityInvocationFailNotify` from
  the server a few seconds after each appear: ability hash 738026896 (instanced ability 20) "has
  no modifier local id 0" on an `ABILITY_META_MODIFIER_CHANGE`. Tests: CMB-89.
- [ ] **L17-6** (fixed for rerun) The realm merchant never showed in the realm: its
  `HomeBasicInfoNotify` carried no `djinn_pos`/`djinn_rot`, as the in-realm shop info sent the
  spot only while the shop was open. The 7.2 client builds the merchant itself from that pose and
  the shop times, so a realm entered before the opening never got one. Official 3.4 always sends
  the realm's spot; ours now does too. Tests: HOM-60.
- [ ] **L18-4** (fixed for rerun) The L17-6 rerun: the realm's `HomeBasicInfoNotify` still had no
  `djinn_pos`/`djinn_rot`, no merchant came at the Friday open, and a relog inside the realm sent
  no `HomeBasicInfoNotify` and stalled before `PostEnterSceneReq`. Cause: the spot was rolled
  among the saved layout's `weekend_djinn` spots, which that account's save lacks, so no spot and
  no pose; official 3.4 `randomDjinnPos` reads the scene config, as ours now does. The login burst
  in a home now sends that home's basic and comfort info, as official `notifyAllData`, and the
  server's own merchant gadget is gone, as official spawns none (052, 11-26 entry). Tests: HOM-60.
- [ ] **L17-5** (fixed for rerun) After the last fruit of tree crop 130001 is picked, the tree
  base gets a DIE disappear but the 7.2 client keeps drawing it until the realm is re-entered.
  Official 3.4 kills each crop gadget (`LifeStateChangeNotify`, dead) before its disappear, base
  first; ours sent the disappear alone. Every crop clear now does the same, so the sprout swap and
  weeding checks are unticked for a rerun too. Tests: HOM-48, HOM-47, HOM-50.
- [ ] **L17-4** (fixed for rerun) Gathering the point a detector hint marks sent an empty
  `OneoffGatherPointDetectorDataNotify` and the map and minimap kept the circle. Official 3.4
  sends the cleared detector back with `is_hint_valid` false; the notify now does too (072,
  11-26 entry). The three `GadgetInteractRsp` (ok, 504, 504) answer three Reqs the client sent
  together, as official. Tests: FEA-196.
- [ ] **L17-3** (fixed for rerun) A buff toy whose buff is a team buff (220028, buff 600202) is paid
  but adds nothing: the widget effect only adds avatar buffs. The buff's type now picks the avatar
  or the team. Tests: FEA-187.
- [ ] **L10-5** Npc 30249 is sent once cond 2016020 meets, but the 7.2 client never draws it, so
  talk 7368201 cannot start. Tests: FEA-348. Reworded to the server side: the packets match
  official 3.4, and no server-sent NPC of block 3002 (30249, 1250, 1251) is drawn on 7.2. The 7.2
  client's NPC appear branch only forwards to its hotfix patch layer, and the int motion at 25
  (PRO-304) is not read on any appear, so its fill changes nothing here.
  Blocks QST-53. Reworded with evidence, not a field mapping: the 7.2 `VehicleInfo` keeps the shared
- [ ] **L16-1** (fixed for rerun) L3-4's rerun at world level 8: the client built the boat at the
  summon spot but the camera faced away, and after a reconnect the kept boat blocked every new
  summon ("No space to summon"). The meet appear and the kept boat are official 3.4; the appear
  now carries the born pos and open AI, and a full logout saves the owner's boats (WLD-399). Rerun
  facing the water, the summon spot clear. Tests: WLD-291, WLD-399.
- [ ] **L16-4** (fixed for rerun) A ridden Waverider was sent `SceneEntityDisappearNotify` MISS
  to its own rider about 200 m from the boarding point: the 7.2 client moves only the boat, and
  the rider's sight centre stayed on the seated avatar's last own position. Each applied vehicle
  move now carries its riders' current avatars (official `processVehicleExtraMove`). Tests:
  WLD-400, WLD-291, WLD-295, QST-171 (81075, then 81078's dash, which was not judged).
- [ ] **L17-2 guest field** (fixed for rerun) The co-op guest's screen did not draw Columbina's
  burst field, which the host's did. Its appear carried no `life_state`: the field's config takes
  `useCreatorProperty`, and a client gadget copied no creator props, so it had no HP and stayed
  `LIFE_NONE`. Official 3.4 `assignProp` copies the prop owner's (else the owner's) props and the
  field is created alive; a client gadget now does too (048, 11-26 entry). The appear still lacks
  official's `ClientGadgetInfo` camp and peer fields, which the 7.2 create carries unmapped at 5,
  14 and 914; if the rerun still fails, map those next. Tests: WLD-261.
- [ ] **R01-6** (fixed for rerun) The 7.2 client leaves fishing on the first cast. On a swap to
  the traveler the server attached the fishing ability groups before the traveler was fielded, so
  they rode in its first `SceneTeamUpdateNotify`; the client added them while the traveler was
  still off stage and dropped their start trigger, the cast became a normal attack that moved the
  avatar off the fishing spot, and the client exited. The swap now sends the team update first,
  as official 3.4 `playerEnterFishing`, then the groups attach and every field avatar, the
  traveler included, gets `AbilityChangeNotify`. A resonance resend still follows the team update
  in the same pass. Tests: FEA-178. Blocks FEA-177, FEA-318 to FEA-320, WLD-290, QST-46.
- [ ] **T2-1** The battle pass level page keeps offering "Unlock Gnostic Hymn" after the purchase,
  and the season intro replays on every open. Fixed for rerun: the notifies' own `is_viewed` is
  sent; the button staying is 7.2 client behaviour (checks reworded). Tests: FEA-49, FEA-55, FEA-56.
- [ ] **L4-3** (fixed for rerun) Hide and seek shows none of its stage countdowns. Official 3.4
  sends each stage's `MultistagePlayInfoNotify` with the stage's scene second and map duration, as
  ours does, and the 7.2 client reads `begin_time + duration` against its scene clock, but it
  draws no full stage countdown: the prepare shows the pick page waiting, the pick counts down its
  last 5 s, the hide its last 3 s, and the seek's timer is the group's challenge. No server
  change; the check is reworded to what 7.2 draws (051, 11-26 16:33 entry). Tests: WLD-347.
- [ ] **H26-1** (blocked) Hide and seek: nothing keeps players in the play area or the hunter
  penned during prepare, pick and hide (reported by the human 2026-11-26). Official 3.4 holds them
  only through the group (suite 3's walls, cage 118001 at state 0 with the hunter's team value 4
  from the hide, state 201 at the seek), gallery 7055's client-side `limitRegion` from the hide,
  and during prepare and pick the client's skill pick page; the 7.2 run's log shows the group part
  sent as official. What the 7.2 client needs to open the pick page and hold its area is client
  recovery (shared with L18-2); the single avatar team (H26-2) is the only server change. Tests:
  WLD-347.
- [ ] **H26-2 / L18-2** (fixed for rerun, partly blocked) Hide and seek players keep their own
  team and abilities, and neither client opens the skill pick page or draws its countdowns
  (reported by the human 2026-11-26; L18-2 from the in-game lead). Cause: the single avatar scene
  team was not built; official 3.4 sets it at the start, so the prepare's move fields only each
  player's current avatar, and clears it at the end; ours now does too (051, "Hide and seek roles
  and single avatar"). Still blocked: the skills' ability groups need 079's gallery indexes, and
  the avatar, skill and ready requests the pick page sends have no 7.2 command id (client
  recovery). Tests: WLD-347, WLD-386.
- [ ] **H26-3** (fixed for rerun) Hide and seek shows no explicit hider and hunter assignment
  (reported by the human 2026-11-26). Cause: the hunter was always the lowest uid; official 3.4
  picks the player with the most plays as a hider (lowest uid on a tie) and counts each player's
  identity on its first entry, which ours now does. The client is told the roles as official:
  `hunter_uid` and `hider_uid_list` in each stage info and the group's role banners at the hide;
  the pick page that lists them before the hide is L18-2's. Tests: WLD-347.
- [ ] **T2-8** A face-the-avatar region spawn refuses with no zone after a console `tp` (fix on
  main, rerun). Tests: WLD-205.
- [ ] **B-9** (fixed for rerun) The gather point detector finds the point but no hint circle
  shows. The 7.2 client files the hint's map mark under the detector data's `scene_id` (4), which
  went out as 0; the hint now keeps the scene it was found in and sends it. A hint saved before
  the fix has no scene, so gather its point before the rerun. Tests: FEA-196, PRO-152.
- [ ] **B-13** The Anemoculus watcher event was never seen; the test now says to approach from out
  of sight, never by `tp` (the client reports it on sighting). Rerun QST-147.
- [ ] **L15-5** World quest 21023's reward at rank 60 shows only the Primogems, no Mora
  (R03-28's rerun). Traced: the hint matches official 3.4's, which leaves
  `is_general_reward_hidden` (7.2 field 7, now mapped) false for a quest reward; false makes the
  7.2 client draw the centre Obtained popup, which shows only the Primogem, instead of the side
  Quest Reward panel, which lists the Mora. Blocked on a human decision: set the flag for quest
  rewards against 3.4, or accept the popup. Tests: ACC-76, QST-7.
- [ ] **R04-2** Every avatar's `weapon_ability_info` goes out empty on scene entry. Fixed for
  rerun: field weapons hold their gadget config abilities and both enter infos carry the weapon
  entity's ability state, and so does an avatar's appear in its `SceneWeaponInfo` (WLD-395);
  monster and equip part weapons hold theirs and the monster appear carries them (WLD-396). No `PlayerEnterSceneInfoNotify` on a same-scene teleport is
  official 3.4 (`Scene::playerEnter` sends it only on a scene change, a relogin or
  `ENTER_GOTO_RECREATE`), so PRO-27's check teleports to another scene and WLD-5 checks the
  same-scene case. Tests: PRO-27, WLD-268, WLD-5, WLD-395, WLD-396.
- [ ] **CAT-2** Leave Domain in a 999 s quit countdown domain sends nothing. Reworded: the 7.2
  client sends no quit for console-entered char master 10001 (client side; the server follows
  official 3.4), so the 999 s check now runs on `DUNGEON_FIGHT` 2182 and the char master check
  is blocked on client recovery. Tests: DUN-85.
- [ ] **CAT-3** (fixed for rerun) The ore detector shows no cooldown ring. The 7.2 client sends
  its own find in `QuickUseWidgetReq.client_detector_info` (18636, config ids at 2) and reads the
  Rsp's `client_detector_result` (9577, success at 6); the quick use now starts the detector group
  with that outcome and answers it. Tests: FEA-197.
- [ ] **B-21** With the Gnostic Hymn bought and its paid reward claimed, the purchase page stays
  open and the level page still offers "Unlock Gnostic Hymn" after a relog (T2-1 on a later
  build). The button is 7.2 client behaviour; the page close is a new check to rerun. Tests: FEA-56.
- [ ] **L6-19** (fixed for rerun) The 7.2 `EvtAvatarEnterFocusNotify` carries an unmapped field 1
  (-1); the guest still sees the aim. Field 1 is the 7.2 message's only int32, mapped as base
  `unknown_01` and forwarded with the rest (3.4 has no such field, so its meaning is not
  recovered). Tests: PRO-49.
- [ ] **L12-6** (MAIN27, minor: ACC-288 itself passed) After the refine page's Auto Add prompt is confirmed, `SetEquipLockStateBatchRsp`
  answers retcode 0 and the refine slots stay empty until Auto Add is pressed again. The reply
  and the store change before it match what the 7.2 client reads; what empties the slots is not
  recovered (009, 11-26 entry). Tests: ACC-288.
- [ ] **L12-2** The 7.2 client logged repeated `EnetPingTimeout` delayed reconnects while every
  `PingReq` was answered. Not a server bug: the 3 s and 6 s ones come from the client's window
  focus handler, which sends a `PingReq` (answered within milliseconds) and keeps the session;
  every immediate one is the client's handler for `ClientReconnectNotify`, sent by a console
  `relog` the moment before. `PingRsp` echoes `seq` and `client_time` as official 3.4. Rerun the
  idle check to close it. Tests: PRO-19.
- [ ] **L13-1** In co-op the host seemed never to get `WorldDataNotify`, saw the guest's arrival
  about 5 s before the guest's loading screen cleared, and stayed in co-op mode after the last
  guest left. Not a server bug: the host got the flag at the first join (07:06:03, before its
  in-place reload), and official 3.4 `setIsInMpMode` notifies only on a change, so later joins
  and every leave send none; the guest's `{1, 2}` rows are its own enter bursts. Official shows
  the guest's avatar at its `EnterSceneDoneReq`, before its `PostEnterSceneReq` clears its
  loading screen, and the toast rides that spawn (033). A world goes single only through the
  host's `internalQuitMpMode` (the last leave ends only a pending quit). Checks reworded to
  official (033, 11-26 entry). Tests: WLD-27.
- [ ] **L13-3** Dungeon 3001 (scene 30001, the only foggy maze) dropped the team from its born
  point (-4.706, 0.016, 4.189) into the abyss until all four were down. Not a server bug: the
  born point is the scene Lua's `born_pos`, which official `enterDungeon` takes without an entry
  option, and the maze floor is the scene's own level (no gadget within 40 m of the born point).
  The 7.2 client draws only fog there, shows the open-world "Down" prompt and no Leave Domain
  icon, and its scene row marks 30001 (comment "test") as not used, so 7.2 lacks the level. The
  drops end as official: a slip revive costs a tenth of max HP, the die prompt allows 10 revives
  and the 240 s limit fails the run. Both 3001 checks are blocked (050, 11-26 entry). Tests:
  DUN-89, DUN-91.
- [ ] **L15-4** (fixed for rerun) The L13-2 rerun still showed no countdown in dungeon 4012, with
  `{1: 480}`, the way points and an empty data notify before `EnterSceneDoneRsp`. A client probe
  showed the 7.2 widget reads key 1 as a level-time deadline in ms, so 480 was already past and the
  page's first tick reset it; the end time is now the run's scene ms plus the limit in ms (050,
  11-26 14:00 entry). Tests: DUN-89.
- [ ] **L14-1** (fixed for rerun) F on the talk gadget "Strange Traces" (group 133107249, config
  249005) sent `GadgetInteractReq` START, answered 802, and talk 1101925 never started. The 802 is
  official 3.4 (`Gadget::interactCheck` refuses a gadget whose script sets `is_enable_interact =
  false`, and nothing enables this one); the run lacked quest 1101923, which talk 1101925's begin
  cond needs running, so no talk was offered. The check now accepts 1101929, 1101925 and 1101923
  first (060, 11-26 entry). Tests: QST-227.
- [ ] **L15-7** (fixed for rerun) A Serenitea Pot visit request the owner answered 10.1 s after
  the notify (the 7.2 owner client's own decline as its popup ran out) got
  `PlayerApplyEnterHomeResultRsp` -1, and the visitor's card stayed "Pending Approval". The
  owner's pending apply was timed in milliseconds; official 3.4 `getApplyPlayerAppId` compares
  whole seconds, a 10 to 11 s window, and now so does the server. Official sends the visitor
  nothing when its own 10 s wait runs out, and drops a result arriving after it, so a run-out
  decline can still leave the card pending, as official; a reply on run-out is a human decision
  (033, 11-26 entry). Tests: HOM-65.
- [ ] **L16-2** (fixed for rerun) No trace effect could be owned: `give 215006` (Zhongli's Echo)
  answered retcode -1, since `ITEM_USE_UNLOCK_AVATAR_TRACE` was not a `useOnGain` op grant ran,
  and nothing else called `unlock_trace_effect`. A trace effect item now unlocks its own trace
  effect on grant and sends `AvatarGainTraceEffectNotify` (056, 11-26 entry). Grant 215006 before
  the co-op check. Tests: ACC-157, WLD-38.
- [ ] **L16-3** (fixed for rerun) With the speed check enforcing, 11 `ForceDragAvatarNotify` over
  2.5 s of walking left the avatar 10 m on, never snapped back. The 7.2 client moves nothing on
  the notify: it sums `delta_time_ms` (unmapped for 7.2 until now, so always 0) over drags more
  than 20 m from its avatar and after 10 s (`CONST_VALUE_FORCE_DRAG_BACK_PARAM` `10, 20`) sends
  `ForceDragBackTransferNotify` (29057), which official 3.4 answers with an in-place transfer.
  The timing fields and 29057 are mapped and the transfer is built; the checks now walk 20 s
  (039 and 009, 11-26 entries). Tests: WLD-53, WLD-357, PRO-162, PRO-305.
- [ ] **L16-8** (fixed for rerun) An open friend list never showed a kicked friend offline: the
  7.2 client sends no `GetPlayerFriendListReq` while the list is open, and official 3.4 pushes
  nothing on a logout. The 7.2 list polls `GetBeyondPlayerInfoReq` (reason 2) every 2 s and copies
  each reply entry's online state onto its friend; the reply now carries each uid's state from
- [ ] **L18-1** The L16-8 rerun: the open friend list still never changes a friend's online
  state. The poll reply now carries it (offline 2 s after a kick, online after the relog), but
  the 7.2 row keeps what the list opened with; reopening shows the right state. What the poll
  reply feeds is not recovered. Tests: FEA-81.
  multi, the contact online (066, 11-26 entry). Tests: FEA-81.
- [ ] **GCG-95** (official shape untried) The redraw's drawn cards go out in a `DRAW` pack of
  their own, seen working in-game; official 3.4 sends them inside the `REDRAW` pack. An in-game
  run can try the official shape (076, Output). Tests: GCG-95.
- [ ] **L16-5** (fixed for rerun) `dungeon 2110` dropped the party into the abyss of scene 50055
  in a loop. Official 3.4 enters it at the same born pos; 2110 is a test-state row whose test level
  the 7.2 client draws no floor for, so ACC-233 now uses daily domain 4200. The `Retcode(170)` 14 s
  after a `tp` came before the client's `PostEnterSceneReq` (041's rule). Found on the way: a
  dungeon now lands at its script's first born point, as official (DUN-112, 050 11-26 entry).
  Tests: ACC-233, DUN-112.
- [ ] **L16-6** (fixed for rerun) Co-op Pyro resonance (Amber host, Mavuika guest) reached both
  lists, but no attributes page showed the 25% bonus. The guest's scene team resend went out
  before its new resonance embryos were granted, so its client never added the ability to its own
  avatars; the grant now runs first. The server notifying no ATK percent is official 3.4 (no
  ability-layer prop is notified), so whether the page can show the bonus is unconfirmed; the new
  packet check settles the server side (044, 11-26 entry). Tests: CMB-152.
- [ ] **L16-7** (fixed for rerun, check reworded) A team entity modifier `REMOVED` was refused in
  a co-op fight: its add rode in the host's init for the guest's Mavuika battle weapon, which
  official 3.4 drops whole and then fails the `REMOVED` the same way. The gadget target not in
  the scene was Amber's bunny dying 6 ms before, the same race as the monsters (044, 11-26
  entry). Tests: CMB-160.
- [ ] **L17-1** (fixed for rerun) A realm visitor's `WorldPlayerInfoNotify` went only to the
  visitor, so the owner's map guest button said "No guests currently" with the visitor inside and
  the kick-from-list check could not run. Official 3.4 `HomeWorld::playerEnter` sends it to
  everyone in the home; a home world enter now does too (052, 11-26 entry). Tests: HOM-70,
  HOM-67.
- [ ] **L18-3** (fixed for rerun) The L17-1 rerun: the realm owner now gets
  `WorldPlayerInfoNotify` [owner, visitor] when a friend visits, but the owner's map still says
  "No guests currently". Every realm entry sent `WorldDataNotify` with the multiplayer flag 0 and
  the world level; official 3.4 `HomeWorld::isInMpMode` is always true and its
  `notifyAllWorldPropData` sends the flag 1 alone, which the burst now does in a home world (041,
  11-26 entry). Tests: HOM-70, HOM-67.
- [ ] **L17-2** (fixed for rerun) Columbina's burst field sent no `EntityTagChangeNotify` `is_add`
  false to either client when it ended. Not a server bug: official 3.4's `Creature::changeTag` is
  reached only from the `ChangeTag` action (spawn's init tags add without a notify), nothing
  clears tags at death, and the field's ability only adds its tag. Check reworded to official
  (045, 11-26 entry). Tests: CMB-110.
## 2. Unbuilt work

- [ ] **FUT 16.1** Roadmap milestones (M0-M8, Final): FUT-9, FUT-15, FUT-16, FUT-17, FUT-18, FUT-19, FUT-20, FUT-21, FUT-22, FUT-23, FUT-24, FUT-25

- [ ] **CMB 7.8** Elemental energy and special gauges (M3, M8): CMB-53
- [ ] **QST 9.5** Quest effects (execs) (M5, M8 (the later feature execs)): QST-222
- [ ] **QST 9.18** The watcher engine (M5, M8): QST-146, QST-234, QST-237
- [ ] **QST 9.25** Watcher kinds reported by other features (M8): QST-181
- [ ] **FEA 10.1** Wishes (M8): FEA-7, FEA-8
- [ ] **FEA 10.22** Open-world activities (M8 (last)): FEA-281, FEA-285
- [ ] **GCG 12.12** NPC opponents and the AI (M8): GCG-68
- [ ] **GCG 12.13** Card behaviour (authored scripts) (M8): GCG-80
- [ ] **PRO 15.1** Codec crate and generator (M1): PRO-13, PRO-14, PRO-153, PRO-15
- [ ] **PLT 14.16** The resource pack (M1, M2, then each consuming plan's milestone): PLT-177, PLT-178, PLT-281, PLT-286, PLT-287, PLT-180, PLT-309

- [ ] **DUN 8.2** Group challenge conditions (M2, M3): DUN-80
- [ ] **WLD 4.6** Client gadgets, ability gadgets and weapons (M1, M3, M6): WLD-263
- [ ] **WLD 2.14** Cutscenes and avatar routes (M2, M5): WLD-103
- [ ] **QST 9.7** The startability gate and quest accept data (M5 (058, 059 gate and report); 080 has no roadmap milestone): QST-88, QST-224, QST-225, QST-90, QST-91, QST-92, QST-93, QST-94
- [ ] **ACC 1.4** World tasks, sessions and the region clock (M1, M6): ACC-42


- [ ] **PRO 15.22** The message catalogue (Final): PRO-147, PRO-148

## 3. Test batches

Setup batches first, then the rest by sub-area.

- [ ] **Batch 1** Co-op / second client (136 tests): ACC-20, ACC-250, ACC-30, ACC-33, ACC-44, ACC-69, ACC-73, ACC-142, ACC-265, ACC-186, ACC-233, WLD-60, WLD-73, WLD-78, WLD-110, WLD-131, WLD-168, WLD-173, WLD-187, WLD-213, WLD-237, WLD-238, WLD-242, WLD-245, WLD-264, WLD-265, WLD-266, WLD-267, WLD-268, WLD-270, WLD-306, WLD-276, WLD-281, WLD-285, WLD-308, WLD-309, WLD-316, WLD-320, CMB-22, CMB-73, CMB-145, CMB-77, CMB-80, CMB-152, CMB-96, CMB-104, CMB-106, CMB-160, CMB-110, CMB-113, DUN-4, DUN-24, DUN-82, DUN-84, DUN-29, DUN-98, DUN-99, QST-84, QST-129, QST-130, QST-133, QST-168, QST-171, FEA-47, FEA-81, FEA-85, FEA-88, FEA-94, FEA-135, FEA-145, FEA-161, FEA-165, FEA-207, FEA-327, FEA-329, FEA-208, FEA-209, FEA-211, FEA-219, HOM-23, HOM-34, HOM-43, HOM-48, HOM-55, HOM-60, HOM-99, HOM-61, HOM-63, HOM-64, HOM-65, HOM-66, HOM-68, HOM-69, HOM-70, HOM-82, GCG-37, GCG-42, GCG-45, PLT-81, PLT-93, PLT-131, PLT-171, PLT-187, PLT-191, PLT-229, PRO-27, PRO-192, PRO-49, PRO-208, PRO-73, PRO-220, PRO-224, PRO-77, PRO-225, PRO-226, PRO-191, PRO-109, PRO-111, PRO-258, PRO-261, PRO-262, PRO-278, PRO-145, PRO-288, HOM-106, ACC-271, WLD-310, CMB-163, FEA-328, FEA-219, FEA-220, GCG-42, WLD-27, WLD-27, WLD-38, DUN-111, CMB-136, MP-72, WLD-261, GCG-44
- [ ] **Batch 2** Fresh account (38 tests): ACC-84, ACC-89, ACC-136, ACC-145, ACC-148, ACC-169, ACC-198, WLD-22, WLD-77, WLD-90, WLD-95, WLD-123, WLD-375, CMB-4, CMB-87, DUN-109, DUN-110, QST-1, QST-2, QST-41, QST-218, QST-170, FEA-10, FEA-116, FEA-141, HOM-27, PLT-246, PLT-85, PLT-86, PLT-133, PLT-141, PLT-171, PLT-224, PRO-69, PRO-218, PRO-154, ACC-161
- [ ] **Batch 3** Needs a pack edit (25 tests): WLD-357, WLD-53, WLD-87, WLD-117, WLD-190, WLD-296, QST-66, FEA-3, FEA-25, FEA-30, FEA-62, FEA-175, HOM-28, PLT-162, PLT-285, ACC-124, QST-216, PRO-162, PRO-305, WLD-351, QST-272
- [ ] **Batch 4** Needs time shift / reset (40 tests): ACC-86, ACC-205, ACC-206, ACC-240, WLD-173, WLD-177, WLD-178, WLD-238, WLD-239, WLD-246, WLD-288, WLD-289, WLD-391, DUN-59, QST-113, QST-126, QST-162, FEA-34, FEA-46, FEA-57, FEA-129, FEA-145, FEA-152, FEA-309, FEA-311, FEA-166, FEA-170, FEA-191, FEA-237, FEA-258, FEA-260, FEA-269, HOM-37, HOM-47, HOM-60, HOM-62, HOM-91, PRO-270, GCG-42, PRO-294, ACC-62
- [ ] **Batch 5** Activity calendar entries (open-shen-cli activity calendar set, one per check) (35 tests): ACC-241, WLD-242, FEA-10, FEA-29, FEA-41, FEA-354, FEA-225, FEA-236, FEA-251, FEA-264, FEA-265, FEA-269, FEA-349, FEA-356, PLT-213, PLT-305, PRO-302, QST-58, FEA-357, FEA-271, FEA-272, FEA-343, FEA-344, FEA-263, QST-273
- [ ] **Batch 6** Serenitea Pot (own realm) (69 tests): WLD-115, WLD-333, DUN-22, QST-213, FEA-188, HOM-1, HOM-2, HOM-7, HOM-8, HOM-9, HOM-16, HOM-19, HOM-25, HOM-101, HOM-102, HOM-26, HOM-28, HOM-30, HOM-32, HOM-34, HOM-37, HOM-95, HOM-46, HOM-47, HOM-48, HOM-49, HOM-55, HOM-58, HOM-59, HOM-98, HOM-61, HOM-64, HOM-65, HOM-66, HOM-67, HOM-73, HOM-83, HOM-84, HOM-85, PRO-133, PRO-135, PRO-289, PRO-136, PRO-138, PRO-171, PRO-139, PRO-157, PRO-282, PRO-283, PRO-284, PRO-291, HOM-39, PRO-155, PRO-156, HOM-105, PRO-295, PRO-296, HOM-106, HOM-77
- [ ] **Batch 7** Card game outside duels (tavern, deck builder, shop) (15 tests): GCG-5, GCG-6, GCG-7, GCG-10, GCG-13, GCG-27, GCG-40, GCG-82, PRO-140, PRO-141, FEA-38, PRO-297
- [ ] **Batch 8** Fishing (pool 1002, tp 1850 196 -1271 3) (11 tests): WLD-259, WLD-289, FEA-179, FEA-180, PLT-187, PRO-151, PRO-119, PRO-267, QST-191, QST-244
- [ ] **Batch 9** Reputation, bounties, requests (Mondstadt, openstate 800 1) (18 tests): FEA-148, FEA-155, FEA-156, FEA-157, FEA-308, FEA-310, FEA-161, FEA-311, FEA-312, FEA-164, FEA-165, PRO-95, PRO-96, PRO-240, PRO-241
- [ ] **Batch 10** Open-world exploration (statues, blossoms, Archive, handbook) (23 tests): WLD-185, QST-156, QST-158, QST-167, QST-172, QST-175, QST-190, FEA-123, FEA-124, FEA-125, FEA-131, FEA-142, FEA-143, FEA-144, FEA-148, FEA-152, FEA-154, PRO-95, PRO-98
- [ ] **Batch 11** Achievements and watchers (open world) (42 tests): WLD-171, QST-148, QST-149, QST-150, QST-151, QST-152, QST-162, QST-163, QST-164, QST-171, QST-175, QST-176, QST-178, QST-179, QST-186, QST-245, QST-246, QST-250, QST-251, QST-252, QST-235, QST-253, QST-256, QST-255, FEA-252, FEA-282, PRO-82, PRO-129, QST-170, QST-270
- [ ] **Batch 12** Galleries, event dungeons, mist trial (10 tests): WLD-170, WLD-173, WLD-181, WLD-184, WLD-327, WLD-339, WLD-382, QST-148, FEA-222, PRO-115
- [ ] **Batch 13** Gadgets and widgets (21 tests): ACC-200, WLD-154, WLD-163, WLD-169, WLD-172, WLD-179, WLD-180, WLD-182, WLD-187, WLD-188, QST-148, FEA-183, FEA-187, FEA-194, FEA-196, FEA-198, FEA-199, FEA-222, FEA-269, PRO-80, PRO-103, QST-244
- [ ] **Batch 14** Shop, gacha, battle pass (10 tests): FEA-10, FEA-38, FEA-40, FEA-355, PRO-120, PRO-140, QST-255
- [ ] **Batch 15** Open-world group scripts (scene 3 at the named tp) (18 tests): WLD-162, WLD-169, WLD-170, WLD-172, WLD-173, WLD-176, WLD-178, WLD-179, WLD-182, WLD-183, WLD-184, WLD-188
- [ ] **Batch 16** Other (29 tests): QST-148, QST-160, FEA-146, FEA-196, FEA-199, FEA-200, FEA-333, FEA-229, FEA-335, FEA-238, FEA-242, FEA-252, GCG-37, PRO-83, PRO-90, PRO-132, PRO-137, PRO-140, ACC-290
- [ ] **Batch 17** Card game duels (170 tests): FEA-212, GCG-17, GCG-18, GCG-19, GCG-20, GCG-21, GCG-24, GCG-85, GCG-25, GCG-26, GCG-89, GCG-90, GCG-32, GCG-86, GCG-92, GCG-59, PRO-76, PRO-142, PRO-150, PRO-286, QST-37, QST-57, GCG-2, GCG-16, GCG-28, GCG-29, GCG-30, GCG-33, GCG-34, GCG-35, GCG-36, GCG-37, GCG-42, GCG-50, GCG-51, GCG-52, GCG-53, GCG-55, GCG-56, GCG-58, GCG-60, GCG-62, GCG-63, GCG-87, GCG-88, GCG-64, GCG-68, GCG-70, GCG-71, GCG-72, GCG-73, GCG-74, GCG-75, GCG-76, GCG-77, GCG-78, GCG-79, GCG-80, GCG-83, GCG-84, PRO-140, PRO-143, PRO-144, PRO-287, PRO-292, GCG-97, GCG-100, GCG-101
- [ ] **Batch 18** Server config and restarts (68 tests): ACC-16, ACC-28, ACC-31, ACC-33, ACC-60, ACC-61, ACC-79, ACC-86, ACC-95, ACC-240, WLD-52, WLD-358, WLD-75, WLD-190, WLD-193, WLD-210, WLD-214, WLD-217, WLD-223, WLD-228, WLD-229, WLD-248, WLD-276, WLD-296, CMB-5, CMB-25, CMB-27, CMB-126, CMB-28, CMB-132, CMB-133, CMB-30, CMB-50, CMB-65, CMB-88, CMB-89, DUN-19, DUN-28, DUN-87, DUN-51, QST-246, FEA-35, FEA-81, GCG-53, PLT-9, PLT-23, PLT-41, PLT-42, PLT-43, PLT-48, PLT-52, PLT-54, PLT-58, PLT-250, PLT-95, PLT-262, PLT-132, PLT-143, PLT-200, PLT-296, PLT-306, PLT-226, PRO-88, PRO-275
- [ ] **Batch 19** Packet checks (read the gate trace) (116 tests): ACC-263, ACC-199, WLD-50, WLD-393, DUN-89, DUN-90, QST-81, QST-147, FEA-91, FEA-94, FEA-297, FEA-105, FEA-136, FEA-339, PLT-53, PLT-55, PLT-84, PLT-88, PLT-96, PLT-190, PLT-191, PLT-215, PLT-308, PRO-32, PRO-33, PRO-35, PRO-37, PRO-40, PRO-193, PRO-194, PRO-195, PRO-196, PRO-42, PRO-43, PRO-198, PRO-199, PRO-200, PRO-47, PRO-48, PRO-202, PRO-203, PRO-56, PRO-57, PRO-59, PRO-210, PRO-211, PRO-71, PRO-227, PRO-83, PRO-85, PRO-87, PRO-88, PRO-154, PRO-229, PRO-231, PRO-232, PRO-233, PRO-234, PRO-235, PRO-237, PRO-99, PRO-100, PRO-101, PRO-102, PRO-190, PRO-207, PRO-239, PRO-243, PRO-244, PRO-246, PRO-247, PRO-248, PRO-250, PRO-252, PRO-253, PRO-254, PRO-255, PRO-108, PRO-112, PRO-256, PRO-257, PRO-259, PRO-260, PRO-116, PRO-117, PRO-118, PRO-263, PRO-265, PRO-120, PRO-186, PRO-273, PRO-274, PRO-276, PRO-279, PRO-280, PRO-285, QST-238, FEA-25, GCG-44, HOM-77
- [ ] **ACC 1.1** Logging in and the login burst (10 tests): ACC-7, ACC-248, ACC-8, ACC-9, ACC-12, ACC-13, ACC-18, ACC-19
- [ ] **ACC 1.2** The born screen (2 tests): ACC-23, ACC-24
- [ ] **ACC 1.3** Leaving, saving and offline grants (3 tests): ACC-33, ACC-37, ACC-39, ACC-40
- [ ] **ACC 1.5** Game server startup and configuration (1 test): ACC-52
- [ ] **ACC 1.6** Profile: nickname, signature, birthday, name cards and pictures (5 tests): ACC-53, ACC-256, ACC-56, ACC-57, ACC-59
- [ ] **ACC 1.8** Player props, stamina and open states (4 tests): ACC-66, ACC-67, ACC-69
- [ ] **ACC 1.9** Adventure rank and world level (2 tests): ACC-73
- [ ] **ACC 1.10** Resin (1 test): ACC-82
- [ ] **ACC 1.11** Player time, pause and the daily reset (1 test): ACC-86
- [ ] **ACC 1.12** The bag: granting items (4 tests): ACC-88, ACC-91, ACC-92, ACC-93
- [ ] **ACC 1.13** Bag limits and overflow (4 tests): ACC-95, ACC-97, ACC-99, ACC-100
- [ ] **ACC 1.14** Bag notifies and payments (3 tests): ACC-103, ACC-104, ACC-105
- [ ] **ACC 1.15** Currency debt (1 test): ACC-106
- [ ] **ACC 1.16** Item use and cooldowns (6 tests): ACC-107, ACC-110, ACC-111, ACC-114
- [ ] **ACC 1.17** Weapons (2 tests): ACC-260, ACC-119
- [ ] **ACC 1.21** Character level, ascension and levels 95 to 100 (2 tests): ACC-132, ACC-134
- [ ] **ACC 1.22** Talents and constellations (3 tests): ACC-137, ACC-138
- [ ] **ACC 1.23** Equipping weapons and artifacts (1 test): ACC-141
- [ ] **ACC 1.24** Character stats and the character screen (1 test): ACC-142
- [ ] **ACC 1.26** Outfits, gliders, weapon skins and trace effects (6 tests): ACC-151, ACC-153, ACC-155, ACC-266, ACC-157
- [ ] **ACC 1.27** Friendship (3 tests): ACC-159, ACC-160
- [ ] **ACC 1.28** Expeditions (8 tests): ACC-162, ACC-165, ACC-267, ACC-166, ACC-167, ACC-268, ACC-269
- [ ] **ACC 1.29** Trial and mirror characters (2 tests): ACC-169, ACC-171
- [ ] **ACC 1.30** Renames and recommendations (1 test): ACC-174
- [ ] **ACC 1.31** Party setup (2 tests): ACC-178, ACC-179
- [ ] **ACC 1.33** Quest team locks and scene teams (3 tests): ACC-187, ACC-188
- [ ] **ACC 1.34** Elemental resonance and team counters (1 test): ACC-190
- [ ] **ACC 1.35** Waypoints, areas, world scenes and forces (1 test): ACC-193
- [ ] **ACC 1.36** Map pins and map areas (2 tests): ACC-290
- [ ] **ACC 1.38** Domain records and the weekly boss discount (4 tests): ACC-202, ACC-203, ACC-205, ACC-207
- [ ] **ACC 1.39** Consoles, targets and permissions (1 test): ACC-208
- [ ] **ACC 1.40** Item, prop and character commands (2 tests): ACC-217, ACC-220
- [ ] **ACC 1.41** World and combat commands (6 tests): ACC-224, ACC-230, ACC-231, ACC-232, ACC-233
- [ ] **ACC 1.42** Quest commands (2 tests): ACC-274, ACC-235
- [ ] **ACC 1.43** Session, server and clock commands (3 tests): ACC-236, ACC-275, ACC-239
- [ ] **ACC 1.44** Feature commands (2 tests): ACC-244, ACC-276
- [ ] **WLD 2.1** Scene entry and login placement (7 tests): WLD-3, WLD-4, WLD-5, WLD-12
- [ ] **WLD 2.2** Teleports, waypoints and revive points (7 tests): WLD-13, WLD-353, WLD-354, WLD-15, WLD-16, WLD-20, WLD-21
- [ ] **WLD 2.3** World and scene membership (2 tests): WLD-23, WLD-28
- [ ] **WLD 2.4** Scene team and field avatars (3 tests): WLD-32, WLD-33
- [ ] **WLD 2.5** Entity ids and the scene entity (1 test): WLD-39
- [ ] **WLD 2.6** Movement, position and the speed check (4 tests): WLD-47, WLD-51, WLD-54
- [ ] **WLD 2.7** Sight: appear and disappear (3 tests): WLD-55, WLD-59
- [ ] **WLD 2.8** Sight: rooms, eye points and group vision types (3 tests): WLD-66, WLD-361
- [ ] **WLD 2.9** Entity authority and combat invocation forwarding (1 test): WLD-72
- [ ] **WLD 2.10** Areas, scene unlocks and forces (2 tests): WLD-74, WLD-78
- [ ] **WLD 2.11** Weather and climate (7 tests): WLD-79, WLD-80, WLD-394, WLD-81, WLD-84, WLD-398
- [ ] **WLD 2.12** Game time (2 tests): WLD-92, WLD-94
- [ ] **WLD 2.13** Scene tags, level tags and terrain reloads (3 tests): WLD-96, WLD-97, WLD-98
- [ ] **WLD 2.14** Cutscenes and avatar routes (2 tests): WLD-100, WLD-101
- [ ] **WLD 3.1** Group loading and unloading (11 tests): WLD-107, WLD-109, WLD-111, WLD-112, WLD-114, WLD-116, WLD-119, WLD-120, WLD-121
- [ ] **WLD 3.2** Suites and flow groups (8 tests): WLD-124, WLD-125, WLD-126, WLD-128, WLD-129
- [ ] **WLD 3.3** Triggers, events, variables and timers (4 tests): WLD-130, WLD-133, WLD-134, WLD-135
- [ ] **WLD 3.4** Regions (5 tests): WLD-136, WLD-137, WLD-140
- [ ] **WLD 3.5** Group members, tides and pool tides (6 tests): WLD-141, WLD-142, WLD-143, WLD-145
- [ ] **WLD 3.6** Group persistence and dead groups (5 tests): WLD-146, WLD-147, WLD-148, WLD-149
- [ ] **WLD 3.8** Client-driven group events (3 tests): WLD-151, WLD-152, WLD-153
- [ ] **WLD 3.9** ScriptLib core (1 test): WLD-158
- [ ] **WLD 3.10** ScriptLib: groups, variables and suites (1 test): WLD-164
- [ ] **WLD 3.12** ScriptLib: client notifies (1 test): WLD-169
- [ ] **WLD 3.13** ScriptLib: scene, weather, time and cutscenes (1 test): WLD-175
- [ ] **WLD 3.14** ScriptLib: players, chains and challenges (1 test): WLD-186
- [ ] **WLD 3.15** ScriptLib: gadgets and gadget controllers (8 tests): WLD-190, WLD-191, WLD-192, WLD-197, WLD-198, WLD-199, WLD-200, WLD-201
- [ ] **WLD 3.16** ScriptLib: monsters and tides (6 tests): WLD-206, WLD-207, WLD-208
- [ ] **WLD 4.1** Gadget spawn, state and interaction (9 tests): WLD-209, WLD-211, WLD-212, WLD-216, WLD-217, WLD-219, WLD-220
- [ ] **WLD 4.2** Chests and search points (9 tests): WLD-223, WLD-225, WLD-226, WLD-227, WLD-229, WLD-230
- [ ] **WLD 4.3** Ley line blossoms, boss chests and general rewards (8 tests): WLD-234, WLD-235, WLD-236, WLD-240
- [ ] **WLD 4.4** Gathering, trees and ore (8 tests): WLD-244, WLD-248, WLD-249
- [ ] **WLD 4.5** Ground drops and energy particles (7 tests): WLD-253, WLD-254, WLD-255, WLD-256, WLD-257
- [ ] **WLD 4.6** Client gadgets, ability gadgets and weapons (10 tests): WLD-261, WLD-264, WLD-265, WLD-266, WLD-268, WLD-270, WLD-371, WLD-371
- [ ] **WLD 4.7** Platforms, routes and seelies (8 tests): WLD-271, WLD-272, WLD-277, WLD-278
- [ ] **WLD 4.8** Worktops (3 tests): WLD-280, WLD-282
- [ ] **WLD 4.9** Gadget persistence (1 test): WLD-283
- [ ] **WLD 4.10** Env animals (6 tests): WLD-284, WLD-285, WLD-288
- [ ] **WLD 5.1** Monster spawn, names and levels (7 tests): WLD-298, WLD-372, WLD-373, WLD-301, WLD-304, WLD-306, WLD-396
- [ ] **WLD 5.2** Alert and engaged players (1 test): WLD-307
- [ ] **WLD 5.3** Monster death and drops (11 tests): WLD-311, WLD-312, WLD-313, WLD-314, WLD-317, WLD-318, WLD-319, WLD-320
- [ ] **WLD 5.5** NPCs (1 test): WLD-322
- [ ] **WLD 6.1** Galleries (timed minigames) (1 test): WLD-328
- [ ] **WLD 6.4** Seal battles (1 test): WLD-392
- [ ] **CMB 7.1** Fight properties and the attributes page (5 tests): CMB-1, CMB-3, CMB-120, CMB-7, CMB-9
- [ ] **CMB 7.2** HP changes, healing, guards and godmode (3 tests): CMB-13, CMB-14
- [ ] **CMB 7.4** Server damage recompute (4 tests): CMB-26, CMB-30
- [ ] **CMB 7.5** Kills, deaths and life state (4 tests): CMB-35, CMB-36, CMB-39, CMB-40
- [ ] **CMB 7.6** Team death, revive and drowning (5 tests): CMB-41, CMB-42, CMB-136
- [ ] **CMB 7.7** Fall damage (3 tests): CMB-46, CMB-47
- [ ] **CMB 7.8** Elemental energy and special gauges (1 test): CMB-51
- [ ] **CMB 7.9** Stamina (4 tests): CMB-57, CMB-59, CMB-60, CMB-61
- [ ] **CMB 7.10** Server buffs and satiation (2 tests): CMB-141, CMB-142
- [ ] **CMB 7.11** HP debts (Bond of Life) (4 tests): CMB-67, CMB-68, CMB-69, CMB-72
- [ ] **CMB 7.12** Elemental auras and reactions (3 tests): CMB-74
- [ ] **CMB 7.13** Combat notify forwarding and co-op sync (1 test): CMB-163
- [ ] **CMB 7.14** Chairs (1 test): CMB-80
- [ ] **CMB 7.15** Skill cooldowns and share cooldowns (5 tests): CMB-82, CMB-83, CMB-84, CMB-153
- [ ] **CMB 7.16** Fight statistics (2 tests): CMB-85, CMB-86
- [ ] **CMB 7.17** Ability runtime: instances, grants and embryos (6 tests): CMB-88, CMB-89, CMB-90, CMB-91, CMB-95
- [ ] **CMB 7.18** Ability actions and values (5 tests): CMB-104, CMB-105, CMB-106, CMB-111
- [ ] **CMB 7.19** Climate meters, weather and Snezhnaya frigid (3 tests): CMB-114, CMB-115
- [ ] **CMB 7.20** Ability ScriptLib bindings (4 tests): CMB-117, CMB-118, CMB-119
- [ ] **DUN 8.1** Group challenges: start, banners, timers and view (5 tests): DUN-1, DUN-2, DUN-3, DUN-5
- [ ] **DUN 8.2** Group challenge conditions (6 tests): DUN-6, DUN-7, DUN-9, DUN-10, DUN-11
- [ ] **DUN 8.3** Father and child challenges (5 tests): DUN-13, DUN-14, DUN-111
- [ ] **DUN 8.4** Challenge records (1 test): DUN-16
- [ ] **DUN 8.5** Domain entrances and the entry panel (10 tests): DUN-17, DUN-18, DUN-19, DUN-20, DUN-109, DUN-110
- [ ] **DUN 8.7** Entering, quitting and restarting a dungeon (3 tests): DUN-85, DUN-112
- [ ] **DUN 8.8** Dungeon instances, levels and pass rules (6 tests): DUN-30, DUN-31, DUN-32, DUN-89
- [ ] **DUN 8.9** Death, revive and way points in dungeons (2 tests): DUN-36, DUN-37
- [ ] **DUN 8.11** Reward tree (statue) claims (1 test): DUN-42
- [ ] **DUN 8.12** Co-op domains: candidate teams (4 tests): DUN-46, DUN-49, DUN-50
- [ ] **DUN 8.13** Persistent dungeons (1 test): DUN-51
- [ ] **DUN 8.14** Spiral Abyss: schedule, menu and records (6 tests): DUN-52, DUN-53, DUN-54, DUN-102, DUN-55, DUN-56
- [ ] **DUN 8.15** Spiral Abyss: teams, entry and blessings (4 tests): DUN-57, DUN-58, DUN-59, DUN-60
- [ ] **DUN 8.16** Spiral Abyss: chamber runtime (4 tests): DUN-63, DUN-64, DUN-66
- [ ] **DUN 8.17** Spiral Abyss: settle, stars and rewards (5 tests): DUN-69, DUN-70, DUN-72
- [ ] **QST 9.1** The quest lifecycle: accept, start, finish, fail, rollback (16 tests): QST-3, QST-201, QST-203, QST-4, QST-5, QST-6, QST-7, QST-8, QST-206, QST-10, QST-13, QST-17
- [ ] **QST 9.2** The quest log, variables and quest notifies (3 tests): QST-22, QST-27, QST-29
- [ ] **QST 9.3** Accept conditions (1 test): QST-32
- [ ] **QST 9.4** Quest objectives (contents) (11 tests): QST-42, QST-44, QST-47, QST-50, QST-212, QST-54, QST-55, QST-248
- [ ] **QST 9.5** Quest effects (execs) (23 tests): QST-61, QST-62, QST-217, QST-219, QST-64, QST-68, QST-69, QST-70, QST-73, QST-74, QST-75, QST-223
- [ ] **QST 9.6** Quest entities, quest teleports and world routes (5 tests): QST-79, QST-81, QST-84
- [ ] **QST 9.7** The startability gate and quest accept data (1 test): QST-85
- [ ] **QST 9.8** NPC talks (5 tests): QST-97, QST-99, QST-100, QST-227, QST-257
- [ ] **QST 9.9** Bargains (5 tests): QST-103, QST-104, QST-105, QST-259
- [ ] **QST 9.10** Item giving (5 tests): QST-106, QST-107, QST-108
- [ ] **QST 9.11** Sumeru deduction pages (2 tests): QST-110, QST-111
- [ ] **QST 9.12** Quest renames (1 test): QST-112
- [ ] **QST 9.13** Daily commissions (5 tests): QST-115, QST-116, QST-117, QST-118, QST-120
- [ ] **QST 9.16** Story co-op (hangouts) (2 tests): QST-130, QST-131
- [ ] **QST 9.17** Story quests and story keys (1 test): QST-136
- [ ] **QST 9.19** Client-reported watchers (1 test): QST-147
- [ ] **QST 9.22** Watcher triggers: items, logins, world level and quests (1 test): QST-165
- [ ] **QST 9.24** Watcher triggers: movement, combat stats and records (1 test): QST-175
- [ ] **QST 9.27** The Archive (codex) (2 tests): QST-194, QST-268
- [ ] **FEA 10.1** Wishes (3 tests): FEA-17, FEA-290, FEA-26
- [ ] **FEA 10.2** Shops (1 test): FEA-33
- [ ] **FEA 10.3** Battle pass (2 tests): FEA-45, FEA-50
- [ ] **FEA 10.4** Top-up and recharge (2 tests): FEA-294, FEA-295
- [ ] **FEA 10.5** Mail (10 tests): FEA-69, FEA-70, FEA-71, FEA-72, FEA-74, FEA-76
- [ ] **FEA 10.6** Friends, profiles and private chat (14 tests): FEA-80, FEA-82, FEA-83, FEA-87, FEA-90, FEA-91, FEA-96
- [ ] **FEA 10.7** Cooking, processing, forging and crafting (17 tests): FEA-100, FEA-101, FEA-102, FEA-103, FEA-296, FEA-298, FEA-104, FEA-111, FEA-300, FEA-302, FEA-114, FEA-115, FEA-117, FEA-303, FEA-119
- [ ] **FEA 10.8** Statues of the Seven (2 tests): FEA-122, FEA-127
- [ ] **FEA 10.9** Ley line blossoms (2 tests): FEA-134, FEA-139
- [ ] **FEA 10.11** Exploration progress and the Adventurer's Handbook (2 tests): FEA-149, FEA-304
- [ ] **FEA 10.12** City reputation, requests and bounties (Natlan bounty board) (2 tests): FEA-167
- [ ] **FEA 10.13** Tribal reputation (Natlan) (4 tests): FEA-169
- [ ] **FEA 10.16** Gadgets (widgets) (7 tests): FEA-186, FEA-322, FEA-191, FEA-193, FEA-196, FEA-202, FEA-205
- [ ] **FEA 10.17** Matching and drafts (4 tests): FEA-218
- [ ] **FEA 10.19** The activity calendar and the events menu (1 test): FEA-240
- [ ] **FEA 10.21** Activity domains: effigy, slab loop, char amusement and mist trial (2 tests): FEA-254
- [ ] **FEA 10.22** Open-world activities (16 tests): FEA-257, FEA-265, FEA-273, FEA-348, FEA-356, FEA-359
- [ ] **HOM 11.3** Realm layouts, rooms and scenes (1 test): HOM-20
- [ ] **HOM 11.6** Furniture crafting (3 tests): HOM-93, HOM-94, HOM-104
- [ ] **HOM 11.8** Gardening (2 tests): HOM-46, HOM-50
- [ ] **HOM 11.12** Visitors (3 tests): HOM-65, HOM-90
- [ ] **HOM 11.16** Home achievements and handbook targets (1 test): HOM-97
- [ ] **GCG 12.4** Starting a duel (1 test): GCG-22
- [ ] **GCG 12.8** The Cat's Tail tavern (1 test): GCG-40
- [ ] **GCG 12.10** Duel rules engine (2 tests): GCG-92, GCG-57
- [ ] **MP 13.1** Co-op availability and the co-op screen (2 tests): MP-6
- [ ] **MP 13.2** Applying, accepting and joining a world (4 tests): MP-14, MP-18, MP-59
- [ ] **MP 13.4** Leaving, kicking and the dissolve (3 tests): MP-27, MP-32, MP-33
- [ ] **MP 13.5** Co-op world chat (1 test): MP-36
- [ ] **MP 13.6** Co-op matching (2 tests): MP-37, MP-41
- [ ] **MP 13.7** Region services in multi (16 tests): MP-43, MP-45, MP-46, MP-47, MP-48, MP-49, MP-50, MP-51, MP-52, MP-54, MP-55, MP-57, MP-68, MP-69
- [ ] **PLT 14.1** The client patch (11 tests): PLT-1, PLT-3, PLT-4, PLT-5, PLT-6, PLT-8, PLT-9, PLT-10, PLT-11
- [ ] **PLT 14.2** Keys and crypto (2 tests): PLT-14, PLT-18
- [ ] **PLT 14.3** Accounts and the account login (13 tests): PLT-239, PLT-240, PLT-22, PLT-24, PLT-26, PLT-27, PLT-28, PLT-241, PLT-29, PLT-30, PLT-31, PLT-34, PLT-38
- [ ] **PLT 14.4** SDK web endpoints (11 tests): PLT-40, PLT-41, PLT-247, PLT-248, PLT-249, PLT-43, PLT-45, PLT-46, PLT-47
- [ ] **PLT 14.5** Region list and dispatch (4 tests): PLT-56, PLT-57, PLT-60, PLT-61
- [ ] **PLT 14.6** KCP (6 tests): PLT-62, PLT-64, PLT-65, PLT-66, PLT-251, PLT-254
- [ ] **PLT 14.7** Gate sessions: frames, keys, version and limits (8 tests): PLT-73, PLT-74, PLT-75, PLT-83, PLT-84
- [ ] **PLT 14.8** Gate login, routing and kicks (9 tests): PLT-87, PLT-255, PLT-256, PLT-257, PLT-258, PLT-90, PLT-95, PLT-97
- [ ] **PLT 14.9** Node: the region registry and login arbitration (5 tests): PLT-100, PLT-102, PLT-107, PLT-109
- [ ] **PLT 14.10** Dbgate: the region's database door (5 tests): PLT-111, PLT-116, PLT-117, PLT-118, PLT-119
- [ ] **PLT 14.12** The broker: in-process, hub and NATS (1 test): PLT-131
- [ ] **PLT 14.13** The gate to game tunnel (1 test): PLT-143
- [ ] **PLT 14.14** Game engine core: ECS, signals, timers and persistence (2 tests): PLT-151, PLT-263
- [ ] **PLT 14.15** The Lua VM (2 tests): PLT-157, PLT-161
- [ ] **PLT 14.16** The resource pack (4 tests): PLT-165, PLT-167, PLT-176
- [ ] **PLT 14.17** The protocol toolchain and client versions (3 tests): PLT-188, PLT-190, PLT-191
- [ ] **PLT 14.18** Shared types (1 test): PLT-196
- [ ] **PLT 14.19** Operator tools: admin API and CLI (30 tests): PLT-201, PLT-204, PLT-205, PLT-289, PLT-290, PLT-291, PLT-293, PLT-295, PLT-297, PLT-206, PLT-207, PLT-298, PLT-299, PLT-300, PLT-208, PLT-209, PLT-210, PLT-211, PLT-301, PLT-302, PLT-303, PLT-212, PLT-214, PLT-216
- [ ] **PLT 14.20** Server bootstrap: config, logging, metrics and shutdown (3 tests): PLT-217, PLT-218, PLT-220
- [ ] **PLT 14.21** The all-in-one binary and the plugin facade (1 tests): PLT-226, PLT-227
- [ ] **PLT 14.22** Containers, deployment and CI (11 tests): PLT-228, PLT-229, PLT-230, PLT-231, PLT-232, PLT-307, PLT-233, PLT-234, PLT-236
- [ ] **PRO 15.1** Codec crate and generator (2 tests): PRO-8
- [ ] **PRO 15.2** Session and login (3 tests): PRO-18, PRO-19
- [ ] **PRO 15.3** Scene entry and transfer (3 tests): PRO-27, PRO-32
- [ ] **PRO 15.4** Entities, AI and movement (2 tests): PRO-36
- [ ] **PRO 15.5** Game time, camera and reminders (2 tests): PRO-43, PRO-44
- [ ] **PRO 15.7** Party and avatars (1 test): PRO-56
- [ ] **PRO 15.12** Quests, talks, watchers and the codex (1 test): PRO-87
- [ ] **PRO 15.14** Gadget wheel and portable waypoints (1 test): PRO-152
- [ ] **PRO 15.15** Dungeons, tower and matching (5 tests): PRO-113
- [ ] **PRO 15.16** Crafting and fishing (1 test): PRO-118
- [ ] **PRO 15.17** Shops, wishes, battle pass and top-up (1 test): PRO-122
- [ ] **PRO 15.18** Mail (1 test): PRO-126

## 4. Blocked

Bugs are in section 1. By blocker: client recovery, human decisions, prerequisites, then server data (079 entry titles).

- [ ] client recovery (045 open question: area level override): CMB-33
- [ ] client recovery (060 open question 2: notify fields 1 and 13, reply field 9): QST-122
- [ ] client recovery (060 open question 3: what the "Use Long-Term Encounter Points" button sends): QST-125
- [ ] client recovery (6.5 to 7.0 scene entity id): WLD-356
- [ ] client recovery (7.2 Leave Domain for a char master row, CAT-2): DUN-85 (test)
- [ ] client recovery (7.2 Sennight Gauntlet progress bar source): GCG-42 (test)
- [ ] client recovery (7.2 `AddNoGachaAvatarCardNotify` level fields): ACC-129
- [ ] client recovery (7.2 `AvatarChangeElementTypeRsp`): ACC-149
- [ ] client recovery (7.2 `AvatarExpeditionStartRsp` field 12): ACC-168
- [ ] client recovery (7.2 `CheckAddItemExceedLimitNotify` item lists): ACC-96
- [ ] client recovery (7.2 `CombatEndType` values and a combat end list): DUN-65
- [ ] client recovery (7.2 `PROP_MAX_TPS_STAMINA` number): FEA-143
- [ ] client recovery (7.2 `PlayerLoginReq`, `PlayerLoginRsp` and `GetPlayerTokenRsp` fields): PLT-92
- [ ] client recovery (7.2 `ReliquaryDecomposeReq`): ACC-264
- [ ] client recovery (7.2 `SetIsAutoUnlockSpecificEquipReq`): ACC-262
- [ ] client recovery (7.2 `Summon` keys for `hasDrop`, `isElite`, `levelDelta` and `affixList`): WLD-265
- [ ] client recovery (7.2 `TreasureMapRegionInfo` and `TreasureMapActivityDetailInfo` progress fields): FEA-273
- [ ] client recovery (7.2 coop var field): QST-239
- [ ] client recovery (7.2 fishing exits on the first cast, R01-6): WLD-290, FEA-177, FEA-318, FEA-319, FEA-320
- [ ] client recovery (7.2 name map keys the values cannot place, 018's "Entries server plans need"): PLT-287
- [ ] client recovery (7.2 names only `GearActivityFinishPlayPictureRsp`): FEA-286
- [ ] client recovery (7.2 reaction to `AvatarWeaponSkinDataNotify`, its timestamp and the use time type key): ACC-156
- [ ] client recovery (7.2 team counter notifies): ACC-191
- [ ] client recovery (7.x chunking rule and whether the client compresses its own frames): PLT-78
- [ ] client recovery (70900006's obfuscated gear field, which may allow 8): WLD-215
- [ ] client recovery (Imaginarium Theater extra targets: who counts `TRIGGER_ELEMENT_REACTION` and what its params mean): QST-240
- [ ] client recovery (Imaginarium Theater rules and messages): FUT-11
- [ ] client recovery (R12-1: every 7.2 activity with watchers except 5099 draws a blank events page, so nothing can be claimed there): FEA-337 (test), FEA-338 (test)
- [ ] client recovery (Stygian Onslaught rules and messages): FUT-12
- [ ] client recovery (`AbilityInvocationFixedNotify` invoke fields): PRO-50
- [ ] client recovery (`AbilityMixinGlobalShield.max_shield`): DUN-79
- [ ] client recovery (`ActivityBannerClearReq` and `ActivityPlayOpenAnimNotify` have no 7.2 type): FEA-235
- [ ] client recovery (`ActivityBannerClearReq`, `ActivityPlayOpenAnimNotify` cmd ids): PRO-131
- [ ] client recovery (`AddNoGachaAvatarCardNotify` `initial_level`, `initial_promote_level`): PRO-60
- [ ] client recovery (`AvatarSkillDepotExcelConfigData` special proud skill open keys, `AvatarFlycloakExcelConfigData` id pair): PLT-282
- [ ] client recovery (`BackRebornGalleryReq` 7.2 command id): WLD-330
- [ ] client recovery (the loop dungeon condition and reward requests have no 7.2 type): FEA-248
- [ ] client recovery (`ChapterStateNotify` `need_player_level`, `need_begin_time`): PRO-164
- [ ] client recovery (`CharAmusementInfo` `preview_stage_index`, `total_cost_time`): PRO-185
- [ ] client recovery (`CharAmusementInfo` `total_cost_time` and `preview_stage_index`): WLD-384
- [ ] client recovery (`CheckAddItemExceedLimitNotify` item lists): PRO-66
- [ ] client recovery (`CityReputationInfo` parent quest lists): PRO-167
- [ ] client recovery (`CoinCollectChooseSkillReq` 7.2 command id): WLD-381
- [ ] client recovery (`CoinCollectChooseSkillReq` cmd id): PRO-180
- [ ] client recovery (`CrystalLinkEnterDungeonReq` has no 7.2 command id): FEA-255
- [ ] client recovery (`EnterIrodoriChessDungeonReq` 7.2 command id): WLD-389
- [ ] client recovery (`EntityFightPropChangeReasonNotify.change_hp_debts`): PRO-51
- [ ] client recovery (`EntityMoveRoomNotify` 7.2 command id): WLD-65
- [ ] client recovery (`EntityMoveRoomNotify` cmd id): PRO-163
- [ ] client recovery (`ExpeditionChallengeEnterRegionNotify` cmd id, `cur_challenge_id`): PRO-182
- [ ] client recovery (`FungusCultivateReq` and `FungusRenameReq` have no 7.2 type): FEA-267
- [ ] client recovery (`FungusCultivateReq` has no 7.2 type): FEA-347
- [ ] client recovery (`FurnitureMakeHelpReq` cmd id): PRO-158
- [ ] client recovery (`FurnitureMakeHelpReq` command id): HOM-42
- [ ] client recovery (`GCGArenaSettle`'s win and fail counts, so `GCGSettleNotify.arena_settle`): GCG-102
- [ ] client recovery (`GCGPVEStartGameRsp` has no 7.2 command id): GCG-103
- [ ] client recovery (`GCGTCTavernInfoNotify` fields 3 and 10, the invited character's 7.2 point): GCG-41
- [ ] client recovery (`GachaActivityCreateRobotReq` has no 7.2 message): FEA-346
- [ ] client recovery (`GalleryFlowerCatchNotify` 7.2 command id): WLD-337
- [ ] client recovery (`GalleryStopNotify` `reason` field): WLD-379
- [ ] client recovery (`GetCityReputationMapInfoRsp` city lists and new flags): PRO-97
- [ ] client recovery (`HomeLimitedShopGoods` goods id, disable type and buy limit): PRO-170
- [ ] client recovery (`HomePlantInfoReq` command id): HOM-51
- [ ] client recovery (`InBattleMechanicusBuildingPointsNotify` 7.2 command id): WLD-348
- [ ] client recovery (`JourneyStartPickGameReq`, `JourneyInvitePickGameReq`, `GCGPickDetailReq`, `GCGPickGiveUpReq` and the `GCGPick*` replies have no 7.2 command id): GCG-104
- [ ] client recovery (`LanternRiteDoFireworksReformReq` cmd id): PRO-177
- [ ] client recovery (`LevelEntity` and `dungeonAbilities` binout keys): PLT-172
- [ ] client recovery (`META_TRIGGER_ELEMENT_REACTION`'s reaction, source and reactor type fields): DUN-77, DUN-78
- [ ] client recovery (`MistTrialFloorLevelNotify`, `DigActivityMarkPointChangeNotify` cmd ids): PRO-183
- [ ] client recovery (`PlayerEyePointStateNotify` region ids): PRO-34
- [ ] client recovery (`PlayerEyePointStateNotify` region ids): WLD-360
- [ ] client recovery (`PlayerGetForceQuitBanInfoReq`'s 7.2 command id): FEA-331
- [ ] client recovery (`PlayerLoginReq.client_token`, the four `PlayerLoginRsp` fields): PRO-17
- [ ] client recovery (`QuestProgressUpdateNotify.fail_progress_list`): PRO-92
- [ ] client recovery (`QuestUpdateQuestTimeVarNotify` cmd id): PRO-165
- [ ] client recovery (`QuickUseWidgetReq.is_force_ignore_cd`): PRO-105
- [ ] client recovery (`RedeemLegendaryKeyReq` cmd id): PRO-166
- [ ] client recovery (`RedeemLegendaryKeyReq` command id): QST-233
- [ ] client recovery (`SceneGalleryLuminanceStoneChallengeInfo` counts and `LuminanceStoneChallengeGallerySettleInfo`): WLD-341
- [ ] client recovery (`StartArenaChallengeLevelReq` has no 7.2 command id): DUN-8
- [ ] client recovery (`StartEffigyChallengeReq` has no 7.2 command id; only the console enters): FEA-245
- [ ] client recovery (the vintage camp notifies have no 7.2 command id): FEA-263
- [ ] client recovery (`VintageHuntingStartGalleryReq` has no 7.2 message): FEA-340
- [ ] client recovery (`WinterCampEditSnowmanCombinationReq` and the winter camp gift, wish, reward and triathlon restart requests have no 7.2 command): FEA-343
- [ ] client recovery (`WorldRoutineTypeInfo` progress fields): PRO-168
- [ ] client recovery (`fail_progress_list` field of the 7.2 `QuestProgressUpdateNotify`): QST-209
- [ ] client recovery (`maxHpDebtRatio` and `hpDebtTags`, hidden in 7.2; 018 names): CMB-70
- [ ] client recovery (a 7.2 screen listing finished quests): QST-21 (test)
- [ ] client recovery (a 7.2 screen that lists finished world quests; the quest log has no completed tab): QST-21 (test)
- [ ] client recovery (a 7.2 screen that reads `ChapterStateNotify`): QST-25 (test)
- [ ] client recovery (a 7.2 screen that shows `ChapterStateNotify`; Tribal Chronicles reads the tribal chapter list instead, see `tribal.rs`): QST-25 (test)
- [ ] client recovery (a captured 7.2 session of hits with their client numbers): CMB-31
- [ ] client recovery (a captured `AbilityControlBlock` and a captured session's local ids): CMB-101
- [ ] client recovery (each cond's meaning, by the recovery rule of 059): QST-39
- [ ] client recovery (each content's meaning, by the recovery rule of 059): QST-59
- [ ] client recovery (each exec's meaning, by the recovery rule of 059): QST-77
- [ ] client recovery (no 7.2 command id; 060 open question 1): QST-135
- [ ] client recovery (no 7.2 field carries them): FEA-153
- [ ] client recovery (rule 3's reaction rule text): GCG-65
- [ ] client recovery (scene play invite and owner messages): WLD-352
- [ ] client recovery (the 7.2 Stellar Reunion messages and client logic): FUT-13
- [ ] client recovery (the 7.2 `HomeWorldBgmExcelConfigData` room and exterior usable keys): HOM-34
- [ ] client recovery (the 7.2 client has no command id for it, and the base schema lacks the command): FEA-92
- [ ] client recovery (the 7.2 fields of those mixins): CMB-32
- [ ] client recovery (the 7.2 pose notify): ACC-158
- [ ] client recovery (the 7.2 tank config, `Fishtank.json` unreadable in the dump): HOM-56
- [ ] client recovery (the 7.2 widget type registry): FEA-182
- [ ] client recovery (the Bartender request cmd ids): PRO-173
- [ ] client recovery (the Channeller Slab loop dungeon cmd ids): PRO-161
- [ ] client recovery (the Effigy Challenge cmd ids): PRO-160
- [ ] client recovery (the Fleur Fair cmd ids): PRO-179
- [ ] client recovery (the Fungus cmd ids): PRO-176
- [ ] client recovery (the Lua key that fills `pos_follow_config_id_map`; it is not in the 3.4 sources): HOM-100
- [ ] client recovery (the Sea Lamp cmd ids): PRO-174
- [ ] client recovery (the V2 enter request has no 7.2 command id; only the console enters): FEA-246
- [ ] client recovery (the activity dungeon entry cmd ids): PRO-159
- [ ] client recovery (the anchor point cooldown fields): PRO-104
- [ ] client recovery (the background widget's kind): FEA-201 (test)
- [ ] client recovery (the balloon notifies' 7.2 command ids): WLD-335
- [ ] client recovery (the client ack has no 7.2 command): FEA-151
- [ ] client recovery (the fall notifies' 7.2 command ids): WLD-336
- [ ] client recovery (the gallery score notify cmd ids): PRO-184
- [ ] client recovery (the hit and fall notifies' 7.2 command ids): WLD-338
- [ ] client recovery (the invite countdown, `getInviteValidTimeSec`, is not in the 7.2 client): FEA-330
- [ ] client recovery (the listed activity request cmd ids): PRO-181
- [ ] client recovery (the listed card game message fields): PRO-143
- [ ] client recovery (the loop dungeon requests have no 7.2 command id): FEA-247
- [ ] client recovery (the mp play requests have no 7.2 command id): FEA-215
- [ ] client recovery (the rogue diary start requests' 7.2 command ids): FEA-283
- [ ] client recovery (the roguelike and rogue diary cmd ids): PRO-178
- [ ] client recovery (the row reader's byte for the flag): DUN-15
- [ ] client recovery (the rule row's timer and draw fields): GCG-54
- [ ] client recovery (the slot order of `CONST_VALUE_HOME_BLUEPRINT_CD_LIMIT`; `PlayerApplyCreateBlueprintNotify` command id): HOM-77
- [ ] client recovery (the three requests have no 7.2 command id): FEA-228
- [ ] client recovery (the trigger collection order): GCG-58
- [ ] client recovery (the unused `TribalReputation` fields, the rows' `LLJPGFLHBBJ` and the request that claims them): FEA-315
- [ ] client recovery (their 7.2 command ids, 051 task): WLD-344
- [ ] client recovery (their 7.2 inputs, see 045's progress): CMB-109
- [ ] client recovery (their command ids): HOM-57
- [ ] client recovery (v72 field for `murderer_entity_id`): DUN-38
- [ ] client recovery (v72 numbers of `invoke1st` to `invoke6th`): CMB-92
- [ ] client recovery (what drives the 7.2 host HUD 1P marker, 033 Q3): MP-16
- [ ] client recovery (what makes the 7.2 client give a monster its named top bar): WLD-300
- [ ] client recovery (where the 7.2 client offers the main house entry; the teapot's F enters the realm directly): PRO-133 (test)
- [ ] client recovery (which 7.2 `GroupLinksBundle` column is `isDefaultShowMark`): PLT-175
- [ ] client recovery (which game hours count as daytime for `IS_DAYTIME`, by the recovery rule of 059): QST-261
- [ ] human decision (005 open questions: the agent's eviction choices, the `Evicted` close cause and its `Timeout` code, await confirmation): PLT-68
- [ ] human decision (007 open questions 2 and 3: payload placement shapes and a selector re-sent without its payload): PLT-185
- [ ] human decision (008 open question 1: the pointer commit subject): PLT-195
- [ ] human decision (008 open questions 2 to 4: base names the 7.2 dump contradicts, the confidence tier of label-built names, contested same-label claims): PLT-194
- [ ] human decision (009 q1): PRO-26
- [ ] human decision (009 q2): PRO-149
- [ ] human decision (009 q4: 9800 is the only candidate, unconfirmed): PRO-89
- [ ] human decision (009 q5): PRO-81
- [ ] human decision (009 q6): PRO-45
- [ ] human decision (010 open question: renumber `AuditKind` behind an `AUDIT_KIND_NONE = 0` or record an exception): PLT-136
- [ ] human decision (013 open question 1: past `max_handshakes`, close at once or queue with a bound): PLT-142
- [ ] human decision (014 open question 1: keep the Postgres trim mark upsert or switch to `FOR UPDATE`): PLT-124
- [ ] human decision (014 open question 2: keep refusing a standalone MongoDB server): PLT-125
- [ ] human decision (016 open question: reword 001's data principle to name the zip form): PLT-166
- [ ] human decision (018 open questions): PLT-181
- [ ] human decision (018: the extraction is still undesigned): PLT-179
- [ ] human decision (019 open question: what `AbilityLuaCall` passes to `call_with_args`, `param` alone or more; answered for gadgets only): PLT-160
- [ ] human decision (021 open question: make clearing an unresolved slot expressible for a guest): PLT-153
- [ ] human decision (022 open question: wait 60 s for the `World` stage's ping or 5 s for every stage): PLT-225
- [ ] human decision (023 open question: add a version to `AccountInfo`, or document sdk as single-instance): PLT-35
- [ ] human decision (023 open question: keep the fixed 32 in-flight bound or make it configurable): PLT-244
- [ ] human decision (025 open question 7: keep a failed list for 15 s or clear it at once): PLT-59
- [ ] human decision (026 open question 1: an unset `advertise_host` defaults to `127.0.0.1` or follows the bound address): PLT-82
- [ ] human decision (026 open question 2: whether a flood should close the session by default): PLT-76
- [ ] human decision (027 open question 1): PLT-99
- [ ] human decision (027 open question 3: abort a grant node returns after the session closed mid-request, or leave it to node's pending expiry): PLT-261
- [ ] human decision (028 open question 5: report a lower-epoch re-announcement on the same game as a conflict): PLT-108
- [ ] human decision (028 open questions 1 and 2: require synced clocks on node and server hosts): PLT-104
- [ ] human decision (028 open questions 3 and 4: report the previous presence while a relogin is pending, and restore it when its target game is purged): PLT-103
- [ ] human decision (029 open question 1: the retcode a trim past the last issued seq answers): PLT-115
- [ ] human decision (029 open question 2: keep `pub mod ops` public for `tests/ops.rs`, or move the suite into the crate): PLT-123
- [ ] human decision (029 open question 3: cap or tie `lanes` to the pool size): PLT-114
- [ ] human decision (030 open questions 2, 3 and 5: bound the world wait by the save drain timeout, keep the schedule rebuild after a panic, cap the deferred drain per wake): PLT-156
- [ ] human decision (031 open question 2): ACC-253
- [ ] human decision (031 open question 3): ACC-252
- [ ] human decision (033 Q1), human decision (033 Q2): HOM-14
- [ ] human decision (035 open question: keep the grant guard on `create_account`): PLT-203
- [ ] human decision (037 open question 2: what discover refresh and change-character-index do): GCG-30
- [ ] human decision (039 open question 2, keep the pick until evidence shows a tag dropped): WLD-99
- [ ] human decision (039 open question 3, a margin around the polygon): WLD-76
- [ ] human decision (040 open question 1): WLD-63
- [ ] human decision (044 open question: scene leave guards): CMB-121
- [ ] human decision (045 open question: `AvatarSkillInfoNotify` on a full entry): CMB-154
- [ ] human decision (045 open question: `SwitchHealToHPDebtsMixin` payload): CMB-71
- [ ] human decision (045 open question: read a raw ball body through the protocol facade, or leave it unread): CMB-54
- [ ] human decision (045 open question: special energy gauge source): CMB-52
- [ ] human decision (046 open question 2): WLD-138
- [ ] human decision (046 open question 3, off by default until each group's suite is settled): WLD-118
- [ ] human decision (047 open question: `isSuccessWhenNotSettled`): DUN-15
- [ ] human decision (048 open question on bare chests, keep official `FAIL`): WLD-224
- [ ] human decision (048 open question on boss chest stand-ins): WLD-241
- [ ] human decision (048 open question on packs without `BinOutput/LevelDesign/Routes`): WLD-274
- [ ] human decision (048 open question, a stricter switch to stop it): WLD-273
- [ ] human decision (049 open question 1, the 7.2 `SceneEntityAiInfo` route field 9): WLD-321
- [ ] human decision (049 open question 3, the seeded `maxCount`): WLD-250
- [ ] human decision (049 task `npc/scope.rs`: whether quest-created NPCs take quest visibility): WLD-323
- [ ] human decision (053 open question on `GetConfigIdByEntityId` for a missing entity, 0 or -1): WLD-167
- [ ] human decision (053 open question on `StopReminderNotify` 4838 and `SetLimitOptimizationNotify`): WLD-160, WLD-365
- [ ] human decision (053 open question on a fractional `delay_time`, truncated): WLD-204
- [ ] human decision (053 open question on the reference-only names): WLD-161, WLD-366, WLD-367, WLD-368
- [ ] human decision (054 open question 1): ACC-75
- [ ] human decision (054 open question 2): ACC-64
- [ ] human decision (054 open question 3): ACC-78
- [ ] human decision (056 open question 8): ACC-158
- [ ] human decision (058 open question "Quest 0 placeholder accept lists"; default: excluded): QST-87
- [ ] human decision (058 open question "Quest scripts"): QST-18
- [ ] human decision (058 open question "Random parent quests": official creates them only from scene encounters): QST-16
- [ ] human decision (058 open question "The 7.2 tribal chapter list"): QST-26
- [ ] human decision (058 open question "`BinOutput/Quest/` fill for 13 excel quest 0 placeholders"; default: kept): QST-87
- [ ] human decision (059 open question "UNREGISTER_DYNAMIC_GROUP third param"): QST-71
- [ ] human decision (059 open question "finishCondComb / failCondComb of mixed lists"): QST-40
- [ ] human decision (061 open question 1: `OBTAIN_AVATAR`'s filter type slot): QST-234, QST-254
- [ ] human decision (061 open question 2: `LEVEL_AVATAR_FINISH_DUNGEON_COUNT`'s slot order): QST-237
- [ ] human decision (063 Q1): FEA-13
- [ ] human decision (064 Q1): FEA-51
- [ ] human decision (064 Q2): FEA-53
- [ ] human decision (067 open question 2): QST-199
- [ ] human decision (068 Q1, Q2): FEA-108
- [ ] human decision (068 Q3, Q4): FEA-106
- [ ] human decision (072 Q1): FEA-195
- [ ] human decision (074: official 3.4 has no card game arena, PvE activity or pick duel; each needs a design): GCG-102, GCG-103, GCG-104
- [ ] human decision (075 Q1): HOM-76
- [ ] human decision (076 open question 1: confirm the assumption Cicin's Cold Glare is built on, that Cryo Cicins' usages pass their limit and stay): GCG-80
- [ ] human decision (076 open question 2: what Iansan's Caloric Balancing Plan counts, prepared skills or Plunging Attacks, and whose Nightsoul points it reads): GCG-80
- [ ] human decision (076 open question 3: whether Crucible of Death and Life's "Skills no longer consume Nightsoul points" covers Mavuika's Flamestrider Techniques or her Ring, which keyword 58 says are no skills): GCG-80
- [ ] human decision (076 open question 4: which Normal Attack Mika's Soulwind makes cheaper, and when his talent's +2 lands, since a Normal Attack ends the turn): GCG-80
- [ ] human decision (077 open question: whether native Windows splits `Astrolabe.dll.orig.<name>` at the last dot and finds the original in `Plugins/` as Wine does): PLT-238
- [ ] human decision (080 open question "Per-row provenance": a row field or the README sentence): QST-96
- [ ] human decision (080 open question on the `source` of rows that replace derived ones: `Curated` or a new source value): QST-96
- [ ] human decision (q077 follow-up): QST-123 (test)
- [ ] human decision (062 open question: confirm the GM fungus cultivation taking official's cultivate row and step, built on that reading, for `FUNGUS_FIGHTER_CULTIVATE_FUNGUS`): QST-273
- [ ] human decision (shelved 2026-11-17: "No guard"; revived when a new client build is added, `scan` shows different instruction lengths at the site, or a run crashes at the server key site): FUT-14
- [ ] prerequisite (067's achievements): QST-149 (test), QST-166 (test)
- [ ] prerequisite (CMB-98): CMB-97 (test)
- [ ] prerequisite (FEA-285: the arena challenge activity): QST-237
- [ ] prerequisite (QST-16): QST-216 (test), QST-222 (test)
- [ ] prerequisite (`tp` entering scene 6): FEA-265 (test)
- [ ] prerequisite (a 7.2 draft that autostarts a gallery outside the island party; none does): FEA-220 (test)
- [ ] prerequisite (a 7.2 fail settle while a die prompt is up in a row with the flag; none of the 27 has a time limit): DUN-94 (test)
- [ ] prerequisite (a 7.2 gadget config that lists `entityTags.initTags`; none does): WLD-221 (test)
- [ ] prerequisite (a 7.2 group script turning interact on for gadget 70510009; none does): QST-236 (test)
- [ ] prerequisite (a 7.2 group that sets `is_trigger_reload_group`; none does): WLD-113 (test)
- [ ] prerequisite (a 7.2 matched play that opens; none does): FEA-328 (test)
- [ ] prerequisite (a 7.2 monster config that lists `entityTags.initTags`; none does): WLD-305 (test)
- [ ] prerequisite (a 7.2 monster drop holding an `autoEnterBag` material; none does): WLD-254 (test)
- [ ] prerequisite (a 7.2 play that spawns the `TowerDefenceV4` towers): CMB-128 (test)
- [ ] prerequisite (a 7.2 row using `HOME_DO_PLANT`; none does): HOM-108 (test)
- [ ] prerequisite (a 7.2 row using `OBTAIN_AVATAR`; none does): QST-254 (test)
- [ ] prerequisite (a 7.2 script that starts a handball gallery): WLD-340 (test)
- [ ] prerequisite (a 7.2 team that puts `TeamAbility_StarSuperconductor_Buff_AddHurt` on the active avatar): CMB-132 (test)
- [ ] prerequisite (a 7.2 web event listing watcher 5002005): QST-160 (test)
- [ ] prerequisite (a 7.2 web event listing watcher 5003020): QST-167 (test)
- [ ] prerequisite (a Beyond handbook owner adding its watchers): QST-148 (test)
- [ ] prerequisite (a foggy maze the 7.2 client draws; 3001 is the only one, L13-3): DUN-89 (test), DUN-91 (test)
- [ ] prerequisite (a kind that raises an activity score): FEA-234 (test)
- [ ] prerequisite (a pack rebuilt with the resource pack's `Official` accept rows): QST-258 (test)
- [ ] prerequisite (a reachable Pitch Pot or toy brick gadget): CMB-83 (test)
- [ ] prerequisite (a reachable world gallery, 051's Stage A task): WLD-326 (test)
- [ ] prerequisite (a three-game setup; the local run starts one game server): HOM-15 (test)
- [ ] prerequisite (a world pickup that calls `check_loose`): ACC-95 (test)
- [ ] prerequisite (activity 2001 open with its watchers and a gadget 70950021 spawned): QST-270 (test)
- [ ] prerequisite (activity 2011, Michiae Matsuri, open with its watchers, and a wisp of 28050105 spawned): QST-235 (test)
- [ ] prerequisite (activity dungeons: the ten 7.2 `DungeonLevel` gadget configs belong to them): WLD-302 (test)
- [ ] prerequisite (an activity listing the 1200101 watchers, with group 302001005 in the pack): QST-246 (test)
- [ ] prerequisite (an activity listing watcher 1200522, of the same activity as 1200524): QST-263 (test)
- [ ] prerequisite (an activity listing watcher 1200524; no 7.2 activity does): QST-236 (test)
- [ ] prerequisite (an activity listing watcher 1300126; no 7.2 activity does): FEA-138 (test)
- [ ] prerequisite (an activity listing watcher 1300136; no 7.2 activity does): FEA-137 (test)
- [ ] prerequisite (an activity that lends mirror avatars): ACC-173 (test)
- [ ] prerequisite (drowning that kills the whole team): CMB-134 (test)
- [ ] prerequisite (region 14 of activity 5011 reachable while a battle pass season on schedule 1200 runs): QST-271 (test)
- [ ] prerequisite (something that pushes the `AddServerBuff` intent; nothing does yet): CMB-164 (test)
- [ ] prerequisite (the 7.2 client lacks `ChannellerSlabSaveAssistInfoReq`): FEA-248, PRO-161
- [ ] prerequisite (the 7.2 client lacks `IrodoriEditFlowerCombinationReq`, `IrodoriScanEntityReq` and `IrodoriFillPoetryReq`): QST-58, FEA-358
- [ ] prerequisite (the 7.2 client lacks `VintageDecorateBoothReq`): FEA-263
- [ ] prerequisite (the 7.2 client lacks the Vintage Market requests): PRO-175, FEA-341
- [ ] prerequisite (the 7.2 client lacks the expedition requests): FEA-259, PRO-182
- [ ] prerequisite (island party galleries, a transfer guard play, an operator co-op block, scene play battles): MP-7
- [ ] server data (079 "Access card upgrades"): ACC-200 (test)
- [ ] server data (079 "Activity group loading execs"): WLD-331, FEA-256
- [ ] server data (079 "Activity schedules and conditions"): QST-35 (test), QST-65 (test), FEA-224, PLT-271, PLT-288, PRO-127
- [ ] server data (079 "Artifact stat weights"): ACC-121, PLT-273
- [ ] server data (079 "Avatar rename mails"): ACC-175
- [ ] server data (079 "Battle pass reward plans"): FEA-51, FEA-53, PLT-267
- [ ] server data (079 "Battle pass seasons"): FEA-43, FEA-46
- [ ] server data (079 "Blossom day offset"): FEA-128
- [ ] server data (079 "Boss and blossom chests"): WLD-233, WLD-239, DUN-44, FEA-132
- [ ] server data (079 "Card game card count limits"), server data (079 "GCG skill configs"): PLT-279
- [ ] server data (079 "Challenge settle and counting"): DUN-12
- [ ] server data (079 "Char amusement overall server fields"): WLD-346, FEA-249
- [ ] server data (079 "Chest drop fields in group scripts"): WLD-224
- [ ] server data (079 "Chest drop tags"): WLD-222
- [ ] server data (079 "Codex capture and fish counts"): QST-241
- [ ] server data (079 "Common Lua module bodies"): WLD-122, WLD-325 (test), WLD-326 (test), WLD-329 (test), WLD-335, DUN-92, FEA-272, FEA-280
- [ ] server data (079 "Common Lua module bodies"), server data (079 "Gadget and monster controllers"): CMB-162
- [ ] server data (079 "Coop point ends and quest coop points"): QST-232, QST-134
- [ ] server data (079 "Custom dungeon tables and stages"): FEA-223
- [ ] server data (079 "Daily commission pools"): QST-114, PLT-270
- [ ] server data (079 "Death zone and regional play configs"): FEA-173, FEA-174, FEA-176, FEA-204, PLT-272
- [ ] server data (079 "Distance check const slot order"): WLD-218
- [ ] server data (079 "Drop landing and spread constants"): WLD-252, WLD-254
- [ ] server data (079 "Drop trees"): WLD-222
- [ ] server data (079 "Drop trees"), server data (079 "Chest drop tags"), server data (079 "Monster drop tags"), server data (079 "Subfield drops"): PLT-264
- [ ] server data (079 "Dungeon first pass rewards"): ACC-204
- [ ] server data (079 "Dungeon previous difficulty gates"): DUN-21
- [ ] server data (079 "Dungeon strengthen points"): DUN-41
- [ ] server data (079 "Duplicate character conversion"): ACC-127, FEA-19
- [ ] server data (079 "Encounter point amounts"): QST-231, PLT-269
- [ ] server data (079 "Escoffier cook drops"): FEA-106
- [ ] server data (079 "Exhibition keys, series and displays"): FEA-287, FEA-288 (test), FEA-289
- [ ] server data (079 "Expiring material delete rows"): ACC-124
- [ ] server data (079 "Fish catch drops"): FEA-318
- [ ] server data (079 "Fleur fair dungeon params and section execs"): WLD-349, FEA-279
- [ ] server data (079 "Fungus fighter opening execs"): FEA-266
- [ ] server data (079 "GCG AI trees and timing"): GCG-67
- [ ] server data (079 "GCG card preview flags"): GCG-68
- [ ] server data (079 "GCG match punish times"): GCG-46
- [ ] server data (079 "GCG skill configs"): GCG-81
- [ ] server data (079 "GCG tavern character quests"): GCG-41
- [ ] server data (079 "GCG tavern refresh interval"): GCG-38
- [ ] server data (079 "GCG week guest open conditions"): GCG-43
- [ ] server data (079 "Gacha banners and pools"): FEA-2, FEA-18, FEA-23, FEA-31, PLT-265
- [ ] server data (079 "Gadget and monster controllers"): WLD-195, WLD-370, CMB-112, PLT-276
- [ ] server data (079 "Gadget chain event groups"): WLD-369
- [ ] server data (079 "Gadget play configs"): WLD-202
- [ ] server data (079 "Gallery and activity ability groups"): WLD-331, CMB-98, FEA-246
- [ ] server data (079 "Gallery transfer points and timeout"): FEA-220
- [ ] server data (079 "Gameplay recommendation config"): ACC-177
- [ ] server data (079 "Gate per-command frequency limits"): PLT-77
- [ ] server data (079 "Gather respawn and gather point lists"): WLD-203, WLD-247
- [ ] server data (079 "Gear start and stop values"): WLD-215
- [ ] server data (079 "Group link bundle server fields"): FEA-171, FEA-172, FEA-284, PLT-175
- [ ] server data (079 "Hide and seek skill gallery indexes"): WLD-386, FEA-275
- [ ] server data (079 "Home block auto-gen configs"): HOM-21 (test), HOM-22
- [ ] server data (079 "Home furniture group configs"): HOM-80, HOM-81
- [ ] server data (079 "Home furniture group configs"), server data (079 "Home wood exchange limit"): PLT-268
- [ ] server data (079 "Home reward event conditions"): HOM-45, HOM-92
- [ ] server data (079 "Hunting bounty finish type and associated group"): FEA-160, FEA-162, FEA-163
- [ ] server data (079 "Instable spray buff gacha"): WLD-343
- [ ] server data (079 "Item output limits"): ACC-101
- [ ] server data (079 "Level tag series beyond the client table"): WLD-99
- [ ] server data (079 "Lua key server messages"): WLD-174
- [ ] server data (079 "Mail by reason"): ACC-98, FEA-77
- [ ] server data (079 "Match punish daily recover"): FEA-216, PRO-110
- [ ] server data (079 "Mist trial exhibition server keys"): FEA-253
- [ ] server data (079 "Mist trial level execs"): FEA-250
- [ ] server data (079 "Monster drop tags"): WLD-315
- [ ] server data (079 "Natlan bounty fights and rewards"): FEA-352
- [ ] server data (079 "Natlan donation rules"): FEA-353
- [ ] server data (079 "Parent quest video keys"): QST-28 (test), PLT-266
- [ ] server data (079 "Platform exclusive gliders"): ACC-285
- [ ] server data (079 "Post-3.4 ScriptLib and region behaviour"): WLD-138, WLD-159, WLD-364
- [ ] server data (079 "Post-3.4 quest, talk and watcher server types"): QST-39, QST-59, QST-76, QST-221, QST-77, QST-102, QST-145
- [ ] server data (079 "Quest accept data"): WLD-334, QST-36 (test), QST-40, QST-210 (test), QST-43 (test), QST-211 (test), QST-48 (test), QST-214 (test), QST-52 (test), QST-215 (test), QST-56 (test), QST-57 (test), QST-63 (test), QST-65 (test), QST-67 (test), QST-72 (test), QST-75 (test), QST-87, QST-95, QST-96, QST-98 (test), QST-101 (test), QST-109 (test), QST-112 (test), FEA-159, FEA-306, FEA-307, FEA-176 (test), FEA-232 (test), GCG-1 (test), GCG-3, PLT-174, PRO-96 (test)
- [ ] server data (079 "Random tasks and encounter quests"): WLD-150 (test), QST-16, QST-128 (test), QST-269 (test)
- [ ] server data (079 "Roguelike dungeon weights"): FEA-283, QST-260
- [ ] server data (079 "Scene climate areas"): WLD-86
- [ ] server data (079 "Scene environment zones"): WLD-286
- [ ] server data (079 "Scene nav data"): WLD-105
- [ ] server data (079 "Scene point arrays"): WLD-102, WLD-275
- [ ] server data (079 "Security channel decrypt tables"): ACC-17
- [ ] server data (079 "Server group, block and scene Lua"): WLD-106, WLD-118, WLD-324
- [ ] server data (079 "Server group, block and scene Lua"), server data (079 "Common Lua module bodies"): PLT-164
- [ ] server data (079 "Sign-in, bonus and op activity schedules"): FEA-243, DUN-96, WLD-397
- [ ] server data (079 "Sign-in, bonus and op activity schedules"); nothing sends `OpActivityStateNotify` yet: PRO-128
- [ ] server data (079 "Snezhnaya frigid"): CMB-116
- [ ] server data (079 "Strongbox output pools"): ACC-264
- [ ] server data (079 "Subfield drops"): WLD-250
- [ ] server data (079 "Summer time float signal order"): FEA-268
- [ ] server data (079 "Summer time sprint boat race groups"): FEA-342
- [ ] server data (079 "Tower defense controller scripts"): WLD-348, WLD-387, WLD-388, FEA-345
- [ ] server data (079 "Traveler Pyro, Hydro and Cryo ability groups"): ACC-150, CMB-99
- [ ] server data (079 "Trial avatar combat force"): ACC-147
- [ ] server data (079 "Trial avatar loadouts"): ACC-172
- [ ] server data (079 "Tribal chapter states"): QST-26
- [ ] server data (079 "Tribal reputation refusals and info extras"): FEA-169
- [ ] server data (079 "Vehicle const slot order"): WLD-294
- [ ] server data (079 "Vision level grid widths and ranges"): WLD-62, WLD-108, PLT-278
