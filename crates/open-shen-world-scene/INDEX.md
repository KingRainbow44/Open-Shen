# Index of `open-shen-world-scene/`

World state and scenes for one world task: entity ids, spawn and despawn, peers and authority,
the combat invocation router, movement and its speed check, game time and the two save parts.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_scene` with `InternalBuild`.
- `proto/save.proto`: Save parts `ScenePresenceCompBin` and `OwnedWorldCompBin`; pinned by
  `proto/schema.lock`.
- `src/aoi/mod.rs`: `viewers_of`, every player in the entity's scene until the sight grid lands.
- `src/area.rs`: `CurrentArea` and the `SceneUnlockFacts` cached fact.
- `src/authority.rs`: `Authority`, `AuthorityRule` (owner, viewer, host), `refresh_authority`
  with one `EntityAuthorityChangeNotify` per scene.
  - [ ] **In-game:** in co-op, approach a hilichurl camp with the guest first, then walk the
    host in and the guest away; the monsters keep fighting without freezing or snapping back.
- `src/config.rs`: `WorldSceneConfig` and `SpeedCheckConfig`, the `[game.world]` switches.
- `src/enter/membership.rs`: `ScenePresence`, a player's scene membership.
- `src/entity.rs`: Base components (`Transform`, `Motion`, `EntityKind` and others),
  `spawn_entities` and `despawn_entities` with their appear and disappear batches.
- `src/error.rs`: `SceneError` and its retcodes, pinned against the protocol's numbers.
- `src/events.rs`: `GameTimeChanged`, `GameHourPassed`, `LeftQuestSceneRange`, `SpeedKick`,
  `WorldFullKick`.
- `src/ids.rs`: `EntityIdAlloc` (one counter per scene, rewind with skip), `InScene` and its
  `EntityIndex` hooks, `entity_by_id`, `AreaId`, `SceneTagId`, `LevelTagId`.
- `src/info.rs`: `InfoHooks`, `build_entity_info`, `ShownLook` and the avatar costume notify.
  - [ ] **In-game:** in co-op, the host changes the on-field avatar's costume; the guest sees
    the new costume on that avatar at once, without a relog.
- `src/invoke.rs`: `CombatInvocationsNotify` handler, `CombatInvokeRoutes`, `official_forward`
  (the authority table), `recipients`, `forward_rule`, `plan_forwards`.
- `src/kind.rs`: `SceneKind`, `SceneLifetime`, the scene kind markers.
- `src/lib.rs`: Module list and `PLUGIN`.
- `src/location.rs`: `PlayerLocation`, `SavedPresence`, `QuestSceneRanges`, the 5 s location
  broadcast.
- `src/movement.rs`: Entity move, sync transform and forced position handlers, `place_player`,
  bounds and speed drag-backs, the official speed check (`MoveType`, `speed_step`,
  `SpeedSamples`, `over_limit`).
  - [ ] **In-game:** log in and walk, sprint, climb and glide for two minutes; no
    rubber-banding, and after a relog the avatar stands where it stopped.
  - [ ] **In-game:** in co-op, the partner walks around; their avatar moves smoothly on this
    client with no jumps.
  - [ ] **In-game:** with `[game.world.speed_check] enforce = true`, sprint, swim, glide and
    dash a Waverider for two minutes; no drag-back happens and the log shows no over-limit line.
  - [ ] **In-game:** with `enforce = true` and a pack whose `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`
    limits are 1, sprint; the avatar snaps back to where it stood, and walking slowly afterwards
    is accepted with no second snap.
- `src/peer.rs`: `Peer`, `Peers`, `assign_peer`, `release_peer`, `host_peer`, `peer_of`.
- `src/persist.rs`: `PRESENCE` and `OWNED_WORLD` persist entries.
- `src/plugin.rs`: `PLUGIN`: world init, timers, handlers, player hooks, persist entries.
- `src/proto.rs`: Generated `open_shen.world_scene` messages.
- `src/scene.rs`: `SceneRoot`, `SceneIndex`, `SceneLayout(s)`, `get_or_spawn_scene_of_kind`,
  `despawn_scene`, `players_in_scene`.
- `src/tags.rs`: `TagOp`, `SceneTagOp`, `apply_tag_ops`, `record_tag_op`.
- `src/testing.rs`: Test harness: a world from the real plugin, players, avatars, outbox reads.
- `src/time.rs`: Game clock (one game minute per second), lock, pause, `set_game_time`,
  `ChangeGameTimeReq`, the hour timer and the 10 s time sync.
  - [ ] **In-game:** set the time to 18:00 from the clock menu; the sky turns to evening and
    the menu shows the new time after reopening it.
- `src/weather.rs`: `WeatherLock` and `lock_weather`.
- `src/world.rs`: `WorldState`, `WorldMode`, `OwnedWorld`, `OwnedScene`, `WorldRoot`,
  `set_mode`.
