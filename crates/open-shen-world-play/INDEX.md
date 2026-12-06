# Index of `open-shen-world-play/`

The world side of scene minigames (plan 051): galleries with their progress and kinds, seal
battles on seal gadgets, and multistage plays with the char amusement, chess, fleur fair, hide and
seek, Irodori chess and mechanicus kinds.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/error.rs`: `PlayError` and its retcodes.
- `src/events.rs`: `GalleryStarted`, `GallerySettled` (one per gallery player still in the world),
  `SealBattleEnded`, `CharAmusementTeamSwitch` (the game seam lends the trial avatars),
  `CharAmusementEnded` (one per scene player at the play's end, for 062's activity; nothing
  receives it yet), `HideAndSeekEnded` (the game seam clears the owner's activity for that play
  index), `HideAndSeekEntered` (a play player's first entry and camp; the game seam counts it),
  `HideAndSeekDisappeared` with its `Disappearance`s (the game seam bans them),
  `ScenePlayBattleSettled` with its `SettledPlayer`s (every world player and its battle uid
  values; the game seam routes it to the watchers), `ScenePlayBattleToggled` (a battle enabled or
  cleared; the game seam refreshes the match facts), `FleurFairDungeonFinished` (one per scene
  player at the fleur fair play's end, for 062's section watchers), `FleurFairDungeonWon` (per
  settled player of a won fleur fair dungeon, for 062's success reward),
  `MechanicusDungeonSettled` (per settled player of a mechanicus play, with its kill count, for
  062's watchers) and `ChessDungeonSettled` (per settled chess player, with the standing towers).
- `src/gallery/ability.rs`: Official `BaseGallery`'s ability groups over world-ability's
  `attach_ability_groups`, one refresh per list: `GroupChange`, `change_selectable_group` (`FAIL` off a running gallery
  or past the row's selectable list; the listed uids, or all, among the gallery's players in its
  scene), `add_start_groups` (the row's `abilityGroupList` and `teamAbilityGroupList` at the
  start) and `remove_all_groups` (all four lists, at the stop and on leaving the scene); every
  attach is marked with the row's `controlGroupId` as the abilities' source.
- `src/gallery/balloon.rs`: Official `BalloonGallery`: `BalloonParam` (balloon scores, combo
  window, combo ratios), `Balloon` and `BalloonPlayer` (score, combo, max combo, shots, window
  end), `trigger_gadget_id` shots, `GalleryBalloonShootNotify` to the shooter,
  `GalleryBalloonScoreNotify` to the players, `balloon_info`, and the settle's
  `SettleDetail::Balloon` (every player's score, the owner, single player at the launch).
- `src/gallery/bounce_conjuring.rs`: Official `BounceConjuringGallery`: `BounceConjuring` and
  `BounceConjuringPlayer` (score, machines, damage, hits, fevers, caught gadgets), the score keys,
  `GalleryBounceConjuringHitNotify` to the scorer, `bounce_conjuring_info` totals and the
  settle's `SettleDetail::BounceConjuring` (`BounceConjuringSettle`).
- `src/gallery/buoyant_combat.rs`: Official `BuoyantCombatGallery`: `BuoyantCombat` (the row's
  revise levels and score multiples, the level the start set, kills and score), `set_level`, the
  start setting the control group's revise level to the level's (official `setReviseLevel`), the
  kill score keys, `buoyant_combat_info`, the stop on an avatar death and the settle's
  `SettleDetail::BuoyantCombat` on any stop.
- `src/gallery/char_amusement.rs`: Official `CharAmusementCommonGallery` on every 7.2
  `GALLERY_TYPE_CHAR_AMUSE_*` type: `CharAmusementScore` (zeroed at the start),
  `UpdatePlayerGalleryScore`'s `add_score`, `max_score` and three flags into
  `char_amusement_info`, the stop reason handed to the scene's char amusement play.
- `src/gallery/coin_collect.rs`: Official `CoinCollectGallery`: `CoinCollectSkills` by uid,
  each player's choice through the game's `CoinCollectChoice` at the start and on a return, the
  skill row's `abilityName` groups on its avatars until it leaves or the gallery stops;
  `CoinCollect` (the level naming the gallery and its coin total at start, the script's coin
  count and last coin time, both or neither, with an info notify either way),
  `coin_collect_info`, and the settle's
  `CoinCollectResult` (the row's duration, or the last coin's time on a Lua success; none for a
  gallery no level names).
- `src/gallery/counts.rs`: Official `BulletGallery` and `BrokenFloorGallery`: `PlayerCounts` by
  uid, `add_hit_count` and `add_fall_count`, `GalleryBulletHitNotify` and
  `GalleryBrokenFloorFallNotify` to the scorer, `bullet_info` and `broken_floor_info`.
- `src/gallery/electrohercules.rs`: Official `ElectroherculesBattleGallery`:
  `ElectroherculesBattle` (stage, level and difficulty from `init_detail`, the start's scene
  time) and the settle's `SettleDetail::Electrohercules` (`ElectroherculesSettle`, the finish
  time rounded up) on a Lua success only.
- `src/gallery/fall.rs`: Official `FallGallery`: `FallParam` (ball scores, score per second
  left), `Fall` and `FallPlayer` (score, catches by ball, landed, time cost), catches and the
  landing, `GalleryFallCatchNotify` to the player, `GalleryFallScoreNotify` to the players, the
  stop once everyone in the scene landed, `fall_info`, and the settle's `SettleDetail::Fall`
  (every player's score, the owner, single player at the launch).
- `src/gallery/flower.rs`: Official `FlowerGallery`: `Flower` (target scaled by the scene's player
  count at the start, shared score), the target in `GalleryStartNotify` through `StartDetail`,
  `catch_flower_score`, `GalleryFlowerCatchNotify` to the players, the stop at the target,
  `flower_info`.
- `src/gallery/handball.rs`: Official `HandballGallery`: `HandballBall` and `BallPlace`,
  `set_ball` on a running handball gallery, its `handball_info` once a ball is set.
- `src/gallery/hide_and_seek.rs`: Official `HideAndSeekGallery`: `HideAndSeekRound` (visible,
  caught and ghost uids, the result), the group's four `update_type` updates (the result ends the
  gallery's play's stage), `hide_and_seek_info`.
- `src/gallery/instable_spray.rs`: Official `InstableSprayGallery::doBuffGacha`:
  `InstableSprayBuffs` (the last roll), `do_buff_gacha` over the level row naming the gallery and
  the gacha stage by the gallery's time.
- `src/gallery/irodori_master.rs`: Official `IrodoriMasterGallery` (`GALLERY_TYPE_SWORD_WAY`):
  `IrodoriMaster` (`init_detail`, `cg_end` starting the clock once), the score's `is_finish` and
  `timeout` flags and finish time, the info oneof, the stop when another player enters, and the
  settle's `SettleDetail::IrodoriMaster` (`MasterSettle`, `MasterSettleReason`).
- `src/gallery/kinds.rs`: `GalleryKind` (every 7.2 `GALLERY_TYPE_*`, `Unknown` past them),
  `GalleryKindDef` (hooks including `can_start` and `on_player_enter`), `GalleryKinds`,
  `register_gallery_kind` (052 registers the home kinds, the game seam the mist trial, fungus
  capture and effigy V2 kinds),
  `ScoreUpdate` (whole numbers, every number as a float, booleans, strings, whole-number lists,
  the caller's uid and source entity); a type with no
  module runs on the base and warns once.
- `src/gallery/luminance.rs`: Official `LuminanceStoneChallengeGallery`: `LuminanceStone` from the
  row's `param`, kill and mud scores through `update_player_score`, its info oneof, the stop when
  the team falls, the settle detail on a time up or client quit.
- `src/gallery/mod.rs`: Official `BaseGallery` and `SceneGalleryComp`: `Gallery`, `GalleryId`,
  `GalleryStage`, `StopReason`, `SettleDetail` and `PlayerScores` (the balloon and fall settles; the coin
  collect one is `CoinCollectResult`),
  `is_single`, `SceneGalleries` on the scene, `start` (every scene player, the
  scene owner's, official refusal order), `start_for` (a given uid set, or a prepared gallery), `prepare_for` (official `initGallery` alone), `start_home` (052's home galleries), `any_running`, `in_running_gallery`, `control_groups`
  (official `fillControlGroupSet`),
  the single prepare (the co-op prepare in co-op), the duration timer on the scene clock, `stop` (the caller's interrupt flag,
  group event, notify, `GallerySettled`), progress `init_progress`, `add_progress_score`,
  `set_progress_score`, `set_revive_point`, `update_player_score` (`scoring_player` for the
  kinds), `StartDetail` in the start notify, `scene_info`, the coalesced
  `SceneGalleryInfoNotify` (`mark_info`, `recipients` and `raise_on_control_group` open to the
  game seam), the
  leave-scene stop, `on_quit_mp_mode` (033's quit to single stops
  every gallery of the host's scene, interrupted, reason `None`), the kinds' avatar death and
  player enter calls and the despawning hook; the row's ability groups go on at the start,
  before the kind's `on_start`, and come off at the stop and on leaving; on a world scene the
  row's `groupId` list is registered as dynamic groups from the start until the gallery goes.
- `src/gallery/param.rs`: `row_param` (the gallery row's `param`) and `split_map` for its
  `"key:value"` lists.
- `src/gallery/progress.rs`: Official `GalleryProgress`: thresholds from 0, the stage rule, clamp
  to full, `NoDegrade`, `ScoreType`, `ProgressStep`.
- `src/gallery/revive.rs`: The scene's `AfterLastValid` `ReviveOverride` from the first running
  gallery (a prepare included) whose revive point is a `points` entry of its loaded group;
  `point` also finds hide and seek's born points.
- `src/gallery/vintage_hunting.rs`: Official `VintageHuntingGallery`: `VintageHunting` (the stage
  the row naming the gallery picks: boars scored by stage 1's `boarScoreList`, captures typed by
  the hunting monster table, boss weak times), the info oneof, `is_finish` and an avatar death
  stopping it, and the settle's `SettleDetail::VintageHunting` (`HuntingSettle`).
- `src/handlers.rs`: `InterruptGalleryReq` and `GetAllSceneGalleryInfoReq` (7.2 ids 29535, 346),
  and `BackRebornGalleryReq` (2858, a notify handler: its reply has no command) back to the
  running gallery's revive point with `GALLERY_BACK` and the control group's event.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-play`, after world-dungeon): the
  gallery kinds, the info notify react system, the subscribers, the despawning hooks, the
  seal's `leaving` hook and `any_running` as world-dungeon's candidate gallery check.
