# Index of `open-shen-world-play/`

The world side of scene minigames (plan 051): galleries with their progress and kinds, and seal
battles on seal gadgets.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/error.rs`: `PlayError` and its retcodes.
- `src/events.rs`: `GalleryStarted`, `GallerySettled` (one per gallery player still in the world),
  `SealBattleEnded`.
- `src/gallery/ability.rs`: Official `BaseGallery`'s ability groups over world-ability's
  `attach_ability_groups`, one refresh per list: `GroupChange`, `change_selectable_group` (`FAIL` off a running gallery
  or past the row's selectable list; the listed uids, or all, among the gallery's players in its
  scene), `add_start_groups` (the row's `abilityGroupList` and `teamAbilityGroupList` at the
  start) and `remove_all_groups` (all four lists, at the stop and on leaving the scene).
  - [ ] **In-game:** waits on activity-loaded dynamic groups (046's `GroupReason` has no activity
    reason): with Windblume's balloon gallery 1001 of group 133003788 started (scene 3,
    `tp 2887 260 -1841 3`), the gate trace shows an `AbilityChangeNotify` for the current avatar
    whose embryos include `ActivityAbility_WindFlora_BalloonShoot`, and when the gallery ends
    another without it.
- `src/gallery/coin_collect.rs`: Official `CoinCollectGallery`'s skill choices only:
  `CoinCollectSkills` by uid, empty until something routes the 7.2 `CoinCollectChooseSkillReq`.
- `src/gallery/handball.rs`: Official `HandballGallery`: `HandballBall` and `BallPlace`,
  `set_ball` on a running handball gallery, its `handball_info` once a ball is set.
- `src/gallery/kinds.rs`: `GalleryKind` (every 7.2 `GALLERY_TYPE_*`, `Unknown` past them),
  `GalleryKindDef` (hooks including `can_start` and `on_player_enter`), `GalleryKinds`,
  `register_gallery_kind` (052 registers the home kinds, the game seam the mist trial kind),
  `ScoreUpdate`; a type with no module runs on the base and warns once.
- `src/gallery/luminance.rs`: Official `LuminanceStoneChallengeGallery`: `LuminanceStone` from the
  row's `param`, kill and mud scores through `update_player_score`, its info oneof, the stop when
  the team falls, the settle detail on a time up or client quit.
- `src/gallery/mod.rs`: Official `BaseGallery` and `SceneGalleryComp`: `Gallery`, `GalleryId`,
  `GalleryStage`, `StopReason`, `SceneGalleries` on the scene, `start` (every scene player, the
  scene owner's, official refusal order), `start_for` (a given uid set), `start_home` (052's home galleries), `any_running`,
  the single prepare, the duration timer on the scene clock, `stop` (the caller's interrupt flag,
  group event, notify, `GallerySettled`), progress `init_progress`, `add_progress_score`,
  `set_progress_score`, `set_revive_point`, `update_player_score`, `scene_info`, the coalesced
  `SceneGalleryInfoNotify`, the leave-scene stop, the kinds' avatar death and player enter calls
  and the despawning hook; the row's ability groups go on at the start, before the kind's
  `on_start`, and come off at the stop and on leaving.
  - [ ] **In-game:** start a world-quest timed minigame; the countdown and score UI appear,
    scoring updates the counter, and when time runs out the result shows and the quest step
    completes.
  - [ ] **In-game:** start the same minigame and leave for another scene; the minigame ends and
    the quest step does not complete.
  - [ ] **In-game:** in a gallery with a revive point, let the whole party fall in combat; the
    party revives at the gallery's revive point, not at a teleport waypoint.
- `src/gallery/progress.rs`: Official `GalleryProgress`: thresholds from 0, the stage rule, clamp
  to full, `NoDegrade`, `ScoreType`, `ProgressStep`.
- `src/gallery/revive.rs`: The scene's `AfterLastValid` `ReviveOverride` from the first running
  gallery (a prepare included) whose revive point is a `points` entry of its loaded group.
- `src/handlers.rs`: `InterruptGalleryReq` and `GetAllSceneGalleryInfoReq` (7.2 ids 29535, 346).
  - [ ] **In-game:** quit a single-player gallery from its in-UI exit button; it stops at once and
    the result screen shows the interrupt result.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-play`, after world-dungeon): the
  luminance kind, the info notify react system, the subscribers and the despawning hook.
- `src/seal.rs`: Official `GadgetSealComp`: `SealBattles` by seal gadget, `start` with
  `SealParams` (keep alive, kill monster; energy charge refused), the one second tick,
  `SealBattleBeginNotify`, `SealBattleProgressNotify`, `SealBattleEndNotify`,
  `EVENT_SEAL_BATTLE_END`, and the losses on leaving, a lone team's death, a missing avatar on
  the scene-owned tick, or the gadget despawning (at once, `SealWatch`).
  - [x] **In-game:** `prop player_world_level 0` (the wave of group 133001275 then spawns at
    its own levels 12 to 18), `tp 1564 254 -1641 3`, and pick "Into the Fray" on worktop 1817 of
    group 133001106 (x 1564, z -1641); the progress ring appears around the seal at its 18 m
    radius with a 0 of 10 count and a timer counting down from 100 seconds, a kill of the wave
    inside it counts, and at 10 of 10 the seal opens and the four chests around it unlock.
- `src/team.rs`: `all_dead`, every field avatar of a player dead.
- `src/testing.rs`: The test world: scene 3 with control group 9 (gallery and seal event probes,
  a seal gadget, revive point 901), a second world scene, seven gallery rows (a home one, a
  prepared luminance one and a handball one among them; `TIMED` with all four ability group
  lists), five test ability groups, players entering through the handshake, `wipe_team`.
- `tests/pack.rs`: Every gallery type of the pack named by `OPEN_SHEN_TEST_PACK` maps to a kind;
  row 19001's luminance stone params parse.
