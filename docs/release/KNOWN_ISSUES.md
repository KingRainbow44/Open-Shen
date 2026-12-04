# Known issues

What does not work yet in this playtest, and how to get past it. Written for players: say what you
will see and what to do, not why. The part below the line is the auditors' working seed; it goes
before the list is handed out.

## For playtesters

Each issue is one entry under its area: what goes wrong, then the workaround, or "none yet".

```md
- **<What goes wrong, as the player sees it.>** <What to do instead, or "None yet.">
```

Areas not part of this playtest may not work at all: limited-time events, the Serenitea Pot,
minigames, fishing, gadgets, expeditions, top-up and user-generated content.

### Account and login

### The world

### Characters, combat and upgrades

### Quests and commissions

### Domains, bosses and the Spiral Abyss

### Card game

### Wishes, shop, battle pass and mail

### Exploration, achievements and the Archive

### Co-op, friends and chat

### Resin and crafting

---

## Seed: open lines on MAJOR features

Every `FAIL` and `blocked:` line on a MAJOR feature of `docs/CATALOGUE.md` at
`dfaf41239`, by release component. An auditor confirms each against the release candidate, writes
the player-facing entry above for the ones players will meet, and deletes the seed line. A
`blocked:` line under a check usually blocks only that check's setup, not the feature. A MAJOR
feature not built, or failing its smoke step, gets an entry too.

### Account, login and onboarding

- ACC-16, FAIL 2026-12-03 A-3: every ping failed the tick time check after the restart; the saved
  pivot sat ahead of the clock after an earlier `time shift`. Check: with `[game.login_save]
  ping_checks = true`, play a minute, log out, wait for the save, close and restart the client, log
  in and play a ...
- ACC-17, blocked: server data (079 "Security channel decrypt tables": a server white-box key no
  packet carries) Feature: The security channel report on `PingReq` is checked as official ...
- ACC-76, FAIL 2026-11-26 L15-5 rerun: with `quest_id` 21023 in the hint the Obtained popup still
  listed only Primogem 20, no Mora. Check: at adventure rank 60, `quest accept 2102301 --force
  @<uid>` and `quest finish` 2102301, 2102302 and 2102303 so world quest 21023 rewards ...

### Server platform

- ACC-42, blocked: human decision (keeping the test server out of swap: the first co-op leave after
  a long stay pages its memory back in) Feature: A world stays responsive under co-op load and after
  admin clock moves: requests are ...
- ACC-42, FAIL 2026-11-27 L19-2: on the optimised build the host world's `slow_inputs` went from 27
  to 36 over the three cycles (no warning printed, as the throttle skipped those counts), and the
  guest's own world logged ... Check: host and guest in co-op, guest leaves and rejoins 3 times; the
  host world's `world stats` debug line (once a minute ...
- ACC-42, FAIL 2026-11-27 L21-2: on MAIN68 the host world's `slow_inputs` went from 0 to 1 over the
  three cycles (`TowerAllDataReq took 56.812724ms to handle` on the second join), and the guest's
  own world logged ... Check: host and guest in co-op, guest leaves and rejoins 3 times; the host
  world's `world stats` debug line (once a minute ...
- ACC-42, FAIL 2026-11-27 V7-1: on MAIN72 the host world's `slow_inputs` went from 14 to 15 over the
  three cycles, the first leave's `ChangeWorldToSingleModeReq` in the host world (`leave of
  100000009 took 106.034861ms`, extract 94.9 ms ... Check: host and guest in co-op, guest leaves and
  rejoins 3 times; the host world's `world stats` debug line (once a minute ...
- ACC-42, FAIL 2026-11-28 L25-5: on MAIN93 the host world's `slow_inputs` went from 21 to 68 over
  the three cycles, all at the second and third rejoins (`CombatInvocationsNotify took 113.946868ms`
  and `141.926679ms`, 0 major faults each). ... Check: host and guest in co-op, guest leaves and
  rejoins 3 times; the host world's `world stats` debug line (once a minute ...
- ACC-42, FAIL 2026-11-28 L26-4: on MAIN97 the host world's `slow_inputs` went from 215 to 224 over
  the three cycles and the host world logged `a world call took 168.307674ms` on the second join,
  with 11752 major faults and 24 GiB of swap ... Check: host and guest in co-op, guest leaves and
  rejoins 3 times; the host world's `world stats` debug line (once a minute ...
- ACC-42, FAIL 2026-11-29 L28-7: on MAIN117 the host world's `slow_inputs` went from 9 to 18 over
  the three cycles (8 of them at the first join), and the host world logged `a world call took
  170.7ms` (10568 major faults) on the first join ... Check: host and guest in co-op, guest leaves
  and rejoins 3 times; the host world's `world stats` debug line (once a minute ...
- PLT-312, FAIL 2026-12-03 A-8: on 6868f2e08 every 7.2 client (uids 9, 27 and 12) died about 6 s
  after `PlayerLoginRsp` once `CheckSegmentCRCNotify` `{module 1, size 4096}` reached it: no
  `CheckSegmentCRCReq` came back, the gate closed each ... Check: put `[["0", "1000", "x"]]` in
  `trees/1.json`, set `[game.segment_crc] dir = "trees"`, restart the game server and log in; the
  gate trace ...
- PLT-312, FAIL 2026-12-03 A-8: the 7.2 client got `CheckSegmentCRCNotify` (module 1, offset 0, size
  4096) at login, sent no `CheckSegmentCRCReq` and crashed within six seconds, three logins out of
  three. Check: put `[["0", "1000", "x"]]` in `trees/1.json`, set `[game.segment_crc] dir =
  "trees"`, restart the game server and log in; the gate trace ...
- PLT-250, FAIL 2026-12-03 A-1: the stop reply had no `region_info`; the 7.2 client threw a
  `NullReferenceException` in its region-dispatch coroutine and stayed on "Preparing to download
  resources". Fixed for rerun: every non-success reply ... Feature: Runtime maintenance: a
  `maintenance/<region>` sdk setting (listed at start, every 60 s ...
- PLT-250, FAIL 2026-12-03 A-1: the window set (`ok`), but the 7.2 client booted under it stopped at
  "Preparing to download resources" with a `NullReferenceException` right after
  `SetServerDispatchConfig`; no maintenance dialog. The reply ... Feature: Runtime maintenance: a
  `maintenance/<region>` sdk setting (listed at start, every 60 s ...
- PLT-77, blocked: server data (079 "Gate per-command frequency limits": no packet carries them)
  Check: add `[gate.limits.cmd_frequency.PingReq]` with `discard_packet_freq_limit = 0.1` and log
  in; the session stays up, the gate warns ...
- PLT-103, blocked: human decision (028 open question 4: restore a pending relogin's previous entry
  when its target game is purged; asked again, as the case is argued not to arise) Feature: A
  relogin on another client disconnects the first as a relogin; two racing logins go to ...
- PLT-136, blocked: human decision (010 open question: renumber `AuditKind` behind an
  `AUDIT_KIND_NONE = 0` or record an exception) Feature: Internal messages are pinned by lock files
  (transport, common), so a field is never ...
- PLT-178, blocked: prerequisite (PLT-281: a released 7.2.0 pack for the job to download and
  validate) Feature: The pack tool's `validate` runs as a CI job against the pinned Open Shen
  revision.
- PLT-281, blocked: prerequisite (the end of the project: nothing is published before then, so the
  pack repository has no remote to release from) Feature: A `packs/7.2.0` pack is built and
  released, passing `the_real_pack_loads_without_errors`.
- PLT-180, blocked: human decision (018 open question: where the maintainer-supplied map data set
  comes from and which overlay tables it seeds) Feature: The pack carries the maintainer-supplied
  map data set, with the overlay tables it seeds ...
- PLT-288, FAIL 2026-12-03 A-9: after the operator entry ended Wavebinder and was removed, the
  schedule notify reopened 5357001 but `GetActivityInfoRsp` kept 5357 out (also after a relog); the
  menu never listed it again. Feature: Activity schedule entries come from the pack (a
  `Server/ActivitySchedule` table loaded by ...

### World: scenes, movement, teleports and map

- WLD-13, FAIL 2026-12-03 C-8: the map Teleport button (click and F) on a scene 3 waypoint sends no
  SceneTransToPointReq; no loading screen. Check: teleport to a waypoint in the same map, then to
  one in another map (Enkanomiya or the Chasm underground); both loading screens clear on the ...
- WLD-426, blocked: prerequisite (its only caller, the coin collect draft's
  `startCoinCollectTransferGuard`, needs the coin collect play, whose requests have no 7.2 command
  id, 009 12-03) Feature: A play's transfer guard holds a big world scene (official 3.4
  `SceneTransferGuardComp`) ...
- WLD-426, blocked: prerequisite (no 7.2 client starts a coin collect play: its requests have no
  command id, 009 12-03) Check: A hosts B, both start a coin collect draft at a coin collect
  challenge and agree; while both are moved to the start, B's teleport through ...
- FEA-176, FAIL 2026-12-03 V-1: every packet as expected, but no dark pressure or crystal meter drew
  at the waypoint, only a purple screen-edge tint. Fixed for rerun once the mapping in the waiting
  line lands: the notify now carries each ... Check: on an account that never entered scene 7 (the
  vars are saved), teleport to an Enkanomiya waypoint (scene 7); the client gets one ...
- PRO-32, blocked: prerequisite (no seen 7.2 `ToTheMoonQueryPathReq` is option 2; every one is
  `NORMAL`) Check: watch flying and swimming monsters move; any `ToTheMoonQueryPathReq` on 6111 with
  option 2 reads as `FIRST_CAN_GO` with its candidate ...
- PRO-32, blocked: prerequisite (no seen 7.2 path query uses option 3) Check: let a monster chase
  the avatar across uneven ground; any `QueryPathReq` on 2302 with option 3 reads as
  `FIRST_CAN_GO_SUCCESS_ONLY`.

### World: groups and scripts

- WLD-110, FAIL 2026-12-03 A-12: with 500103 met (`ActivityCondStateChangeNotify` lists it), group
  133003151 still loaded at `tp 2349 284 -1731 3`, on two visits. Check: run `open-shen-cli activity
  calendar set activity 5001001 5001 2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and relog so
  Crucible 5001 is ...