- `src/multistage/char_amusement.rs`: Official `CharAmusementMultistagePlay` and
  `CharAmusementDungeonContext`: `CharAmusementContext` on the dungeon scene (`insert_context`
  from `DungeonScene.team`, none when the first level lends nothing, `next_level`,
  `assign_trial_avatars`), `CharAmusementPlay` (levels,
  galleries, trial avatar ids, preview and gallery counts, cost times, score, the last gallery
  stop reason), the counted stages, the info oneof, `gallery_ids`, `add_score`, `switch_team`
  (official checks, then `CharAmusementTeamSwitch` for the play's team), the end's
  `CharAmusementEnded` per scene player (summed cost times on a success, 0 on a failure), the
  all-player-enter event on `TransferFinished` and the `LeftScene` drop.
- `src/multistage/chess.rs`: Official `ChessMultistagePlay` and its `TowerDefensePlay` points,
  no towers: `ChessReads` (the seam's team chess levels), `ChessPlay` from the dungeon's
  map row and the team's level rows (a play uid outside the team refused, the escape limit also
  into the group's variable), building
  points (out-of-scene no-op, 9254 for too few, the co-op factor from `CONST_VALUE_CHESS_PARAMS`),
  the six value setters, the mystery and round pools, kill stage seconds, `chess_info`, the play
  kept on its scene at the end, the dungeon settle's `MultistagePlaySettleNotify` and
  `ChessDungeonSettled` per play player with an opening chess, and `leaves_running_play` (a
  leave hook's check that the player leaves a running play before its dungeon settles); the
  card entry points (`pick_card`, `ChessPickCardReq`, `manual_refresh_cards`, kill points, a
  late player's offer, a leaver's offer returned), their notifies and
  `EVENT_MECHANICUS_PICKED_CARD`.
- `src/multistage/chess_card.rs`: Official `ChessMultistagePlay`'s card half: const 425's
  `CardConfig`, the pools less the banned tags, offers (teach offers first), picks with their
  curse, manual refreshes and the player info.
- `src/multistage/chess_effect.rs`: Official `TowerDefensePlay`'s picked cards and
  `tower_defense_effect.cpp`'s effects: rounds, starts and expiries, the stack server global
  values (gadget 0 for every tower), and the cost, offer, quality and kill point modifiers.
- `src/multistage/fleur_fair.rs`: Official `FleurFairMultistagePlay` with the activity's
  `initDungeonParam`: `FleurFairReads` (the seam's opening fleur fair section), `FleurFairPlay`
  (a gallery per room and an ability group per grade drawn from the section row, energy per uid
  from its initial value), the preview, gallery and boss stages (params, cost seconds, a boss
  timeout failing), the boss stage's grade ability groups on every avatar until the end or a
  leave (the `player_leaving` hook), energy add, set and read with `FleurFairBuffEnergyNotify`,
  the gallery stage finish, the temp values, `fleur_fair_info`, the co-op preview's all-enter
  event, `FleurFairDungeonFinished` per scene player at the end (costs, least energy, galleries,
  uid values, buff count), and on a won dungeon settle `FleurFairDungeonWon` per settled player
  with the section's success reward (the play kept on its scene at the end).
- `src/multistage/foundation.rs`: Official `FoundationComp` and the chess and Irodori chess tower
  hooks: `Foundation` (point, play, status, locker, builder, tower, gear) by `attach`,
  `FoundationReq` (lock, unlock, build, demolish, rebuild, rotate) with official's codes, the
  gear spawned on the point with the play's tower values (a rotating one as a point array
  platform, turned by the mechanicus rotation constants one turn at a time), a gear dying
  another way freeing its foundation, `kill_random_gears` for the chess `KILL_GEARS` card,
  Irodori's entry cards on the gear limits and refund, `FoundationNotify` and the
  `foundation_info` entity hook.
- `src/multistage/hide_and_seek.rs`: Official `HideAndSeekMultistagePlay`, reduced: `start` (the
  map row, 2 to 4 players, the group registered for the owner and unregistered on a refusal),
  `HideAndSeekPlay` (hunter, born order, entered players, own stage, match id), `prey_uids`, `camp`,
  `find`, `of_gallery`, the stage chain prepare, pick, hide, seek, settle on the map's durations, the born
  point transfers at prepare, the gallery from hide to seek's end, the end when too few entered,
  the info per client (`InfoShape`: the 7.2 `hide_and_seek_v4_info` under play type 16 with v4
  stage types 36 to 39, or the 3.4 `hide_and_seek_info` for another named version) with official
  `fillInBattleInfo`'s map (each player's current avatar, costume, skills and ready flag, empty
  off the scene), the pick page's `picking`, `set_avatar`, `set_ready` (the ready notify, the
  last ready cutting the stage to 5 s) and `select_skills` (v4 ids held in the play as
  `PickedSkills`, answered held or default), `entered` from `TransferFinished`
  before hide with `HideAndSeekEntered`, world-scene's `SingleAvatarMode` from the start to the
  end or drop (fields grow back), `HideAndSeekEnded` (also when its group's removal drops it,
  which leaves the group registered), and official `doPlayerDisappearPunish`'s pick
  (`on_disconnect`, the missed seek time counted at re-entry, `HideAndSeekDisappeared` at a
  matched seek's end).
- `src/multistage/irodori_chess.rs`: Official `IrodoriChessMultistagePlay` and its
  `IrodoriTowerDefensePlay`, no cards or towers' foundation part: `IrodoriChessContext` (the
  entry's cards and level on the dungeon scene), `IrodoriChessPlay` from the dungeon's map row
  (a one-player team and the context required), the build and kill stages only, `left_monsters`
  keeping the most held, building points (out-of-scene no-op, 9254 for too few, -1 past the
  maximum), the selected cards, `destroy_tower` (a gear gadget only), tower values kept per
  gadget id (0 for every gear's gadget), `irodori_chess_info`, every scene kill counted with its
  `kill_score`, the play kept on its scene at the end, and the dungeon settle's
  `MultistagePlaySettleNotify` (`irodori_chess_settle_info`) to each settled player with the
  seam's `IrodoriChessRecord` level record.
- `src/multistage/mechanicus.rs`: Official `MechanicusMultistagePlay`'s init, points and end:
  `MechanicusPlay` (`rounds`, `init_building_points`, points by uid, the monster pool), its init
  (a dungeon scene, both params, every uid in the scene), `add_building_points` (official's
  not-in-battle, overflow and too-few refusals), the pool, and `on_end` feeding world-dungeon's
  `MultistageEnded` to the scene's dungeon; the build and kill stages (the kill stage bonus),
  the card stage with no cards, ended by its timer, the twelve value setters
  (`CanUseSkillNotify`), `mechanicus_info`, every scene kill counted with its `kill_score` to
  every play player, a late entrant joining at the initial points, the play kept on its scene at
  the end, and the dungeon settle's `MechanicusDungeonSettled` per settled play player.
- `src/multistage/mod.rs`: Official `SceneMultistagePlay` and `SceneMultistagePlayComp`:
  `MultistageKind` (Lua builds types 1, 2, 5, 6 and 7, type 3 is `hide_and_seek::start`'s),
  `MultistagePlay`, `SceneMultistagePlays` on the scene, `init`
  (official refusals), `find`, `start_stage` (the kind's init first, the stage timer on the
  scene clock, `rewrite_stage_time`), `end_stage`, `end`, the play and uid values, `MultistagePlayInfoNotify`, the
  stage end and end notifies, the stage start and end group events (a kind's own stage as
  `param2`, the end's raised after the kind moved on) and the despawning hook; official
  `onGroupRemove` (`PlayGroup` on the group entity: its despawn drops the group's plays at once,
  raising and sending nothing), `take_ended` (the dungeon settle takes the play a kind kept on
  its scene at its end), `MultistagePlayFinishStageReq` (the group's end stage request event,
  9501 and 9502 refusals); custom: a dropped hide and seek one sends `HideAndSeekEnded`, where
  official only clears it. `holds_group`, the unload pass hook keeping a live play's group
  loaded unless its type's row lets the main group unload (official `isCanUnloadByMultistage`).
- `src/scene_play.rs`: Official `BaseScenePlayBattle`, reduced: `ScenePlayBattles` on the owner's
  main world scene by play id (a cleared battle stays at `None`), `BattleKind`, `BattleState`,
  `BattleEnd`, `BattleParam` (stages and their begins), `enable` (the 5 s player count: a direct
  battle interrupted by a second world player, an init one prepared once enough stand in the
  entry's area), the prepare (single prepare for a direct battle), ready, `prestart`, start and
  time-up timers on the wall clock, `add_progress`, `sub_progress`, `fail`, uid values,
  `set_team_entity_gadget`, `uid_op`, `interrupt`, `stop` (the score, `ScenePlayBattleSettled`,
  the result event and notify, then the clear, `ClearQueued` behind the settle),
  `ScenePlayBattleToggled` on each enable and clear, the state, stage, result and interrupt
  events to the entry's notify groups (found or loaded, run at once outside Lua; under a Lua call
  they queue and the clear queues behind them), `ScenePlayBattleInfoNotify` to the scene and
  `direct_battle_running` (co-op listing 1227), `server_lua_call_groups` (the entry rows'
  `CurScenePlay` groups of battles not cleared), joins (`joined`: the world's players at the
  prepare, a player entering after it on `PlayerPhase::Spawned`, a direct battle interrupted
  instead; the play's ability group rows on their avatar or all, and `BattleWatchers`, the game's
  mp play watcher hooks) and exits (on `PlayerPhase::Leaving` until the clear runs, a direct
  battle interrupted first while two players stay, and at the clear: the uid values, the
  watchers and the groups); the play team entities (one per scene player from the prestart, a
  late entrant's own, `SyncScenePlayTeamEntityNotify` to the scene, kept through scene changes,
  deleted on a world leave and at the clear), the init's co-op switch and born transfer, the
  count's and `force_back_to_born`'s pull back, the interrupt's safe point (saved as the return
  point and previous scene spot of an owner elsewhere) and `direct_rewards` granted through the game's
  `BattleRewards` hook into the result, the reborn point of each battle from the prepare to
  the start in the scene's `NearestReborn`, and `on_avatar_died`'s all-avatar-die event, with the
  dead player's uid, to each battle from the init to the start.
- `src/seal.rs`: Official `GadgetSealComp`: `SealBattles` by seal gadget, `start` with
  `SealParams` (keep alive, kill monster, energy charge with its kill charges and 50 m reach),
  the one second tick, `SealBattleBeginNotify`, `SealBattleProgressNotify`, `SealBattleEndNotify`,
  `EVENT_SEAL_BATTLE_END`, `EVENT_SEAL_BATTLE_PROGRESS_DECREASE`, and the losses on leaving, a lone team's death, a missing avatar on
  the scene-owned tick, or the gadget leaving the scene (`on_leaving` on world-scene's `leaving`
  hook, so the end notify reaches its viewers before the disappear; a despawn past
  `despawn_entities` still loses at once, `SealWatch`), and `on_clock_rewound` (a live rewind
  moves every battle's stamps back).
- `src/testing.rs`: The test world: scene 3 with control group 9 (gallery, seal, multistage,
  back to revive point, scene play battle, will unload and end stage request event probes, a
  seal gadget, three foundation gadgets outside its suite, revive point 901), a second world scene, fourteen gallery rows (a
  home one, a prepared luminance one, a handball one, a char amusement football one and the five
  Stage A kinds on 7.2's params among them; `TIMED` with all four ability group lists), scene
  play 2's entry on group 9 around the born point with its match and dragon spine score rows,
  five test ability groups, char amusement
  stages 1, 3 and 5 with three trial avatars, char amusement dungeon 5311 on scene 3 (also chess
  map 9999, levels 1 and 2, the chess co-op const and group 9's escape variable, three chess
  cards and the card const, three chess gears, Irodori gear costs and limits), hide and
  seek map 1001039 on group 9 with born points 902 to 905 and gallery 7055, activity 5111's
  default skills, Irodori chess map 1 on dungeon 5311 with two tower gears, fleur fair activity
  2003's section 1 (section 2 with a weightless room) and two of its named ability groups,
  variants with
  group 9 `dynamic_load`, at the born point or out of its load range, players entering through
  the handshake, `wipe_team`.
- `tests/pack.rs`: Every gallery type of the pack named by `OPEN_SHEN_TEST_PACK` maps to a kind;
  row 19001's luminance stone params parse.
