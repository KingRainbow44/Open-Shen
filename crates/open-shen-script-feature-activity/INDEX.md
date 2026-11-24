# Index of `open-shen-script-feature-activity/`

The binding crate for feature-activity (plan 053): the schedule reads, activity push tips, the
treasure seelie and float signal, the Aster mid reward, the effigy and channeller slab, the
exhibition, the expedition challenge, the Graven Innocence photo mark, the mist trial, the fungus
fighter, the Lantern Rite, vintage present, luminance stage and Luna Rite, the roguelike and rogue
diary, and the treasure map, winter camp, find hilichurl, crystal link and dig `ScriptLib`
functions.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

The `activity.rs` checks need an operator `activity` calendar entry, set through admin.

- `src/activity.rs`: `GetActivityOpenAndCloseTimeByScheduleId` and
  `GetActivityDayIndexByScheduleId` over the calendar entry of the schedule (`{0, 0}` and 0
  without one), `TryRecordActivityPushTips` on the scene owner (0 once, -1 after or while the
  activity is not opening) and `GetTreasureSeelieDayByGroupId` (group 0 the frame's, -1 for a group no
  region names); `UnlockFloatSignal` always -1 (its signal order is server-only, 079) and
  `TreasureSeelieCollectOrbsNotify`, which finds the scene owner and sends nothing (the base schema
  gives the notify no command).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5020001 5020
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then `tp 1800 202 275 3` to the Oceanid of group
    133102769 (scene 3) and pick option 2901 on one of its boss starter worktops (769062 to
    769065); the Oceanid spawns and the debug log of the group's `PrintContextLog` reads
    `## act_time=[1793491200,1798761600]`. Without the entry the same pick logs
    `## act_time=[0,0]`, and after the kill the fight resets and can be started again.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2014001 2014
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` (`SUMMER_TIME_2_8`), then `tp 320 121 307 9`.
    There run `open-shen-cli player quest <uid> accept 4007010 --force` and `player quest <uid>
    finish 4007010`, whose finish moves group 199001071 to suite 3, the only suite with the
    region. Walk east into region 71021 of that group (7 m around x 333, z 307); push tip
    2014012 is recorded and tutorial 1185 shows. Walking out and in again, also after a relog,
    shows nothing more. If `tp` cannot enter scene 9 yet, this waits on it.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5091001 5091
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` (`TREASURE_SEELIE`, whose kind loads the group),
    `tp 55 252 2790 3` and collect the energy orbs of group 133315072 (scene 3); the trace log's
    `MarkGroupLuaAction` `ActivityTreasureSeelie1` carries `region_order` 1, that region's
    `openDay`.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2005001 2005
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z` (`SUMMER_TIME`, whose kind loads the group), then
    `tp -264 202 -641 4` into region 71003 of group 144004071 (scene 4); the server log shows
    `ScriptLib.UnlockFloatSignal in group 144004071: bad argument group_id: the float signal
    order is server-only data`.
  - [ ] **In-game:** with the 5091001 entry set as in the seelie day check above,
    `tp 55 252 2790 3` and collect an energy orb of group 133315072; the debug log reads
    `treasure seelie orbs <n> of 3 for <uid>, not sent: no command`.
- `src/aster.rs`: `CreateAsterMidGeneralRewardGadget`: the frame group's gadget made with the
  Aster mid difficulty's drop, reward and resin for every world player; 0 for a dead one-off, -1
  for no group, owner, table key, difficulty row or spawn. No Aster activity check, as official.
  No in-game check: no 7.2 script calls it.
- `src/bundle_play.rs`: `GetLanternRiteValue` and `SetLanternRiteValue` over 062's runtime
  Lantern Rite value, `VintageFinishGroupByPresentId` (-5 without the frame's group, a refused
  grant's retcode), `TryFinishLuminanceStoneChallengeStage` (needs the frame's group; `group_id`
  only names the bundle, loaded or not, 0 the frame's, through 069's `bundle_of_group`) and
  `GetLunaRiteSacrificeNum`, always 0 (its request has no 7.2 command, 062).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2010001 2010 <begin>
    <end>` (`SEA_LAMP_2_4`), with `<begin>` before now and `<end>` a month later (both like
    `2026-11-22T05:00:00Z`), log in, run `grouplink register 20104401 2010` in the console, then
    `tp 167 201 -900 3`. Entering region 201075 of group 133108201 (scene 3) pops the Lantern
    Rite challenge tutorial and the gate trace shows `WorktopOptionNotify` with `option_list`
    `[175]` for worktop 201001. The worktop stands in open water at y 200, so summon a Waverider
    and sail up to it: it offers "Start Challenge" (option 175). Before this branch
    `GetLanternRiteValue` answered -1 and the option never showed.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 2016001 2016 <begin>
    <end>` (`VINTAGE`), with `<begin>` two 04:00 resets before now and `<end>` a month later, log
    in, then `tp 2006 208 -831 3` and open chest 168001 of group 133002168 (scene 3); the reward
    hint of reward 3057304 shows and the chest disappears (gadget 70800272 is one-off). The group
    does not load again after you walk out of range and back, nor after a relog.
  - [ ] **In-game:** waits on `tp` entering scene 6: run `open-shen-cli activity calendar set
    activity 5079001 5079 <begin> <end>` (`LUMINANCE_STONE_CHALLENGE`), with `<begin>` before
    now, log in, run `grouplink register 50790104 5079`, then `tp 934 726 335 6`, pick option 7
    on worktop 582002 of group 166001582 and win the challenge. Its call is stage 4's, so at
    stage 1 the activity page still shows stage 1 (official refuses a stage that is not the
    current one); no other 7.2 group calls it.
- `src/crystal_link.rs`: `CrystalLinkDungeonTeamSetUp`, always -1: official needs the crystal
  link dungeon context, which only the unbuilt `CrystalLinkEnterDungeonReq` sets (053).
- `src/dig.rs`: `DigSetSearchingTarget` (the frame group's bundle, the gadget's script position
  and the hint group's place into feature-activity's `DigTargets`; 5 for a missing bundle,
  gadget or hint place, as official) and `DigRetractAllWidget` (0 with an opening `DIG`: no dig
  scanner gadget exists, the mark point notify has no command).
- `src/effigy.rs`: The effigy reads (`GetEffigyChallengeLimitTime`,
  `GetEffigyChallengeMonsterLevel`, `IsEffigyChallengeConditionSelected`, true in a dungeon
  without the context) and
  `CreateEffigyChallengeMonster` (a random monster of each pool on the first free group point of
  its tag, its row's affixes and drop id kept, the picked affixes added),
  `GetEffigyChallengeV2DungeonDifficulty`, the slab loop reads and
  `CreateChannellerSlabCampRewardGadget` (the camp gadget with world-gadget's `GeneralReward`
  for the owner), over feature-activity's `ActivityDungeon` on a 050 dungeon scene; -1 or false
  outside one, without the scene owner or the opening activity, as official.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5014001 5014
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon effigy 1 3 22 66`;
    dungeon 4030 (scene 40037) loads. Pick the option on the worktop of group 240037001; the
    challenge timer starts at 3:30 (condition 22) and the boss of pool 15007 spawns on point
    1002 at Lv. 70 (difficulty 3's level 69 as the scene revise, on the pool row's 1) with
    affix 5030 (condition 66).
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5107001 5107
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon effigy2 3 2 3`;
    challenge dungeon 4050 (scene 40061) loads. Start its challenge at the worktop of group
    240061001; suite 3 (difficulty 2's) loads and its Hydro Hypostasis spawns at Lv. 70
    (difficulty 2's revise level 69 on the group's 1). `actdungeon effigy2 3 0` enters normal
    dungeon 4054 instead.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2004001 2004
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon slab 5 1 201 315`;
    loop dungeon 7223 (scene 44013) loads. Pick the option on the worktop of group 244013001;
    the challenge timer starts at 10:00 (condition 201) and condition 315's branch raises the
    first tide to 4, so 7 monsters spawn (6 without it).
  - [ ] **In-game:** with schedule 2004001 open, `tp 1145 212 849 3` to the slab camp of group
    133104674 (stage 1's first camp, the one feature-activity's kind loads) and defeat its
    treasure hoarders; the reward gadget (config 674007) appears with the owner as its qualified
    taker. Taking it is not built.
