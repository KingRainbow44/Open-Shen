# Index of `open-shen-world-home/`

The home world (plan 052): the owner's realm layouts, their validation and comfort, edit mode,
visitors, the trust rank, plant fields, picture frames, custom furniture and the weekend merchant.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `proto/save.proto`: The `world-home/*` save messages (`HomeBasicCompBin`, `HomeSceneCompBin`,
  `HomePlantCompBin`, `HomeFishCompBin`, `HomeLimitedShopCompBin`, `HomePictureFrameCompBin`,
  `HomeCustomFurnitureCompBin`, `HomeGroupRecordCompBin`) and `schema.lock`.
- `src/arrangement/comfort.rs`: `block_comfort`, `scene_comfort`, `module_comfort` (area max, doors
  and stairs once, the level's comfort limit), `info_notify` (`HomeComfortInfoNotify`).
- `src/arrangement/defaults.rs`: `default_grant` (official `addHomeBlockDefaultFurniture`): one
  furniture item per piece of each unlocked block of a scene not yet granted to its owner, and per
  door and stair on the scene's first entry.
- `src/arrangement/edit.rs`: `EditState` (with the edit scene), `change_edit_mode` (the pre-change
  notify to every player in the home, the basic and comfort notifies to the owner), `enter_finish`,
  `check_update` (cooldowns from `CONST_VALUE_HOME_CD_LIMIT`, then `validate`), `save_no_change`
  (official `onHomeSaveArrangementNoChangeReq`: edit mode, cooldown, edit scene, then the cooldown
  restarts).
- `src/arrangement/frames.rs`: `HomePictureFrames`, `sync_frames` (deployed `CoopPictureFrame`
  pieces), `update_frame` (the seam's picture check run before the set), `frame_list`;
  `HomeCustomFurniture`, `sync_custom` (deployed
  `CustomBaseFurnitrue` pieces), `init_custom`, `check_custom_edit`, `custom_edit_items`,
  `apply_custom_edit` (the repair against owned parts), `custom_info`
  (`HomeCustomFurnitureInfoNotify`).
- `src/arrangement/mod.rs`: `SceneArrangement`, `BlockArrangement`, `Furniture` and the placed npc,
  animal, field, suite and group shapes; client and default-save conversions (weekend djinn spots stay server side), `arrange_counts`,
  `keep_unsent_blocks` (a 7.2 save lists only its edited blocks), `drop_unmatched_groups` and
  `remove_deployed` (a group short of its config's units goes with its piece), and `apply` (store, room change on a new main house, the records of moved groups dropped, plant, frame and custom furniture sync, the plant notify,
  shop refresh, respawn, `HomeArrangementChanged` for the scene, and on a new house the old and
  new room).
- `src/arrangement/validate.rs`: `ArrangementFacts`, `validate` in official order (with the scene
  table for the main house's room), `furniture_needed`, `block_load_cost`; block by block as
  official `checkArrangementData` after the persistent check against the default save's blocks
  (official `ConfigHomeBlock`): each persistent then deployed piece's pose (`POS_ROT_INVALID`) and
  scene-wide guid, the load, animals and companions, suite indexes, fields, groups, custom suite
  indexes; then ids, counts (only the blocks `entered_scenes` says the owner was granted, the
  other live scene only once entered), companions, unlocked suites and the saved bgm
  (`bgm::check_bgm`). A group's root index in
  range, its piece not a second root of the block and of type `GroupFurnitrue`, then checked
  against its `HomeGroupConfig` (the scene's group, its exact units, each unit inside the config's
  cylinder unless `radius` or `height` is absent); a piece without a config has only its unit
  poses checked.
- `src/bgm.rs`: The realm music: `check_bgm` (official `checkHomeBgmUsable`: a music box piece in
  the scene, the bgm row, default or unlocked, usable in the exterior or the room) and
  `change_bgm` (`HomeChangeBgmReq`, the owner's scene keeps the bgm, `HomeChangeBgmNotify` to that
  scene's players).
- `src/error.rs`: `HomeError` and `ArrangementError` with their retcodes.
- `src/events.rs`: `HomeArrangementChanged` (with the module's room and comfort parts),
  `HomeComfortChanged`, `HomeLevelChanged`, `HomeShopRefreshed`, `HomeOwnerLeft`,
  `HomePlantGathered` and the visitor events.
- `src/fish.rs`: `HomeFish` (ponds and scene point fish per module), `Pond`, `sync_ponds`
  (deployed pieces of a raise fish pond type, fish kept while a guid keeps its furniture),
  `check_update` (official order up to the owner's item counts, which the seam checks; a tank's
  capacity from 017's `fishtanks`, every other pond's from `fishponds`),
  `apply_update`, `info_notify` (`HomeFishFarmingInfoNotify`) and `on_arranged` (from
  `arrangement::apply`); the scene point side `check_point_update`, `apply_point_update` and
  `point_info_notify` (`HomeScenePointFishFarmingInfoNotify`); the fish monsters (`FishPond`,
  `pick_born`, `place_fish`, `spawn_scene_fish` from `scenes::spawn::respawn`, one pond's refresh
  after an update); the tank fish (`TankFish`, `pick_tank_born`, `tank_fish`, and `tank_fish_info`,
  the entity info hook sending their pose and `FishtankFishInfo`).
- `src/galleries.rs`: The home gallery kinds on world-play's engine, registered in a home world
  (official `HomeRacingGallery`, `HomeBalloonGallery`, `HomeSeekFurnitureGallery`): the control
  group from the row's `groupFurnitureId` config, `HomeGalleryInPlayingNotify` to a player entering
  who is not in it, `on_left_scene` (a leaving guest drops out and gets `GalleryStopNotify`), the
  scores, the settle notifies and the runs added to the group's record.
- `src/groups/mod.rs`: `home_groups` (official `updateSceneGroups` and `updateHomeGroupData`: each
  group piece's scene group from 017's `furniture_groups`, centred on the root, its virtual pieces
  posing their member config ids, poses moved by the block's `block_centers`), `reload` (046's
  `reload_home_groups` for a live scene, from `scenes::spawn::respawn`), `GroupRecordType` and
  `record_type` (official `getRecordTypeByGroupId`), `moved_groups` (the groups whose root piece
  left or changed guid in a save).
- `src/groups/records.rs`: `HomeGroupRecords` (official `HomeGroupRecordComp`: one record per home
  group, made from its piece's record type and kept when an add fails), `group_player` (official
  `fromPlayer`, from the player's card), `add_stake_play` (Lua `UpdateStakeHomePlayRecord`: the
  listed players standing in a home scene, 1 to 4, newest first, trimmed to
  `CONST_VALUE_HOME_FURNITURE_GROUP_RECORD_NUM_LIMIT`), `add_run` (racing and balloon runs placed
  by time or score, with their rank) and `add_seek_round`, `to_client` and `seek_to_client`.
- `src/handlers.rs`: The music change, edit mode, arrangement, no change save, scene jump,
  transfer, kick, weed and companion summon requests, the group record get (the group's record
  and record type) and
  clear (the owner's only), the basic info get (`HomeBasicInfoNotify` to the asker, none
  outside a home), the online status (the map's guest list: the visitors' cards to the owner, empty
  to anyone else),
  `notify_after_init` (running summon events, plant, pond fish, scene point fish, mark point, custom furniture, then
  picture frame notify) and
  `notify_field`.
- `src/lib.rs`: `PLUGIN` (on world-play), the home world's `init_world`, the save entries.
- `src/module.rs`: `HomeModules`, `ModuleState` (exterior, chosen room, every scene used, guids
  numbered module wide, `change_room`, the room the main house opens on creation and
  `follow_house` for a realm stored with another), `choose_first_module`, `change_module` (old
  scenes despawned once empty), both announcing the live scenes' arrangement and the module
  comfort; `change_companion_costume` (official `notifyHomeAvatarCostumeChange` in the owner's
  home: the module's companions dressed, `HomeAvatarCostumeChangeNotify` and the mark points to
  everyone); `dress_companions` (official `modifyHomeAvatarCostume` over a map, nothing sent).
- `src/persist.rs`: The eight `world-home/*` save entries and their bin conversions; a sown sub
  field saved without `gathers_left` loads with its crop's fresh set, and a stored group without
  its config's units loads without it and its piece.
- `src/plant/crops.rs`: `HomeCrops`, `SubKey`, `refresh_crops` (`All` from `scenes::spawn::respawn`,
  `Changed` from the growth timer, which then sends `HomePlantFieldNotify`), `reschedule` (one wall
  timer at the live scenes' earliest status change), `clear_sub` and `on_gathered` (a harvested
  point leaves `gathers_left`, the last one clears the sub field and its gadgets with `VISION_DIE`,
  then the field notify and `HomePlantGathered`): official `SceneHomeComp::refreshHomePlant`,
  `createHomePlantGadget` (sprout gadget, the crop's gather gadget, or a tree's base gadget and a
  gather gadget per point left at its `child_pose`) and `HomePlantComp::gather`;
  `on_clock_rewound` moves every sown sub field back by a live rewind and notifies its field.
- `src/plant/mod.rs`: `HomeFields`, `SubFieldStatus` by wall time, `next_change`, `fresh_gathers`
  (a tree's typed bundle points, else point 0), `sown_gathers`, `check_sow`, `apply_sow` (then
  the crops and the timer), `weed` (and its crop), `sync_fields`, `field_list`, `on_arranged`
  (`HomePlantInfoNotify` to the owner after a save).
- `src/root.rs`: The home root (`HomeLevel`, `HomeOwnerCard`, `HomeUnlocks`, `HomeClock`),
  `spawn_root`, `level_up`, `add_home_exp` (`HomeBasicInfoNotify` to the home on a change),
  `set_level_by_gm` (official `setLevelByGm`, the exp kept),
  `basic_info` and `notify_basic_info`, `restore_home` (each realm's room follows its main house).
- `src/scenes/marks.rs`: `mark_points` (official `fillHomeMarkPointNotify`: per scene of the module
  its companions, fields and suites, the open blocks' teleport points by guid at their transfer
  point, the main house, the Paimon pieces, deployed pieces moved by the block centre; the
  teapot spirit, and the safe point on the exterior), `current_mark_points` and
  `send_mark_points` (`HomeMarkPointNotify`).
- `src/scenes/mod.rs`: `HomeSceneConfig`, `LiveScenes`, `spawn_live` (the shop's merchant check
  first), `jump` (out of the room to the main house by default, else the exterior's born point),
  `transfer` (to a teleport point's transfer point or the main house), `transfer_points`
  (official `fillTransferPoint`: block centre, offset and yaw), `transfer_to_safe_point` (the
  exterior's scene script born pose), `born_point` (the exterior's arrangement born pose, a
  room's scene script born pose); all three enter with
  `TransferReason::HomeSceneJump`, as official.
- `src/scenes/spawn.rs`: `HomeSpawned`, `respawn` (the scene's home groups, companions, animals,
  pond and scene point fish, teapot spirit, then the scene's crops and server gadget pieces'
  gadgets; no merchant, the client builds it).
- `src/shop.rs`: `HomeLimitedShop`, `HomeWeekClock`, `HomeShopPools`, `shop_time`,
  `check_refresh` (goods roll and merchant spot), the open and close timer, `check_open`,
  `check_buy`, `apply_buy` (goods notify to the other players), `shop_info` and `goods_infos`
  for the seam's notifies and answers, `owner_shop_info` for a player outside the home (the
  copied spot's default save pose; a spot missing, or dropped as a newer week opened, rolled by
  `roll_outside_spot` among the realm's unlocked blocks and handed back as `OwnerSpotRoll`); both
  rolls seeded by `spot_seed` (owner, realm, week), so they agree.
- `src/summon.rs`: `HomeSummons`, `SummonEvent`, `summon_row` (official `isEventCanSummon`),
  `summon` and `finish` (`HomeAvatarSummonEventReq`, `HomeAvatarSummonFinishReq`, the running
  list to everyone in the home), `clear_all` (after a save or realm change), `notify_after_init`.
- `src/testing.rs`: Home tables (the four record-keeping group pieces among them),
  arrangements, a bare home world, and a live one (`live_world_with`, or `live_world_from` a
  changed `live_pack`) with `crop_gadgets` for the crop tests.
- `src/visitors.rs`: `HomeRole`, `HomeAction`, `require`, `admission`, `kick`, `on_owner_leave`
  (edit mode off, the card, `HomeOwnerLeft`), the visitor enter and leave announcements.
- `tests/pack.rs`: The 7.2 home tables and every default arrangement against `validate`.
