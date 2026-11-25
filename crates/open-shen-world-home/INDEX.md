# Index of `open-shen-world-home/`

The home world (plan 052): the owner's realm layouts, their validation and comfort, edit mode,
visitors, the trust rank, plant fields, picture frames, custom furniture and the weekend merchant.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `proto/save.proto`: The `world-home/*` save messages (`HomeBasicCompBin`, `HomeSceneCompBin`,
  `HomePlantCompBin`, `HomeFishCompBin`, `HomeLimitedShopCompBin`, `HomePictureFrameCompBin`,
  `HomeCustomFurnitureCompBin`) and `schema.lock`.
- `src/arrangement.rs`: `SceneArrangement`, `BlockArrangement`, `Furniture` and the placed npc,
  animal, field, suite and group shapes; client and default-save conversions (weekend djinn spots stay server side), `arrange_counts`,
  `keep_unsent_blocks` (a 7.2 save lists only its edited blocks), `drop_unmatched_groups` and
  `remove_deployed` (a group short of its config's units goes with its piece), and `apply` (store, room change on a new main house, plant, frame and custom furniture sync, the plant notify,
  shop refresh, respawn, `HomeArrangementChanged` for the scene, and on a new house the old and
  new room).
  - [ ] **In-game:** swap the main house for another house piece and save; walking through its
    door loads the new house's interior with its default furniture.
  - [ ] **In-game:** in a realm whose exterior has more than one block, place a furnishing in
    edit mode and save; the save is accepted (no 9733), the furnishing stays after leaving edit
    mode and a relog, and the other blocks' furnishings are unchanged.
  - [x] **In-game:** in your own realm on a weekday, only one Tubby stands at the djinn spot;
    `HomeGetArrangementInfoRsp` carries no `weekend_djinn_info_list`.
  - [ ] **In-game:** place the 'On the Pulse' gallery piece, save, reopen edit mode; the piece is
    drawn and selectable, and after leaving edit mode its board stands at the piece.
