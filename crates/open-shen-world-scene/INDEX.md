# Index of `open-shen-world-scene/`

World state and scenes for one world task: entity ids, spawn and despawn, sight and views, scene
entry and transfers, the scene team, peers and authority, the combat invocation router, movement
and its speed check, areas, weather, scene and level tags, game time and the two save parts.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_scene` with `InternalBuild`.
- `proto/save.proto`: Save parts `ScenePresenceCompBin` and `OwnedWorldCompBin` (a scene's
  weather and climate areas in `SceneWeatherAreasBin`); pinned by
  `proto/schema.lock`.
- `src/aoi/anchor.rs`: `LoadAnchor` and `set_anchor`, where 046 loads groups for a player.
- `src/aoi/batch.rs`: Appear and disappear pushes per player, background avatars and last
  motions after a meet (`appear_extras`), `ViewHooks`.
  - [x] **In-game:** teleport into Liyue Harbor, the densest area; every NPC and stall appears
    from one unchunked appear notify and the client does not stall on the loading screen.
  - [x] **In-game:** in co-op, the guest enters the host's world; on the host's client the
    guest's switches to its other party members show the new model at once (background avatars).
  - [ ] **In-game:** walk toward a hilichurl camp while one patrols; the patrolling hilichurl
    appears where it walks and moving, not idle at its spawn (last motion).
- `src/aoi/cell.rs`: `Cell`, `CellRect`, `cell_of` (official `posToCoordinate`).
- `src/aoi/eye.rs`: Eye points (official `setEyePoint`, `clearEyePoint`, `notifyEyePointState`):
  `EyePointSpec`, `EyeRegion`, `EyeStream`, `PlayerEyePoint`, `set_eye_point`,
  `clear_eye_point`, `eye_point`; the view and load anchor follow the point, a view reset drops it.
  - [ ] **In-game:** trigger a group script that sets a player eye point (a camera-led puzzle);
    the camera moves to the point and the entities around it appear, and walking the avatar out
    of the puzzle area returns the view to the avatar.
- `src/aoi/group_vision.rs`: `GroupVisionType` on group members, the player's
  `GroupVisionTypes` (own set, region sets, final set), `VisionTypeMutex` (a held region source
  type hides its targets from the region sets), the set, add, del and reset calls,
  `set_region_group_vision` (official `setRegionGroupVisionActive`: off keeps region sets out of
  the final set; a goto keeps the switch, a new scene drops it) and `holds_group_vision_type`.
  - [ ] **In-game:** walk into a region with a `vision_type_list`, then a group with that vision
    type appears; walking out hides it again.
  - [ ] **In-game:** in scene 3 near x -3721, z -3162 (group 133213025), stand inside region
    25003 (type 321302) within 25002 (321301); the 321301 groups hide, and show again once the
    avatar walks out of 25003 but stays in 25002.
- `src/aoi/mod.rs`: Sight module list and re-exports.
- `src/aoi/sight.rs`: `SceneSight` (a grid per vision level, or rooms), `Eye`, `Slot`,
  `Placement`, `candidates`, `LOBBY_ROOM` (official `lobby_room_id`: room 0 is room 1),
  `SceneSight::room` (official `getRoomId`), `SpawnRoom` (the room a spawning entity is placed in).
  - [x] **In-game:** enter a room scene (a house interior reached through its door); everything
    in the room is present at once, and leaving restores the outside world.
- `src/aoi/system.rs`: `update_sight` (10 Hz), `viewers_of`, `activate_view`, `reset_view` (one
  `VISION_MISS` disappear of the whole view, then the exit hooks), `set_visibility`, `move_room`,
  `room_of`, spawn placement (taking the entity's `SpawnRoom`; an unheld entity claims its
  authority before its first appear) and despawn, `AoiStats`, the `EntityMoveRoomNotify` handler
  (room 0 ignored).
  - [ ] **In-game:** teleport away from a spawned investigate point and back; only one Investigate
    prompt shows and F opens it.
  - [ ] **In-game:** walk from Mondstadt city gate to Windrise and back; trees, chests and
    monsters appear ahead and vanish behind, nothing pops in at arm's length, and the server log
    shows no `update_sight` slow-tick warning.
  - [x] **In-game:** glide off Starfell Valley's highest cliff toward the lake; entities ahead
    load before landing, and no disconnect happens.
  - [x] **In-game:** in co-op, walk the two players 300 m apart; each still sees the other's
    avatar, while the monsters near the other player disappear.
- `src/aoi/view.rs`: `PlayerView`, `ViewState`, `diff_views`, `Viewer`, `can_see` (a member's
  group vision type first).
- `src/aoi/vision.rs`: `VisionLevel`, `VisionSpec`, `VisionTable`, `Visibility`,
  `ActiveParentQuests`, `AoiError`.
- `src/area.rs`: `EnterWorldAreaReq` (official `enterArea`, `CurrentArea`, the city check, the scene
  and level 1 polygon check behind `area_polygon_check`), the `SceneUnlockFacts` cached fact and its
  resend on change, `InstanceForces` with `unlock_instance_force`, `lock_instance_force` and
  `reset_instance_forces` (a dungeon's or home's forces, kept on the scene entity),
  `scene_forces`, `world_scene_info_list` (`PlayerWorldSceneInfoListNotify`) and
  `broadcast_world_scene_list` (a big world's players, then `WorldSceneListSent` for the home).
  - [ ] **In-game:** log in with a fresh account and open the map; Teyvat's map opens, and a scene
    not yet unlocked (Enkanomiya) stays locked (`PlayerWorldSceneInfoListNotify`).
  - [ ] **In-game:** walk from Mondstadt into Liyue; the area name banner shows on crossing and the
    server log shows no unanswered `EnterWorldAreaReq`.
  - [ ] **In-game:** with `[game.world] area_polygon_check = true`, walk from Mondstadt into
    Liyue; the banner shows on crossing and the debug log shows no "from outside it" line.
  - [ ] **In-game:** with `[game.world] area_polygon_check = true`, sprint, then glide, from
    Mondstadt into Liyue; the banner shows on each crossing and the debug log shows no "from
    outside it" line.
  - [ ] **In-game:** with an unlocked airflow force of the current scene relocked through the scene
    unlock fact, that airflow disappears at once while the scene's other airflows stay
    (`SceneForceLockNotify`).
  - [ ] **In-game:** in co-op, with the guest beside the host in scene 3, the host offers an
    Anemoculus at Mondstadt's Statue of The Seven to reach city level 2 (unlocks force 1); force
    1's airflow appears on both clients at once (`SceneForceUnlockNotify` to the scene).
- `src/authority.rs`: `Authority`, `AuthorityRule` (owner, viewer, host), `refresh_authority`
  with one `EntityAuthorityChangeNotify` per scene, `force_authority` (a `Viewer` entity to a
  given peer, for script calls, kept while that player is in the scene until it first sees it),
  `claim_authority` (official `beforeEnterPlayerView`: an unheld entity's holder, set before its
  first appear so the appear carries it).
  - [x] **In-game:** in co-op, approach a hilichurl camp with the guest first, then walk the
    host in and the guest away; the monsters keep fighting without freezing or snapping back.
  - [x] **In-game:** in co-op with both players 2 m apart, `spawn monster 21010101 3 90` on the
    host, then on the guest; both clients see every hilichurl, and each batch chases and hits
    both players' avatars on both screens, none standing frozen or idle on either client.
  - [x] **In-game:** two clients in co-op at a hilichurl camp, both fighting for ten minutes,
    then `time shift +8h`, 20 s, `time reset` and five more minutes; the host world's
    `world stats` lines keep near 600 ticks a minute and the host's ping stays under a second.
- `src/avatar_route.rs`: `PointArrayMove`, `move_avatar_by_point_array` (official
  `internalMoveAvatarByPointArray`: a lead point facing each array point, the script speed over
  each point's velocity, `AvatarFollowRouteNotify` to the avatar's viewers at the scene time).
  - [ ] **In-game:** reach a quest step whose script calls `MoveAvatarByPointArray`; the avatar
    travels along the path facing its way with its effect and ends at the last point, and a
    co-op partner sees the same movement.
- `src/climate.rs`: `climate_area_type` and `modify_climate_area` (official
  `getClimateTypeByClimateAreaId` and `modifyClimateAreaType`) over 017's climate area types and
  the scene's `WeatherAreas` climate state; type 0 closes an area. `climate_area_at` (official
  `getClimateAreaIdByPos`) and the `ClimateMeter` (official `PlayerBasicComp`'s climate meter:
  1 s tick, `update_climate`, `server_buffs`), behind `[game.world] climate_meter`, emitting
  `ClimateChanged` for the game's props and team buffs, then `ClimateAreaChanged` on a new area
  id (official `ChangeClimateAreaEvent`). A full meter whose type and area type
  are both trans climates (official `isTransClimate`: `TransClimate`, `TsurumiMist`,
  `TsurumiRegionalMist`) resets and emits `ClimateMeterFull` with official
  `getTransClimateEnterSceneReason`'s reason; `trans_target` picks the unlocked trans point
  nearest on the plane, else the first listed (official `checkTransferPlayerOnTransClimateFull`).
  `ClimateResistHook` (world-ability's resist sum, `ResistQuery`) scales each rise and fade;
  `change_climate_meter` and `reset_climate_meter` (official `changeCurClimateMeter` and
  `resetCurClimateMeter`) move the meter for 045's climate actions.
  - [x] **In-game:** with `climate_meter = true`, walk into Dragonspine's cold; the meter fills
    and the cold debuff shows, then the second debuff once full.
  - [x] **In-game:** with `climate_meter = true`, walk out of the cold; after the damping second
    the meter drains and the debuffs drop.
  - [x] **In-game:** with `climate_meter = true`, walk into one of scene 3's trans climate areas
    (climate area 4 or 5, `TransClimate`, or 7, `TsurumiMist`) and stay; once the meter fills
    the player is moved to the nearest unlocked trans point of that area with enter reason 73
    (75 in area 7), and the meter starts again from empty.
  - [ ] **In-game:** with `climate_meter = true`, run a group that closes the climate area the
    player stands in (`CloseClimateArea`); the area buff and the meter's type change at once.
- `src/climate_rates.rs`: `JsonClimateType` and `ClimateRates`, the meter's rates and buffs per
  climate type, copied from the 7.2 client's `ConfigClimate` in one place until the pack loads it.
- `src/config.rs`: `WorldSceneConfig` and `SpeedCheckConfig`, the `[game.world]` switches.
- `src/cutscene.rs`: `play_cut_scene` (`CutSceneBeginNotify`), `CutSceneWait` on the scene with
  its timer, the `CutSceneFinishNotify` handler, `player_left` from `leave_scene`,
  `player_entered` from the init finish (replays for the last one waited on), and the end
  (`CutSceneEndNotify`, `CutSceneEnded` with its `CutSceneOutcome`).
  - [ ] **In-game:** at level 25 enter dungeon 2020 (Stormterror, door at scene 3 point 38,
    `tp 2658 303 123 3`) and walk into the 20 m region of group 220025001 around x 11, z 74;
    cutscene 200201 plays with its 60 s wait, and when it ends the group spawns Stormterror.
    (Group 199002050's worktop in scene 9 is `dynamic_load` and nothing in 7.2 registers it.)
  - [ ] **In-game:** start that cutscene and, while it plays, `tp 11 2 74 20025`; after the short
    loading screen the cutscene plays again, and its end still spawns Stormterror.
- `src/enter/burst.rs`: `scene_init_burst`, the `SceneInitFinishReq` notifies in AstaPS's order;
  a full entry asks the `entry_avatar_rows` hooks for each field avatar after the game time.
  - [ ] **In-game:** at scene 3 point 1476 (`tp -141 1331 10077 3`), run
    `quest accept 7513607 --force` and `quest finish 7513607` (its exec changes to level tag
    137), then relog; the scene loads with tag 137's look, not the default
    (`LevelTagDataNotify` in the burst).
  - [ ] **In-game:** log in with a team holding a Hexenzirkel member and one holding a moonsign
    character; the team counter shows on the party bar (the two counter notifies after row 14).
  - [ ] **In-game:** offer oculi at Mondstadt's Statue of the Seven until it reaches level 2
    (unlocks scene 3 force 1), then relog in Mondstadt; the burst's `SceneForceUnlockNotify`
    lists force 1 with `is_add` unset, and the wind current that level unlocks is still up.
- `src/enter/dest.rs`: `TransferDest`, `TransferReason` (with official's three trans climate
  reasons and the home scene jump), `resolve` to a scene and position (a
  dummy point through `SceneDummyPoints`; a `Resume` whose saved scene is of the other world
  kind, as a save made in a home, goes to `prev_*`, else the main scene; a `prev_*` of the
  other world kind is skipped, so a relogin inside the own home stays there, as official
  `reloginInHomeWorld`), `enter_type` (the own big world from the own home is `ENTER_JUMP`, from
  elsewhere `ENTER_BACK`, as official `jumpToScene`), `TransferReason::from_code`,
  `CrossWorldDest`.
  - [x] **In-game:** enter the own home from the teapot, then leave it to a waypoint in Teyvat
    from the map; both loading screens clear and the avatar stands on the chosen waypoint (in
    with `EnterHome` 64, out with `TransPoint` 42 and `ENTER_JUMP`, as official, 033).
  - [x] **In-game:** walk somewhere, force-close the client, relaunch it and log in within two
    minutes; the avatar stands where it was, and doing it again from a second spot lands on that
    second spot, not the first (`Resume` reads the live last valid position).
  - [x] **In-game:** enter the own home from the teapot, walk a few steps and relog from the
    console within the reconnect hold; the login completes in the home where the avatar stood,
    with no -1-4302 error.
  - [x] **In-game:** enter the own home from the teapot, log out and log in after the reconnect
    hold ends; the avatar stands at the Teyvat spot it entered the home from.
- `src/enter/handlers.rs`: The four handshake handlers, `EnterSceneReadyReq` to
  `PostEnterSceneReq`; done puts the current avatar back on the destination (official
  `enterSceneDone`), undoing a stale client move read since init finish.
  - [x] **In-game:** more than five minutes after server start, open char amusement 5099 and run
    `actdungeon amusement 1`; after the stage intro the avatar lands in the football room near
    (200, 0, 199) of scene 51008 and its goals appear, instead of falling from (400, 400).
  - [x] **In-game:** log in with an existing account; the loading screen clears, the avatar stands
    at its saved position with the party bar showing the team, and the time of day matches the
    clock menu.
  - [x] **In-game:** log in with a fresh account after the born flow; the avatar appears at the
    scene's born position.
  - [ ] **In-game:** teleport to a waypoint in the same map, then to one in another map (Enkanomiya
    or the Chasm underground); both loading screens clear on the chosen waypoint.
  - [ ] **In-game:** after each of the above, the party bar and the own avatar show before other
    entities pop in, and no step of the loading screen hangs (the handshake and burst order).
  - [x] **In-game:** in co-op, the host teleports to a waypoint in the same map; on both clients the
    host's avatar shows at the waypoint once, switching characters still works, and no duplicate
    of the old avatar stays behind (ids kept, short burst).
  - [x] **In-game:** log in and wait out the loading screen; the sky shows ordinary weather
    afterwards (`SceneAreaWeatherNotify` at done, empty while no weather area is set).
- `src/enter/membership.rs`: `ScenePresence`, `join_scene` (its `InfoHooks::joining` hooks run
  before the field is placed from `ActiveTeam`, its `joined` hooks last, then the field's current
  avatar follows any `ActiveTeam` change they made),
  `leave_scene` (drops `GroupVisionTypes`, official's new view per scene, runs the
  `player_leaving` hooks once the avatars disappear), `leave_world` (the
  rest get `WorldPlayerInfoNotify`, then `SceneTeamUpdateNotify` without the leaver), weapon id
  reservation.
  - [x] **In-game:** in co-op, the guest leaves; the guest's avatar vanishes at once.
  - [x] **In-game:** with two 7.2 clients, B kicks A, then A joins again and returns to its own
    world; each time B's party list drops A's avatars at once.
- `src/enter/mod.rs`: Enter module list and re-exports.
- `src/enter/notify.rs`: `PlayerEnterSceneNotify`; `dungeon_id` from `InfoHooks::dungeon_id` on
  the destination scene for every enter into it, else the destination's.
  - [x] **In-game:** Domain 5008 from `tp 1699 257 -666 3` (godmode on, `killall all` per wave);
    after the challenge, `tp 0 1 -67 40508`, press F at the statue; the resin dialog opens and
    claiming grants the drop and takes 20 resin.
- `src/enter/points.rs`: `check_point_reach` (any point of the scene's point file), `announce_point_unlock`, and the team revive spot:
  `TeamDeath`, `is_no_hurt_die`, `ReviveOverride` with `ReviveSlot`, `nearest_point` and
  `revive_destination` (official `findRebornPositionRotation`, no quest rewind; any `NORMAL` or
  `TOWER` trans point, `DungeonEntry` included, unlocked by its config or the player).
  - [ ] **In-game:** unlock a waypoint, let the whole team die near it and press revive; the team
    revives on that waypoint.
  - [ ] **In-game:** walk up to a locked waypoint and unlock it; the unlock animation plays and the
    waypoint is usable from the map at once.
- `src/enter/state.rs`: `EnterToken`, `EnterState`, `EnterStep`, `advance`, `EnterError`.
- `src/enter/transfer.rs`: `Entering`, `LeavingWorld`, `begin_transfer` (`FAIL` once an
  `InfoHooks::may_enter` hook refuses the destination scene), `can_transfer_replacing` and
  `begin_transfer_replacing` (an entry whose notify the client never answered is replaced, a
  refusal keeps it), `begin_login_enter`,
  `begin_arrival` (its `ArrivalFrom`: the own home or elsewhere), `jump_in_place`, the transfer
  guards, `set_return_location`.
  - [x] **In-game:** a guest joins a host standing in the open world; the host's screen shows a
    short loading screen and the host stays on the same spot facing the same way afterwards
    (`jump_in_place`).
  - [x] **In-game:** close the client during a waypoint's loading screen and log in again; the
    loading screen clears and the avatar stands where it was (a relogin replaces the entry).
- `src/entity.rs`: Base components (`Transform`, `Motion`, `EntityKind` and others),
  `spawn_entities` and `despawn_entities` with their appear and disappear batches (an avatar
  runs `InfoHooks::avatar_entered` once it gains `InScene`, before any appear, and
  `InfoHooks::avatar_left` before it loses it; any other entity runs `InfoHooks::leaving` before
  its disappear), and their `_except` forms that leave one viewer's notify out.
- `src/error.rs`: `SceneError` (tag and level tag refusals included) and its retcodes, pinned
  against the protocol's numbers.
- `src/events.rs`: `GameTimeChanged`, `GameHourPassed`, `LeftQuestSceneRange`,
  `AvatarOutOfBounds`, `SpeedKick`, `WorldFullKick`, `WorldAreaEntered`, `SceneTagChanged`, `LevelTagChanged`, `CutSceneEnded`,
  `WorldSceneListSent`, `ClimateChanged`, `ClimateAreaChanged`, `ClimateMeterFull`, and the enter and team events (`EnteredScene`, `TransferFinished` and
  others).
- `src/ids.rs`: `EntityIdAlloc` (one counter per scene, rewind with skip), `InScene` and its
  `EntityIndex` hooks, `entity_by_id` (the 7.2 client's `SCENE_ENTITY_ID` names the scene root),
  `CLIENT_ID_BIT` (the top bit the 7.2 client sets on its own ids) and `unmarked`, which
  `spawn_entities` reads the category through (`holds_index` counts an index with the bit too),
  `AreaId`, `WeatherAreaId`, `SceneTagId`, `LevelTagId`.
  - [x] **In-game:** hurt an avatar and eat a Sweet Madame (its heal hangs off the scene entity);
    the HP bar rises and the server log has no "has no ability instance" line.
- `src/info.rs`: `InfoHooks` (entity, avatar, team, mp level, spawned, avatar entered and left,
  the full entry's per-avatar rows, `player_leaving`, `leaving`, scene `despawning`, `may_enter`,
  `joining`, `joined`, `dungeon_id` and `movable` hooks), `build_entity_info`, `ShownLook` and the avatar costume notify,
  `ShownResonances` and `sync_team_resonance` (the scene team resent when an on-field avatar's
  `team_resonance_list` changes).
  - [x] **In-game:** in co-op, the host changes the on-field avatar's costume; the guest sees
    the new costume on that avatar at once, without a relog.
  - [x] **In-game:** open the dressing room for an avatar that is not on the field and wear one
    of its outfits; the dressing room does not hang, the outfit shows as worn, and the avatar
    wears it once switched in.
  - [x] **In-game:** with a team of four holding one Pyro avatar, swap a second Pyro in, then
    out; the Pyro resonance shows at once and goes at once, without another team change.
- `src/invoke.rs`: `CombatInvocationsNotify` handler, `CombatInvokeRoutes`, `InvokeVerdict`
  (`Withhold` lets the later handlers run but forwards nothing), `official_forward`
  (the authority table), `controls`, `recipients`, `forward_rule`, `plan_forwards`,
  `group_receivers`; a golden test that a 7.2 hit's unknown fields echo back byte for byte.
  - [ ] **In-game:** use the Anemo Traveler's elemental skill on a hilichurl; Anemo particles
    drop, each adds 3 energy, and the burst becomes usable.
- `src/kind.rs`: `SceneKind` with its `sight` mode and `is_player_scene`, `SceneLifetime`, the scene
  kind markers.
- `src/lib.rs`: Module list, `PLUGIN` and `BIG_WORLD_MAIN_SCENE`.
- `src/location.rs`: `PlayerLocation`, `SavedPresence`, `QuestSceneRanges`, the 5 s location
  broadcast and its world and scene builders.
- `src/movement.rs`: Entity move (a 7.2 `LAND_SPEED` landing, which has no position, and the
  `NOTIFY` and `FIGHT` moves are withheld, never dropped), sync transform and forced position
  handlers, the
  `EntityForceSyncReq` handler (official `onEntityForceSyncReq`: the current avatar, or a
  non-avatar every `InfoHooks::movable` allows, controlled by the sender under
  `strict_force_sync`; its motion, then its room in a room scene; out of the layout fails, and
  for the avatar reports `AvatarOutOfBounds`),
  `place_player`,
  `set_last_valid` (the script `UpdatePlayerValidPos` checks), `AvatarOutOfBounds` for an own
  avatar's move out of the layout or to `die_y` and below (official `Avatar::checkPosition`, the
  team killed in world-combat; none during a transfer), the speed drag-back, the official speed check (`MoveType`,
  `speed_step`, `SpeedSamples`, `over_limit`), `valid_pos` and `valid_rot` (official
  `isPosValid` and `isValidRot`).
  - [ ] **In-game:** log in and walk, sprint, climb and glide for two minutes; no
    rubber-banding, and after a relog the avatar stands where it stopped.
  - [x] **In-game:** in co-op, the partner walks around; their avatar moves smoothly on this
    client with no jumps.
  - [ ] **In-game:** with `[game.world.speed_check] enforce = true`, sprint, swim, glide and
    dash a Waverider for two minutes; no drag-back happens and the log shows no over-limit line.
  - [ ] **In-game:** with `enforce = true` and a pack whose `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`
    limits are 1, sprint; the avatar snaps back to where it stood, and walking slowly afterwards
    is accepted with no second snap.
  - [ ] **In-game:** in quest 370 step 37005, walk into room 100402 of scene 1004; the lyre gadget
    the client creates there (70300059) stays, and the gate log shows `EntityForceSyncRsp` with
    retcode 0 and no `SceneEntityDisappearNotify` for it.
  - [ ] **In-game:** in Enkanomiya (scene 5, `die_y` 105), jump off a platform's edge into the
    void; once the avatar drops below y 105 the whole team dies, and after the death animation
    it stands back at its last ground position with a tenth of its max HP less.
- `src/peer.rs`: `Peer`, `Peers`, `assign_peer`, `release_peer`, `host_peer`, `peer_of`.
- `src/persist.rs`: `PRESENCE` and `OWNED_WORLD` persist entries; a transient dungeon's tag ops
  are never saved.
- `src/players.rs`: World and scene player lists: `WorldPlayerInfoNotify`,
  `ScenePlayerInfoNotify`, `HostPlayerNotify`.
- `src/plugin.rs`: `PLUGIN`: world init, timers, handlers, player hooks, persist entries;
  `BIG_WORLD_MAIN_SCENE`, scene 3, which the game seam also reads.
- `src/proto.rs`: Generated `open_shen.world_scene` messages.
- `src/scene.rs`: `SceneRoot`, `SceneStamp` (begin time and transaction), `SceneIndex`,
  `SceneLayout(s)` (`contains`: the rectangle, edges in, and above `die_y`), `SceneDummyPoints` and `dummy_point`, `get_or_spawn_scene` (kind from the
  scene row) and `get_or_spawn_scene_of_kind` (inits the scene's weather areas),
  `despawn_scene` (runs the `despawning` hooks first, then drops a transient dungeon's tag ops),
  `players_in_scene`.
- `src/tags.rs`: `TagOp`, `SceneTagOp`, `active_scene_tags`, `apply_tag_ops`, `record_tag_op`,
  `scene_tags_reachable` (official `addSceneTag`'s lookup: a transient dungeon only while the
  owner is in it, a persistent one only once it has an `OwnedWorld.scenes` record),
  `set_scene_tag` and `change_level_tag` (only the target's series subgroup gives way, a tag in
  no series removes none, and only the new tag's scene tag lists apply) with their
  `SceneDataNotify` and `LevelTagDataNotify`, `current_level_tags` (the changed tags plus each
  untouched subgroup's initial tag), and the terrain reload (each scene player jumps in place)
  after an op on a tag without `isSkipLoading`; `change_level_tag_jumping` with a `TerrainJump`
  (official `LevelTagChangeParam`) reloads the level tag's scene when the tag adds or removes a
  scene tag there, even a skip-loading one, the n-th player to the n-th spot with the jump's
  rotation.
  - [ ] **In-game:** log in with a fresh account and open the map; every map layer a fresh
    official account shows is there, those of default tags with a cond included.
  - [ ] **In-game:** with `leveltag 2 @<uid>` (official GM `LEVEL_TAG CHANGE`), switch the scene 5
    level tag from day (1) to night (2); the scene reloads in night lighting.
  - [ ] **In-game:** at scene 3 point 1476 (`tp -141 1331 10077 3`), run
    `quest accept 7513607 --force` and `quest finish 7513607`, whose exec changes to level tag
    137 `5_2_TKC_02` (in no series); scene tag 1499 comes on (1517 is on by default), 1498
    and 1500 go off with no terrain reload, point 1476 unlocks, and no other level tag is
    dropped from `LevelTagDataNotify`. Its dynamic group 133508481 has no script in the 7.2 pack.
  - [ ] **In-game:** in scene 3, finish sub quest 7213402 (its finish adds scene tag 111
    `Ruinup`, which loads); a short loading screen plays, the avatar stands on the same spot
    facing the same way, and the changed terrain shows without a relog.
- `src/team/entities.rs`: `TeamEntity`, `MpLevelEntity` and their spawns.
- `src/team/mod.rs`: `OnField`, `CurrentAvatar`, `current_avatar`, `on_field`,
  `allowed_avatars`, `field_avatars`, `sync_scene_team` (switches and member changes),
  `grown_field` and `grow_field` (a field cut for co-op grows back once a player has left),
  `resized_field` and `resize_fields` (every other field in the scene cut to the player count on
  an entry), `Unentered` and `field_players` (the count every field size reads, a guest on its
  way in left out until its `join_scene` succeeds), `field_players_counting` (that count with the
  asking player itself counted, for its own share).
  - [x] **In-game:** switch characters with the number keys ten times quickly; each switch shows
    the swap effect and the party bar highlights the new character every time.
  - [x] **In-game:** change the party in the party setup screen; the field avatar is the one the
    client names (kept if still in the party, else the avatar that took its slot), the party bar
    lists the new members, and only a scene team update follows, no reload or replace pair.
  - [ ] **In-game:** with a trial avatar leading, finish the quest step that removes it; the
    party bar loses the trial slot.
  - [ ] **In-game:** with four in the party, start Chasing Shadows (main 20101) and enter the Fatui
    hideout (dungeon 1009, scene 20023); Diluc joins as a fifth, trial slot and no one leaves.
  - [x] **In-game:** in co-op, the guest joins; the host's party bar shrinks to two, both players
    see each other's avatars and names, and switching on either side shows on the other.
  - [x] **In-game:** in co-op, the host changes the party in the party setup screen so a different
    character leads; on the guest's client the host's old avatar disappears and the new lead
    stands in its place.
  - [x] **In-game:** with B alone in its still-multiplayer world after a guest left, A joins
    again; B's party bar drops to two avatars at A's arrival.
  - [ ] **In-game:** B alone with four in the party accepts A, then teleports to a waypoint while
    A is still on the loading screen; B's party bar keeps four. A's client is then killed on the
    loading screen; after its two minute hold B's party bar still shows four.
- `src/team/notify.rs`: `SceneTeamUpdateNotify` (`is_in_mp` and the avatar infos while a guest
  is in the world or its host is away, official `SceneTeam::isInMpMode`; the scene avatar info
  carries the owner's peer, as official `Avatar::toClient`), `PlayerEnterSceneInfoNotify`, and the
  per-receiver `SyncTeamEntityNotify` builders.
  - [x] **In-game:** in co-op, host or guest, open Party Setup and swap in an avatar not used this
    session; within a second the gate shows a `ClientAbilityChangeNotify` of several KB for its
    entity id, and once switched in its skill shows the cooldown ring (Noelle: the shield too).
- `src/testing.rs`: Test harness: a world from the real plugin, players, avatars, outbox reads.
- `src/time.rs`: Game clock (one game minute per second), lock, pause, `set_game_time`,
  `force_set_game_time` and `skip_game_time` (with `PlayerGameTimeByLuaNotify`), `ChangeGameTimeReq`,
  the 7.2 wait-until clock's `ClientSetGameTimeReq`, the hour timer and the 10 s time sync, and a new
  owner's `FirstLogin` clock at `CONST_VALUE_INIT_GAME_TIME` (07:18 in 7.2), with game time and
  weather locked.
  - [ ] **In-game:** on a fresh account, after the opening cutscene and the name pick, the sky
    shows morning and the clock menu reads about 07:18; it stays there until Act I's 357.
  - [ ] **In-game:** past Act I's 357, open the clock menu in Mondstadt (scene 3), wait until
    18:00; the sky turns to evening and the clock reads 18:00 afterwards.
  - [x] **In-game:** set the time to 18:00 from the clock menu; the sky turns to evening and
    the menu shows the new time after reopening it.
  - [ ] **In-game:** in co-op, the host sets the time to 18:00; the guest's sky turns to evening
    too and stays there past the next 10 s sync (owner's uid in `PlayerGameTimeNotify`).
- `src/weather.rs`: `ClimateType`, `lock_weather`, the scene's open and closed `WeatherAreas`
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
  - [ ] **In-game:** in scene 3 walk from x -3034, z -4300 south past z -4390; the sunny sky of
    weather area 3084 turns to area 3048's mist within a load cell past the line and back on
    walking north, with no reload (no script or quest exec toggles either area).
- `src/world.rs`: `WorldState`, `WorldMode`, `OwnedWorld`, `OwnedScene`, `WorldRoot`,
  `set_mode`, the `WorldDataNotify` prop keys, `notify_mp_mode` and `notify_world_players`.