- `src/exhibition.rs`: The eleven exhibition functions over feature-activity's `exhibition`:
  key writes and clears on a scene player (-1 for an unknown key), id writes on the id's player
  (-1 without a recovered series), `ClearPermanentSeriesExhibitionData` (-1 for any series but
  a permanent one), reads by uid (0 without the player), and the `AfterSuccess` writes held per
  challenge or gallery run in `ExhibitionPlays` (-1 past 1000 uids). A run's `ChallengeFinished`
  lands its writes on success for its players standing in the play's scene; each successful
  `GallerySettled` lands the settled player's alone; a run's start drops what earlier runs left.
  - [x] **In-game:** `tp -1232 226 3796 3` into the init region of the Sumeru nursery puzzle,
    group 133301110 (scene 3); its enter action picks a level and the debug log reads
    `## TD_SOLD : LF_Exhibition_GetLevelData |levelDataDec = 0`. Run `quest accept 7310607
    --force` and `quest finish 7310607`; the log reads `LF_Exhibition_SetLevelData` with a
    non-zero `levelDataDec` and `curDataDec = 0`. The group's `CurPlayStep` is now `Over`, a
    `no_refresh` variable, so it never reads the value again and loads its finished suite 13.
    Relog and `tp -918 196 3628 3` into the init region of group 133301105, another puzzle on
    the same exhibition id; its `LF_Exhibition_GetLevelData` reads that same non-zero value.
