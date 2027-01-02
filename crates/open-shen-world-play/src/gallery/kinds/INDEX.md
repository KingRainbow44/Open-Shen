# Index of `kinds/`

The gallery kinds: one module per official gallery type, each with its state, score notifies and
settle detail.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `balloon.rs`: Official `BalloonGallery`: `BalloonParam` (balloon scores, combo
  window, combo ratios), `Balloon` and `BalloonPlayer` (score, combo, max combo, shots, window
  end), `trigger_gadget_id` shots, `GalleryBalloonShootNotify` to the shooter,
  `GalleryBalloonScoreNotify` to the players, `balloon_info`, and the settle's
  `SettleDetail::Balloon` (every player's score, the owner, single player at the launch).
- `bounce_conjuring.rs`: Official `BounceConjuringGallery`: `BounceConjuring` and
  `BounceConjuringPlayer` (score, machines, damage, hits, fevers, caught gadgets), the score keys,
  `GalleryBounceConjuringHitNotify` to the scorer, `bounce_conjuring_info` totals and the
  settle's `SettleDetail::BounceConjuring` (`BounceConjuringSettle`).
- `buoyant_combat.rs`: Official `BuoyantCombatGallery`: `BuoyantCombat` (the row's
  revise levels and score multiples, the level the start set, kills and score), `set_level`, the
  start setting the control group's revise level to the level's (official `setReviseLevel`), the
  kill score keys, `buoyant_combat_info`, the stop on an avatar death and the settle's
  `SettleDetail::BuoyantCombat` on any stop.
- `char_amusement.rs`: Official `CharAmusementCommonGallery` on every 7.2
  `GALLERY_TYPE_CHAR_AMUSE_*` type: `CharAmusementScore` (zeroed at the start),
  `UpdatePlayerGalleryScore`'s `add_score`, `max_score` and three flags into
  `char_amusement_info`, the stop reason handed to the scene's char amusement play.
- `coin_collect.rs`: Official `CoinCollectGallery`: `CoinCollectSkills` by uid,
  each player's choice through the game's `CoinCollectChoice` at the start and on a return, the
  skill row's `abilityName` groups on its avatars until it leaves or the gallery stops;
  `CoinCollect` (the level naming the gallery and its coin total at start, the script's coin
  count and last coin time, both or neither, with an info notify either way),
  `coin_collect_info`, and the settle's
  `CoinCollectResult` (the row's duration, or the last coin's time on a Lua success; none for a
  gallery no level names).
- `counts.rs`: Official `BulletGallery` and `BrokenFloorGallery`: `PlayerCounts` by
  uid, `add_hit_count` and `add_fall_count`, `GalleryBulletHitNotify` and
  `GalleryBrokenFloorFallNotify` to the scorer, `bullet_info` and `broken_floor_info`.
- `electrohercules.rs`: Official `ElectroherculesBattleGallery`:
  `ElectroherculesBattle` (stage, level and difficulty from `init_detail`, the start's scene
  time) and the settle's `SettleDetail::Electrohercules` (`ElectroherculesSettle`, the finish
  time rounded up) on a Lua success only.
- `fall.rs`: Official `FallGallery`: `FallParam` (ball scores, score per second
  left), `Fall` and `FallPlayer` (score, catches by ball, landed, time cost), catches and the
  landing, `GalleryFallCatchNotify` to the player, `GalleryFallScoreNotify` to the players, the
  stop once everyone in the scene landed, `fall_info`, and the settle's `SettleDetail::Fall`
  (every player's score, the owner, single player at the launch).
- `flower.rs`: Official `FlowerGallery`: `Flower` (target scaled by the scene's player
  count at the start, shared score), the target in `GalleryStartNotify` through `StartDetail`,
  `catch_flower_score`, `GalleryFlowerCatchNotify` to the players, the stop at the target,
  `flower_info`.
- `handball.rs`: Official `HandballGallery`: `HandballBall` and `BallPlace`,
  `set_ball` on a running handball gallery, its `handball_info` once a ball is set.
- `hide_and_seek.rs`: Official `HideAndSeekGallery`: `HideAndSeekRound` (visible,
  caught and ghost uids, the result), the group's four `update_type` updates (the result ends the
  gallery's play's stage), `hide_and_seek_info`.
- `instable_spray.rs`: Official `InstableSprayGallery::doBuffGacha`:
  `InstableSprayBuffs` (the last roll), `do_buff_gacha` over the level row naming the gallery and
  the gacha stage by the gallery's time.
- `irodori_master.rs`: Official `IrodoriMasterGallery` (`GALLERY_TYPE_SWORD_WAY`):
  `IrodoriMaster` (`init_detail`, `cg_end` starting the clock once), the score's `is_finish` and
  `timeout` flags and finish time, the info oneof, the stop when another player enters, and the
  settle's `SettleDetail::IrodoriMaster` (`MasterSettle`, `MasterSettleReason`).
- `luminance.rs`: Official `LuminanceStoneChallengeGallery`: `LuminanceStone` from the
  row's `param`, kill and mud scores through `update_player_score`, its info oneof, the stop when
  the team falls, the settle detail on a time up or client quit.
- `musket.rs`: The musket's shooting galleries: the `ClosePage` context
  (`GalleryContextNotify`) before any stop, which by itself closes one page however many starts
  opened one.
- `mod.rs`: `GalleryKind` (every 7.2 and 7.3 `GALLERY_TYPE_*`, `Unknown` past them),
  `GalleryKindDef` (hooks including `can_start` and `on_player_enter`), `GalleryKinds`,
  `register_gallery_kind` (052 registers the home kinds, the game seam the mist trial, fungus
  capture and effigy V2 kinds),
  `ScoreUpdate` (whole numbers, every number as a float, booleans, strings, whole-number lists,
  the caller's uid and source entity); a type with no
  module runs on the base and warns once.
- `robot_sniper.rs`: The gun fight at the robots: its page's health, injury and switches, kept and sent
  whole (`GalleryContextNotify`) on each score update and in the gallery's info, and the end of an act.
- `vintage_hunting.rs`: Official `VintageHuntingGallery`: `VintageHunting` (the stage
  the row naming the gallery picks: boars scored by stage 1's `boarScoreList`, captures typed by
  the hunting monster table, boss weak times), the info oneof, `is_finish` and an avatar death
  stopping it, and the settle's `SettleDetail::VintageHunting` (`HuntingSettle`).