- WLD-160, blocked: human decision (053 open question: bind with nothing sent, since no 7.2 command
  reaches `StopReminderNotify` or `SetLimitOptimizationNotify`, 009 11-29) Check: in scene 9,
  interact with conch gadget 81001 of group 199001081 (`EchoConch.lua`) so its reminder plays, then
  walk out of region 81003; the ...
- WLD-365, blocked: human decision (053 open question: bind with nothing sent, since no 7.2 command
  reaches `StopReminderNotify` or `SetLimitOptimizationNotify`, 009 11-29) Check: `tp 1882 196 -1551
  3` and start arena level 1, difficulty 2 at the selector of control group 133001101, which loads
  group 133001111 ...
- WLD-172, FAIL 2026-12-03 B-29: `group setvar` runs 4092 and the debug trigger of suite 3, but 4127
  sends no `BeginCameraSceneLookNotify`. `VARIABLE_CHANGE_4127` trigger) with no tutorial or menu
  open; after 1 s the camera turns to gadget ... Check: in scene 20128, set group 220128004's
  `big_west` variable to 4 (ACC-315; its
- WLD-173, FAIL 2026-11-27 MAIN71: the host got the three `LuaEnvironmentEffectNotify` as official
  sends them, but no rain showed. The host stood in weather area 3151 (cloudy, priority 5000), which
  the hide and seek gallery groups open at ... Check: go to group 133212022 (scene 3, near x -3696,
  z -1759) before its monster has died; when the group loads, the heavy rain effect shows ...
- WLD-174, FAIL 2026-12-03 D-6: Start Game sends `GadgetInteractReq` with field 15 = 1 unmapped and
  gets 829 (`GADGET_INTERACT_COND_NOT_MEET`); no gallery starts. Fixed for rerun: the 7.2 protocol
  maps field 15 as `ui_interact_id` (PRO-99). Check: in the own realm with "Leisure Device: On the
  Pulse" (376151) placed, start its balloon gallery from the record board, then press the ...
- WLD-178, FAIL 2026-12-03 B-18: SLOW, the group loads on suite 1, where `GROUP_LOAD_38004` is not;
  a console `suite 6` before a reload did not run it either. Check: with quest 7303709 finished,
  load group 133301038 (scene 3, near x -676, z 4027) for the first time; its load trigger removes
  scene tags ...
- WLD-179, FAIL 2026-11-28 L23-5: quest accept 7302525 --force started the quest, but group
  133301306's EVENT_QUEST_START trigger never ran and the stone stayed locked. Fixed for rerun: the
  check was wrong, the server matches official. ... Check: `tp -181 236 3471 3` (Vanarana dream
  stone, group 133301306), run `quest accept 7302506 --force` (its begin exec notifies the group) so
  the ...
- WLD-179, FAIL 2026-11-29 L23-5 rerun (MAIN121, uid 9): `quest accept 7302506 --force` reached the
  group (`action_CheckUnlock`) and the stone was at 201, but F gave no prompt at 1 to 3 m and the
  client sent no `AraraDreamStone` notify. ... Check: `tp -181 236 3471 3` (Vanarana dream stone,
  group 133301306), run `quest accept 7302506 --force` (its begin exec notifies the group) so the
  ...
- WLD-179, FAIL 2026-12-03 B-17: scene 9 has no ground at the spot (the avatar falls into the
  abyss); 4006809 sets level tag 16 and scene tag 1015, 4007010 stays unstarted. Check: `tp 333 120
  307 9` (Golden Apple, group 199001071), run `quest accept 4006809 --force` and `quest finish
  4006809` (its exec changes to ...
- WLD-179, FAIL 2026-12-03 D-14: same as B-17 on another account. Check: `tp 333 120 307 9` (Golden
  Apple, group 199001071), run `quest accept 4006809 --force` and `quest finish 4006809` (its exec
  changes to ...
- WLD-182, FAIL 2026-12-03 B-21: with tag 121 the isle has ground and the server unhides and unlocks
  34 and 36 (`GetScenePointRsp` too), but the map draws no icon for either. Check: run `quest accept
  7227507 --force` and `quest finish 7227507` (its exec adds scene 5 tag 121 `AbyssalIsle`, without
  which the isle has no ...

### World: gadgets, monsters and NPCs

- WLD-410, FAIL 2026-12-03 D-3: group 111101178 is dynamic-load and only spawns after `dynamicgroup
  reg`; the projector is then a white cube with no use prompt. Check: `tp 2988 336 -1083 1` to the
  projector of scene 1's group 111101178 (config 178001, gadget 70360275) and use it to show its
  screen, then to ...
- WLD-410, blocked: prerequisite (no live 7.2 scene places a projector: 70360275 is the only
  `Projector` gadget, and its one placement is group 111101178 of scene 1, the excel's `NotUse` test
  scene, a `dynamic_load` group nothing registers ... Check: `tp 2988 336 -1083 1` to the projector
  of scene 1's group 111101178 (config 178001, gadget 70360275) and use it to show its screen, then
  to ...
- WLD-410, FAIL 2026-12-03 D-3: no use prompt on the projector (see the item above). Check: at the
  same projector, use it to show its screen; the screen (config 178002, gadget 70360278) appears,
  and the gate trace shows its ...
- WLD-427, FAIL 2026-12-03 D-6: the board answered 829 to "Start Game"; field 15 was not decoded.
  Fixed for rerun: the 7.2 protocol maps field 15 as `ui_interact_id` (PRO-99). Check: in the own
  realm with "Leisure Device: On the Pulse" (376151) placed, choose "Start Game" on its record
  board; the gate trace shows ...
- WLD-422, blocked: server data (079 "Kill-self creature flag": whether a creature that ends itself
  drops; the client never reads the flag) Check: with `open_shen_world_gadget=debug`, make a
  Magbeast gecko (ability `ConfigAbility_Monster_Magbeast_Gecko`) end itself, as when it flees ...
- WLD-267, FAIL 2026-11-27 L21-4: after the join both clients got the Mitachurl's appear with no
  `weapon_list` and both drew the shield again. Resolved as procedure: the shield seen was the
  Mitachurl's own regrown one (17:06:19); look ... Check: break a shield Mitachurl's shield until it
  drops, then have a co-op guest join and walk up at once; the guest sees the Mitachurl without ...
- WLD-286, FAIL 2026-11-29 L29-6: on MAIN120-OPT no butterfly came back in the almost 3 minutes
  after `weather clear`. Fixed for rerun: official 3.4 behaves the same (`createAnimal` counts an
  empty draw, `onWeatherChange` releases no slot) ... Check: `tp -358 202 -695 3 @<uid>` (butterfly
  zone 165, cap 5, 600 s refresh, sunny weather area 2000), then `weather rain @<uid>`; the reply
  says ...
- WLD-291, FAIL 2026-12-03 B-2: before unlocking, F unlocks the waypoint (no summon is offered); the
  summoned boat was not seen on screen. Check: at the Waverider waypoint 1003 (`tp 4887 440 4703 3`)
  before unlocking it, the prompt offers only "Waverider Waypoint" (the 7.2 client ...

### World play: galleries and seal battles

- WLD-325, FAIL 2026-12-04 D-19: with 2003 open and 7065701 finished, the board's Start plays a
  short client cutscene and sends no request, and `gallery start 1001` (start notifies sent, stage
  START) shows no countdown, score or balloons. Check: with activity 2003 scheduled as under FEA-279
  and quest 7065701 finished, `tp 2875 256 -1831 3` to the draft gadget of group 133003795 and ...
- WLD-326, FAIL 2026-12-04 D-19: with 2003 open and 7065701 finished, the board's Start plays a
  short client cutscene and sends no request, and `gallery start 1001` (start notifies sent, stage
  START) shows no countdown, score or balloons. Check: with activity 2003 scheduled as under FEA-279
  and quest 7065701 finished, `tp 2875 256 -1831 3` to the draft gadget of group 133003795 and ...
- WLD-329, FAIL 2026-12-04 D-19: with 2003 open and 7065701 finished, the board's Start plays a
  short client cutscene and sends no request, and `gallery start 1001` (start notifies sent, stage
  START) shows no countdown, score or balloons. Check: with activity 2003 scheduled as under FEA-279
  and quest 7065701 finished, `tp 2875 256 -1831 3` to the draft gadget of group 133003795 and ...
- WLD-331, blocked: server data (079 "Activity group loading execs": a limited event that never
  reruns) Feature: A gallery's ability groups go on its players at the start and come off at the
  stop or on ...
- WLD-333, FAIL 2026-12-03 D-6: Start Game sends `GadgetInteractReq` with field 15 = 1 unmapped and
  gets 829 (`GADGET_INTERACT_COND_NOT_MEET`); no gallery starts. Fixed for rerun: the 7.2 protocol
  maps field 15 as `ui_interact_id` (PRO-99). Check: in the own realm, place "Leisure Device: On the
  Pulse" (376151), leave edit mode and start its balloon gallery from the piece's record ...
- WLD-391, blocked: prerequisite (no 7.2 group or console command removes a seal mid-battle outside
  Lua) Check: with quest 39004 finished, walk into the ring of group 133007230's seal 973 (`tp 2566
  210 311 3`) and lose that first battle, then start it ...

### Avatars and team

- ACC-129, blocked: prerequisite (the 7.2 new character card shows no level or ascension: a runtime
  read of the 7.2 client drew the same card with 12 and 2 forced to 90 and 6, 009 12-01) Check: on
  an account without Xiangling, `give 3005 1` (the Xiangling card, level 15 by its use params); the
  new character card shows level 15 and ...
- PRO-60, blocked: prerequisite (no 7.2 reader tells 12 and 2 apart: each lands in its own field of
  the 7.2 notify, and a runtime read of the 7.2 client drew the same card with them forced to 90 and
  6, 009 12-01) Feature: `AddNoGachaAvatarCardNotify` (8119) carries the granted card's
  `initial_level` and ...

### Combat, reactions, death and revive

- CMB-128, blocked: prerequisite (tower defense V4 activity 5313, the towers' only play, is a
  limited one-off 6.4 event with no 7.2 schedule; `spawn gadget 73115001` or `73115003` places a
  shooter or trap tower, but its element level ... Check: with `[game.combat] recompute_damage =
  true` and `open_shen_world_combat=debug`, upgrade a `TowerDefenceV4` shooter or trap tower to an
  ...
- CMB-131, FAIL 2026-12-03 A-5: Amber's aimed shot with Sharpshooter's Oath logged "a canHitHead
  attack" instead, as every aimed bow shot does. Check: with `[game.combat] recompute_damage = true`
  and `open_shen_world_combat=debug`, equip Starcaller's Watch (weapon 14517, whose ...
- CMB-30, FAIL 2026-12-03 A-5: Amber's charged shot proves nothing here: it is `canHitHead`, so it
  keeps the client's number before the wane step. Check: with the same switch and log level, fire
  Tighnari's fully charged shot (its `Tighnari_AimingArrow_BeforeFission_Material` bullet carries
  ...
- CMB-170, blocked: server data (079 "Spring const slots": the refill time and tick) Check: heal at
  a statue until the pool drops, then wait a minute nearby; with the gate trace on,
  `CUR_SPRING_VOLUME` climbs back every 15 s.
- CMB-171, blocked: server data (079 "Spring const slots": the manual heal's percent) Check: with a
  hurt avatar, use the heal at a Statue of The Seven; the client sends `SpringUseReq` (21317) with
  the avatar's guid, `SpringUseRsp` ...
- CMB-172, FAIL 2026-12-03 B-4: no statue found; points 3, 4 and 7 show locked waypoints, so the
  menu was never opened. Check: on a fresh account, open a Statue of The Seven's menu; auto heal
  shows switched on.
- CMB-54, blocked: prerequisite (a 7.2 session that sends a raw `GenerateElemBall` body) Feature: A
  7.2 ball payload sent under `ABILITY_NONE` (as an `AvatarSkillStart` does) still spawns ...
- CMB-164, FAIL 2026-12-03 D-15: the trace shows type 2 for all four avatars, but the party list
  shows no buff icon on any of them. Check: with the gate trace on, run `serverbuff add 500301` (a
  team buff); the trace shows `ServerBuffChangeNotify` adding 500301 with type 2 to ...
- PRO-50, blocked: prerequisite (the 7.2 client never sent 6391 in any recorded session) Feature:
  `AbilityInvocationFixedNotify` (6391) carries its six invoke fields (`invoke1st` to ...
- PRO-202, blocked: prerequisite (the 7.2 client never sends `EvtBeingHitsCombineNotify` or
  `EvtFaceToDirNotify` standalone, only as `CombatInvocationsNotify` entries) Check: fight a
  hilichurl camp with a bow user and a melee user for a minute; the gate trace shows
  `EvtBeingHitsCombineNotify` (8440) and ...

### Inventory and character upgrades

- ACC-101, FAIL 2026-12-04 A-16: the third chest drops nothing but still opens (`GadgetStateNotify`
  102) instead of the interaction being refused, so nothing is left to open after the reset. Check:
  pack edit: set `"everydayLimit": 1` on `Server/DropTable.json` row 1050163 (the `chest_drop_id` of
  scene 3 group 133104629's chests, gadget ...
- ACC-308, FAIL 2026-12-03 C-7: the 7.2 `UseItemReq` carries the pick in field 1 (packed `[2]`),
  which the server leaves undecoded; it grants 104112 (the first option) and `UseItemRsp` has no
  `option_idx`. Check: run `give 115013 1`, open it from the bag and pick the second option; the
  chest leaves the bag, one item 104122 lands in it, and ...

### Quests

- QST-297, blocked: server data (079 "Quest accept data": the sub quests' exclusive NPC and place
  lists) Check: accept two fixed quests of different mains whose steps list the same exclusive NPC;
  the second step waits unstarted until the first ends ...
- QST-297, blocked: server data (079 "Quest accept data": the sub quests' exclusive NPC and place
  lists) Check: accept two fixed quests of different mains whose steps list the same exclusive
  place; the second waits until the first ends, then starts.
- QST-297, blocked: server data (079 "Quest accept data": the sub quests' exclusive NPC and place
  lists) Check: with a quest whose step lists an NPC as shared running, start a step of another main
  listing that NPC as exclusive; the first quest leaves ...
- QST-297, blocked: server data (079 "Quest accept data": the sub quests' exclusive NPC and place
  lists) Check: with a step holding an exclusive NPC running, relog; a step of another main listing
  that NPC still waits until the first ends.
- QST-297, blocked: server data (079 "Quest accept data": the sub quests' exclusive NPC and place
  lists); client recovery (the pack's scene NPC born files) Check: with a step holding a daily NPC
  (`isDaily`) its share config does not place running, take a step of another main listing that NPC;
  it waits ...
- QST-58, blocked: prerequisite (the 7.2 client lacks `IrodoriEditFlowerCombinationReq`,
  `IrodoriScanEntityReq` and `IrodoriFillPoetryReq`, FEA-358) Check: `quest accept 7269102 --force`
  (`IRODORI_POETRY_REACH_MIN_PROGRESS` 1) and scan poetry theme 1 far enough; the step finishes.
  Then ...
- QST-260, blocked: prerequisite (the 7.2 client sends no `RoguelikeSelectAvatarAndEnterDungeonReq`:
  no code builds 9347, and its one handler takes it from the server, 009 12-01) Check: `quest accept
  4002012 --force @<uid>` (main 40020) and enter the roguelike dungeon at stage 1; 4002012 finishes
  as the dungeon is entered.
- QST-59, FAIL 2026-12-03 D-11: run in the Serenitea Pot, and `quest finish 1918215` was refused as
  1918215 was not live; 1918220 stayed open. Reworded. Check: on an account that never ran main
  19182, outside the Serenitea Pot (a home world is multiplayer mode, where official single-mode
  steps do ...
- QST-59, FAIL 2026-12-03 D-9: accepted in the Serenitea Pot, so the `LEAVE_SCENE` 20238 fail cond
  failed the step at accept. Reworded. Check: with levels 6 and 7 never started on the account, `tp
  -1791.5 172 8663.4 20238 @<uid>` (scene 20238: 501105's `LEAVE_SCENE` 20238 fail cond ...
- QST-286, FAIL 2026-12-03 D-9: accepted in the Serenitea Pot, so the `LEAVE_SCENE` 20238 fail cond
  failed 501124 at accept; a rerun with level 10 already running finished it at accept. Reworded.
  Check: `QUEST_CONTENT_ABYSS_WAR_LEVEL_STATE_EQUAL`: with level 10 never started on the account (a
  running level finishes the step at accept) ...
- QST-286, FAIL 2026-12-03 D-10: run in the Serenitea Pot; the region started but single-mode 501302
  did not move there, as official. Reworded. Check:
  `QUEST_CONTENT_ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL`: outside the Serenitea Pot (a home world is
  multiplayer mode, where official single-mode ...
- QST-286, blocked: prerequisite (the 7.2 client sends no `RoguelikeSelectAvatarAndEnterDungeonReq`:
  no code builds 9347, and its one handler takes it from the server, 009 12-01) Check:
  `QUEST_CONTENT_ENTER_ROGUE_DUNGEON`: `quest accept 4002012 --force @<uid>` (main 40020, A Tricky
  Situation) and enter the roguelike dungeon ...
- QST-286, blocked: prerequisite (the 7.2 client has no flower edit request, so only the GM finish
  raises it, 059, 009 12-01) Check: `QUEST_CONTENT_IRODORI_FINISH_FLOWER_COMBINATION`: `quest accept
  7268702 --force @<uid>` (main 72687, The Floral Courtyard: Part I) and ...
- QST-286, blocked: prerequisite (the 7.2 client has no `IrodoriFillPoetryReq`, 059, 009 12-02)
  Check: `QUEST_CONTENT_IRODORI_POETRY_FINISH_FILL_POETRY`: `quest accept 7269104 --force @<uid>`
  (main 72691, Irodori Poetry: Part I) and fill ...
- QST-286, blocked: prerequisite (the 7.2 client has no `IrodoriScanEntityReq`, 059, 009 12-02)
  Check: `QUEST_CONTENT_IRODORI_POETRY_REACH_MIN_PROGRESS`: `quest accept 7269102 --force @<uid>`
  (main 72691, Irodori Poetry: Part I) and scan ...
- QST-286, FAIL 2026-12-03 C-5: with all nine listed points locked and the client holding the new
  point list, standing at Natlan point 1167 never sends `UnlockTransPointReq`; the waypoint stays
  lit and 7509701 stays at state 2. Check: `QUEST_CONTENT_UNLOCK_ANY_TRANS_POINT`: `lockpoint 3 1166
  1167 1168 1169 1232 1233 1429 1359 1376 @<uid>`, then ...
- QST-94, FAIL 2026-11-28 L24-1: step 7608502 stuck at [1,0] after talk 7608502; the finish talks
  7608502/7608511 are exclusive by global vars and the drink plot 7608504 was reported before its
  step was accepted. Fixed for rerun in part ... Check: start main 76085 (A Toast Beneath the Moon)
  at its first step (`quest accept 7608501 --force @<uid>` if nothing offers it) and play it to ...
- QST-276, blocked: human decision (080 q253, dialog branch combs) Check: main 24011: `quest accept
  2401108 --force @<uid>` and talk to the step's NPC; the dialog offers talk 2401111 or 2401112, and
  2401108 ...
- QST-280, FAIL 2026-11-28 L25-1: 600713 finished (state 3, `FinishedParentQuestUpdateNotify` for
  6007) but nothing of 6008 followed; `quest-report --live --main 6008` gave
  `Unsupported(Exec(SetOpenStateV2))`. Fixed for rerun: 600802's ... Check: on a pack built with the
  B11 rows, `quest accept 600713 --force @<uid>` then `quest finish 600713 @<uid>`; main 6008 (The
  Dark Side of ...
- QST-299, blocked: human decision (R9 adds its begin exec to a `Recorded` row, 7417902's; built on
  the coordinator's assumed answer) Check: on 7.2.0-wave92 or later, `quest accept 7417902 --force
  @<uid>`; giving 7417902 opens (`GivingRecordChangeNotify`) and handing in its items ...
- QST-294, FAIL 2026-12-03 B-5: Amber is only in the dynamic group 133001072, which a fresh account
  never loads; no MeetNpcReq. Check: on a fresh account, `tp 1568 276.5 -1033.8 3` and `dynamicgroup
  reg 133001072` (Amber's group there is `dynamic_load`, loaded only by an ...
- QST-294, FAIL 2026-12-03 B-30: Amber (NPC 1002) spawns beside the avatar with no name label; the
  client sends no `MeetNpcReq`, relog `MetNpcIdListNotify` is empty. Open, no server cause found:
  Knotty (1029) beside her sent none either, so ... Check: on a fresh account, `tp 1568 276.5
  -1033.8 3` and `dynamicgroup reg 133001072` (Amber's group there is `dynamic_load`, loaded only by
  an ...
- QST-102, blocked: server data (079 "Anecdote states and refresh": the refresh rule; QST-301 opens
  every anecdote until it is recovered) Check: with NPC 9801, finish talk 6980101 of anecdote 100001
  (`FINISH_ANECDOTE` `["100001"]`); the talk ends, and anecdote 100001 reads finished.
- QST-301, blocked: server data (079 "Anecdote states and refresh": the refresh rule; every anecdote
  opens at once on the fallback) Check: log in and go to anecdote 100001's spot in Mondstadt (2267,
  236, -732); the client sends `AnecdoteGetDataReq` (29625), takes ...
- QST-301, blocked: server data (079 "Anecdote states and refresh": the refresh rule; every anecdote
  opens at once on the fallback) Check: finish talk 6980101; `AnecdoteInfoUpdateNotify` (7200)
  carries 100001 at state 3, the talk is no longer offered, and after a relog it stays ...
- QST-301, blocked: server data (079 "Anecdote states and refresh": which anecdotes official opens
  together) Check: with every anecdote open, visit an NPC two anecdotes share (9801 in 100001 and
  100002); the client draws it once and offers both opening ...

### Domains, ley lines and bosses

- DUN-85, FAIL 2026-11-24 CAT-2: the menu only closes (`PlayerSetPauseReq`), no
  `PlayerQuitDungeonReq` is sent, and only a relog leaves Check: `dungeon 10001 @<uid>` (a
  `DUNGEON_CHAR_MASTER` row with a 999 s quit countdown) and pick Leave Domain from the pause menu;
  the gate trace ...
- DUN-89, blocked: prerequisite (a foggy maze the 7.2 client draws; 3001 is the only one, L13-3)
  Check: `dungeon 3001 @<uid>` (scene 30001, the foggy maze: 100 kills in 240 s); the gate trace
  shows `DungeonDataNotify` key 1 about 240 past the ...
- DUN-89, FAIL 2026-11-26 L13-3: only fog and the HUD; the team fell from the born point (-4.706,
  0.016, 4.189) into the abyss until all four were down, then the open-world "Down" prompt. Check:
  `dungeon 3001 @<uid>` (scene 30001, the foggy maze: 100 kills in 240 s); the gate trace shows
  `DungeonDataNotify` key 1 about 240 past the ...
- DUN-91, blocked: prerequisite (a foggy maze the 7.2 client draws; items 2026 and 2027 relax only
  play type 1, L13-3) Check: `dungeon 3001 @<uid>`, then `give 2026` (20 s); the maze countdown
  jumps up by 20 s, and with no other kill the run fails about 260 s after ...
- DUN-94, FAIL 2026-12-04 DUN-94: after `kill self` no `DungeonPlayerDieNotify` is sent;
  `AvatarDieAnimationEndReq` revives the team in place, so no die prompt shows. Check: on a pack
  edit giving dungeon 4069 (scene 47716, a `DUNGEON_STAMINA_FIGHT` row with the flag and 10 revives)
  a `DUNGEON_COND_IN_TIME` pass ...
- DUN-94, FAIL 2026-12-04 A-19: `kill self` sent no `DungeonPlayerDieNotify`; the die animation end
  re-entered the team in place, alive, with no prompt. Check: on a pack edit giving dungeon 4069
  (scene 47716, a `DUNGEON_STAMINA_FIGHT` row with the flag and 10 revives) a `DUNGEON_COND_IN_TIME`
  pass ...
- DUN-119, FAIL 2026-12-04 DUN-119: after the timer fail settle, `kill self` revives the team in
  place in scene 47716 instead of quitting to the entrance. Check: on DUN-94's pack edit of dungeon
  4069 (a `DUNGEON_COND_IN_TIME` pass cond), `dungeon 4069 @<uid>` with `godmode off`, let the timer
  fail ...
- DUN-119, FAIL 2026-12-04 A-19: after the failed settle, `kill self` re-entered the team in place,
  alive, instead of quitting to the entrance. Check: on DUN-94's pack edit of dungeon 4069 (a
  `DUNGEON_COND_IN_TIME` pass cond), `dungeon 4069 @<uid>` with `godmode off`, let the timer fail
  ...
- PRO-98, FAIL 2026-12-03 B-6: two map opens at AR30 sent no `GetBlossomBriefInfoListReq`; the
  server pushes the blossom notifies at login instead. Check: after quest 7065101's talk the client
  sends `OpenBlossomCircleCampGuideNotify` on 26611, camps at 4, refresh at 14. ...

### Spiral Abyss

- DUN-115, blocked: prerequisite (no 3.4 or 7.2 schedule row sets a commemorative reward) Check:
  with a pack whose last finished schedule row sets `commemorativeReward`, open the Abyss menu in
  the next period; that reward arrives once ...
- DUN-59, FAIL 2026-11-30 L34-2: the retry offered the same three blessings and the old pick's buff
  was removed, but the page kept the old pick selected with no Confirm for it; only another card
  could be confirmed, so the same blessing ... Check: pick a blessing in a chamber, fail it and
  retry; the retry offers the blessing choice again and the old pick is not on the team. Unticked
  ...
- DUN-117, blocked: server data (079 "Server group, block and scene Lua": the floor 9 to 12
  chambers' group triggers) Check: pick two teams for floor 9 and enter chamber 1; clear the first
  half; the second half's monsters spawn with team 2 on the field. Clear it ...

### Card game (TCG)

- GCG-102, FAIL 2026-11-29 L28-5: the client sent 28600 (undecodable), no 27786 came, the page said
  "This event has finished". Fixed for rerun: v72 maps the request to 28600 (009, 11-29 L28-5
  entry). Check: open the card game arena page; it loads on the open schedule without an error toast
  (the gate trace shows `GCGGetArenaScheduleInfoReq` ...
- GCG-102, FAIL 2026-11-29 L29-7: 28600 answered on 27786 with retcode 0 and `detail_info {deck_info
  {}, schedule_id 90}`; "Downloading challenge record(s)." was gone but the orange "This event has
  finished" label stayed. The page counts ... Check: open the card game arena page; it loads on the
  open schedule without an error toast (the gate trace shows `GCGGetArenaScheduleInfoReq` ...
- GCG-103, blocked: server data (079 "GCG PvE stage rule cards": which cards a stage puts in play)
  Check: in Endless Swarm stage 1001 (schedule 5148001), the stage's special rules are in play:
  after an enemy character is defeated, each of your ...
- GCG-103, blocked: server data (079 "GCG PvE stage rule cards": which cards a stage puts in play)
  Check: in a card game puzzle stage with a special victory condition (Game of Wits: Enduring
  Victory), keep every character alive to the end of ...
- GCG-104, blocked: human decision (074 open question 6, q364 assumed: also what becomes of a lone
  draft with no round time whose player never returns) Check: two-player rejoin (q364 assumed): in a
  two-client draft (schedule 5119009 or 5119004), relog one client mid-draft; at login it gets the
  ...
- GCG-104, blocked: human decision (074 open question 5: which 7.2 request opens a journey draft; no
  7.2 journey start was found, so no opener is built) Check: open an activity journey stage's draft
  from its page; the pick page opens on the stage's eight groups, and at the finish the journey duel
  ...
- GCG-42, blocked: human decision (074 open question 2: count each week's card game reward items for
  7.2's weekly cap, which 3.4 lacks) Check: open the card game handbook's weekly guest page after a
  card game reward of Lucky Coins this week; the progress bar shows this week's Lucky ...
- GCG-45, FAIL 2026-11-30 L33-1: both got the confirm prompt, but on accepting each client answered
  `PlayerMatchAgreedResultNotify` (both naming one player as target) with `JoinPlayerSceneReq`, the
  server refused it with 509 and cancelled ... Feature: Random card game matching: `check_can_match`
  (3302, ban, row, punishment, no duel, a ...
- GCG-57, FAIL 2026-11-29 H29-1: Chasca's drawn shell turned into a blank card face in her hand; the
  engine sent the shell's `CardHenshin` (115114/115115, `is_show` true) to the opponent unredacted.
  Fixed for rerun: a henshin of a hidden ... Check: duel weekly guest Chasca until she draws a
  Shadowhunt Shell; her hand shows only card backs (no blank card face), and the shell shows its ...
- GCG-67, FAIL 2026-11-30 L33-2: in a rule 2 tavern duel (Marjorie, game 1021) the redraw waited 6.3
  s, but every round whose first action was an attack waited 6.2 to 9.1 s for it, and three later
  actions took 4.2, 4.2 and 8.0 s. Fixed for ... Check: in a world NPC duel (rule 2) time the
  opponent's moves, each from the pack before it (yours included, an elemental tuning counting as a
  ...
- GCG-71, FAIL 2026-12-04 C-12: Lepine-Pauline's pick runs on the server, but the client stays on
  Choose a card; the offered cards are never removed. Check: play Lepine-Pauline or Mystique Soup;
  the Select offer opens, and the picked card's effect runs at once and leaves no card behind.
- GCG-71, FAIL 2026-12-04 C-11: the discount status is created, but the equipped weapon stays on the
  character and never returns to the hand. Check: play Where Is the Unseen Razor? on an equipped
  weapon; the weapon card is back in your hand and the next weapon you play costs 2 dice less.
- GCG-80, FAIL 2026-12-03 C-9: Seats is in hand at battle start and turns Furina to Pneuma, but the
  summon still shows Salon Members after its card_henshin to 112112. Check: `give` Furina, build a
  deck holding her and duel an NPC guest; Seats Sacred and Secular is in your hand as the battle
  begins, playing it on ...

### Shop, battle pass and mail

- FEA-35, FAIL 2026-12-03 A-7: on 5d4979b80 with this anchor (and the region at UTC-5) Paimon's
  Bargains showed Beidou and Noelle, rotate order 5, two months ahead of the default's Barbara and
  Kaeya (order 3); next month is Fischl and ... Check: open Paimon's Bargains and look at the
  monthly character goods; the characters on sale match the official rotation for the current month
  ...
- FEA-35, FAIL 2026-12-03 A-7: with `"2020-09-01T04:00:01+08:00"` on a UTC-5 host the shop showed
  the pair of the month after next (order 5, not 4): that anchor is 2020-08-31 in the region's zone.
  Check: set `[game.shop] rotate_anchor` to 2020-09-01 04:00:01 in the offset of the region's zone
  (`[game.daily] timezone`, else the host's ...
- FEA-74, FAIL 2026-11-29 L27-3: with both players online the global send saved both mailboxes but
  each got only `ClientNewMailNotify`; the open mailbox kept its cached list without "Shortlife"
  until a relog. Fixed for rerun: the refetch a ... Feature: A global mail refetches every mailbox
  in the world, and the refetch sends the mails it ...

### Exploration

- FEA-124, FAIL 2026-12-04 D-20: the gadget is sent and listed by the client, but no wind column
  shows and a glider dropped onto it sinks without a lift. (2033, 238, -674), group 133002223; its
  wind amber (config 2081, gadget 70220011 ... Check: with the Mondstadt statue at level 2 or more,
  teleport to scene 3 near
- FEA-124, FAIL 2026-12-04 D-20: the amber appears, but no wind column shows and a glider gets no
  lift; the amber was never hit (an unbroken amber has no field, 069 12-04). Check: with the
  Mondstadt statue at level 2 or more, teleport to scene 3 near
- FEA-140, FAIL 2026-12-03 B-8: the panel stayed at level 2 and "60 / 10" after replies with levels
  3 and 4 (the Fountain of Lucine likewise until reopened). Fixed for rerun: a successful offer now
  resends `PlayerOfferingDataNotify`, which ... Check: with the offering panel of the Frostbearing
  Tree (offering 1) open, offer twice; after each offer the panel shows the new level and the ...
- FEA-140, FAIL 2026-12-03 B-31: rerun on e7b5597f7: two offers (Notify then Rsp, levels 9 and 10)
  leave the panel at 8 and "370 / 10" until reopened. Fixed for rerun: the notify now follows the
  reply, since the 7.2 reply handler raises its ... Check: with the offering panel of the
  Frostbearing Tree (offering 1) open, offer twice; after each offer the panel shows the new level
  and the ...
- FEA-143, FAIL 2026-12-03 B-32: at 10% Paha Isle exploration one offer (120 sigils) went 0 -> 4;
  the per-level exploration gate (30, 50, 70%) is not enforced. Check: at adventure rank 28 or more
  run `openstate 6004 1` (offering 10, the first Nod-Krai shrine); cutscene 188 plays, the client
  gets ...
- FEA-143, FAIL 2026-12-03 B-9: no scene 3 gadget for offering 19 was found to offer at. Check: run
  `openstate 7011 1` and `give 107036 3`, then offer at the altar of offering 19 (scene 3); the gate
  trace shows `PlayerPropNotify` with ...
- FEA-148, FAIL 2026-12-03 B-7: the chest raised area 3 to 1 explore point, but no way into the
  reputation page was found on this client. Check: open a common chest in Mondstadt, then the city's
  reputation page; the exploration progress rose.
- FEA-152, FAIL 2026-11-27 L22-3: after the unload the Rsp says `is_alive` true with the refresh
  time set; the page shows no respawn line. Check: defeat an Enemies tab monster whose group
  refreshes on a timer, walk away until the group unloads, then open its Enemies tab entry; the ...
- FEA-152, FAIL 2026-12-03 B-23: SLOW, after a Teyvat relog the Rsp marks the killed scene 5 places
  defeated with their refresh time, but the entry picked (Bathysmal Vishap, 38) has living places
  too, and boss 37's monsters do not spawn on ... Check: defeat an Enemies tab monster in another
  world scene (Enkanomiya or The Chasm: Underground Mines) whose group refreshes on a timer, travel
  ...
- FEA-153, FAIL 2026-12-03 B-24: Cryo Regisvine's chest claimed; the Rsp sends `boss_chest_num` 1 of
  `max_boss_chest_num` 100, but the page shows only the resin cost, no claims-left line. Check:
  claim a world boss's chest, then open that boss in the handbook's Enemies tab; its boss chest line
  shows one claim fewer left than its ...

### Achievements, watchers and the Archive

- QST-145, blocked: server data (079 "Ranked match level scores": a limited event that never reruns)
  Check: with a battle pass on schedule 7000 running, win level 6 of the ranked match puzzle in its
  dungeon (`dungeon 10944`, gallery 90606); on the ...
- QST-235, FAIL 2026-12-03 B-14: SLOW, the seat marker shows on the palm but no Sit prompt appears.
  Check: with hidden achievement 81005 (`SIT_DOWN_IN_POINT` scene 3,
  `SitPointOnStatue_ForAchievement`) open, sit on the seat in the hands of ...
- QST-147, FAIL 2026-11-24 B-13: after a console `tp` the Anemoculus was collected but the client
  sent no `WatcherEventTypeNotify`; the test now walks up from out of sight, rerun it Check: on an
  account whose burst still lists 8001 (`WIND_CRYSTAL`), walk up to an uncollected Anemoculus near
  Stormterror's Lair (scene 3 group ...
- QST-148, FAIL 2026-12-03 D-5: login half seen; the subscribe page sends only undecodable cmd 9654
  and no `WatcherEventTypeNotify` follows. Check: log in; `WatcherAllDataNotify` lists the Beyond
  handbook rows 120013 and 120016 (073's `handbook.rs` adds them at login). Open the ...
- QST-148, FAIL 2026-12-03 B-16: SLOW, the login half passes; the Wonderlands pages have no data, so
  nothing can be subscribed or edited. Check: log in; `WatcherAllDataNotify` lists the Beyond
  handbook rows 120013 and 120016 (073's `handbook.rs` adds them at login). Open the ...
- QST-149, FAIL 2026-12-03 B-15: `WatcherChangeNotify` adds 1001, but after a fight the client
  reports nothing and the Tutorials archive stays empty. Fixed for rerun: the check was wrong, the
  server matches official. Row 1001's ... Check: finish quest 35403, which gates the Pyro tutorial
  (global row 1004, a `COMBAT_CONFIG_COMMON` client watcher on ...
- QST-151, FAIL 2026-12-03 B-11: `WatcherChangeNotify` adds 1026, but riding a spawned airflow
  (70690004, 40200001) sends no `WatcherEventNotify`, and no tip shows. Check: finish quest 35725,
  which gates global row 1026 (an `ENTER_AIRFLOW` client watcher), then ride an airflow without
  relogging; the gate trace ...
- QST-152, FAIL 2026-12-03 B-27: burst lists catalog 2 with 9013-9026 finished (server half OK);
  guide book page not found on screen. Check: log in on an account past the Deshret guide's first
  watchers (catalog 2, sync watchers 9013 to 9058 and 10046); the burst's ...
- QST-291, blocked: human decision (061 open question 3: what `condId` gates) Check: finish quest
  7600341 on an account that has not; world watcher 100001001 reaches 1 of 1: the gate trace shows
  `UpdateWorldWatcherNotify` ...
- QST-166, FAIL 2026-11-30 L32-3: in co-op a 21011501 kill moved 82056 and 82057 (82055 was already
  finished on both) only for the killer, or for the world owner on a console kill, never for both
  players. Fixed for rerun: official 3.4 ... Check: in co-op, both players stand by monster 21011501
  and fight it until it has turned on each of them, then one kills it; achievement 82055 ...
- QST-166, FAIL 2026-12-04 B-34: the guest killed a spawned 21011501 that only it had alerted
  (00:37:45Z); no `AchievementUpdateNotify` for 82056/82057 went to the guest (or the host). Not a
  kill: the server log shows the monster's ... Check: in co-op, both players stand by monster
  21011501 and fight it until it has turned on each of them, then one kills it; achievement 82055
  ...
- QST-168, FAIL 2026-11-27 L21: on MAIN72 nothing stood at the spot; group 133213151 loaded with no
  25100101, as the check ran no setup. Resolved as procedure: the check now adds suite 2 by command,
  the path that spawned it and began ... Check: in co-op, the guest runs `tp -3815 336 -3096 3` in
  the host's world, then `suite 133213151 2` once there (the group's first suite is empty ...
- QST-171, FAIL 2026-12-03 B-26: console-spawned Sorush has empty vehicle_info (no owner); no F
  prompt, no VehicleInteractReq. Fixed for rerun: `spawn gadget` of a vehicle gadget now creates the
  target's own vehicle, as `CreateVehicleReq` ... Check: add material 220076 (the Sorush widget),
  slot it and quick-use it; the client sends `QuickUseWidgetReq` with `sorush_info`, then boards the
  ...
- QST-171, FAIL 2026-12-04 B-36: the console Sorush now carries `vehicle_info` with the owner, but F
  sends no `VehicleInteractReq` and shows no prompt; one try ended in a client error -1-4302 dialog.
  Check: add material 220076 (the Sorush widget), slot it and quick-use it; the client sends
  `QuickUseWidgetReq` with `sorush_info`, then boards the ...
- QST-175, FAIL 2026-12-03 B-13: SLOW, `weather thunderstorm` and spawned lightning gadgets never
  strike the avatar. Check: with achievement 81045 (`SceneObj_Storm_Lightning`) open, stand in a
  thunderstorm until lightning strikes the current avatar; 81045 ...
- QST-179, FAIL 2026-12-03 B-25: Kokomi E + Ganyu Q freeze breaks within seconds, never held 10 s;
  no 82019 report. Check: with achievement 82019 (`ABILITY_STATE_PASS_TIME` 65536, 10000 ms) open,
  freeze a hilichurl (Hydro, then Cryo) and keep it frozen for more ...
- QST-181, blocked: prerequisite (the 7.2 client sends no `RoguelikeSelectAvatarAndEnterDungeonReq`,
  as QST-260) Check: run `open-shen-cli activity calendar set battle-pass 2200 2200
  2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` and ...
- QST-181, blocked: prerequisite (`UpgradeRoguelikeShikigamiReq` has no 7.2 command id, FEA-283)
  Check: with the same two entries, upgrade shikigami group 1 to level 2; mission 75903
  (`ROGUE_SHIKIGAMI_UPGRADE` 1, 10) shows 2/10.
- QST-181, blocked: prerequisite (the 7.2 client sends no `RoguelikeSelectAvatarAndEnterDungeonReq`,
  as QST-260) Check: with the same two entries, pass roguelike stage 1 without healing at a spring
  room; mission 75904 (`ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` ...
- QST-181, blocked: prerequisite (`RogueHealAvatarsReq` has no 7.2 command id and no base one,
  FEA-283) Check: with the same two entries, pass roguelike stage 1 without healing at a spring
  room; mission 75904 (`ROGUE_FINISH_WITHOUT_USING_SPRING_CELL` ...
- QST-181, blocked: prerequisite (the 7.2 client has no chess play commands, FEA-345) Check: run
  `open-shen-cli activity calendar set battle-pass 2000 2000 2026-11-01T00:00:00Z
  2027-01-01T00:00:00Z` with FEA-345's 5037 entry ...
- PRO-82, FAIL 2026-12-03 B-11: 682 carries 1026 at 4, but riding a spawned airflow sends no
  `WatcherEventNotify` (29994). Check: finish quest 35725 (it enables global watcher row 1026,
  `ENTER_AIRFLOW`) and ride an airflow without relogging; the gate trace shows ...

### Co-op

- MP-7, blocked: server data (079 "Gallery transfer points and timeout": island party galleries
  started by a draft or a general match; a limited event that never reruns) Feature: The listing
  conditions with no fact on this server yet: the island party gallery transfer ...
- MP-7, blocked: prerequisite (no play here starts a transfer guard; waiting on the coin collect
  multistage play, WLD-426) Check: B and a guest start a coin collect draft and agree; while the
  transfer guard runs, A refreshes the co-op list and B is not listed; once the ...
- PRO-81, blocked: prerequisite (the 7.2 client builds neither request, 009 11-30 and 12-03; a
  non-7.2 client that sends them) Check: send `PSPlayerApplyEnterMpReq` from a non-PlayStation
  client; the answer carries 1218 and the target id, and no join starts.

### Friends and chat

- FEA-92, blocked: human decision (066 open question 1: retire FEA-92) Feature:
  `GetFriendShowNameCardInfoReq` lists another player's shown name cards.

### Resin, cooking, forging and crafting

- FEA-106, blocked: human decision (068 Q3) Feature: Escoffier's skill cooks her dish: the drop
  picked from the const row's three trees, its ...
- FEA-106, blocked: human decision (068 Q3) Check: hold Escoffier's elemental skill until its cook
  progress fills; the dish the picked tree rolls arrives in `AvatarEscoffierSkillCookRsp` ...