- `src/comfort.rs`: `block_comfort`, `scene_comfort`, `module_comfort` (area max, doors and stairs
  once, the level's comfort limit), `info_notify` (`HomeComfortInfoNotify`).
  - [x] **In-game:** place several copies of one piece and some doors in a realm; the adeptal
    energy the client shows equals the server's module comfort.
- `src/crops.rs`: `HomeCrops`, `SubKey`, `refresh_crops` (`All` from `spawn::respawn`, `Changed`
  from the growth timer, which then sends `HomePlantFieldNotify`), `reschedule` (one wall timer
  at the live scenes' earliest status change), `clear_sub` and `on_gathered` (a harvested point
  leaves `gathers_left`, the last one clears the sub field and its gadgets with `VISION_DIE`,
  then the field notify and `HomePlantGathered`): official `SceneHomeComp::refreshHomePlant`,
  `createHomePlantGadget` (sprout gadget, the crop's gather gadget, or a tree's base gadget and a
  gather gadget per point left at its `child_pose`) and `HomePlantComp::gather`.
  - [ ] **In-game:** sow a field in the realm and stay there past the seed's sprout time; the
    sprout appears without leaving the realm, and after the full time it turns into the crop.
  - [ ] **In-game:** harvest a ripe crop as the owner; the item reaches the bag, the crop goes
    and the field slot shows empty and can be sown again.
  - [ ] **In-game:** sow seed 130001 (a tree crop, bundle 150001) and wait until it is ripe;
    the tree stands with its fruit, each fruit is picked on its own, and the tree goes with the
    last.
  - [ ] **In-game:** with a ripe crop, leave the realm and come back; the crop stands where it
    was and can still be harvested.
- `src/custom_tree.rs`: `check_tree`, `TreeNode`, `TreeParts`: a custom gadget's part tree against
  its gadget slots, `CusmtomGadgetSlotExcelConfigData` and the parts limit (official
  `convertCustomTreeInfo`, `checkCustomTreeInfo`).
- `src/defaults.rs`: `default_grant` (official `addHomeBlockDefaultFurniture`): one furniture
  item per piece of each unlocked block of a scene not yet granted to its owner, and per door and
  stair on the scene's first entry.
  - [ ] **In-game:** on a fresh realm, enter it, open edit mode and place one owned courtyard
    wall (371201), save; the save is accepted (no 9721) and the furnishing inventory lists the
    main house piece as owned and placed.
- `src/edit.rs`: `EditState` (with the edit scene), `change_edit_mode` (the pre-change notify to
  every player in the home, the basic and comfort notifies to the owner), `enter_finish`,
  `check_update` (cooldowns from `CONST_VALUE_HOME_CD_LIMIT`, then `validate`), `save_no_change`
  (official `onHomeSaveArrangementNoChangeReq`: edit mode, cooldown, edit scene, then the cooldown
  restarts).
  - [x] **In-game:** enter edit mode, place a furniture piece from inventory, save and leave edit
    mode; the piece stays after leaving and re-entering the realm, and the trust rank screen
    shows the new adeptal energy.
  - [ ] **In-game:** with a friend visiting, try to enter edit mode; the client reports that a
    guest is present and edit mode does not start.
- `src/error.rs`: `HomeError` and `ArrangementError` with their retcodes.
- `src/events.rs`: `HomeArrangementChanged` (with the module's room and comfort parts),
  `HomeComfortChanged`, `HomeLevelChanged`, `HomeShopRefreshed`, `HomeOwnerLeft`,
  `HomePlantGathered` and the visitor events.
- `src/fish.rs`: `HomeFish` (ponds and scene point fish per module), `Pond`, `sync_ponds`
  (deployed pieces of a raise fish pond type, fish kept while a guid keeps its furniture),
  `check_update` (official order up to the owner's item counts, which the seam checks),
  `apply_update`, `info_notify` (`HomeFishFarmingInfoNotify`) and `on_arranged` (from
  `arrangement::apply`); the scene point side `check_point_update`, `apply_point_update` and
  `point_info_notify` (`HomeScenePointFishFarmingInfoNotify`); the fish monsters (`FishPond`,
  `pick_born`, `place_fish`, `spawn_scene_fish` from `spawn::respawn`, one pond's refresh after
  an update).
  - [x] **In-game:** put fish in a pond, then remove the pond in edit mode and save; placing the
    pond again shows it empty, and the fish can go into another pond.
  - [x] **In-game:** put three owned fish in a Fishpond (373601) in your realm; three fish swim in
    the pond right away, at different spots, and after leaving and re-entering the realm.
  - [x] **In-game:** take one fish out of that pond; it disappears without a reload and the others
    swim on.
  - [ ] **In-game:** in a realm whose exterior is scene 2005 or 2006, put owned fish in the scene's
    own fishpond; they swim in it, stay listed after a relog, and a visiting friend sees them too.
- `src/frames.rs`: `HomePictureFrames`, `sync_frames` (deployed `CoopPictureFrame` pieces),
  `update_frame`, `frame_list`; `HomeCustomFurniture`, `sync_custom` (deployed
  `CustomBaseFurnitrue` pieces), `init_custom`, `check_custom_edit`, `custom_edit_items`,
  `apply_custom_edit` (the repair against owned parts), `custom_info`
  (`HomeCustomFurnitureInfoNotify`).
  - [ ] **In-game:** place a coop picture frame, save, and choose a picture for it; the picture
    stays after leaving and re-entering the realm.
  - [ ] **In-game:** place a customisable flower pot or flower shelf, save, open its customise
    page and put flowers in its slots; the flowers show at once, stay after leaving and
    re-entering the realm, and the page's owned counts drop by the flowers used.
  - [ ] **In-game:** fill a pot's slots with flowers so that every owned copy of one flower is
    used, then try to put that flower in a second pot; the client or the server refuses it, and
    the first pot keeps its flowers.
- `src/groups.rs`: `home_groups` (official `updateSceneGroups` and `updateHomeGroupData`: each
  group piece's scene group from 017's `furniture_groups`, centred on the root, its virtual pieces
  posing their member config ids, poses moved by the block's `block_centers`), `reload` (046's
  `reload_home_groups` for a live scene, from `spawn::respawn`), `GroupRecordType` and
  `record_type` (official `getRecordTypeByGroupId`).
  - [ ] **In-game:** place the 'On the Pulse' gallery piece, save, leave edit mode; the piece
    stands in the realm and its record board opens.
  - [ ] **In-game:** with the 'On the Pulse' piece placed, enter edit mode, move it elsewhere and
    turn it, save and leave edit mode; the board and the balloon area stand at the new spot, and
    no gallery board stands at the realm's default gallery spot.
  - [x] **In-game:** enter a realm with no gallery piece placed; no gallery board or balloon
    area (gadgets 77307xxx) appears anywhere in the realm.
- `src/handlers.rs`: The edit mode, arrangement, no change save, scene jump, transfer, kick, weed
  and picture frame requests, the group record get and clear (no record kept yet; the get
  answers the group's record type),
  `notify_after_init` (plant, pond fish, scene point fish, mark point, custom furniture, then
  picture frame notify) and
  `notify_field`.
  - [x] **In-game:** in the realm, open the record board of a placed home gallery piece (the
    racing track or the balloon range); the board opens empty, with no error.
  - [x] **In-game:** in your realm, enter edit mode (7.2 `HomeEnterEditModeFinishReq`, 7167),
    move a furnishing and save; the save is accepted and the furnishing stays moved after a relog.
  - [ ] **In-game:** in your realm, enter edit mode and press Save with nothing changed; the
    editor leaves "Saving" at once, pieces stay selectable, and a change saved after the cooldown
    is accepted.
- `src/lib.rs`: `PLUGIN` (on world-play), the home world's `init_world`, the save entries.
- `src/marks.rs`: `mark_points` (official `fillHomeMarkPointNotify`: per scene of the module its
  companions, fields and suites, the open blocks' teleport points by guid with their transfer
  offset, the main house, the Paimon pieces, deployed pieces moved by the block centre; the
  teapot spirit, and the safe point on the exterior) and `send_mark_points`
  (`HomeMarkPointNotify`).
  - [ ] **In-game:** enter your realm and open the map; the teapot spirit, placed companions and
    the safe point show as marks, and the map's safe point teleport lands at the exterior's spawn.
  - [ ] **In-game:** in edit mode place a teleport waypoint furnishing (373501) and a Paimon piece
    (368134), save and leave edit mode; both show on the realm map at their spots, without
    leaving the realm.
- `src/module.rs`: `HomeModules`, `ModuleState` (exterior, chosen room, every scene used, guids
  numbered module wide, `change_room`, the room the main house opens on creation and
  `follow_house` for a realm stored with another), `choose_first_module`, `change_module` (old
  scenes despawned once empty), both announcing the live scenes' arrangement and the module
  comfort.
  - [x] **In-game:** open the Serenitea Pot for the first time and choose a realm layout; the
    realm loads with the default furniture and the teapot spirit stands at its spot.
  - [ ] **In-game:** in a Floating Abode realm (house 3750102), walk into the main house door;
    `HomeBasicInfoNotify` names room 2202, the client sends `HomeSceneJumpReq` and the house's
    interior (scene 2202) loads.
  - [x] **In-game:** change the realm layout and change back; the first layout's companions,
    animals and teapot spirit each appear once, nothing doubled.
- `src/persist.rs`: The seven `world-home/*` save entries and their bin conversions; a sown sub
  field saved without `gathers_left` loads with its crop's fresh set, and a stored group without
  its config's units loads without it and its piece.
  - [ ] **In-game:** on an account whose realm stored the 'On the Pulse' gallery piece without
    units (saved before its virtual pieces were mapped), enter the realm and edit mode; the piece
    is gone from the realm and a save of any change to its block is accepted (no 9781). After
    that save the piece can be placed again from the inventory, and saving it is accepted.
- `src/plant.rs`: `HomeFields`, `SubFieldStatus` by wall time, `next_change`, `fresh_gathers`
  (a tree's typed bundle points, else point 0), `sown_gathers`, `check_sow`, `apply_sow` (then
  the crops and the timer), `weed` (and its crop), `sync_fields`, `field_list`, `on_arranged`
  (`HomePlantInfoNotify` to the owner after a save).
  - [x] **In-game:** place a new field in edit mode, save and leave edit mode, then press F at it
    without leaving the realm; the plant screen shows its free slots (not 0/0) and a seed sows.
  - [ ] **In-game:** sow seeds in a field, log out for the sprout time, log back in and enter the
    realm; the field shows sprouts, and after the full time the crop can be harvested.
  - [ ] **In-game:** with a friend visiting, the friend tries to harvest a ripe crop; the client
    offers no gather, or the server refuses it, and the owner can still harvest it.
- `src/root.rs`: The home root (`HomeLevel`, `HomeOwnerCard`, `HomeUnlocks`, `HomeClock`),
  `spawn_root`, `level_up`, `add_home_exp` (`HomeBasicInfoNotify` to the home on a change),
  `basic_info` and `notify_basic_info`, `restore_home` (each realm's room follows its main house).
  - [x] **In-game:** place a furnishing never placed before and save; the trust rank exp on the
    realm screen does not change (the official server adds none for a placement).
- `src/scenes.rs`: `LiveScenes`, `spawn_live` (the shop's merchant check first), `jump`,
  `transfer`, `transfer_to_safe_point` (the exterior's scene script born pose), `born_point` (the
  exterior's arrangement born pose, a room's scene script born pose); all three enter with
  `TransferReason::HomeSceneJump`, as official.
  - [x] **In-game:** enter the realm room from the exterior and via the teapot jump; the player
    stands on the room floor facing the interior.
  - [ ] **In-game:** in the realm's room, use the map's teleport to the realm's safe point; the
    player lands at the exterior's spawn point.
  - [x] **In-game:** walk through the main house door; the interior loads, and walking out
    lands at the exterior's born point (the arrangement born pose).
  - [x] **In-game:** in a Floating Abode realm, walk into the main house door; the gate trace
    shows `PlayerEnterSceneNotify` for scene 2202 with `enter_reason` 68, and the room's walls
    and floor draw instead of the starfield.
- `src/shop.rs`: `HomeLimitedShop`, `HomeWeekClock`, `HomeShopPools`, `shop_time`,
  `check_refresh` (goods roll and merchant spot), the open and close timer, `check_open`,
  `check_buy`, `apply_buy` (goods notify to the other players), `shop_info` and `goods_infos`
  for the seam's notifies and answers, `owner_shop_info` for a player outside the home (the
  copied spot's default save pose; a spot missing, or dropped as a newer week opened, rolled by
  `roll_outside_spot` among the realm's unlocked blocks and handed back as `OwnerSpotRoll`); both
  rolls seeded by `spot_seed` (owner, realm, week), so they agree.
  - [ ] **In-game:** on an account that chose a realm but has not entered it since the last
    Friday 04:00, log in outside the home between Friday 04:00 and Monday 04:00; the Serenitea
    Pot menu shows the merchant's spot before visiting the home, and the same spot after a relog.
  - [ ] **In-game:** on such an account, note the merchant's spot in the Serenitea Pot menu, then
    enter the realm; the merchant stands at that same spot.
  - [ ] **In-game:** on a weekend, open the realm merchant's shop as the owner and as a visitor;
    the goods count matches the trust rank's shop slots, a buy lowers the remaining count for
    both, and a visitor cannot open it before Saturday 04:00.
  - [ ] **In-game:** stay in the realm across the shop's Friday 04:00 opening; the merchant
    appears without leaving the realm, and is gone after the Monday 04:00 close.
  - [ ] **In-game:** on a Saturday, enter the realm for the first time that week, then change
    the realm layout; the merchant stands in the realm both times.
- `src/spawn.rs`: `HomeSpawned`, `respawn` (the scene's home groups, companions, animals, pond
  and scene point fish, teapot spirit, merchant, then the scene's crops).
  - [ ] **In-game:** place a companion in the realm and an animal; both appear at their positions
    for the owner and for a visiting friend.
- `src/testing.rs`: Home tables, arrangements, a bare home world, and a live one
  (`live_world_with`) with `crop_gadgets` for the crop tests.
- `src/validate.rs`: `ArrangementFacts`, `validate` in official order (with the scene table for
  the main house's room), `furniture_needed`, `block_load_cost`; block by block as official
  `checkArrangementData` after the persistent check against the default save's blocks (official
  `ConfigHomeBlock`): each persistent then deployed piece's pose (`POS_ROT_INVALID`) and
  scene-wide guid, the load, animals and companions, suite indexes, fields, groups, custom suite
  indexes; then ids, counts (only the blocks `entered_scenes` says the owner was granted, the
  other live scene only once entered), companions and unlocked suites. A group's root index in
  range, its piece not a second root of the block and of type `GroupFurnitrue`, then checked
  against its `HomeGroupConfig` (the scene's group, its exact units, each unit inside the config's
  cylinder unless `radius` or `height` is absent); a piece without a config has only its unit
  poses checked.
  - [ ] **In-game:** on a pack carrying `Server/HomeworldGroup/HomeworldGroup_0001.json`, place
    furniture 376101 with its units in the realm and save; the save is accepted.
  - [ ] **In-game:** with the same pack, drag one of 376101's units far from the others and save;
    the server refuses the save with `HOME_INVALID_ARRANGE_GROUP_PARAM`.
  - [ ] **In-game:** on a pack without the group json, place furniture 376101 with its units and
    save; the save is accepted, and the realm reloads with the group where it was placed.
  - [ ] **In-game:** try to place more of one piece than owned; the client shows the shortage and
    the server refuses the save without changing the realm.
  - [ ] **In-game:** place a second copy of a furnishing limited to one per realm; the server
    refuses the save.
  - [x] **In-game:** in one realm block, place furnishings until the load shows yellow (above
    10000, below 16000) and save; the save is accepted (no 9779) and the pieces stay.
- `src/visitors.rs`: `HomeRole`, `HomeAction`, `require`, `admission`, `kick`, `on_owner_leave`
  (edit mode off, the card, `HomeOwnerLeft`), the visitor enter and leave announcements.
  - [ ] **In-game:** with a friend visiting, the owner logs out; the friend stays in the realm and
    can keep walking around it.
  - [ ] **In-game:** with the owner away, let three friends try to enter the realm in turn; the
    third is refused as full, and with the owner inside a third and fourth player can enter.
  - [ ] **In-game:** with the owner in the realm, a friend enters and later leaves; the owner's
    client shows the friend's arrival and departure.
- `tests/pack.rs`: The 7.2 home tables and every default arrangement against `validate`.
