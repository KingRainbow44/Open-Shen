# Index of `open-shen-world-play/`

The world side of scene minigames (plan 051): galleries with their progress and kinds, seal
battles on seal gadgets, and multistage plays with the char amusement, hide and seek and
mechanicus kinds.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/error.rs`: `PlayError` and its retcodes.
- `src/events.rs`: `GalleryStarted`, `GallerySettled` (one per gallery player still in the world),
  `SealBattleEnded`, `CharAmusementTeamSwitch` (the game seam lends the trial avatars),
  `CharAmusementEnded` (one per scene player at the play's end, for 062's activity; nothing
  receives it yet), `HideAndSeekEnded` (the game seam clears the owner's activity for that play
  index).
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
- `src/gallery/balloon.rs`: Official `BalloonGallery`: `BalloonParam` (balloon scores, combo
  window, combo ratios), `Balloon` and `BalloonPlayer` (score, combo, max combo, shots, window
  end), `trigger_gadget_id` shots, `GalleryBalloonShootNotify` to the shooter,
  `GalleryBalloonScoreNotify` to the players, `balloon_info`, and the settle's
  `SettleDetail::Balloon` (every player's score, the owner, single player at the launch).
  - [ ] **In-game:** waits on the `FleurFair_BalloonShoot` common module body, activity-loaded
    dynamic groups and the notifies' 7.2 command ids: with balloon gallery 1001 of group
    133003788 running (scene 3, `tp 2887 260 -1841 3`), shoot the balloons; each raises the
    score by its own value, a second hit within three seconds shows a combo of 2 and 1.2 times
    the score, and a minus balloon takes 50 off and clears the combo.
- `src/gallery/char_amusement.rs`: Official `CharAmusementCommonGallery` on every 7.2
  `GALLERY_TYPE_CHAR_AMUSE_*` type: `CharAmusementScore` (zeroed at the start),
  `UpdatePlayerGalleryScore`'s `add_score`, `max_score` and three flags into
  `char_amusement_info`, the stop reason handed to the scene's char amusement play.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5099001 5099
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon amusement 1`; after
    the 40 second wait in dungeon 5311 the football room's HUD reads "Goals Scored: 0/35", and
    each goal raises the first number.
- `src/gallery/coin_collect.rs`: Official `CoinCollectGallery`: `CoinCollectSkills` by uid,
  empty until something routes the 7.2 `CoinCollectChooseSkillReq`; `CoinCollect` (the level
  naming the gallery and its coin total at start, the script's coin count and last coin time,
  both or neither, with an info notify either way), `coin_collect_info`, and the settle's
  `CoinCollectResult` (the row's duration, or the last coin's time on a Lua success; none for a
  gallery no level names). Its abilities stay unbuilt.
  - [ ] **In-game:** with the coin collect activity open, start level 1 (gallery 33001, group
    133004067) and pick coins; the HUD's coin count rises toward 40 with each pick.
- `src/gallery/counts.rs`: Official `BulletGallery` and `BrokenFloorGallery`: `PlayerCounts` by
  uid, `add_hit_count` and `add_fall_count`, `GalleryBulletHitNotify` and
  `GalleryBrokenFloorFallNotify` to the scorer, `bullet_info` and `broken_floor_info`.
  - [ ] **In-game:** waits on the `BulletGame` and `WindFlora_RecordFloorBreakable` common
    module bodies and the notifies' 7.2 command ids: in the Fleur Fair dungeon (scene 35800),
    each hit in bullet gallery 6005 raises the hit counter, and each fall in broken floor
    gallery 6003 raises the fall counter.
