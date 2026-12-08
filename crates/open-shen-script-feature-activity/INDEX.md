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

- `src/activities/aster.rs`: `CreateAsterMidGeneralRewardGadget`: the frame group's gadget made with
  the Aster mid difficulty's drop, reward and resin for every world player; 0 for a dead one-off, -1
  for no group, owner, table key, difficulty row or spawn. No Aster activity check, as official.
  No in-game check: no 7.2 script calls it.
- `src/activities/crystal_link.rs`: `CrystalLinkDungeonTeamSetUp` (official
  `forceSetUpDungeonTeam`'s reads: -1 without the owner's crystal link run on the scene, its open
  level or the team), then 062's `SetUpCrystalLinkTeam` intent for the game's switch.
- `src/activities/dig.rs`: `DigSetSearchingTarget` (the frame group's bundle, the gadget's script
  position and the hint group's place into feature-activity's `DigTargets`; 5 for a missing bundle,
  gadget or hint place, as official) and `DigRetractAllWidget` (0 with an opening `DIG`: no dig
  scanner gadget exists, the mark point notify has no command).
- `src/activities/effigy.rs`: The effigy reads (`GetEffigyChallengeLimitTime`,
  `GetEffigyChallengeMonsterLevel`, `IsEffigyChallengeConditionSelected`, true in a dungeon
  without the context) and
  `CreateEffigyChallengeMonster` (a random monster of each pool on the first free group point of
  its tag, its row's affixes and drop id kept, the picked affixes added),
  `GetEffigyChallengeV2DungeonDifficulty`, the slab loop reads and
  `CreateChannellerSlabCampRewardGadget` (the camp gadget with world-gadget's `GeneralReward`
  for the owner), over feature-activity's `ActivityDungeon` on a 050 dungeon scene; -1 or false
  outside one, without the scene owner or the opening activity, as official.
- `src/activities/expedition.rs`: `ExpeditionChallengeEnterRegion` and `FinishExpeditionChallenge`
  over 062's expedition kind for the frame's group and the scene owner: 0, else -1 without the
  group, the owner or an opening expedition, and for a refused finish.
- `src/activities/find_hilichurl.rs`: `FinishFindHilichurlLevel` over feature-activity's
  `finish_level` for the frame's group, `CommonPlayerTipsNotify` to the scene's players on a finish.
- `src/activities/fleur_fair.rs`: `GetFleurFairDungeonSectionId`: 0 outside a dungeon, else the
  first scene player's latest fleur fair section from feature-activity's `latest_dungeon_section`.
  No in-game check: no 7.2 script calls it.
- `src/activities/fungus_fighter.rs`: `GetCurFungusFighterPlotConfigIdList`, `GetCurFungusFighterTrainingParams`
  (`{0, 0, 0}` on failure, official's), `SetCurFungusFighterTrainingParams` and
  `GetCurFungusFighterTrainingValidBackupFungusIdList` (the running training's alive backups,
  062's `valid_backup_fungus`) over 062's
  `FungusFighter` context on a fungus fighter dungeon of that type, and `IsFungusCaptured` over the scene owner's opening `FUNGUS_FIGHTER` record (-1 without
  it or for a monster no fungus is captured as).
- `src/activities/graven.rs`: `InvaildGravenPhotoBundleMark`: the scene owner's opening Graven
  Innocence marks the bundle invalid (062's `invalid_photo_bundle`); nil either way.
- `src/activities/hide_and_seek.rs`: `GetHideAndSeekPlayIndex` (the scene owner's opening
  `HIDEANDSEEK` counter, 0 without it) and `GetHideAndSeekPlayerSkillList` (`uid`'s camp's gallery
  indexes off its own activity; `{}` without one, which every 7.2 skill is, 079).
- `src/activities/mist_trial.rs`: `FailMistTrialDungeonChallenge` (`MistTrialDunegonFailNotify` to
  each player in the dungeon with an opening `MISTTRIAL`, 0 even with none) and
  `SetMistTrialServerGlobalValue` (the owner's level row key on the owner's team entity, then
  `MistTrialFloorLevelNotify`), -1 off a dungeon and, for the second, without the activity, the
  row or the team entity.
- `src/activities/mod.rs`: Binding module list, one per activity.
- `src/activities/roguelike.rs`: The eleven roguelike and rogue diary functions:
  `EnterRogueDungeonNextLevel` settles a run's level won and asks the seam for the next (-1 off a
  run or once settled); `EnterRogueCell`, `GetRogueCellState` and `SetRogueCellState` answer from
  the running level's rooms (-1, `GetRogueCellState` 0, for a group with no room; enter and set 0
  without the scene owner), the set queuing the room group's `EVENT_ROGUE_CELL_STATE_CHANGE`;
  `IsRogueBossCellPrevCellFinish` whether a passed path from the start borders the boss room;
  `DoRoguelikeCardGachaByLua` draws the frame group's won room's cards and finishes a store
  room it replaces, even when its own roll fails (-1 then, and when no room can draw);
  `TriggerRoguelikeCurseByLua` triggers a curse of
  the dungeon's pool and sets its values on the team and copies (0 whatever the activity says);
  `DisableRoguelikeTrapBySgv` 0, logging the key's card (no command for the trap notify); the
  three -1 outside a dungeon or without the scene owner's opening roguelike activity;
  the diary's round and room and room finish through `rogue_diary::run` (`{}` and -1 while no
  run is loaded), and the stage the progress's (0 without one). The
  gacha, curse and trap calls answer 0 without the scene owner, as official.
