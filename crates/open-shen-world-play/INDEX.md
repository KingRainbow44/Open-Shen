# Index of `open-shen-world-play/`

The world side of scene minigames (plan 051): galleries with their progress and kinds, and seal
battles on seal gadgets.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/error.rs`: `PlayError` and its retcodes.
- `src/events.rs`: `GalleryStarted`, `GallerySettled` (one per gallery player still in the world),
  `SealBattleEnded`.
- `src/gallery/kinds.rs`: `GalleryKind` (every 7.2 `GALLERY_TYPE_*`, `Unknown` past them),
  `GalleryKindDef` (hooks including `can_start` and `on_player_enter`), `GalleryKinds`,
  `register_gallery_kind` (052 registers the home kinds), `ScoreUpdate`; a type with no module
  runs on the base and warns once.
- `src/gallery/luminance.rs`: Official `LuminanceStoneChallengeGallery`: `LuminanceStone` from the
  row's `param`, kill and mud scores through `update_player_score`, its info oneof, the stop when
  the team falls, the settle detail on a time up or client quit.
- `src/gallery/mod.rs`: Official `BaseGallery` and `SceneGalleryComp`: `Gallery`, `GalleryId`,
  `GalleryStage`, `StopReason`, `SceneGalleries` on the scene, `start` (every scene player, the
  scene owner's, official refusal order), `start_home` (052's home galleries), `any_running`,
  the single prepare, the duration timer on the scene clock, `stop` (the caller's interrupt flag,
  group event, notify, `GallerySettled`), progress `init_progress`, `add_progress_score`,
  `set_progress_score`, `set_revive_point`, `update_player_score`, `scene_info`, the coalesced
  `SceneGalleryInfoNotify`, the leave-scene stop, the kinds' avatar death and player enter calls
  and the despawning hook.
  - [ ] **In-game:** start a world-quest timed minigame; the countdown and score UI appear,
    scoring updates the counter, and when time runs out the result shows and the quest step
    completes (needs the `StartGallery` and score `ScriptLib` bindings).
  - [ ] **In-game:** start the same minigame and leave for another scene; the minigame ends and
    the quest step does not complete (needs the same bindings).
  - [ ] **In-game:** in a gallery with a revive point, let the whole party fall in combat; the
    party revives at the gallery's revive point, not at a teleport waypoint (needs the same
    bindings).
- `src/gallery/progress.rs`: Official `GalleryProgress`: thresholds from 0, the stage rule, clamp
  to full, `NoDegrade`, `ScoreType`, `ProgressStep`.
- `src/gallery/revive.rs`: The scene's `AfterLastValid` `ReviveOverride` from the first running
  gallery (a prepare included) whose revive point is a `points` entry of its loaded group.
- `src/handlers.rs`: `InterruptGalleryReq` and `GetAllSceneGalleryInfoReq` on base messages.
  - [ ] **In-game:** quit a single-player gallery from its in-UI exit button; it stops at once and
    the result screen shows the interrupt result (needs the 7.2 id of `InterruptGalleryReq`).
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-play`, after world-dungeon): the
  luminance kind, the info notify react system, the subscribers and the despawning hook.
- `src/seal.rs`: Official `GadgetSealComp`: `SealBattles` by seal gadget, `start` with
  `SealParams` (keep alive, kill monster; energy charge refused), the one second tick,
  `SealBattleBeginNotify`, `SealBattleProgressNotify`, `SealBattleEndNotify`,
  `EVENT_SEAL_BATTLE_END`, and the losses on leaving, a lone team's death, a missing avatar on
  the scene-owned tick, or the gadget despawning (at once, `SealWatch`).
  - [ ] **In-game:** at scene 3 group 133001106 (near x 1592, z -1615) pick the seal's worktop
    option; the progress ring appears around the seal, a kill of the group's monsters inside it
    counts, and the seal opens on completion (needs the `StartSealBattle` binding).
  - [ ] **In-game:** start the 133001106 seal battle, then have the group remove the seal
    mid-battle; the seal's progress UI clears on the client.
- `src/team.rs`: `all_dead`, every field avatar of a player dead.
- `src/testing.rs`: The test world: scene 3 with control group 9 (gallery and seal event probes,
  a seal gadget, revive point 901), a second world scene, six gallery rows (a home one and a
  prepared luminance one among them), players entering through the handshake, `wipe_team`.
- `tests/pack.rs`: Every gallery type of the pack named by `OPEN_SHEN_TEST_PACK` maps to a kind;
  row 19001's luminance stone params parse.