- `src/gallery/fall.rs`: Official `FallGallery`: `FallParam` (ball scores, score per second
  left), `Fall` and `FallPlayer` (score, catches by ball, landed, time cost), catches and the
  landing, `GalleryFallCatchNotify` to the player, `GalleryFallScoreNotify` to the players, the
  stop once everyone in the scene landed, `fall_info`, and the settle's `SettleDetail::Fall`
  (every player's score, the owner, single player at the launch).
  - [ ] **In-game:** waits on the `FleurFair_Parachute` common module body, activity-loaded
    dynamic groups and the notifies' 7.2 command ids: with fall gallery 2001 of group 133001591
    running (scene 3, `tp 1813 200 -1549 3`), glide through the balls and land; each ball raises
    the score (35, 200 or 400), the landing adds 10 per second left, and the minigame ends once
    every player landed.
- `src/gallery/flower.rs`: Official `FlowerGallery`: `Flower` (target scaled by the scene's player
  count at the start, shared score), the target in `GalleryStartNotify` through `StartDetail`,
  `catch_flower_score`, `GalleryFlowerCatchNotify` to the players, the stop at the target,
  `flower_info`.
  - [ ] **In-game:** waits on the `WindFlora` common module body: alone in catch flower gallery
    6002 of the Fleur Fair dungeon (scene 35800), the start shows a target of 200, catches
    raise the counter, and reaching 200 ends the minigame.
- `src/gallery/handball.rs`: Official `HandballGallery`: `HandballBall` and `BallPlace`,
  `set_ball` on a running handball gallery, its `handball_info` once a ball is set.
- `src/gallery/kinds.rs`: `GalleryKind` (every 7.2 `GALLERY_TYPE_*`, `Unknown` past them),
  `GalleryKindDef` (hooks including `can_start` and `on_player_enter`), `GalleryKinds`,
  `register_gallery_kind` (052 registers the home kinds, the game seam the mist trial, fungus
  capture and effigy V2 kinds),
  `ScoreUpdate` (whole numbers, every number as a float, booleans, the caller's uid and source
  entity); a type with no
  module runs on the base and warns once.
- `src/gallery/luminance.rs`: Official `LuminanceStoneChallengeGallery`: `LuminanceStone` from the
  row's `param`, kill and mud scores through `update_player_score`, its info oneof, the stop when
  the team falls, the settle detail on a time up or client quit.
- `src/gallery/mod.rs`: Official `BaseGallery` and `SceneGalleryComp`: `Gallery`, `GalleryId`,
  `GalleryStage`, `StopReason`, `SettleDetail` and `PlayerScores` (the balloon and fall settles; the coin
  collect one is `CoinCollectResult`),
  `is_single`, `SceneGalleries` on the scene, `start` (every scene player, the
  scene owner's, official refusal order), `start_for` (a given uid set), `start_home` (052's home galleries), `any_running`,
  the single prepare, the duration timer on the scene clock, `stop` (the caller's interrupt flag,
  group event, notify, `GallerySettled`), progress `init_progress`, `add_progress_score`,
  `set_progress_score`, `set_revive_point`, `update_player_score` (`scoring_player` for the
  kinds), `StartDetail` in the start notify, `scene_info`, the coalesced
  `SceneGalleryInfoNotify` (`mark_info` and `recipients` open to the game seam's kinds), the
  leave-scene stop, `on_quit_mp_mode` (033's quit to single stops
  every gallery of the host's scene, interrupted, reason `None`), the kinds' avatar death and
  player enter calls and the despawning hook; the row's ability groups go on at the start,
  before the kind's `on_start`, and come off at the stop and on leaving.
  - [ ] **In-game:** waits on a timed gallery a 7.2 script starts (none does outside the mist
    trial rooms; balloon gallery 1001 once `FleurFair_BalloonShoot` exists): start it; the
    countdown and score UI appear, scoring updates the counter, and when time runs out the
    result shows.
  - [ ] **In-game:** waits as above: start balloon gallery 1001 and leave for another scene; the
    minigame ends with no result.
  - [ ] **In-game:** waits as above: in balloon gallery 1001, whose revive point is point 795002
    of group 133003795, let the whole party fall; the party revives at that point, not at a
    teleport waypoint.
  - [ ] **In-game:** waits on a reachable world gallery (the Stage A task): with a second player
    in the owner's world, the owner starts a world-quest timed minigame and the guest goes back
    to their own world; the owner then picks "Return to Single-Player"; after the client's
    reconnect the minigame UI does not come back and the quest step does not complete.
- `src/gallery/param.rs`: `row_param` (the gallery row's `param`) and `split_map` for its
  `"key:value"` lists.
- `src/gallery/progress.rs`: Official `GalleryProgress`: thresholds from 0, the stage rule, clamp
  to full, `NoDegrade`, `ScoreType`, `ProgressStep`.
- `src/gallery/revive.rs`: The scene's `AfterLastValid` `ReviveOverride` from the first running
  gallery (a prepare included) whose revive point is a `points` entry of its loaded group;
  `point` also finds hide and seek's born points.
- `src/handlers.rs`: `InterruptGalleryReq` and `GetAllSceneGalleryInfoReq` (7.2 ids 29535, 346).
  - [ ] **In-game:** quit a single-player gallery from its in-UI exit button; it stops at once and
    the result screen shows the interrupt result.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-play`, after world-dungeon): the
  gallery kinds, the info notify react system, the subscribers, the despawning hooks and the
  seal's `leaving` hook.
- `src/multistage/char_amusement.rs`: Official `CharAmusementMultistagePlay` and
  `CharAmusementDungeonContext`: `CharAmusementContext` on the dungeon scene (`insert_context`
  from `DungeonScene.team`, none when the first level lends nothing, `next_level`,
  `assign_trial_avatars`), `CharAmusementPlay` (levels,
  galleries, trial avatar ids, preview and gallery counts, cost times, score, the last gallery
  stop reason), the counted stages, the info oneof, `gallery_ids`, `add_score`, `switch_team`
  (official checks, then `CharAmusementTeamSwitch` for the play's team), the end's
  `CharAmusementEnded` per scene player (summed cost times on a success, 0 on a failure), the
  all-player-enter event on `TransferFinished` and the `LeftScene` drop.
  - [x] **In-game:** run `open-shen-cli activity calendar set activity 5099001 5099
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`, then in chat `actdungeon amusement 1`; dungeon
    5311 (scene 51008) loads, the wait screen names the first minigame (level 9, football
    gallery 28009) and lists the lent trial avatars, and after the 40 second preview the
    player is moved into the football room.
- `src/multistage/hide_and_seek.rs`: Official `HideAndSeekMultistagePlay`, reduced: `start` (the
  map row, 2 to 4 players, the group registered for the owner and unregistered on a refusal),
  `HideAndSeekPlay` (hunter, born order, entered players, own stage), `prey_uids`, `camp`,
  `find`, the stage chain prepare, pick, hide, seek, settle on the map's durations, the born
  point transfers at prepare, the gallery from hide to seek's end, the end when too few entered,
  the info oneof with official `fillInBattleInfo`'s map (each player's current avatar, costume
  and camp default skills, empty off the scene, never ready), `entered` from `TransferFinished`
  before hide, and `HideAndSeekEnded` (also when its group's removal drops it, which leaves the
  group registered).
  - [ ] **In-game:** run `open-shen-cli activity calendar set activity 5111001 5111
    2026-11-01T00:00:00Z 2027-01-01T00:00:00Z`; with a second player in the owner's world, both
    `tp 1970 211 -885 3`, then the owner runs `hideandseek start 1001039` in chat; both players
    are moved onto group 133002118's born points (hunter at x 1970, z -885), the client shows
    the multistage countdowns 10, 70, 40, 240 and 20 seconds in turn, gallery 7055 starts at the
    hide stage, and the play ends after the settle countdown.
  - [x] **In-game:** same setup; during the settle countdown the owner runs `hideandseek end`;
    it replies `hide and seek play is settling` and the play still ends when the countdown runs
    out.
- `src/multistage/mechanicus.rs`: Official `MechanicusMultistagePlay`'s init, points and end:
  `MechanicusPlay` (`rounds`, `init_building_points`, points by uid, the monster pool), its init
  (a dungeon scene, both params, every uid in the scene), `add_building_points` (official's
  not-in-battle, overflow and too-few refusals), the pool, and `on_end` feeding world-dungeon's
  `MultistageEnded` to the scene's dungeon; its build, kill and card stages are refused.
- `src/multistage/mod.rs`: Official `SceneMultistagePlay` and `SceneMultistagePlayComp`:
  `MultistageKind` (Lua builds types 1 and 7, type 3 is `hide_and_seek::start`'s),
  `MultistagePlay`, `SceneMultistagePlays` on the scene, `init`
  (official refusals), `find`, `start_stage` (the kind's init first, the stage timer on the
  scene clock), `end_stage`, `end`, the play and uid values, `MultistagePlayInfoNotify`, the
  stage end and end notifies, the stage start and end group events (a kind's own stage as
  `param2`, the end's raised after the kind moved on) and the despawning hook; official
  `onGroupRemove` (`PlayGroup` on the group entity: its despawn drops the group's plays at once,
  raising and sending nothing); custom: a dropped hide and seek one sends `HideAndSeekEnded`,
  where official only clears it.
  - [ ] **In-game:** after `actdungeon amusement 1` in dungeon 5311, win the first minigame
    (reach its target); the wait screen returns naming level 11 (brick wall gallery 28011) with
    the stage counter at 2.
  - [x] **In-game:** after `actdungeon amusement 1` in dungeon 5311, fail the first minigame
    (let its time run out short of the target); the dungeon fails and settles.
- `src/seal.rs`: Official `GadgetSealComp`: `SealBattles` by seal gadget, `start` with
  `SealParams` (keep alive, kill monster; energy charge refused), the one second tick,
  `SealBattleBeginNotify`, `SealBattleProgressNotify`, `SealBattleEndNotify`,
  `EVENT_SEAL_BATTLE_END`, and the losses on leaving, a lone team's death, a missing avatar on
  the scene-owned tick, or the gadget leaving the scene (`on_leaving` on world-scene's `leaving`
  hook, so the end notify reaches its viewers before the disappear; a despawn past
  `despawn_entities` still loses at once, `SealWatch`).
  - [x] **In-game:** `prop player_world_level 0` (the wave of group 133001275 then spawns at
    its own levels 12 to 18), `tp 1564 254 -1641 3`, and pick "Into the Fray" on worktop 1817 of
    group 133001106 (x 1564, z -1641); the progress ring appears around the seal at its 18 m
    radius with a 0 of 10 count and a timer counting down from 100 seconds, a kill of the wave
    inside it counts, and at 10 of 10 the seal opens and the four chests around it unlock.
- `src/team.rs`: `all_dead`, every field avatar of a player dead.
- `src/testing.rs`: The test world: scene 3 with control group 9 (gallery, seal and multistage
  event probes, a seal gadget, revive point 901), a second world scene, fourteen gallery rows (a
  home one, a prepared luminance one, a handball one, a char amusement football one and the five
  Stage A kinds on 7.2's params among them; `TIMED` with all four ability group lists), five test ability groups, char amusement
  stages 1, 3 and 5 with three trial avatars, char amusement dungeon 5311 on scene 3, hide and
  seek map 1001039 on group 9 with born points 902 to 905 and gallery 7055, activity 5111's
  default skills, a variant with
  group 9 `dynamic_load`, players entering through the handshake, `wipe_team`.
- `tests/pack.rs`: Every gallery type of the pack named by `OPEN_SHEN_TEST_PACK` maps to a kind;
  row 19001's luminance stone params parse.
