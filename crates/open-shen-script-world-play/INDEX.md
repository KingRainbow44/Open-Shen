# Index of `open-shen-script-world-play/`

The binding crate for world-play (plan 053): the gallery, seal battle, multistage, tower
defense, scene play battle and fleur fair `ScriptLib` functions, bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/gallery/ability.rs`: `AttachGalleryAbilityGroup`, `DelGalleryAbilityGroup` and their team
  twins: the indexed selectable group onto or off the started gallery's players (`{}` for all), -1
  for a missing or stopped gallery or an index past the row's list.
- `src/gallery/kinds.rs`: The kind calls: `SetHandballGalleryBallPosAndRot`,
  `GetCoinCollectGalleryPlayerSkillInfo` (`{}` until something fills the choices),
  `InstableSprayRandomBuffs` (always `{}`, its gacha table is server-only) and
  `InstableSprayGetSGVByBuffId`.
- `src/gallery/mod.rs`: `StartGallery`, `SetPlayerStartGallery` (a uid set of at most four),
  `StopGallery` (`is_fail` the interrupt flag),
  `StopGalleryByReason`, `IsGalleryStart`, the progress inits, add, set and get,
  `SetGalleryRevivePoint`, `UpdatePlayerGalleryScore` (whole numbers, every number as a float,
  booleans, strings and whole-number lists by key, the frame's uid and source entity),
  `GetGalleryUidList` and `GetGalleryTransaction`, each finding its gallery in the frame's scene.
- `src/lib.rs`: `PLUGIN` (`script-world-play`), the installer pushed into 046's `VmInstallers`
  after the core's, and world-group's `CurPlayGroups` set to world-play's gallery control groups
  and battle groups.
- `src/multistage/fleur_fair.rs`: The six fleur fair play calls over world-play's
  `multistage::fleur_fair` keyed `(group_id, play_index)`: the galleries, buff energy set, add and
  read, the gallery stage finish and the gallery temp value; `GetFleurFairDungeonSectionId` is
  script-feature-activity's. Dungeon 5310's scripts call all six (`Common/WindFlora_Main`, the
  `WindFlora*`, `BubbleGame` and `BulletGame` galleries); the in-game check is WLD-349's.
- `src/multistage/hide_and_seek.rs`: `GetHideAndSeekHunter`, `GetHideAndSeekMap`,
  `GetHideAndSeekPlayGalleryId` and `GetHideAndSeekPreyUidList` on the frame group's hide and
  seek play (0 or `{}` without one).
- `src/multistage/mod.rs`: The multistage play and char amusement calls over world-play's
  `multistage`: init (with the param table's number lists), stage start and end, play end and
  values on the frame group's play; uid values through `Scene::findGroup`;
  `CharAmusementMultistagePlaySwitchTeam`, `CharAmusementUpdateScore` (always nil),
  `GetCharAmusementGalleryTarget` and `GetCharAmusementMultistagePlayGalleryIdVec` by the key
  alone; official failure values.
- `src/multistage/tower_defense.rs`: The mechanicus calls over world-play's `multistage::mechanicus`
  by the key alone: building points, the monster pool, `SetMechanicusChallengeState` (always -1, no
  card is picked) and `CreateFoundation` (spawns into the frame's group, its foundation under no
  play); the four chess calls over `multistage::chess` (the points' own codes, the mystery table
  read whole) and `CreateFoundations` under a chess or Irodori chess play (each foundation under
  that play); the Irodori chess calls over `multistage::irodori_chess` (the points' own codes, the
  selected cards, tower kills and kept tower values, gadget 0 for every tower;
  `ForceSetIrodoriFoundationTowers` always -1). The pack's `Common/TowerDefense_Challenge`,
  `V2_0/TowerDefense_Challenge_V2.0` and `V2_6/TowerDefense_*_V3.0` modules call them; the in-game
  checks are WLD-387, WLD-388 and WLD-389's.
- `src/scene_play.rs`: The thirteen scene play battle calls over world-play's `scene_play`,
  each finding its battle as official `findScenePlayBattlePtr` (the group, 0 the frame's, the
  scene owner in the world, the entry whose activate or open groups hold the group, then the
  battle on the frame's scene), with official's failure value without one (-1, 0 for
  `GetScenePlayBattleType` and `GetScenePlayBattleHostUid`); `PrestartScenePlayBattle` reads
  its table as official (a 0 put first, rising thresholds), `AddScenePlayBattleProgress` cuts a
  float toward 0 and subtracts a negative, `CreateScenePlayGeneralRewardGadget` spawns the
  entry's own general reward config at its reward group, each player paid its own world level's
  column.
- `src/seal.rs`: `StartSealBattle` on a seal gadget of the frame's own group, the table read as
  official `createBattle` (a missing `battle_type` is keep alive).
- `src/testing.rs`: Test harness: the owner in scene 3, control group 9 with a seal gadget, a plain
  gadget and revive point 901, seven gallery rows (general, luminance stone, another scene,
  handball, coin collect, instable spray, char amusement football), the general row's four ability
  group lists and their groups, two coin collect skills and one instable spray buff, char amusement
  stage 1 with its three levels and `put_amusement_context`, the multistage stage event probes and
  the `Record` probe; mechanicus dungeon 7001 on scene 3 (`make_dungeon`; also chess map 1 at
  level 1 with a card and a curse, `make_chess_dungeon` putting the owner on its team; fleur fair
  section 1 of activity 2003, `make_fleur_fair_dungeon` adding the owner's section read; Irodori
  chess map 1 with a gear on gadget config 92's gadget, `make_irodori_dungeon` adding the entry
  context) and group 9 gadget 93 outside its suite (also scene play 2's entry on group 9, paying
  gadget 93 at two world level columns).
