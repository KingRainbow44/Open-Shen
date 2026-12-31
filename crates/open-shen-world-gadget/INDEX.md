# Index of `open-shen-world-gadget/`

Gadgets, monsters and NPCs for one world task (plans 048 and 049, M2): spawning from group
members, gadget states and interactability, the interact check and apply halves, chests, world
drops (trifles) and their pickup, gather points with respawn, worktops, the group save part,
monster weapons and the monster death pipeline.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_gadget` with `InternalBuild`.
- `examples/missing_chest_drops.rs`: Writes `docs/data/` from a pack: common
  chests with no drop (after the pack's `Server/ChestDropFix` rows), chests on an empty drop row,
  the empty drop rows by table, and the script gadgets with no level the server refuses. Prints and
  counts each script that fails to load; stops on a Lua memory failure.
- `proto/save.proto`: Save parts `GroupGadgetsCompBin` (with the fish pool's `FishPoolPartBin`,
  105, a custom gadget's `CustomTreePartBin`, 109, and an object's `PaintPartBin`, 110; field 2
  the group's `BossDeathPartBin`s), `GroupMonstersCompBin`, the world owner's
  `EnvAnimalZonesCompBin` and `OwnerVehiclesCompBin` and each player's `RefreshCyclesCompBin`;
  pinned by `proto/schema.lock`.
- `src/ability/elem_ball.rs`: The `GenerateElemBall` ability action registered in `lib.rs`, official
  `generateElemBallHandler`: `ceil(baseEnergy * ratio / per_ball)` balls of the material (a 7.x
  phlogiston or magnet ball's `per_ball` is its param 0, after Starlight (kitkat-multiverse) 7.0), more
  than 20 refused, `BigWorldOnly` skipped outside the big world, each scene player getting their
  own owner-only trifles at the payload's position and room, born `IN_AIR` under `ABILITY`. Its real-pack
  tests drive the logged 7.2 Anemo Traveler tap invoke to `AvatarSkillStarted` for skill 10067,
  and `DropBall_Base_1` applied to a monster to two Anemo particles.
- `src/ability/equip_parts.rs`: The monster equip part actions `TriggerDropEquipParts`,
  `TriggerThrowEquipPart` and `TriggerCreateGadgetToEquipPart` (official `Monster`'s weapon gadget
  map, here `Monster.weapons`): a part is a weapon's `EquipPart`, else its gadget config's
  `equipment.attachTo`; a dropped or thrown weapon leaves the monster's info but stays in the
  scene and turns `Viewer`, and a created one (hidden, with its props at full HP, held wherever
  the monster is, `AuthorityRule::Follow`) joins with `TriggerCreateGadgetToEquipPartNotify` to
  the viewers.
- `src/ability/kill_self.rs`: The `KillSelf` ability action (official `killSelfHandler`): at once or
  after its `duration` on a wall timer, a living creature dies through `change_hp(SubKillSelf)`
  with its `kill_self_type` and its drop bans, then the target leaves with `VISION_DIE` (a gadget
  without HP through `leave_dead`), a group member recorded through `record_left`, at once
  or, when it is dead, through `KillSelfLeave` queued behind the death pipeline, which leaves a
  `Dying` target to that pipeline's own leave so its `OnDie` hooks run first. A parked vehicle
  doesn't drown on the word of a client that let it fall (world-scene's `is_misplaced`).
- `src/ability/mod.rs`: The gadget ability executors registered in `lib.rs`, official 3.4
  `AbilityComp` handlers: `CreateGadget` (`byServer` only, at the payload's pose and in its room,
  owned by the source or target, `AbilityGadget` filling `SceneGadgetInfo.ability_gadget`),
  `CreateMovingPlatform` (an `Ability` platform at the source, with `AbilityGadget` too; both
  take the owner's group vision type, `owner_group_vision`),
  `KillServerGadget` (the target's `SubCreature` gadgets of one id) and
  `ServerCreateGadgetOnKillMixin`'s kill hook (in the killed creature's room). A created gadget
  with no props of its own takes its owner's (042's `init_gadget_props` creator). Every created
  gadget is `Viewer`; `CreateGadget`
  and `CreateMovingPlatform` ones are first held by their owner's authority peer
  (`force_authority`) and move on when that peer leaves. Its
  `on_creature_died`, subscribed before the death handlers, kills alive-by-owner sub creatures
  (`kill_companions`, which a death without HP to lose calls too) and
  runs world-ability's `owner_killed`; `leaving_with_owner`, 039's `InfoHooks::leaving_with`, takes
  the living alive-by-owner ones out in their owner's disappear. `spawn_at_avatar`
  (`ITEM_USE_MAKE_GADGET`, the game seam's item effect).
- `src/ability/reborn.rs`: The `GadgetReborn` ability action: a group's gadget is removed silently and
  spawned from its script entry again after the delay, a number or one of its server values.
- `src/ability/set_down.rs`: The `SpectacleBuildRecreateGadget` ability action: the gadget the player
  carries in a level bank spawns as its group's member again, where the client puts it.
- `src/ability/system_value.rs`: The `SetSystemValueToOverrideMap` and
  `SetCrystalShieldHpToOverrideMap` ability actions registered in `lib.rs`: a level's
  `ElementCoeffExcelConfigData` value into the running ability's server override map. The level is
  7.2's configured one (none while its key is unset), the dungeon revise level, the area level as
  the 7.2 client's getter gives it (the held `AreaLevelOverrideMixin` level, else the level layout's
  area at the sending player's avatar, adjusted by the held world level, else the owner's), or, in a
  pack without layouts, an
  open-world monster's own level (other open-world targets get none). `SetOvergrowDamgeToGlobalValue`
  writes a Bloom family core's reaction damage into its server dynamic values.
- `src/arc_light.rs`: `OpenArcLights`, on a scene: the lights of `SceneTables::arc_lights` its players
  were told are open. `open` adds one as its gadget spawns, `shut_gone` (every tick) takes out those
  whose gadget is gone (`ArcLightStateChangeNotify`; not while the group is only out of range, for
  whoever still flies), `on_scene_enter_done` lists them to whoever entered.
- `src/chest/blossom.rs`: `BlossomChest` (official `BlossomChestComp`): `create` on a group
  config (every player in the world qualified, the row's `chest_gadget_id` in place of the
  script's gadget, the first appear carrying `blossom_chest`), the claim `check` (804, 815, 814,
  816 and 817 in official order, after which the seam opens resin) and `plan` (`check`, then
  original resin times the row's `resin` once per claim (`claim_times`, up to two) with one roll
  each, none on a free chest, a stand-in (`loot::reward::stand_in_cost`: one Condensed, Fragile or
  Transient Resin, or the day's resin purchase in Primogems) for three (7.2's recipe, official
  3.4 rolled two) only where it replaces that resin, else 681; a Reunion privilege claim checked
  with the chest row's refresh type before the cost (else `FAIL`) for two rolls of one claim; an op
  activity bonus priced as original resin, its rolls from the game seam's op activity pick) and
  `apply` (the claim, state 102,
  `BlossomChestOpened`, then gone with `ANY_GADGET_DIE`, `VISION_DIE` and
  `EVENT_BLOSSOM_CHEST_DIE`, or in co-op a 10 s life with `BlossomChestInfoNotify`), and `start`,
  the life timer of a chest back from its save; `on_clock_rewound` moves a live rewind's
  `dead_time` back, restarts the timer and resends. The seam pays and grants. `create` records the
  chest's reward point, `apply` takes the claimer off it and the chest's going drops it.
- `src/cannon.rs`: Fontaine's launcher cannons: answers `SLC_ArkheCannon_Shoot` with a flight along
  the group's coins, or straight along the barrel.
- `src/chest/boss.rs`: `BossChest` (official `BossChestComp`, in dungeons too): a boss's
  death (`on_boss_died`, from the monster pipeline) activates its live chest with
  `BossChestActivateNotify`, else waits on the group (`BossDeaths`, saved with the gadget parts,
  dropped by a load's `cleanBin` in `forget_deaths`) for a chest made within 300 scene seconds
  (`prepare`, before the appear; a live boss leaves it locked). Qualified are the
  drop owners and the scene owner, until the script's `life_time` (0 a week). `check` (804, 810,
  812 unless `chest_dungeon` names the scene's dungeon, 809 and 813 in official order, 811 in a
  dungeon scene without one, then the claim with the script's resin and take count, the drop at
  the boss's level (a missing or empty one taking the boss fallback there) and that dungeon), `apply` (state 102, the last claimer destroys it with
  `ANY_GADGET_DIE` and `VISION_DIE`), the life timer (`on_clock_rewound` moves `dead_time` back by
  a live rewind and restarts it), and the appear's `boss_chest` content. The
  seam checks the week's takes, pays and grants. A 40 resin
  chest outside a dungeon is a world boss's: its end refreshes the group after
  `WorldBossConfig::respawn_after`, and the first co-op claim cuts its life to the client's
  countdown.
- `src/chest/mod.rs`: `Chest` (with the script's `autopick` as `auto_pick`), `ChestKind`,
  `ChestOpened`, the chest check (boss chests refuse, as they claim through `chest::boss`, and so
  do blossom chests `chest::blossom` did not make; official's three group 133104622 chests stay
  locked below Liyue's statue level 10, through `CityLevelRead`), the `Finish` reward (the
  script's nonzero `chest_drop_id` once, else the `drop_tag` row of 017's `ChestDrops` at the
  script level, the first a drop table holds; else the `FallbackKind` tag of 3.4 data that a
  group chest-named gadget, search point or boss chest gets, at its world level lifted level,
  logged at debug with a count; else `FAIL`) and open in
  official `ChestComp` order (die event, `ChestOpened` with its `WorldChestOpenNotify`,
  state 102, then dead and gone with `VISION_DIE`), and the
  opened chest record that outranks script and saved state. A `Server/ChestDropFix` row (017's
  `ChestDropFixes`, by scene, group and config id) replaces the script's `chest_drop_id` and
  `drop_tag` at spawn. `set_chest_drop` gives a client-made chest its `chest_drop_id`,
  `set_chest_drop_tag` a common chest a GM's `drop_tag` (and level) in place of its drop and
  fallback;
  `Chest::item_limit` is the roll's item limit type, resolved at spawn, `set_by_quest` a
  quest-made chest's. The
  chests the 7.2.0 pack leaves without a drop, and how to add a row, are in
  `docs/data/` at the repository root.
- `src/chest/reward_point.rs`: `RewardPoints` (official `PlayerWorld`'s reward points: by group and
  config id, the create second and the qualified and remaining uids, never saved), `create`,
  `interact`, `destroy`, and `latest_reserved_time` (official
  `getRewardPointLatestReservedTimeForPlayer` over `CONST_VALUE_MP_REWARD_RESERVED_TIME_CONFIG`),
  read by the game's co-op kick check and `quit_mp_valid_time`.
- `src/client.rs`: `ClientGadget` and `ClientGadgetLife`, official `GadgetClientComp`: the
  gadgets the client announces with `EvtCreateGadgetNotify` (arrows, bullets, fields), spawned
  under the client's own entity id with `Gadget::owner` (whose origin owner it inherits) and
  abilities, seen by every viewer
  with no appear to its creator (official `exclude_uid`), forwarded by `forward_type`;
  `EvtDestroyGadgetNotify` from the creator only (forwarded even once gone, official), the
  creator's `LeftScene`, and a `ByOwner` gadget's owner dying or leaving the scene or the team
  despawn them. `LocalGadgetOwner` marks a `ByOwner` gadget's owner; its death, its despawn, an
  avatar owner leaving the scene or the team, or a same-scene teleport of its player
  (`InfoHooks::avatar_hidden`) sends the scene `EvtLocalGadgetOwnerLeaveSceneNotify`, a change of
  character doesn't. The gadget gets its fight props at the
  config's `levelOption` level (`client_gadget_level`: owner's `CreatureLevel`, which an avatar
  lacks so it reads 1, sender's world level, sender's dungeon revise level or config). An id must
  carry the client mark of the sender's `ProtocolVersion` (`sender_mark`), the common mark when
  the version is unknown. It spawns in the notify's `room_id`, under `sight_group_with_owner`
  joins its owner's sight group (`Visibility::WithOwner`), and is held by the sender, or by the
  holder of an owner that is not an avatar unless `is_peer_id_from_player` is set (`holder_of`).
  `EvtDestroyServerGadgetNotify` (`on_destroy_server`) kills any gadget in the sender's scene
  whose config sets `canRemoveByClient` and takes it away with `VISION_DIE`.
- `src/commands.rs`: The plugin's admin command `weather <player> <climate> [forecasts] | clear`,
  with the env animals moved after, `commands` and `register`.
- `src/custom_gadget/mod.rs`: Official `CustomGadgetComp`: `CustomGadgetTree` on every
  `CustomGadget` gadget (its saved tree, else `default_tree`, each slot's `initPartsId` breadth
  first), shown as the appear's `custom_gadget_tree_info`; `update_tree`
  (`GadgetCustomTreeInfoNotify` to viewers).
- `src/custom_gadget/tree.rs`: `check_tree`, `converts`, `TreeNode` (with its client shape),
  `TreeParts`: a custom gadget's part tree against its gadget slots,
  `CusmtomGadgetSlotExcelConfigData` and the parts limit (official `convertCustomTreeInfo`,
  `checkCustomTreeInfo`).
- `src/env_animal/gadget.rs`: Official `GadgetEnvAnimalComp` on `EnvAnimal` gadgets (butterflies,
  fireflies): `EnvAnimal`, `EnvAnimalRules`, `FirewormEscape`, the catch (dead, then
  `VISION_PICKUP`) and the one-second pass (far-away death, alive time and escape radius
  `VISION_GATHER_ESCAPE`; the alive-time leave hands a scene spawn's zone slot back through
  `env_animal/mod.rs`; fireworm 70590008 blinks 5 m away in a big world, official
  `firewormSpecialEscape`, until its blink count runs out).
- `src/env_animal/mod.rs`: Official `SceneEnvAnimalComp` on every big world scene: `SpawnRules`
  from the const table, `SceneEnvAnimals` (tracked animals, runtime only) and the
  pass every `interval_s` on the world root: groups the avatars, counts their animals, and per
  group under its cap draws a point 5 to 40 m from one avatar, keeps it in a `ZONE_ANIMAL` zone
  of that player's level-1 area, and spawns the zone's weighted animal for the scene owner's hour
  and climate. Spawned monsters die once every avatar has been far away too long; a spawned
  gadget carries its zone (`EnvAnimalZone`) and frees a slot of it when its alive time ends
  (`release_zone`, official `onEnvAnimalTimeout`, skipped for the first zone).
  `switch_scene_env_animals` backs 053's `SwitchSceneEnvAnimal` (official
  `setIsEnableRefreshEnvAnimal`, and `clearEnvAnimals` with `VISION_MISS` for type 0).
  `on_weather_change` (official `onWeatherChange`, run by world-scene's `WeatherChanged` and the
  game's `weather` command) sends off
  each tracked gadget the climate at its spot excludes; `fireworm_blink` (official
  `fireWormEscapeBlink`) spawns the blinked fireworm with `VISION_MEET`. Zone counts live in
  `env_animal/zones.rs`.
- `src/env_animal/zones.rs`: `EnvAnimalZones`, the scene env animal zone counts by scene on the
  world owner (official `SceneEnvAnimalCompBin`), save part `world-gadget/env-animals`
  (`ENV_ANIMAL_ZONES`), and `reset_env_animal_zones`, official `fromBin`'s login day check.
- `src/error.rs`: `SpawnError` with its conversion to 046's spawn error, `GadgetError`,
  `SubfieldError`, `BlossomChestError`, `PlayError`,
  `NoEnvAnimalRefresh` (the game refuses such a pack at load), `VehicleError`.
- `src/fish_pool/`: `FishPool`, `FishPoolSave` and `Fish` (official `FishPoolComp` and
  `MonsterFishComp`) on a `FishPool` gadget with a script `fishing_id`. `mod.rs`: the types,
  `FishingRules` (`CONST_VALUE_FISHING`, agent slot order), `attach`, `AnglerExited`, the hurt
  dispersal, the leaving hooks and the pool and fish infos. `angler.rs`: the cast steps the seam
  calls (`check_enter`, `enter`, `start`, `cast`, `check_bite`, `bite`, `begin_battle`,
  `check_battle_end`, `take_catch`, `empty_after_catch`, `finish_battle`, `exit`) and the cast
  filter. `upkeep.rs`: the one-second timer (anglers and their timeouts, the flee radius
  dispersal, the 5 s fish refresh, the daily count). `stock.rs`: the pure refresh plan over the
  stocks (official `refreshFish` and `selectFish`).
- `src/gadget/consts.rs`: `GadgetState` and `GadgetType` (official 3.4 codes, `IMMOVABLE` as
  official `Entity::isMovable`), the `GadgetState`,
  `GadgetBornType` (official `NONE` and `GROUND` only), `RouteType` and `RouteRecordMode` Lua
  tables and `SANDBOX_TABLES`.
- `src/gadget/death.rs`: `GadgetDied` (room, killer, owners: the killer else the world owner, the
  script's drop and its item limit type, the killing ability's name) and `DieDrop` (the
  script's `drop_id` with official `getGadgetItemLimitType`, resolved at spawn), the official `Gadget::onDie` order, one routine for world-combat's `CreatureDied`
  and a script kill's `die_by_script` (marked `ScriptDeath` for the pass to skip): the event,
  then `GadgetDying` queued behind it (`GadgetDieHooks`, 053's controller `OnDie`, while the
  gadget is still there, a gather point's refresh time, `VISION_DIE`, the dead record), then
  `ANY_GADGET_DIE` naming the killer. `Dying` marks a dead gadget or monster until its queued
  leave runs; a group removal leaves such a member to that leave.
- `src/gadget/mod.rs`: `Gadget`, `QuestGadget` (excel type `QuestGadget` with no interact row),
  `GadgetStateComp`, `StateBeginTime` (written at spawn),
  `Interactable`, `TalkState`, `StatueClaims` (050's reward statue claims), `GadgetSpawn`,
  `spawn_gadget` (an owned one inherits the owner's
  origin owner; a script gadget whose prop row has
  no curve at its level is refused, `NoGadgetCurve`; props from world-combat's
  `init_gadget_props` at its level, `DieDrop`, then world-ability's `init_gadget_abilities` and
  `insert_init_tags`, the config's `entityTags.initTags` as `EntityTags` with no notify
  (`insert_config_tags`, shared with monsters);
  `spawn_gadget_as` appears with another vision type than `VISION_BORN`),
  046's spawn and remove builders (a group gadget at `group_spawn_level`; a kill takes a living
  gadget's HP to zero and runs `gadget/death.rs`'s `die_by_script` there),
  `report_death` (`record_death`, then the event), `record_left` (dead record through world-group's
  `record_deleted`, current suite only), `leave_dead` and `leave_dead_as`
  (`notify_dead`, `LifeStateChangeNotify` dead unless its HP already sent it, then `VISION_DIE` or
  the given disappear; a death takes `ability::kill_companions` with it), the
  `SceneGadgetInfo` hook (with `gadget_talk_state`, `ClientGadgetInfo` for a client gadget,
  `statue_gadget` from `StatueClaims` for every reward statue, and `offering_info` from
  `Offering`, an `OfferingGadget`'s script `offering_config` id, official `OfferingComp`)
  and the `KillHooks::gadget_owner` and `gadget_type` hooks, `lua_gadget_id`, 045's
  `LuaCallHooks::gadget_id`, and `movable`, 039's `InfoHooks::movable`.
- `src/gadget/paint.rs`: Objects that take paint: `GadgetDrawPlayLoadReq` and `GadgetDrawPlaySaveReq`
  of a player who sees them, over `SavedPaint` (saved with a persistent gadget's part) and the
  synced board, and `allows_state`, which refuses the finished state of the score ability while no
  shot has the wanted color. All but one of its tests run on the real pack.
- `src/gadget/state.rs`: `set_state`, `reset_state` (official `is_update_start_time`),
  `state_begin_time`, `set_interactable` (`InteractEnabled` when it turns the flag on, official
  `GadgetInteractableEvent`), `set_talk_state` (`GadgetTalkChangeNotify` on a
  change), `revert_to_script` (in place only for a gear, a common chest or a gadget with no
  official comp, as official `revertInitState`; else refused and rebuilt), `GadgetStateChanged`
  (with the gadget entity), the `GadgetStateNotify` send and the `ChangeGadgetState` ability
  action registered in `lib.rs`.
- `src/gather.rs`: `Gather`, `GatherConfig`, `Gathered` (with the gather row's area and point type),
  `created_gadget_id` (the gather row's
  gadget replaces the script's placeholder), the gather check and pick (`DropHintNotify` to the
  gatherer first, then dead and gone with `VISION_DIE`), the respawn timer (main suite points
  only, as the load; due by the row's save type policy through
  `CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID`, a day-begin type from the group's time for it set by
  `start_save_refresh`, else `respawn_after`) and the load-time
  refresh of due points and of dead points with no refresh record (`GroupLoadHooks::restored`);
  `on_clock_rewound` moves a loaded group's pick stamps back by a live rewind.
- `src/gear.rs`: Official `GearComp` on excel type `Gear`: `Gear` (values, maxima, last times),
  `GearValue`, `gear_value` and `set_gear_value` (clamped, `EntityPropNotify` with
  `PROP_GEAR_START_VAL` or `PROP_GEAR_STOP_VAL` to the viewers on a change), and the one-second
  timer from spawn emitting `GearTicked` (unix seconds) for 053's controller `OnTimer`.
- `src/interact/check.rs`: `InteractDistance` from the const table, `InteractLogLimit`,
  `InteractLogRecord`, the visibility and distance checks, `record_distance` (nothing for a
  trifle, as official skips `INTERACT_TYPE_PICK_ITEM`), `flush_logs`.
- `src/interact/deshret_obelisk.rs`: Official `DeshretObeliskComp`: `DeshretObelisk` (the script's
  arguments), `reveal` (the seam's half of the interact: `DeshretObeliskChestInfoNotify` of the
  chests left, `MarkedObelisk` saved on the world owner) and its resend on each scene entry.
- `src/interact/echo_shell.rs`: Official `EchoShellComp`: `EchoShell` (the script's first argument,
  shown as `shell_info`), the owner-only check and `ShellAct` (a picked shell dies out of its group,
  a played one raises `EVENT_ECHO_SHELL_INTERACT`); the seam asks the activity in between.
- `src/interact/mod.rs`: `InteractPlan`, `plan` and `apply`, the two halves of 032's
  `GadgetInteractReq`, `reachable` (the visibility and distance checks alone, for the seam's
  statue and blossom chest paths), `GadgetInteracted` (with the script's interact row) and
  `EnvAnimalCaught` (a finished env animal catch, the gadget or monster id, its group and config); a
  monster target goes to `monster/env_animal.rs`, a gadget env animal to `env_animal/gadget.rs`, and
  a
  trifle plans its pickup (`PickItem`) with no distance check; a quest gadget (`QuestGadget`) dies on a `Finish`, out of its group, and its
  `GadgetInteracted` drives 059's `INTERACT_GADGET`; a viewpoint (`View`) goes to
  `interact/view.rs`. A gadget only its interact row drives (`Consume`) answers `CONSUME`, as
  official; a row's `INTERACT_ACTION_SET_GADGET_CHAIN_BUFF` puts the gadget's chain in
  `InteractPlan.chain_buff`. `InteractReward::item_limit` gives the seam the reward's official
  output limit code.
- `src/interact/projector.rs`: The `ProjectorOptionReq` handler (op 1 raises a projector gadget's
  screen to 201, op 2 lowers it to 0) and `ProjectorRules`, `[game.world] strict_projector_owner`.
- `src/interact/true_ice.rs`: Melting Snezhnaya's True Ice, by the skill's `KillTrueIceGadget` action
  within reach or by `IceCreatureDestroyReq`: kills each gadget of `TrueIceResourceExcelConfigData`
  the player sees and emits `TrueIceRefunded` with the material of its row, unless the client asks for
  no refund. `TrueIceSkill` says who can, all until the game sets it. A chest of that table refunds as
  it opens. A gadget with `PlayerBuilt` melts for its builder alone, seen or not, after
  `BuiltIceMelted`.
- `src/interact/ui.rs`: Official `UIInteractComp` on `UIInteractGadget` gadgets: `UiInteract`,
  `select` (`EVENT_SELECT_UIINTERACT` on the gadget's group with the option as `param1`).
- `src/interact/view.rs`: Official `GadgetViewComp` on `ViewPoint` gadgets: `View` (its info's
  `interact_id` is the gadget id), `SceneryViewed` for the codex, then the group death
  (`ANY_GADGET_DIE`, one-off record) and dead then `VISION_DIE` on a `Finish`.
- `src/interact/worktop.rs`: `Worktop`, `set_options`, `del_option`, the `SelectWorktopOptionReq`
  handler, `select_by_gm` (the same checks and events with no response, for the GM `worktop`) and
  `WorktopSelected`. Options start as the script's `worktop_config.init_options`, and are
  saved only when the gadget is `persistent` and the config `is_persistent`.
- `src/lib.rs`: Module list, re-exports, `PLUGIN` (`world-gadget`; its init installs the
  `KillHooks` and `LuaCallHooks` gadget hooks) and the `MemberBuilders` dispatch by kind, `is_alive` (monsters live until killed, gadgets while `Life` is alive), and `is_killable` for its
  `killable` hook (a gadget without HP too).
- `src/loot/cycle.rs`: The `RefreshCycleDropSubfield` ability action: `RefreshCycles`, a player's
  saved uses of each `RefreshCycleRow` with its cooldown and daily limit, the subfield drop of the
  one that names it, and `RefreshCycleDataNotify` after each use and on each scene entry.
- `src/loot/guest_ban.rs`: Official `guest_ban_drop_`: `GuestBanDrop` (a group monster's or gadget's
  nonzero script bits, with the official bit constants) and `drop_players`, the death, activity,
  HP and subfield drops' owner-only swap (the world owner if in the entity's scene, else nobody).
- `src/loot/item_limit.rs`: The item limit type a drop counts under: `SpawnedBy`, `gadget_limit`
  (official `getGadgetItemLimitType`), `monster_limit` (official `getMonsterItemLimitType`) and
  their scene one-off and daily fallbacks, `death_drop` (a poly drop monster's tag and limit type
  when it dies).
- `src/loot/mod.rs`: Loot module list.
- `src/loot/reward.rs`: `CONDENSED_ROLLS`, `MAX_CLAIM_TIMES` and `claim_times` (the 7.2 multiple
  claim: one by default, two only with original resin, else 830), shared with 050's statue.
  `ClaimCost` and `stand_in_cost` (the 7.2 Condensed, Fragile, Transient Resin and Primogem
  claims, three rolls where the cost is 20 original resin, else 681). `PRIVILEGE_ROLLS`,
  `PrivilegeClaim` and `reunion_privilege_valid` over `ReunionPrivilegeRead`, official
  `isReunionPrivilegeValid`, which the game installs with feature-reunion (else never valid);
  a claim with an empty type name is never valid.
  `GeneralReward` (official `GroupGadgetGeneralRewardParam`: reward or its
  `RewardDrop` drop form, a drop per player over it, qualified and remaining uids, resin, dead
  time, destroy cd, the
  creator's item limit type), inserted on
  a spawned gadget; appear notifies carry it as `general_reward`. The take (official
  `GadgetGeneralRewardComp`): `plan` (`interactCheck`: 821, 820, 822, a material cost `FAIL`, the
  resin cost, the script's `autopick`) and `apply` (state 102, `GeneralRewardTaken`,
  `EVENT_GENERAL_REWARD_TAKEN`; destroyed with `EVENT_GENERAL_REWARD_DIE` at the last taker or
  outside co-op, else a `destroy_cd_s` life timer and `GadgetGeneralRewardInfoNotify` to viewers).
  Every destroy first emits `GeneralRewardDestroyed` (official `GeneralRewardDestroyEvent`, the
  gadget's group, for the scene owner's activities).
  `CONDENSED_ROLLS`, the rolls of a condensed resin claim, shared by the blossom chest and 050's
  statue.
- `src/loot/subfield.rs`: `drop_subfield`, official `Creature::internalDropSubfield`: the entity's
  017 `SubfieldDrops` row by kind and id, `SubfieldDropCount` up to its `maxCount`, the named
  subfield's drop at the entity's level emitted as `SubfieldDropped` (reason `SUBFIELD_DROP`,
  the row's item limit type;
  owners every player in its scene, none drops nothing) for the seam to roll; and the
  `DropSubfield` ability action on a gadget or monster target. The guest ban through
  `loot/guest_ban.rs` (banned with the owner out of the scene: no drop, no count); no per-player
  daily count. Inert on the 7.2 pack: it carries neither subfield overlay, so nothing drops yet.
- `src/loot/trifle.rs`: Official `TrifleComp` world drops: `DropConfig` (`max_split_count`),
  `Landing` (a gun of the shooter always lands in the bag), `split_drops` (one line per weapon or
  artifact piece), `bag_items`, `Trifle`,
  `drop_origin` (a living monster gives `MONSTER_HIT`, a dead one `MONSTER_DIE`; the source's
  room, official `Scene::dropItem`; the drop's `item_limit`, which its trifles keep),
  `spawn_world_drops` (owner-only, official scatter ring, `scatter`), `spawn_trifle` (one trifle of the
  item's or the default material gadget, `trifle_gadget` content, an optional lifetime), pickup
  and the 600 s expiry of drops and element balls, both dead then `VISION_DIE`.
- `src/maglev.rs`: `on_scene_enter_done` unlocks the scene's `SceneTables::maglev_lines` for the player who
  entered, one `MaglevStateChangeNotify` each.
- `src/monster/alert.rs`: `MonsterAlert`, the alerted avatars, and `on_alert_change`, official
  `onMonsterAlertChangeNotify`: only the monster's authority client changes the set, and an add to
  an empty set raises `MONSTER_BATTLE` to the group; `on_ai_sync_alerts`, official
  `onEntityAiSyncNotify` from world-combat's `AiSyncAlerts`: the sender's player joins each listed
  monster's set with no authority check and leaves the monsters missing since its last list;
  `AlertMonsters`, the player's alert set
  (official `alert_monster_set_`, cleared on leaving or re-entering the scene and as a monster
  despawns), read by `player_in_alert` for world-combat's `StaminaHooks`. Both paths skip a
  monster official `isLogIgnored` holds for: no AI config, or `aibeta.friendliness` above 0.
- `src/monster/death.rs`: `kill_monster` (official `killSuiteEntity`: a monster with HP goes to
  zero through world-combat's `kill` with `SubScript` and `die_by_script` runs the death there,
  `OnDie` and the leave queued as `MonsterDying`; one without runs the pipeline), the official
  `Monster::onDie` order (the challenge kill counts before the despawn), `MonsterDied` (room,
  script `drop` and `drop_tag`, monster level, excel `kill_drop`, script climate area, drop owners:
  engaged players and the killer, else the world owner, and each drop's owners after
  `loot/guest_ban.rs`), `BossKilledByHate` (the monster's group and config, engaged
  players and the killer, skipped on a `Disappear` kill-self), summons alive by their owner killed with `SubSummon`, the
  summoner's slot freed (`summon.rs`), and
  `on_creature_died`, world-combat's `CreatureDied` subscriber, which queues `MonsterDying` as a
  script kill does. A boss chest's boss reports its
  death to `chest::boss` before `MonsterDied`; `MonsterDieHooks` (053's controller `OnDie`) run
  right after `MonsterDied`'s subscribers, the monster still in the scene, with the killing hit's element; its
  `kill_self_type` is
  `ANY_MONSTER_DIE`'s `param2` and its `HpReason` both death events' `param3`.
- `src/monster/env_animal.rs`: Official `MonsterEnvAnimalComp`: an env animal's plan (its
  `EnvAnimalGatherExcelConfigData` items, `FAIL` for any other monster or a missing row) and
  `capture`, recorded dead without a kill event, sent dead (`LifeStateChangeNotify`), then gone
  with `VISION_PICKUP`.
- `src/monster/hate.rs`: `engaged_players`, official `getEngagedPlayerOnScene`: the owners of the
  alerted entities and the players whose `LastDeath` names this monster, less players outside the
  monster's scene. Damage alone engages nobody, as official never reads its hurt map there.
- `src/monster/hp_drop.rs`: Official `Monster::dropChangeHp`: `DroppedHpPercent` and, on
  world-combat's `HpRatioChanged` (none under its `ban_hp_percentage_drop`), `MonsterHpDropped`
  for each excel `hpDrops` threshold crossed for the first time, owned like `MonsterDied`'s
  drops with no killer; saved by `persist.rs`.
  Official `onChangeHp`: `SPECIFIC_MONSTER_HP_CHANGE` with the old and new whole percent when its
  tens digit changes, both from the HP the change carries. A `BanAllDrop` monster drops none.
- `src/monster/level.rs`: `group_spawn_level`, official `Group::getAdjustedLevel`: a group
  monster's or gadget's script level plus world-group's `GroupRecords::revise_level` and the
  scene's `SceneReviseLevel` (a dungeon's level revise or a tower level's monster level), through
  world-combat's `adjust_monster_level` at the world owner's `WorldLevel`, unless the block entry
  sets `is_ignore_world_level_revise` or the group is in a dungeon scene without a
  `DungeonWorldLevel` (a dynamic level dungeon's created world level, which it then uses);
  `owner_world_level`, also a player vehicle's. `monster_spawn_level`, that level capped at the
  top monster curve level (official caps group monsters only), and `dungeon_revise_level`
  (official `AbilityComp::getDungeonReviseLevel`: a dungeon scene's `SceneReviseLevel` plus 1,
  adjusted at its `DungeonWorldLevel`), the client gadget `DungeonLevel` option. `mp_scale`, the
  world's player count for co-op scaling, and `rescale_monsters`, official
  `PlayerWorld::onPlayerCountChange`: living group monsters in big world scenes take the new count
  through world-combat's `refresh_mp_props`.
- `src/monster/mod.rs`: `Monster` (with the script's `drop` and its `drop_limit`), `MonsterKind` (official 3.4 codes), `MonsterWeapon`, `LevelRoute`,
  `spawn_monster` with its weapons, world-combat's `init_monster_props`, world-ability's
  `init_monster_abilities` and the config's `entityTags.initTags` as `EntityTags` with no notify
  (official `Monster::initWithParam`), `affix_list`, `group_names` (official `Group::createMonster`: the type
  describe's title and a random name of its special name lab, a nonzero script value winning, an
  empty lab refusing the spawn; the row's `describeId` names the describe when the digit rule
  finds none), the
  group builder (a script spawn's born type and level route) raising `ANY_MONSTER_LIVE` (at the adjusted level,
  `param2` 1 for script and tide spawns), the `SceneMonsterInfo` hook (with the script's
  `ai_config_id`, the `LevelRoute` as `level_route_id`, each weapon's ability state, `is_light`
  from the script's `LightConfig`, its `MarkFlag` and world-combat's cached `AttackTarget`) and `force_alert`
  (`MonsterForceAlertNotify` to group viewers), `spawn_monster` gives each monster its config's
  `SummonSlots`, `leaving_with` (the weapons and the living summons alive by it leave with a
  monster; `summons_alive_by` is also 039's `InfoHooks::leaving_with`), and the saved
  `DroppedHpPercent` restored at the group's load.
- `src/monster/route.rs`: `MonsterRoute` and `set_monster_route`, official
  `Monster::setupMonsterRoute`: a point array route built as a platform's, with reach events, speed
  level and arrive range, sent to viewers in `MonsterPointArrayRouteUpdateNotify` and on appear in
  `SceneMonsterInfo` and, for the 7.2 client, `SceneEntityAiInfo`; `arrival_point`, 046's
  `MemberBuilders` hook for a client `PLATFORM_ARRIVAL` (a route point with a reach event only).
- `src/monster/summon.rs`: The `Summon` ability action, official `summonHandler`: a monster (the
  target, else the source for an owned gadget target) with room in its `SummonSlots` tag (official
  `summon_map_` from the config's `summonTags`) spawns the monster at the payload's pose with
  `VISION_MEET`, at its level plus `levelDelta`, held by its authority peer, `Summoned` (tag, alive
  by owner, master and born slot) and `BanAllDrop` without `hasDrop`, in the summoner's sight group
  under `sightGroupWithOwner` and with its group vision type, elite under `isElite`;
  `MonsterSummonTagNotify` on each add and death (`on_summon_died`), and the appear's
  `owner_entity_id`, `summoned_tag`, `summon_tag_map` and `servant_info` (`summon_info`).
- `src/monster/watcher.rs`: `ServerFinishWatcherMixin`'s kill hook, official
  `AbilityServerFinishWatcherMixin::onKill`: a monster's non-`Disappear` death, its predicates on
  the killer with the kill's attack tag, then `WatcherProgressAdded` (one step) for the engaged
  players and the killer in the scene.
- `src/npc/mod.rs`: `Npc` (its parent quest, 0 for a group NPC), `spawn_npc`, the group builder
  and the `SceneNpcInfo` hook, which reads the room from the room sight.
- `src/persist.rs`: `GADGET_PARTS`, `SavedGadgets`, `GadgetPart` (state, interactability, talk
  state, worktop options, platform, blossom chest, boss chest, custom gadget tree): persistent gadgets, chests and blossom chests
  per group, saved from live
  members and applied once, to each member's first spawn after load. A part the main suite does
  not take (an extra suite's included) spawns its gadget at load, as official `initEntity`; the
  load drops the rest (`GroupLoadHooks::created`), and all of them when it picks another suite,
  the saved one is gone from the script, or the group is a flow group (`GroupLoadHooks::cleaned`).
  The group's `BossDeaths` ride in the same part (official `GroupBin.boss_die_info_map`).
  A running `Config` platform marks the parts changed at every save, its index moving with time.
  `MONSTER_PARTS`, `SavedMonsters`: each live member monster's `DroppedHpPercent` in hundredths,
  as official `GroupMonsterBin`, restored to the monster the load's spawn creates; pool tide
  monsters are not saved.
- `src/platform/mod.rs`: `Platform`, `PlatformKind`, `RouteType`, `start` (`StartPlatform`'s,
  emitting `PlatformStarted` for a stopped platform), `stop`, `set_route`,
  `set_point_array`, `build_route`, `platform_info` and the first sight start. An `Ability`
  platform (`CreateMovingPlatform`) has no route (official reads its config's `move.route`, not
  modelled) and reports its `PlatformOffset`, inactive. A `Config` platform's
  route is 017's `SceneRoutes` row (an undefined one is `UnknownRoute`, one failing official init
  is kept half built), simulated on the scene
  clock as official `PlatformComp`: the gadget moves with it, a reach timer raises
  `PLATFORM_REACH_POINT` and `PLATFORM_ARRIVAL` to the group, run before the stop notify, and stops
  at `reachStop` points. A one
  way end stops it only on its first `reachStop` arrival: restarted there (its reach is then
  ignored), or ending on a point without one, it stays started at its last point, as official. Each
  view entry, and each exit while still in the scene's sight (not a despawn), runs an update, which
  arms a restored running platform's timer. `PointArray` platforms follow their `ArrayRoutePoint`
  legs, turning as they go, and reach with the array id and point id; `set_route_index_to_next` and
  `platform_point_array` back the two script calls. `rotate_by_speed_and_angle` (official
  `rotateBySpeedAndAngle`) turns a point array platform in place on a one point route. `part`
  saves a route platform simulated to the
  save, only past point 0 and off its temp route, and a point array platform's point id by its
  `record_mode` (official `toBin`, `getPointIdToSave`). A restored platform, or a flow disk's `MOVING_PLATFORM_USE_CONFIG` one, spawns at its
  route index, turned to that point on a `ROT_ROUND` route, else in its script rotation. Every update writes the simulated rotation to the gadget,
  so a `ROT_ANGLE` or `ROT_ROUND` scene route turns it and `platform_info`'s `start_rot` follows.
- `src/platform/rotation.rs`: Official `Quaternion` math for routes: euler round trips,
  `delta_degrees`, `turn_towards` (official `calcQuaternion`), `spin` about an axis, and for scene
  routes `AxisAngle`, `round_turn` (official `calcAxisAngle` with rounds), `angle_axis` and
  `turned`; `child_pose` (official `createHomeGatherBundle`) for 052's home trees.
- `src/platform/route.rs`: `SimRoute` (official `PlatformRoute::init` from a scene route, half built
  on a failed init: reversed, reciprocated, leg times by the next point's velocity, each point's
  `rotType` reach and leave rotations and its wait and move turns;
  `from_point_array`, official `ArrayRoutePoint::initByPointArray`, with pace and turn) and the
  pure simulation: `simulate`
  (official `simulatePlatformFromStartTime`, temp route then `simulateRoute`, turning a
  `ROT_ANGLE` or `ROT_ROUND` route as official `simulateTowardsThisPointByTime`, its target-point
  and whole-span wait quirks kept), `temp_delay_ms` and
  `next_check_ms` (official `checkNextReachTriggerPoint`, its current-wait formula and 10 s cap).
- `src/play.rs`: `GadgetPlay` (official `GadgetPlayComp` with `GadgetCruciblePlay`, 051
  "Gadget plays"): `attach` from a script `crucible_config` (`from_config`, official
  `initCrucible`), `play_info` on the appear, `start` (refused without the scene owner's open
  mp play through `MpPlayRead`, which the game seam installs), the countdown and stop timers,
  `add_progress` (`GadgetPlayStageChanged`, `GadgetPlayDataNotify`, a win at the last stage),
  `stop` and the leaving hook (`GadgetPlayStopNotify`), uid values, `notify_uid_op`, and the
  `EVENT_GADGET_PLAY_START`, `_START_CD` and `_STOP` group events; the start and stop reach the
  mp play's battle through `MpPlayBattleHooks` (`MpPlayBattleEnd`), the stop scored first:
  `CrucibleScoring` (`CONST_VALUE_CRUCIBLE_CONFIG`; official `getBattleScore` and
  `calculateBattleInfo`'s `BattleInfo`), `assign_titles` and `BattleTitle`, and the stop notify's
  team score and per-player title; a player entering or leaving the world mid-battle joins or
  exits it (`MpPlayBattleHooks::join` and `exit`, a leaver's uid values dropped), and
  `on_quit_mp_mode` loses a started play once the world is single; `MpPlayRewardPoint` is the mp
  play reward gadget's appear content.
- `src/proto.rs`: Generated `open_shen.world_gadget` messages.
- `src/roguelike.rs`: `RoguelikeOperator` (official `RoguelikeOperatorComp`): a roguelike room
  operator's room, which `scene_gadget_info` sends as `roguelike_gadget_info`; 062's seam sets it.
- `src/snezhnaya_train/mod.rs`: 045's Snezhnaya trains: `SnezhnayaTrain` (the state
  `SceneGadgetInfo.snezhnaya_train_state` carries, and the caller), a track's station train
  attached at spawn (`CurveMoveGadget`) only under `SnezhnayaTrainRules`
  (`[game.world] station_train_state`), the `SnezhnayaTrainCallReq` handler (emits
  world-ability's `PlayerTrainCalled` with its state unless the call is refused) and the
  `PlayerTrainCalled` answer: the caller's train spawned at the call point (on the pack's train
  curve, else at the caller) or moved there, server position included, with
  `SnezhnayaTrainStateNotify` to its viewers; `LeftScene` despawns the caller's train.
  `place_player_train` and `set_player_train_state` let a script stand it at a curve and hold it, once
  its player has joined.
- `src/snezhnaya_train/curve.rs`: `send_along_curve`: a group's own `CurveMoveGadget` (kuuhenki, golems) sent
  along one of the client's curves from any of its points, by the same state as the trains; `follow_curves` runs a ride on while
  nobody sees it and ends it at the end of a curve the pack has (the group hears
  `EVENT_PLATFORM_REACH_POINT`), `stop_ride` ends it where it is (`platform::stop`).
- `src/snezhnaya_train/figures.rs`: The decorations quests put in a player's own train: `TrainFigures`, the seam's
  read of them, seeded as a called train spawns, and `show_figure` for one that changes.
- `src/snezhnaya_train/ride.rs`: 045's quest trains: a group train's state at spawn on its
  `Server/SnezhnayaTrainRide.json` legs or the leg under it, the start on
  `SnezhnayaTrain_Running_State`, and the state a running train appears with.
- `src/snezhnaya_train/station.rs`: What the caller's train map hears (`SnezhnayaTrainTravelNotify`):
  the station a called train stands at, each one a ride passes, its stop, and the same again once a
  scene has loaded; the siding a train called to some stations waits on, and the stop of a train
  called just past a station.
- `src/snezhnaya_train/travel.rs`: 045's `SnezhnayaTrainSetDestinationReq`: the caller's own train
  leaves on the path the train map sends.
- `src/spawn/amber_wind.rs`: Official `getAmberWindNewGadgetId`: a group `AmberWind` gadget in a
  group with an area spawns as the id its city's reached statue level names (`new_gadget_id`), the
  level read through `CityLevelRead`, which the game installs.
- `src/spawn/mod.rs`: Spawn module list.
- `src/spawn/overlay.rs`: `overlay_groups`, 049's `WorldSpawns` overlay: each 017
  `WorldSpawnRow` of a block with no scripted group becomes 046's `OverlayGroup`, one suite
  holding its monsters and gadgets (a spawn naming both is a monster), with the overlay's own
  load mesh and the row's optional `refreshId` as its `refresh_id`. The game builds and inserts
  it with `[game.world] world_spawns` on.
- `src/spawn/wave.rs`: `wave_layout`, official `CreateGadgetWave`'s grid: cells per axis truncated
  from the box over the gadget size, official's selection sampling then a shuffle, each cell's
  centre with official's float y; `MAX_WAVE_GADGETS` (80).
- `src/testing.rs`: Test harness: a world from the real plugins, a small pack (or any pack through
  `Harness::with_data`), Lua probes, and `test_pack`, the real pack `OPEN_SHEN_TEST_PACK` names.
- `src/vehicle/mod.rs`: `Vehicle` (official `GadgetVehicleComp`, on every excel type `Vehicle`
  gadget: owner, seats, stamina, and phlogiston only on a gadget `PhlogistonVehicles` lists, those
  whose
  config abilities hold an `Auto` or `Vehicle` target phlogiston site), `create_player_vehicle` (official `createPlayerVehicle`: needs type
  `Vehicle` and a `BinOutput/Gadget` vehicle block, `VISION_MEET`, the block's level and stamina,
  the config's initial tags, its born pos, with the AI open in its appear,
  an older vehicle of the same owner and gadget dies with `SUB_REPLACE`), `VehicleLimits` (the
  `CONST_VALUE_VEHICLE_CONFIG` slots: the enter distance's slot 0, the other four guessed),
  `check_create` and `start_create_cooldown` (the summon's distance from its point and the
  player's cooldown, `LastVehicleCreate`), `check_ride_distance` (an `ENTITY_MOVE` route: a rider
  whose own avatar moves too far from its vehicle gets off, not in the 4 s it may still climb in),
  `exit_on_far_transfer` (an
  `avatar_hidden` hook: a same-scene teleport ending too far from the vehicle gets the rider off),
  `QuestVehicle` (a quest summon's marker, kept out of the save), `LeavesUnridden` (gone once nobody
  rides it, so never saved: Sorush; `exit_and_leave_it` lets it hover until its owner's next one, scene
  change or loss of sight), `take_away`, `exit_for` (an exit naming its reason), `in_enter_reach`,
  `clear_owned_vehicles` (the
  quest `CLEAR_VEHICLE`'s assumed reading: an owner's vehicles of one gadget in a scene die with
  `ATTACK_BY_RECYCLE`, as official `clearVehicleByUidAndConfigid`, and the saved ones of that
  scene are forgotten), the public `DRIVER_SEAT`, `enter`, `exit`,
  `riding`, `rider_vehicle_type` (official `getCurVehicleType`), the `VehicleInteractReq` handler (success to the scene, a refusal to the sender),
  the `LeftScene` cleanup (a guest's vehicles die with `SUB_PLAYER_LEAVE`), the
  `player_leaving` hook that gets a rider off as it leaves its scene, avatar guid intact, the
  `leaving` and `despawning` hooks that unseat riders of a vehicle or scene going away,
  `SceneGadgetInfo.vehicle_info` and the rider avatar's `cur_vehicle_info`, and the rider's
  `VehicleEntered` and `VehicleExited` (official `EnterVehicleEvent` and `ExitVehicleEvent`, with
  the seconds seated from each `Rider`'s wall clock entry; `VehicleExited` names the gadget and
  goes through `VehicleExitHooks`, inline), the block's team buff while seated, the rider's
  last valid place kept on boarding and put back on getting off (`BoardedFrom`), vehicle stamina
  (`change_stamina`, `proc_stamina`, `set_motion`; world-combat's `VehicleStaminaHooks` and an
  `ENTITY_MOVE` route), `VehicleKilled` (official `VehicleKilledEvent`) and the
  `ScenePlayerLocationNotify` `vehicle_loc_list`, `on_phlogiston_changed` (a spend or a ball
  pick's refill, capped at `CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT`; the rest of an `Auto` spend goes
  to the driver). No distance or cooldown
  check: the `CONST_VALUE_VEHICLE_CONFIG` slot order is unrecovered.
- `src/vehicle/operate.rs`: 7.2's `OperateEntityMixin` hooks: the player whose invoke added its
  modifier (`AppliedModifier::added_by`) becomes the entity's `Operator`, one entity per player,
  told a vehicle's own phlogiston; that modifier's remove, the player's leaving and a despawn end
  it; `operating` (045 "Operated entities", ACC-306).
- `src/vehicle/phlogiston_ball.rs`: 7.2's `HumanDragonCollabPickPhlogistonBallMixin` invoke
  (argument 136, registered in `lib.rs`): the sender's own trifle of the mixin's ball gadget is
  taken and the saurian it drives, else operates, refilled by the ball item's
  `ITEM_USE_ADD_PHLOGISTON` param (045, ACC-306).
- `src/vehicle/riders.rs`: `carry_riders`, the `ENTITY_MOVE` route after world-scene's that moves
  each rider of a vehicle with the vehicle's applied move, or kills the vehicle (`SubKillSelf`) on a
  `MOTION_DESTROY_VEHICLE` one (official `processVehicleExtraMove`).
- `src/vehicle/save.rs`: Save part `world-gadget/vehicles` (official `SceneBin.vehicle_list`):
  the world owner's vehicles in player scenes but its `QuestVehicle`s and `LeavesUnridden`s, gadget id and pose, kept in
  `SavedVehicles` and made again when their scene spawns (official `initVehicleEntity`).
- `src/vehicle/transfer.rs`: The mounts asked for by a Lua call no script defines
  (`UnscriptedLuaCall`): `SLC_Transfer_Vehicle` seats the caller in the vehicle of a living saurian's
  species tag (`SAURIANS`) or of a totem (`TOTEMS`) and takes the saurian away for a minute, the
  totem for 15 s, both from up to `SAURIAN_M` away, `SLC_TryOnMothSpirit` in the moth
  spirit where they stand. Also the Spiritsconces: a boarded one leaves its group, which grows
  another after 15 s, and a killed saurian leaves one.
- `src/weapon.rs`: `WeaponGadget` and `sync_field_weapons`, official `AvatarWeaponGadget`: a
  hidden `Weapon` entity, `ChildOf` the avatar, under 041's `OnField.weapon_id` for each field
  avatar whose weapon has an excel row; respawned when the item or the id changes (the seam renews
  the id on a weapon wear) and despawned off the field; the shooter's guns the same way under
  `GunIds`. `init_weapon`, official
  `WeaponGadget::init` for every weapon (field, monster, equip part): props at level 1 and full
  HP, then the gadget config's abilities. `AvatarEquipChangeNotify` is the game seam's; the
  weapon's scene info is player-core's.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every scene 3 gather point spawns as
  a modelled gadget, none as the `GatherPoint` placeholder.
