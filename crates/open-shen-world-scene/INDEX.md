# Index of `open-shen-world-scene/`

World state and scenes for one world task: entity ids, spawn and despawn, sight and views, scene
entry and transfers, the scene team, peers and authority, the combat invocation router, movement
and its speed check, areas, weather, scene and level tags, game time and the two save parts.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_scene` with `InternalBuild`.
- `proto/save.proto`: Save parts `ScenePresenceCompBin` (with a guest's pending room locks and
  the area play type) and `OwnedWorldCompBin` (a scene's weather and climate areas and its
  forecasts in `SceneWeatherAreasBin`, its spring pool); pinned by `proto/schema.lock`.
- `src/aoi/anchor.rs`: `LoadAnchor` and `set_anchor`, where 046 loads groups for a player.
- `src/aoi/batch.rs`: Appear and disappear pushes per player, background avatars and last
  motions after a meet (`appear_extras`), `ViewHooks`.
- `src/aoi/cell.rs`: `Cell`, `CellRect`, `cell_of` (official `posToCoordinate`).
- `src/aoi/eye.rs`: Eye points (official `setEyePoint`, `clearEyePoint`, `notifyEyePointState`):
  `EyePointSpec`, `EyeRegion`, `EyeStream`, `PlayerEyePoint`, `set_eye_point`,
  `clear_eye_point`, `eye_point`; the view and load anchor follow the point, a view reset drops it.
- `src/aoi/mod.rs`: Sight module list and re-exports.
- `src/aoi/sight.rs`: `SceneSight` (a grid per vision level, or rooms), `Eye`, `Slot`,
  `Placement`, `candidates`, `LOBBY_ROOM` (official `lobby_room_id`: room 0 is room 1),
  `SceneSight::room` (official `getRoomId`), `SpawnRoom` (the room a spawning entity is placed in).
- `src/aoi/system.rs`: `update_sight` (10 Hz), `refilter_vision_types` (changed vision types show and hide their groups
  in the same tick; the regions run before it), `viewers_of`, `activate_view`, `reset_view` (one
  `VISION_MISS` disappear of the whole view, then the exit hooks), `set_visibility`, `show_again` (for
  one player), `move_room`, `room_of`, spawn placement (taking the entity's `SpawnRoom`; an unheld entity claims its
  authority before its first appear) and despawn, `AoiStats`, the `EntityMoveRoomNotify` handler
  (room 0 ignored).
- `src/aoi/view.rs`: `PlayerView`, `ViewState`, `diff_views`, `Viewer`, `can_see` (a member's
  group vision type first).
- `src/aoi/vision/group.rs`: `GroupVisionType` on group members, the player's
  `GroupVisionTypes` (own set, region sets, final set), `VisionTypeMutex` (a held region source
  type hides its targets from the region sets), the set, add, del and reset calls,
  `set_region_group_vision` (official `setRegionGroupVisionActive`: off keeps region sets out of
  the final set; a goto keeps the switch, a new scene drops it) and `holds_group_vision_type`.
- `src/aoi/vision/mod.rs`: `VisionLevel`, `VisionSpec`, `VisionTable`, `Visibility`,
  `ActiveParentQuests`, `AoiError`.
- `src/area/mod.rs`: `EnterWorldAreaReq` (official `enterArea`, `CurrentArea`, the city check, the
  scene and level 1 polygon check behind `area_polygon_check`, with a 10 m margin), `login_area` (a
  login entry's area from the spot's level 1 polygon, else the held one), the `SceneUnlockFacts`
  cached fact and its resend on change, `InstanceForces` with `unlock_instance_force`,
  `lock_instance_force` and
  `reset_instance_forces` (a dungeon's or home's forces, kept on the scene entity),
  `scene_forces`, `world_scene_info_list` (`PlayerWorldSceneInfoListNotify`, each layer scene's
  `MapLayerInfo` with its layers and groups from the facts, empty ones included; a layer or
  group change resends it, and so does a new nation of the region switcher) and
  `broadcast_world_scene_list` (a big world's players, then `WorldSceneListSent` for the home).
  `world_map_layers` reads the owner's cached layer info for entry and scene-data updates.
- `src/area/play.rs`: `AreaPlay` (official `last_area_play_type_`, saved with the presence part),
  `on_climate_area_changed` and `on_climate_type_changed` (official `onChangeClimateArea`,
  `onChangeClimateType`) and `notify_area_play` (`AreaPlayInfoNotify`, official
  `notifyAreaPlayData`); a spawn with `climate_meter` off drops a saved `Climate`; the regional
  play type is not set yet.
- `src/authority.rs`: `Authority`, `AuthorityRule` (owner, viewer, host, or following another
  entity's holder, as monster weapons do), `refresh_authority` with one
  `EntityAuthorityChangeNotify` per viewer of the changed entities (followers settled after their
  leaders), the 1 s co-op timer `refresh_stale_holders` (a stale-ping holder's entities re-picked,
  a sight group together),
  `force_authority` (a `Viewer` entity and its followers to a given peer, for script calls, kept
  while that player is in the scene until it first sees it or, in co-op, goes stale),
  `claim_authority` (official `beforeEnterPlayerView`: an unheld entity's holder, set before its
  first appear so the appear carries it), `AuthorityPrefs`, `AuthorityLocked` and
  `unlock_authority` (which also drops a forced hold), the `RefreshEntityAuthNotify` handler
  (official `onRefreshEntityAuthNotify`: up to 20 closest-preferring entities re-picked in order).
- `src/climate/codes.rs`: `JsonClimateType`, official's climate type codes and `is_trans`.
- `src/climate/mod.rs`: `climate_area_type` and `modify_climate_area` (official
  `getClimateTypeByClimateAreaId` and `modifyClimateAreaType`) over 017's climate area types and
  the scene's `WeatherAreas` climate state; type 0 closes an area. `climate_area_at` (official
  `getClimateAreaIdByPos`) and the `ClimateMeter` (official `PlayerBasicComp`'s climate meter:
  1 s tick, `update_climate`, `server_buffs`, on `rates`, 017's `SceneTables::climate`; held
  under a client time lock), behind
  `[game.world] climate_meter`, emitting
  `ClimateChanged` for the game's props and team buffs, then `ClimateAreaChanged` on a new area
  id (official `ChangeClimateAreaEvent`) and `ClimateAreaEntered` when the area's climate type
  moves to a nonzero one (official `EnterClimateAreaEvent`), then `ClimateTypeChanged` when the
  meter's type moves (official `ChangeClimateTypeEvent`). A full meter whose type and area type
  are both trans climates (official `isTransClimate`: `TransClimate`, `TsurumiMist`,
  `TsurumiRegionalMist`) resets and emits `ClimateMeterFull`, after the type moves, with official
  `getTransClimateEnterSceneReason`'s reason; `trans_target` picks the unlocked trans point
  nearest on the plane, else the first listed (official `checkTransferPlayerOnTransClimateFull`).
  `ClimateResistHook` (world-ability's resist sum, `ResistQuery`) scales each rise and fade;
  `change_climate_meter` and `reset_climate_meter` (official `changeCurClimateMeter` and
  `resetCurClimateMeter`) move the meter for 045's climate actions.
- `src/commands.rs`: The plugin's admin command `clock <player> <hour>[:<minute>]`, `commands` and
  `register`.
- `src/config.rs`: `WorldSceneConfig` (with `check_unexpected_pos`) and `SpeedCheckConfig`, the
  `[game.world]` switches (`keep_last_valid_across_console_tp` the only looser-than-official one).
- `src/enter/handshake/burst.rs`: `scene_init_burst`, the `SceneInitFinishReq` notifies in AstaPS's
  order (the scene's play team entities to every scene player, as official
  `notifyAllPlayTeamEntity`); a full entry asks the `entry_avatar_rows` hooks for each field avatar
  after the game time.
- `src/enter/handshake/handlers.rs`: The four handshake handlers, `EnterSceneReadyReq` to
  `PostEnterSceneReq`; done puts the current avatar back on the destination (official
  `enterSceneDone`), undoing a stale client move read since init finish.
- `src/enter/handshake/mod.rs`: Handshake module list.
- `src/enter/handshake/notify.rs`: `PlayerEnterSceneNotify`; `dungeon_id` from
  `InfoHooks::dungeon_id` on the destination scene for every enter into it, else the destination's.
- `src/enter/handshake/state.rs`: `EnterToken`, `EnterState`, `EnterStep`, `advance`, `EnterError`.
- `src/enter/membership.rs`: `ScenePresence`, `ConsoleTeleport` (the token of the game console's
  teleport), `place_entering` (`place_player` on the destination; with
  `keep_last_valid_across_console_tp` a console teleport keeps its scene's last valid position),
  `join_scene` (its `InfoHooks::joining` hooks run
  before the field is placed from `ActiveTeam`, its `joined` hooks last, then the field's current
  avatar follows any `ActiveTeam` change they made; the mp level entity is made after `joining`),
  `drop_entry` (an unfinished entry given up: `EntryDropped`, and its unused scene goes),
  `leave_scene` (drops `GroupVisionTypes`, official's new view per scene, runs the
  `player_leaving` hooks once the avatars disappear), `leave_world` (the
  rest get `WorldPlayerInfoNotify`, then `SceneTeamUpdateNotify` without the leaver), weapon id
  reservation.
- `src/enter/mod.rs`: Enter module list and re-exports.
- `src/enter/points.rs`: `check_point_reach` (any point of the scene's point file), `announce_point_unlock`, and the team revive spot:
  `TeamDeath`, `is_no_hurt_die`, `ReviveOverride` with `ReviveSlot`, `NearestReborn` (scene play
  reborn points, the nearest taken after the last valid position), `nearest_point` and
  `revive_destination` (official `findRebornPositionRotation`, no quest rewind; any `NORMAL` or
  `TOWER` trans point, `DungeonEntry` included, unlocked by its config or the player).
- `src/enter/transfer/dest.rs`: `TransferDest`, `TransferReason` (with official's three trans
  climate
  reasons, the home scene jump, the gallery, the gallery back and the force quit), `resolve` to a scene and position (a
  dummy point through `SceneDummyPoints`; a dungeon's born point is its `SceneBornPoints` entry,
  as official `DungeonScene::getBornPoint`; a `Resume` whose saved scene is of the other world
  kind, as a save made in a home, goes to `prev_*`, else the main scene; a `prev_*` of the
  other world kind is skipped, so a relogin inside the own home stays there, as official
  `reloginInHomeWorld`), `enter_type` (the own big world from the own home is `ENTER_JUMP`, from
  elsewhere `ENTER_BACK`, as official `jumpToScene`), `TransferReason::from_code`,
  `CrossWorldDest`.
- `src/enter/transfer/guard.rs`: Official `SceneTransferGuardComp`: `TransferGuard` on a big world
  scene entity, `GuardParam`, `start_guard`, `attach_guard`, `stop_guard`, its 1 s timer
  (`TransferGuardKick` for every other guest, the timeout stop), entered and left players,
  `guard_refuses_jump` and `guard_refuses_entry` (the current and destination scene's, read by
  `begin_transfer`) and `guard_unlists` (the co-op listing's 1251).
- `src/enter/transfer/mod.rs`: `Entering`, `LeavingWorld`, `begin_transfer` (`FAIL` once an
  `InfoHooks::may_enter` hook refuses the destination scene; a started `TransferDest::Point`
  transfer emits `PointJumpStarted`; never same-scene out of a retired scene; a denied
  `scene.enter` check is `FAIL` after the hooks, before anything moves),
  `begin_transfer_anew` (its own scene entered as from outside, for a dungeon's retry),
  `can_transfer_replacing` and
  `begin_transfer_replacing` (by `Replace`: any unfinished entry as official, or only one whose
  notify the client never answered; a player out of any scene is `CUR_SCENE_IS_NULL`; a refusal
  keeps it), `begin_login_enter`,
  `begin_arrival` (its `ArrivalFrom`: the own home, a guest's relogin or elsewhere),
  `jump_in_place`, the transfer guards, `set_return_location`.
- `src/enter/unexpected_pos.rs`: Official `checkUnexpectedPos` behind `check_unexpected_pos`: the 15
  s timer, `in_open_area` (the scene's open area file, none holds everything) and `safe_spot` (the
  scene row's `safePoint`), a `Gm` jump there.
- `src/entity.rs`: Base components (`Transform`, `Motion`, `EntityKind` and others),
  `spawn_entities` and `despawn_entities` with their appear and disappear batches (an avatar
  runs `InfoHooks::avatar_entered` once it gains `InScene`, before any appear, and
  `InfoHooks::avatar_left` before it loses it; any other entity runs `InfoHooks::leaving` before
  its disappear; what `InfoHooks::leaving_with` names joins the same disappear), and their
  `_except` forms that leave one viewer's notify out; `hide_avatar` (hidden but still in the
  scene, then `InfoHooks::avatar_hidden`); `EntitiesSpawned` and `EntitiesDespawned`, one per
  scene of a call, read before removal and built only while a plugin listens.
- `src/error.rs`: `SceneError` (tag and level tag refusals included) and its retcodes, pinned
  against the protocol's numbers.
- `src/events.rs`: `GameTimeChanged`, `GameHourPassed`, `WeatherChanged`, `LeftQuestSceneRange`, `ReachedQuestPlace`, `CrossedShooterPlace`,
  `AvatarOutOfBounds`, `MonsterOutOfBounds`, `SpeedKick`, `WorldFullKick`, `TransferGuardKick`, `WorldAreaEntered`, `SceneTagChanged`, `LevelTagChanged`, `CutSceneEnded`,
  `WorldSceneListSent`, `ClimateChanged`, `ClimateAreaChanged`, `ClimateAreaEntered`, `ClimateMeterFull`,
  `ClimateTypeChanged`, and the enter and team events (`EnteredScene` with its enter type, `TransferFinished`,
  `EntryDropped`, `PointJumpStarted` and others), `EntitiesSpawned`, `EntitiesDespawned` and their `PlacedEntity`.
- `src/ids.rs`: `EntityIdAlloc` (one counter per scene, rewind with skip), `InScene` and its
  `EntityIndex` hooks, `entity_by_id` (the 7.2 client's `SCENE_ENTITY_ID` names the scene root),
  `CLIENT_ID_BIT` (the top bit the 7.2 client sets on its own ids) and `unmarked`, which
  `spawn_entities` reads the category through (`holds_index` counts an index with the bit too),
  `AreaId`, `WeatherAreaId`, `SceneTagId`, `LevelTagId`.
- `src/info.rs`: `InfoHooks` (entity, avatar, team, mp level, spawned, avatar entered, left and hidden,
  the full entry's per-avatar rows, `player_leaving`, `leaving`, `leaving_with`, scene `despawning`, `may_enter`,
  `joining`, `joined`, `dungeon_id`, `movable`, `scene_locations`, `team_changed`, `team_updated` and `level_configs_changed` hooks), `build_entity_info`
  (with the 7.2 int motion on avatar, monster, NPC, vehicle and item appears), `ShownLook` and the avatar costume notify,
  `joining`, `joined`, `dungeon_id`, `movable`, `scene_locations`, `team_changed`, `team_updated` and `level_configs_changed` hooks), `build_entity_info`, `ShownLook` and the avatar costume and trace effect notifies,
  `ShownResonances` and `sync_team_resonance` (the scene team resent when an on-field avatar's
  `team_resonance_list` changes without a team change, a depot or promote change, in
  `ResonanceResend` so embryo grants run first),
  `run_team_changed` (the `team_changed` hooks, official `onSceneTeamChange`'s rebuild before a
  team change's update), `run_team_updated` (the `team_updated` hooks, right after that update or
  the init burst) and `mark_resonances_shown` (after an update that was built, so a burst
  without one leaves the lists to `sync_team_resonance`).
- `src/invoke.rs`: `CombatInvocationsNotify` handler, `CombatInvokeRoutes`, `InvokeVerdict`
  (`Withhold` lets the later handlers run but forwards nothing), `official_forward`
  (the authority table), `controls`, `recipients`, `forward_rule`, `plan_forwards`,
  `group_receivers`; a golden test that a 7.2 hit's unknown fields echo back byte for byte.
- `src/kind.rs`: `SceneKind` with its `sight` mode and `is_player_scene`, `SceneLifetime`, the scene
  kind markers.
- `src/lib.rs`: Module list, `PLUGIN`, `BIG_WORLD_MAIN_SCENE` and `default_main_scene`.
- `src/movement/location.rs`: `PlayerLocation`, `SavedPresence`, `QuestSceneRanges` (each range told once at its `RangeEdge`), the 5 s
  location broadcast and its world and scene builders.
- `src/movement/mod.rs`: Entity move (a 7.2 `LAND_SPEED` landing, which has no position, and the
  `NOTIFY` and `FIGHT` moves are withheld, never dropped), sync transform and forced position
  handlers, the
  `EntityForceSyncReq` handler (official `onEntityForceSyncReq`: the current avatar, or a
  non-avatar every `InfoHooks::movable` allows, controlled by the sender under
  `strict_force_sync`; its motion, then its room in a room scene; out of the layout or not
  finite fails, and
  for the avatar reports `AvatarOutOfBounds`, for a monster `MonsterOutOfBounds`),
  `place_player`, `carry_rider` (official `processVehicleExtraMove`: a seated rider's current
  avatar takes its vehicle's applied move, speed checked, with the player location, so the sight
  centre follows the vehicle), `landing_pos` (official `Entity::setMotionInfo`: an avatar's
  `FALL_ON_GROUND` at x and z below `f32::EPSILON` keeps its x and z),
  `set_last_valid` (the script `UpdatePlayerValidPos` checks), `AvatarOutOfBounds` for an own
  avatar's move out of the layout or to `die_y` and below (official `Avatar::checkPosition`, the
  team killed in world-combat; none during a transfer), `MonsterOutOfBounds` for a monster's
  move (not a fight or none one) or forced position out of it (official `Monster::checkPosition`), the speed drag-back and the
  `ForceDragBackTransferNotify` handler (official `onForceDragBackTransferNotify`: with
  enforcement on, an in-place transfer to the last drag's server position), the official speed check (`MoveType`,
  `speed_step`, `SpeedSamples`, `over_limit`), `valid_pos` and `valid_rot` (official
  `isPosValid` and `isValidRot`).
- `src/movement/parked.rs`: `Parkable`, on every vehicle: with no driver or operator, only a holder
  within `REACH_M` moves it, and no force sync does. What a client farther off says of it is refused
  until that client has it in its place again (`stays_parked`, `is_misplaced`), and the client is
  shown it anew as its player comes back (`show_misplaced`), at most once a second.
- `src/movement/route.rs`: `PointArrayMove`, `move_avatar_by_point_array` (official
  `internalMoveAvatarByPointArray`: a lead point facing each array point, the script speed over
  each point's velocity, `AvatarFollowRouteNotify` to the avatar's viewers at the scene time plus
  `min(PlayerRtt, 999)` ms), and `follow_route` for stops no array holds.
- `src/peer.rs`: `Peer`, `Peers`, `assign_peer`, `release_peer`, `host_peer`, `peer_of`.
- `src/persist.rs`: `PRESENCE` and `OWNED_WORLD` persist entries; a transient dungeon's tag ops
  are never saved.
- `src/plugin.rs`: `PLUGIN`: world init, timers, handlers, player hooks, persist entries;
  `default_main_scene` (official `getDefaultWorldMainSceneId`: the default world's
  `WorldExcelConfigData` main scene, else `BIG_WORLD_MAIN_SCENE`, scene 3), which a big world's
  `WorldState::main_scene` and the game seam read.
- `src/proto.rs`: Generated `open_shen.world_scene` messages.
- `src/scene/cutscene.rs`: `play_cut_scene` (`CutSceneBeginNotify`), `CutSceneWait` on the scene
  with its timer, the `CutSceneFinishNotify` handler, `player_left` from `leave_scene`,
  `player_entered` from the init finish (replays for the last one waited on), and the end
  (`CutSceneEndNotify`, `CutSceneEnded` with its `CutSceneOutcome`).
- `src/scene/level_config.rs`: `LevelConfigs` on a scene (official `level_config_name_vec_`: the
  scene row's level entity config, then each one added), `add_level_config`, `reset_level_configs`
  and the names `SceneDataNotify` lists.
- `src/scene/mod.rs`: `SceneRoot`, `SceneStamp` (begin time and transaction), `SceneIndex`,
  `SceneLayout(s)` (`contains`: the rectangle, edges in, and above `die_y`), `SceneDummyPoints` and `dummy_point`, `SceneBornPoints`, `get_or_spawn_scene` (kind from the
  scene row) and `get_or_spawn_scene_of_kind` (inits the scene's weather areas),
  `despawn_scene` (runs the `despawning` hooks first, then drops a transient dungeon's tag ops
  unless the scene is retired), `retire_scene` (off the index, so the next spawn of its id is a
  fresh instance; it goes with its last player; a `WithWorld` kind is refused), `is_retired` and
  `reinstate_scene` (the index entry and the tag ops back),
  `players_in_scene`.
- `src/scene/tags.rs`: `TagOp`, `SceneTagOp`, `active_scene_tags`, `apply_tag_ops`, `record_tag_op`,
  `scene_tags_reachable` (official `addSceneTag`'s lookup: a transient dungeon only while the
  owner is in it, a persistent one only once it has an `OwnedWorld.scenes` record),
  `set_scene_tag` and `change_level_tag` (only the target's series subgroup gives way, a tag in
  no series removes none, and only the new tag's scene tag lists apply) with their
  `SceneDataNotify` and `LevelTagDataNotify` (an entry notify still queued takes the new tags too),
  `current_level_tags` (the changed tags plus each
  untouched subgroup's initial tag), `SceneChangeTagReq` (the owner's own world, a quest the owner
  runs through `QuestTalkHook`, the tag row's scene, `UnknownTag` for no row), and the terrain
  reload (each scene player jumps in place) after an op on a tag without `isSkipLoading`;
  `change_level_tag_jumping` with a `TerrainJump`
  (official `LevelTagChangeParam`) reloads the level tag's scene when the tag adds or removes a
  scene tag there, even a skip-loading one, the n-th player to the n-th spot with the jump's
  rotation.
- `src/team/entities.rs`: `TeamEntity`, `MpLevelEntity`, `PlayTeamEntity` (a scene play
  battle's, never in vision, not `PlayerOwned`; `play_team_entity_info` for its notifies), their
  spawns and the `team_entity` lookup.
  battle's or a treasure map detector's, never in vision, not `PlayerOwned`;
  `play_team_entity_info` for its notifies),
  their spawns, `sync_play_team_entities` and `delete_play_team_entity` (official
  `Scene::notifyPlayTeamEntity` and `delPlayTeamEntity`).
- `src/team/mod.rs`: `OnField`, `GunIds` (an id per gun of a fielded shooter, `renew_gun_ids` after a change), `CurrentAvatar`, `current_avatar`, `on_field`, `renew_weapon_id` (a
  field avatar's new weapon id, official `createAndSetWeaponGadget`), `allowed_avatars`,
  `SingleAvatarMode` and `allowed_avatars_now` (1 per player during hide and seek, what every field
  size reads), `field_avatars`, `sync_scene_team` (switches and member changes), `grown_field` and
  `grow_field` (a field cut for co-op grows back from the given team, to at most four, once a
  player has left, not in a dungeon), `resized_field` and `resize_fields` (every other field in
  the scene cut to the player count on an entry), `Unentered`
  and `field_players` (the count every field size reads, a guest on its way in left out until its
  `join_scene` succeeds), `field_players_counting` (that count with the asking player itself
  counted, for its own share).
  `send_team_change` (the one `SceneTeamUpdateNotify` of a change, its resonances rebuilt first),
- `src/team/notify.rs`: `SceneTeamUpdateNotify` (`is_in_mp` and the avatar infos while a guest
  is in the world or its host is away, official `SceneTeam::isInMpMode`; the scene avatar info
  carries the owner's peer, as official `Avatar::toClient`; `is_on_scene` only for an avatar placed
  in sight, official `Entity::isOnScene`), `PlayerEnterSceneInfoNotify`, and the
  per-receiver `SyncTeamEntityNotify` builders.
- `src/testing.rs`: Test harness: a world from the real plugin, players, avatars, outbox reads.
- `src/weather/forecast.rs`: The forecast refresh (official `refreshWeatherArea`, `randNextWeather`,
  `refreshWeatherOnTime`): `AreaForecast`, `Refresh`, `roll`, `rand_next_weather` over 017's
  weather templates every `CONST_VALUE_WEATHER_INTERVAL` game hours, `refresh_weather_areas`
  (owner's weather lock, the hour notify, `WeatherChanged`), `refresh_weather_on_time`,
  `on_scene_weather_forcast` (official `onSceneWeatherForcastReq`) and `force_forecast` (GM
  `WEATHER`'s count).
- `src/weather/mod.rs`: `ClimateType`, `lock_weather`, the scene's open and closed `WeatherAreas`
  (`scene_weather_areas`; `init_scene_weather`, official `initWeatherArea` once at spawn and none
  in a room; `open_weather_area` and `close_weather_area`, official `addWeatherArea` and
  `removeWeatherArea`, on the owned world for a world or room scene, else `SceneWeather` on the
  scene), `weather_area_at` and `climate_at` with `MeshCell` and the `WeatherCells` hook
  (official `findWeatherAreaByPosition`), `PlayerWeather` taken from position on entry, leave,
  each open or close and the 1 s check (`ClimateCheck`), `enter_weather_area` (ScriptLib
  `EnterWeatherArea`), `force_climate` (official GM `WEATHER`: a runtime `ForcedClimates` entry
  over the player's height area's default, notified to everyone standing in it, read by
  `climate_at` too and dropped when the area closes), `set_ability_climate` (045's
  `ChangeEnviroWeather`: a runtime `AbilityClimates` entry over the forced and default climate,
  its `trans_duration` kept in later notifies, dropped when the area closes),
  `weather_area_by_position`, and the `SceneAreaWeatherNotify` builder (official
  `WeatherArea::toClient`).
- `src/world/mod.rs`: `WorldState`, `WorldMode`, `OwnedWorld`, `OwnedScene` (with its room lock and
  spring pool),
  `WorldRoot`,
  `set_mode`, the `WorldDataNotify` prop keys, `notify_mp_mode` and `notify_world_players`.
- `src/world/players.rs`: World and scene player lists: `WorldPlayerInfoNotify`,
  `ScenePlayerInfoNotify`, `HostPlayerNotify`, and the 1 s `WorldPlayerRTTNotify` timer.
- `src/world/room_lock.rs`: Official `PlayerRoomScene`'s lock: `set_room_locked` (an entered room of
  the player's own world from anywhere, never the main scene; a guest's waits in
  `PendingRoomLocks`) and the 1 s timer landing those, then sending a locked room's owner to the
  main scene's last valid place, else its born point (`ForceQuitScene`).
- `src/world/spring.rs`: Official `PlayerWorldScene`'s spring: `SpringPool` on `OwnedScene`,
  `SpringRules` (the spring consts), `spring_heal` (official `Avatar::useSpring`'s amounts,
  `SpringUse` manual or auto), `change_pool`, `recover`, `spring_pool` and `edit_spring_pool`.
- `src/world/time.rs`: Game clock (one game minute per second), lock, pause, `set_game_time`,
  `force_set_game_time`, `set_game_time_by_gm` (official GM `CHANGE_GAME_TIME`, refused to a guest)
  and `skip_game_time` (with `PlayerGameTimeByLuaNotify`), `ChangeGameTimeReq`,
  the 7.2 wait-until clock's `ClientSetGameTimeReq`, the hour timer and the 10 s time sync, and a new
  owner's `FirstLogin` clock at `CONST_VALUE_INIT_GAME_TIME` (07:18 in 7.2), with game time and
  weather locked; the hour and each time set run the forecast refresh. `set_client_lock` (official
  `setIsGameTimeLockedByClient`): a per-player `ClientTimeLocked`; the owner's also stops the clock.
