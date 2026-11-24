# Index of `open-shen-script-world-play/`

The binding crate for world-play (plan 053): the gallery, seal battle, multistage, tower
defense, scene play battle and fleur fair `ScriptLib` functions, bound into the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/ability.rs`: `AttachGalleryAbilityGroup`, `DelGalleryAbilityGroup` and their team twins:
  the indexed selectable group onto or off the started gallery's players (`{}` for all), -1 for
  a missing or stopped gallery or an index past the row's list.
  - [ ] **In-game:** `activity calendar set activity 5022001 5022 2026-11-01T00:00:00Z
    2027-01-01T00:00:00Z` through `open-shen-cli`, then enter mist trial dungeon 7100 (scene
    43001); once group 243001005 starts gallery 7007 and group 243001008's `Gflag` reaches 2,
    the gate trace shows an `AbilityChangeNotify` adding `selectableAbilityGroups[0]` of gallery
    7007 to the avatars, with no "ScriptLib.AttachGalleryAbilityGroup is not bound" line. Waits
    on 062's `MistTrialSelectAvatarAndEnterDungeonReq`, a stub.
- `src/fleur_fair.rs`: The fleur fair play calls answer official's no-play failure, as no fleur
  fair play is built; `GetFleurFairDungeonSectionId` is script-feature-activity's. No in-game
  check: no 7.2 script calls them.
- `src/gallery.rs`: `StartGallery`, `SetPlayerStartGallery` (a uid set of at most four),
  `StopGallery` (`is_fail` the interrupt flag),
  `StopGalleryByReason`, `IsGalleryStart`, the progress inits, add, set and get,
  `SetGalleryRevivePoint`, `UpdatePlayerGalleryScore` (whole numbers, every number as a float
  and booleans by key, the frame's uid and source entity),
  `GetGalleryUidList` and `GetGalleryTransaction`, each finding its gallery in the frame's scene.
  - [x] **In-game:** start sub-quest 7221003 (quest 72210) by group 133217160 (scene 3, near
    x -4739, z -3708); the server sends `GalleryStartNotify` for gallery 9001 and logs no
    "ScriptLib.StartGallery is not bound" line, and the challenge's success or failure sends
    `GalleryStopNotify` for 9001 with no "ScriptLib.StopGallery is not bound" line.
- `src/hide_and_seek.rs`: `GetHideAndSeekHunter`, `GetHideAndSeekMap`,
  `GetHideAndSeekPlayGalleryId` and `GetHideAndSeekPreyUidList` on the frame group's hide and
  seek play (0 or `{}` without one).
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5111001 5111
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`; with a second player in the owner's world, both
    `tp 1970 211 -885 3`, then the owner runs `hideandseek start 1001039` in chat; group 133002118
    (`V3_3/HideAndSeek_Gallery_V3`) loads and both players land on its born points; 80 s later,
    as the hide stage starts, the server log shows `LF_Assign_Character_Card is called` and no
    "ScriptLib.GetHideAndSeek" line saying "is not bound".
- `src/kinds.rs`: The kind calls: `SetHandballGalleryBallPosAndRot`,
  `GetCoinCollectGalleryPlayerSkillInfo` (`{}` until something fills the choices),
  `InstableSprayRandomBuffs` (always `{}`, its gacha table is server-only) and
  `InstableSprayGetSGVByBuffId`.
  - [ ] **In-game:** `tp -4739 240 -3708 3`, then with group 133217160 on suite 2 run `quest
    accept 7221003 --force`; the gallery 9001 target marker appears on gadget 160001 (x -4739,
    y 233, z -3708) and the distance to it counts down as the avatar walks there. Waits on the
    group reaching suite 2: no 7.2 quest data refreshes it there (079 quest accept data).
- `src/lib.rs`: `PLUGIN` (`script-world-play`), the installer pushed into 046's `VmInstallers`
  after the core's.
- `src/multistage.rs`: The multistage play and char amusement calls over world-play's
  `multistage`: init, stage start and end, play end and values on the frame group's play; uid
  values through `Scene::findGroup`; `CharAmusementMultistagePlaySwitchTeam`,
  `CharAmusementUpdateScore` (always nil), `GetCharAmusementGalleryTarget` and
  `GetCharAmusementMultistagePlayGalleryIdVec` by the key alone; official failure values.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5099001 5099
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon amusement 1`; in
    dungeon 5311 (scene 51008) group 251008007 inits play 1 with no
    "ScriptLib.InitSceneMultistagePlay" line in the server log, the wait stage `WaitStage_1`
    starts with a 40 second countdown, and after it the football minigame (gallery 28009) HUD
    reads "Goals Scored: 0/35" alone.
- `src/scene_play.rs`: The thirteen scene play battle calls (`PrestartScenePlayBattle` to
  `CreateScenePlayGeneralRewardGadget`), each official's answer for a missing battle: -1, 0 for
  `GetScenePlayBattleType` and `GetScenePlayBattleHostUid`. No battle can start: the 7.2
  protocol has no scene play owner check or invite request.
  - [ ] **In-game:** blocked until something loads group 133001413 (scene 3, `dynamic_load`,
    Aster 2001; no bundle or console command loads it). Once loaded, `tp 1883 197 -1553 3` and
    submit Aster energy at BigAster 413001 (gadget 70900361); the server log shows
    `ScriptLib.AddScenePlayBattleProgress` answering "group 133001413 has no scene play battle",
    and no "is not bound" line for it.
- `src/seal.rs`: `StartSealBattle` on a seal gadget of the frame's own group, the table read as
  official `createBattle` (a missing `battle_type` is keep alive).
  - [ ] **In-game:** `prop player_world_level 0` (the wave of group 133001275 then spawns at
    its own levels 12 to 18), `tp 1564 254 -1641 3`, and pick "Into the Fray" on worktop 1817 of
    group 133001106 (x 1564, z -1641); the progress ring appears around the seal with its 18 m
    radius, the UI shows a 0 of 10 count and a timer counting down from 100 seconds, and the
    count rises with each kill of the wave inside the ring. (Seen before v72 mapped the radius
    and maximum: the option starts the battle, the begin and progress notifies arrive with max
    10 and radius 18, the monsters spawn, and it ends at its 100 s limit, but the client showed
    no radius, count or timer; kills not tried, the world level had lifted the wave to 84.)
- `src/testing.rs`: Test harness: the owner in scene 3, control group 9 with a seal gadget, a plain
  gadget and revive point 901, seven gallery rows (general, luminance stone, another scene,
  handball, coin collect, instable spray, char amusement football), the general row's four ability
  group lists and their groups, two coin collect skills and one instable spray buff, char amusement
  stage 1 with its three levels and `put_amusement_context`, the multistage stage event probes and
  the `Record` probe; mechanicus dungeon 7001 on scene 3 (`make_dungeon`) and group 9 gadget 93
  outside its suite.
- `src/tower_defense.rs`: The mechanicus calls over world-play's `multistage::mechanicus` by
  the key alone: building points, the monster pool, `SetMechanicusChallengeState` (always -1, no
  card is picked) and `CreateFoundation` (spawns into the frame's group); the chess, Irodori
  chess and `CreateFoundations` calls answer official's failure, as no tower defense play is
  built. No in-game check: no 7.2 script inits a mechanicus, chess or Irodori chess play.