- `src/expedition.rs`: `ExpeditionChallengeEnterRegion` and `FinishExpeditionChallenge` over 062's
  expedition kind for the frame's group and the scene owner: 0, else -1 without the group, the
  owner or an opening expedition, and for a refused finish.
  - [ ] **In-game:** with schedule 5017001 of activity 5017 open since today's reset (the
    `expedition.rs` check in feature-activity's index), `tp -2302 225 -4228 3` into group
    133209058's region 58011 (scene 3); the server log has no
    `ScriptLib.ExpeditionChallengeEnterRegion` failure and the gate log drops
    `ExpeditionChallengeEnterRegionNotify` for the 7.2 client.
    Finish the challenge, then walk out and in again; nothing more is dropped for it.
- `src/find_hilichurl.rs`: `FinishFindHilichurlLevel` over feature-activity's `finish_level`
  for the frame's group, `CommonPlayerTipsNotify` to the scene's players on a finish.
- `src/fleur_fair.rs`: `GetFleurFairDungeonSectionId`: 0 outside a dungeon, else the first scene
  player's latest fleur fair section from feature-activity's `latest_dungeon_section`. No in-game
  check: no 7.2 script calls it.
- `src/fungus_fighter.rs`: `GetCurFungusFighterPlotConfigIdList`, `GetCurFungusFighterTrainingParams`
  (`{0, 0, 0}` on failure, official's), `SetCurFungusFighterTrainingParams` and
  `GetCurFungusFighterTrainingValidBackupFungusIdList` (always empty: only the select request,
  its command id not in the maintainer-supplied 7.2 version dump, fills it) over 062's
  `FungusFighter` context on a fungus fighter dungeon of that type, and `IsFungusCaptured` over the scene owner's opening `FUNGUS_FIGHTER` record (-1 without
  it or for a monster no fungus is captured as).
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 2017001 2017 <begin>
    <end>`, `<begin>` four days before now and `<end>` a month later (both like
    `2026-11-22T05:00:00Z`), log in, then `tp -858 235 3897 3` to group 133301512 (scene 3); its
    two fungus (configs 512001 and 512002) spawn. Without the entry neither spawns.
  - [x] **In-game:** with that entry, in chat `fungus capture 4`, then `tp 0 300 0 3` and back
    with `tp -858 235 3897 3` so the group loads again; fungus 512001 (monster 26090491) no
    longer spawns, 512002 still does.
  - [x] **In-game:** with that entry, in chat `fungus capture 1`, `fungus cultivate 1`, then
    `actdungeon fungus 8101`; dungeon 8101 (scene 47101) loads and the server log has no
    `ScriptLib.GetCurFungusFighterTrainingParams` or `SetCurFungusFighterTrainingParams` failure
    for group 247101001, whose load picks the round 1 pools.
  - [ ] **In-game:** with that entry, in chat `fungus capture 5`, `fungus cultivate 5` and the
    same for 9 and 10, then `actdungeon fungusplot 8111 1 5 9 10`; dungeon 8111 (scene 47103)
    loads and, with `RUST_LOG=open_shen_script=debug`, group 247103001 logs both its
    `TD: group load` lines. The four picked partners spawn only from quest 4008206's
    `EVENT_QUEST_START`, which needs its server-only begin exec (079#quest-accept-data), so
    `quest accept 4008206 --force` alone spawns none.
- `src/graven.rs`: `InvaildGravenPhotoBundleMark` on official's no-activity path (nil, nothing
  changed): the Graven Innocence kind and its photo records are not built (053).
- `src/hide_and_seek.rs`: `GetHideAndSeekPlayIndex` (the scene owner's opening `HIDEANDSEEK`
  counter, 0 without it) and `GetHideAndSeekPlayerSkillList` (`uid`'s camp's gallery indexes off
  its own activity; `{}` without one, which every 7.2 skill is, 079).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5111001 5111
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`; with a second player in the owner's world, both
    `tp 1970 211 -885 3`, then the owner runs `hideandseek start 1001039` in chat; 80 s later, as
    group 133002118's hide stage starts, the server log shows `LF_Assign_Character_Card is
    called` and no "ScriptLib.GetHideAndSeekPlayIndex" or
    "ScriptLib.GetHideAndSeekPlayerSkillList" line saying "is not bound".
- `src/lib.rs`: `PLUGIN` (`script-feature-activity`), the installer pushed into 046's
  `VmInstallers` after the core's, `ExhibitionPlays` and the challenge and gallery start and end
  subscribers.
- `src/mist_trial.rs`: `FailMistTrialDungeonChallenge` (`MistTrialDunegonFailNotify` to each
  player in the dungeon with an opening `MISTTRIAL`, 0 even with none) and
  `SetMistTrialServerGlobalValue` (the owner's level row key on the owner's team entity, then
  `MistTrialFloorLevelNotify`), -1 off a dungeon and, for the second, without the activity, the
  row or the team entity.
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5114001 5114
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then enter mist trial dungeon 8301 (scene
    47201); when group 247201001 raises the floor level, the gate trace shows a
    `ServerGlobalValueChangeNotify` for `SGV_ABILITY_Mist_Level` on the team entity, and when the
    whole party falls the client gets `MistTrialDunegonFailNotify` for 8301, with no "is not
    bound" line for either call. `MistTrialFloorLevelNotify` has no 7.2 mapping, so the gate
    drops it. Waits on 062's `MistTrialSelectAvatarAndEnterDungeonReq`, a stub.
- `src/roguelike.rs`: The eleven roguelike and rogue diary functions on official's no-runtime
  path, as 062 builds neither kind: the four rogue cell calls -1 (`GetRogueCellState` 0), as no
  dungeon is entered by the roguelike activity (its levels are server-only, 079);
  `IsRogueBossCellPrevCellFinish` false; `DoRoguelikeCardGachaByLua` -1;
  `TriggerRoguelikeCurseByLua` and `DisableRoguelikeTrapBySgv` 0 in a dungeon with the scene
  owner's opening roguelike activity (no curse pool, no command for the trap notify), else -1;
  the diary's round and room `{}`, stage 0 and room finish -1, as no diary play can start. The
  gacha, curse and trap calls answer 0 without the scene owner, as official.
  - [ ] **In-game:** test dungeon 2110 (scene 50055) has no 7.2 entry point: run
    `open-shen-cli activity calendar set activity 2008001 2008 <begin> <end>`, with `<begin>`
    before now and `<end>` a month later (both like `2026-11-22T05:00:00Z`), log in, enter
    dungeon 2110 with `dungeon 2110 @<uid>` and step on trap 16001 of group 250055016 (gadget
    70310101, near x 101, z 133); its `RogueDungeon_Gadget` `TriggerTrap` runs and the debug log reads `no
    roguelike curse triggered` or `roguelike trap disabled by SGV_ROGUE_TRAPBLOCK`, with no
    `ScriptLib.TriggerRoguelikeCurseByLua` or `DisableRoguelikeTrapBySgv` failure.
- `src/testing.rs`: Test harness: 069's group link reads placing only the dig hint group, the
  owner restored (stood in or taken out of scene 3 on
  demand, or entered with a team entity), group 7 of scene 3 loaded (reloadable, its
  `action_call` also run on a challenge fail; three points, a camp gadget in no suite), group 8
  left unloaded, one `SUMMER_TIME_2_8` activity with one push tip, an `EXPEDITION` whose
  challenge 1 is on group 7, two treasure seelie regions (one on group 7), an effigy, a slab and
  a `MISTTRIAL` activity with their rows, Aster mid difficulty 1, a `SEA_LAMP_2_4`, a `VINTAGE` with two presents on
  group 7 (one whose reward overflows its material's stack) and one on group 8, a
  `LUMINANCE_STONE_CHALLENGE` whose first stage's bundle holds group 7 and the never loaded group
  9 (and names the dig hint group), a `TREASURE_MAP` whose spot and bonus spot are group 7 (its
  `monster_pools` holds pool 1004, a tag 2 and a tag 3 monster; its second gadget makes two snow
  drifts), a `WINTER_CAMP` with two explores on group 7, a `FIND_HILICHURL` with levels on groups
  7 and 8, a `CRYSTAL_LINK`, a `DIG`, a `FLEUR_FAIR` with two sections opened by day execs, a `FUNGUS_FIGHTER` activity with one fungus, a `ROGUELIKE_DUNGEON` and a `ROGUE_DIARY`, a
  general gallery and a kill count challenge, nine dungeons (two fungus fighter ones) that can be
  put on the scene with an
  `ActivityDungeon`, two monster pools, operator calendar entries and the wall clock set by each
  test, the `Record` probe, and a `probe` gadget controller running the same call without a
  group.
- `src/treasure_map.rs`: `GetBonusTreasureMapSolution` (`{}` without a drawn solution),
  `CreateTreasureMapSpotRewardGadget` (the gadget with world-gadget's `GeneralReward` drop form:
  the row's token drop for the spot's tokens and its misc drop) and `CreateMonstersFromMonsterPool`
  (a weighted pool of the group's `monster_pools`, each monster on the first point of its tag,
  at its level plus the row's revise level, with the drop tag; -5 for each failure, as
  official), over feature-activity's `TREASURE_MAP` kind.
- `src/winter_camp.rs`: `WinterCampGetExploreGroupBundleId`, `WinterCampGetBattleGroupBundleId`
  and `WinterCampSnowDriftInteract` (1 for no drop, 0 for a drop, the group's gadget count as
  its drifts) over feature-activity's `WINTER_CAMP` kind.