- `src/activities/treasure_map.rs`: `GetBonusTreasureMapSolution` (`{}` without a drawn solution),
  `CreateTreasureMapSpotRewardGadget` (the gadget with world-gadget's `GeneralReward` drop form:
  the row's token drop for the spot's tokens and its misc drop) and `CreateMonstersFromMonsterPool`
  (a weighted pool of the group's `monster_pools`, each monster on the first point of its tag,
  at its level plus the row's revise level, with the drop tag; -5 for each failure, as
  official), over feature-activity's `TREASURE_MAP` kind.
- `src/activities/winter_camp.rs`: `WinterCampGetExploreGroupBundleId`,
  `WinterCampGetBattleGroupBundleId` and `WinterCampSnowDriftInteract` (1 for no drop, 0 for a drop,
  the group's gadget count as its drifts) over feature-activity's `WINTER_CAMP` kind.
- `src/activity.rs`: `GetActivityOpenAndCloseTimeByScheduleId` and
  `GetActivityDayIndexByScheduleId` over the calendar entry of the schedule (`{0, 0}` and 0
  without one), `TryRecordActivityPushTips` on the scene owner (0 once, -1 after or while the
  activity is not opening) and `GetTreasureSeelieDayByGroupId` (group 0 the frame's, -1 for a group no
  region names); `UnlockFloatSignal` on the owner's summer time (-1 when it refuses) and
  `TreasureSeelieCollectOrbsNotify`, which finds the scene owner and sends nothing (the base schema
  gives the notify no command).
- `src/bundle_play.rs`: `GetLanternRiteValue` and `SetLanternRiteValue` over 062's runtime
  Lantern Rite value, `VintageFinishGroupByPresentId` (-5 without the frame's group, a refused
  grant's retcode), `TryFinishLuminanceStoneChallengeStage` (needs the frame's group; `group_id`
  only names the bundle, loaded or not, 0 the frame's, through 069's `bundle_of_group`) and
  `GetLunaRiteSacrificeNum`, always 0 (its request has no 7.2 command, 062).
- `src/exhibition.rs`: The eleven exhibition functions over feature-activity's `progress::exhibition`:
  key writes and clears on a scene player (-1 for a key with no id or a group its storage row
  lacks), id writes on the id's player (-1 without a series row), `ClearPermanentSeriesExhibitionData` (-1 for any series but
  a permanent one), reads by uid (0 without the player), and the `AfterSuccess` writes held per
  challenge or gallery run in `ExhibitionPlays` (-1 past 1000 uids). A run's `ChallengeFinished`
  lands its writes on success for its players standing in the play's scene; each successful
  `GallerySettled` lands the settled player's alone; a run's start drops what earlier runs left.
  Installs `ExhibitionReads` (the player's dungeon) and clears a dungeon's series on
  `EnteredScene`.
- `src/lib.rs`: `PLUGIN` (`script-feature-activity`), the installer pushed into 046's
  `VmInstallers` after the core's, `ExhibitionPlays` and the challenge and gallery start and end
  subscribers.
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
