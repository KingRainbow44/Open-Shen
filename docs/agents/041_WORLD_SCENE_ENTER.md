# Human - World Scene Enter

"World / player / features"

"One entity, components from both sides"

"One task per world"

"In the host's world task"

"Official transfer"

"Drain to fixpoint after each handler"

"Pure logic, outbox + events"

"Gate decodes"

"World first"

---

# Agent - World Scene Enter

## Scope

The scene-entry half of `crates/open-shen-world-scene` (`src/enter/`, `src/team/`,
`src/players.rs`): the enter-scene state machine from `PlayerEnterSceneNotify` with its token
through `EnterSceneReadyReq`, `SceneInitFinishReq` and its burst, `EnterSceneDoneReq` and
`PostEnterSceneReq`; transfers between points and scenes inside one world, and the hand-off of
transfers that leave the world; joining and leaving a scene and a world; the scene team (on-field
markers on the shared avatar entity, the team entity, the mp level entity, avatar switching and
co-op team sizes); world and scene player lists for co-op peers; trans point reach checks;
revive destinations; and moving a player's avatar along a scene point array.

Left to other plans: ids, spawn, authority, time, tags, weather (039); views and load anchors
(040); the login sequence that calls `begin_login_enter` (031); co-op apply and join, cross-world
moves and home visits, which call `begin_arrival` (033); handlers that cross the seam:
`SceneTransToPointReq`, `UnlockTransPointReq`, `ChangeAvatarReq`, `SetUpAvatarTeamReq`,
`WorldPlayerReviveReq` (032, calling the functions below); HP restore on revive and life state
(043); ability blocks in the burst (044); dungeon entry, dungeon revive points and dungeon scene
teams (050); the play team entity contents (051); home scenes (052).

## Depends on

- 039_WORLD_SCENE_CORE: `SceneKind`, `SceneRoot`, `get_or_spawn_scene`, `despawn_scene`,
  `SceneLayouts`, `WorldState`, `WorldMode`, `OwnedWorld`, `OwnedScene`, `SceneLocation`,
  `EntityIdAlloc`, `InScene`, `Transform`, `Motion`, `PlayerOwned`, `VisionContext`,
  `spawn_entities`, `despawn_entities`, `InfoHooks`, `build_entity_info`, `Peer`, `host_peer`,
  `release_peer`, `Authority`, `AuthorityRule`, `refresh_authority`, `PlayerLocation`,
  `SavedPresence`, `active_scene_tags`, `weather_notify`, `game_minutes`, `SceneError`.
- 040_WORLD_SCENE_AOI: `Visibility`, `activate_view`, `reset_view`, `set_anchor`, `LoadAnchor`,
  `PlayerView`, `viewers_of`.
- 020_ECS_CORE: prelude, `PlayerUid`, `ObjectGuid`, `PlayerIndex`, `Outbox`, `Recipient`, `emit`,
  `WorldRng`, `WallClock`, `WorldOwner`, `WorldKind`, `HandlerCtx`, `Registrar::on_request`,
  `PlayerPhase`, seam components `ActiveTeam`, `Avatar`, `AvatarSceneInfo`, `Equipment`,
  `PlayerCard`, `WorldLevel`.
- 003_TYPES: `Uid`, `PeerId`, `SceneId`, `PointId`, `DungeonId`, `Vec3`, `EntityCategory`,
  `PlayerDieType`, `Retcode` (adds `ENTER_SCENE_TOKEN_INVALID`, `IN_TRANSFER`,
  `CUR_SCENE_IS_NULL`, `POINT_TOO_FAR`, `INVALID_SCENE_ID`, as 039 lists).
- 017_RESOURCES_TABLES: `ScenePoints`, `ScenePoint` with `$type` variants `SceneTransPoint`,
  `VirtualTransPoint`, `PersonalSceneJumpPoint`, `DungeonEntry`, `DungeonExit`, fields `pos`,
  `rot`, `tran_pos`, `tran_rot`, `tran_scene_id`, `point_type` (`type`) and `unlocked`. Variant
  and field names assumed from the pack shape; reconcile with 017.
- 031_GAME_LOGIN_SAVE: calls `enter::begin_login_enter(world, player, LoginEnter { kind })`.
  031 passes its own `LoginKind`; this plan defines `LoginEnterKind` here (a world crate cannot
  name the game's types), and the game maps it. 031's `LoginKind::Transfer` becomes `begin_arrival`. 031 maps `LoginKind` to
  `LoginEnter` (reported, see 031).
- 032_GAME_SEAM: assumed names kept: `enter::can_transfer(&World, Entity)`,
  `enter::begin_transfer(&mut World, Entity, TransferDest, TransferReason)`,
  `can_change_equip`, `can_change_team`, events `EnteredScene`, `LeftScene`,
  `TransPointUnlocked`. `TransferPlayer` lives in player-core, which cannot name `TransferDest`;
  its executor in 032 maps player-core's destination to `TransferDest` (reconcile there). 032's
  `ChangeAvatarReq` order says the scene team "sends `SceneTeamUpdateNotify`" on a switch; this
  plan sends it only when the team's members change, and then with no replace pair (below;
  057's team change order still lists the pair, reported).
- 033_GAME_COOP_TRANSFER: must subscribe to `CrossWorldTransfer` and call `begin_arrival` after
  `restore_player` in the target world (reported, see 033). It calls `is_entering`,
  `in_own_main_world` and `in_dungeon` (below), `jump_in_place` for the host when the first guest
  arrives, and `set_return_location` before a cross-world
  move into the player's own big world, whose `Resume` arrival then lands there. Its
  `coop_reason` maps its reasons onto `TransferReason` (`TeamJoin`, `TeamBack`, `EnterHome`, and
  a cross-world move's own reason, decoded with `TransferReason::from_code`).
- 039_WORLD_SCENE_CORE also gives `SceneUnlockFacts` (burst rows 4 and 5) and `SpeedSamples`.
- 053_SCRIPT_LIB: binds `MoveAvatarByPointArray` and `MoveAvatarByPointArrayWithTemplate` to
  `move_avatar_by_point_array` (M5), reading `speed` from the param table.
- 017_RESOURCES_TABLES and 018_RESOURCE_PACK: the scene point array table `ScenePointArrays`
  (017), built by 018 from `BinOutput/Scene/PointArray`.
- 043_WORLD_COMBAT_DAMAGE: the team's last die type and `isRevivableAfterAllDead`, passed to
  `revive_destination` as `TeamDeath` by 032's revive transaction.

## Design

### Module layout

```
src/enter/mod.rs        register, re-exports
src/enter/state.rs      EnterToken, EnterState, EnterStep, EnterError, advance
src/enter/dest.rs       TransferDest, TransferReason, Destination, Resolved, resolve, enter_type
src/enter/transfer.rs   Entering, can_transfer, begin_transfer, begin_login_enter, begin_arrival,
                        jump_in_place, is_entering, in_own_main_world, in_dungeon,
                        set_return_location
src/enter/notify.rs     player_enter_scene_notify
src/enter/handlers.rs   the four request handlers
src/enter/membership.rs ScenePresence, join_scene, leave_scene, leave_world, take_off_field
src/enter/burst.rs      scene_init_burst
src/enter/points.rs     check_point_reach, announce_point_unlock, revive_destination, nearest_point
src/team/mod.rs         OnField, CurrentAvatar, TeamOverride, allowed_avatars, field_avatars,
                        grown_field, grow_field, resized_field, resize_fields, sync_scene_team
src/team/entities.rs    TeamEntity, MpLevelEntity, spawn_team_entity, ensure_mp_level
src/team/notify.rs      scene_team_update, player_enter_scene_info, sync_team_entity
src/players.rs          world_player_info, scene_player_info, host_player
src/avatar_route.rs     PointArrayMove, move_avatar_by_point_array
```

### Presence

```rust
/// The player is a member of this scene: from SceneInitFinishReq until it leaves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenePresence { pub scene: Entity, pub scene_id: SceneId, pub kind: SceneKind }

/// A transfer in progress: from PlayerEnterSceneNotify until PostEnterSceneReq.
#[derive(Component, Debug)]
pub struct Entering {
    pub token: EnterToken,
    pub state: EnterState,
    pub dest: Destination,
    pub reason: TransferReason,
    pub enter_type: EnterType,
    pub origin: Origin,
    pub vision: VisionContext,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    Login(LoginEnterKind),
    Arrival(ArrivalFrom),
    InWorld { scene_id: SceneId, pos: Vec3, same_scene: SameScene },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameScene { Yes, No }
```

A player can hold both: during a transfer it keeps `ScenePresence` of the old scene until
`EnterSceneReadyReq`, and gets the new one at `SceneInitFinishReq`. A same-scene transfer keeps
its `ScenePresence` throughout (below).

### State machine (`state.rs`)

Official states: `ENTER_SCENE_NONE`, `NOTIFY`, `READY`, `INIT`, `DONE`, `POST`
(hk4e-sources `Player::enterSceneReady` and siblings). `NONE` and `POST` both mean "no transfer"
here and are the absence of `Entering`.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnterToken(pub u32);

impl EnterToken {
    /// Uniform in 1000..=99999 (AstaPS's range), never equal to `previous` (agent).
    pub fn generate(rng: &mut WorldRng, previous: Option<EnterToken>) -> Self;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterState { Notified, Ready, Initialized, Done }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterStep { Ready, InitFinish, Done, Post }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advanced { To(EnterState), Finished }

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EnterError {
    #[error("enter token {got} does not match {expected:?}")]
    TokenMismatch { expected: EnterToken, got: u32 },
    #[error("{step:?} is not valid in state {state:?}")]
    OutOfOrder { state: EnterState, step: EnterStep },
    #[error("no transfer in progress")]
    NotEntering,
}

impl EnterError {
    /// TokenMismatch -> ENTER_SCENE_TOKEN_INVALID (official 521); the rest -> FAIL.
    pub const fn retcode(self) -> Retcode;
}

/// Pure transition; the token is checked before the state, as the official handlers do.
pub fn advance(state: EnterState, token: EnterToken, step: EnterStep, got: u32)
    -> Result<Advanced, EnterError>;
```

```
Notified --Ready--> Ready --InitFinish--> Initialized --Done--> Done --Post--> Finished
any other (state, step) pair: OutOfOrder; token first: TokenMismatch
```

A failed step changes nothing and answers with the step's response carrying the error retcode and
the server's token (official behaviour). Repeating a step (a client retry) is `OutOfOrder`.

### Destinations (`dest.rs`)

```rust
#[derive(Clone, Debug, PartialEq)]
pub enum TransferDest {
    Point { scene_id: SceneId, point_id: PointId },
    Pos { scene_id: SceneId, pos: Vec3, rot: Option<Vec3> },
    Born { scene_id: SceneId },
    Dungeon { scene_id: SceneId, dungeon_id: DungeonId, at: Option<(Vec3, Vec3)> },   // 050
    /// A named dummy point of the scene (060's talk exec, through 059's `TransferToScenePoint`).
    DummyPoint { scene_id: SceneId, name: Arc<str> },
    /// The saved location: login, and returning to one's own world.
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferReason {
    Login, DungeonReviveOnWaypoint, DungeonEnter, DungeonQuit, Gm, QuestRollback, Revival,
    PersonalScene, TransPoint, ClientTransmit, ForceDragBack, TeamKick, TeamJoin, TeamBack, Lua,
    HostFromSingleToMp, AnchorPoint, ReloadTerrain, EnterHome, ExitHome, ChangeHomeModule,
    HomeSceneJump, TalkExec,
}

impl TransferReason {
    /// EnterReason wire codes: 1, 12, 13, 14, 21, 31, 32, 41, 42, 43, 44, 51, 52, 53, 56, 58, 60,
    /// 62, 64, 65, 66, 68, 78.
    pub const fn code(self) -> u32;
    /// The reason whose `code` this is; carries a cross-world move's reason across the gate.
    pub fn from_code(code: u32) -> Option<Self>;
    /// Vision for the arriving avatar (agent): Login, TeamJoin, TeamBack, TeamKick MEET, and
    /// ForceDragBack MEET (official `onForceDragBackTransferNotify`); Revival,
    /// DungeonReviveOnWaypoint REBORN; everything else TRANSPORT.
    pub const fn vision(self) -> VisionType;
}

// GalleryBack (official ENTER_REASON_GALLERY_BACK, 83, TRANSPORT): 051's BackRebornGalleryReq.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Destination { pub scene_id: SceneId, pub kind: SceneKind, pub pos: Vec3,
                         pub rot: Vec3, pub dungeon: Option<DungeonId> }

pub enum Resolved { Here(Destination), OtherWorld(CrossWorldDest) }

#[derive(Clone, Debug, PartialEq)]
pub struct CrossWorldDest { pub kind: WorldKind, pub owner: Uid, pub dest: TransferDest }

pub fn resolve(world: &World, player: Entity, dest: &TransferDest) -> Result<Resolved, Retcode>;
pub fn enter_type(origin: &Origin, to: SceneKind, own_world: OwnWorld) -> EnterType;   // pure

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnWorld { Yes, No }
```

`resolve`:

- `Point`: the scene's point table entry; `tran_pos` and `tran_rot` when present, else `pos` and
  `rot`; a `PersonalSceneJumpPoint` with `tran_scene_id` goes to that scene. No entry:
  `NOT_FOUND_CONFIG`.
- `Born`: the scene layout's `born_pos` and `born_rot`; no layout: `NOT_FOUND_CONFIG`.
- `DummyPoint`: the named entry of the scene's dummy point table (039's `SceneDummyPoints`, from
  `scene<s>_dummy_points.lua`), at its `pos` and `rot`. No such entry: `NOT_FOUND_CONFIG`.
- `Dungeon`: the one scene entity of that scene id in this world (039), at `at` or the layout's
  born position.
- `Resume` (own world only): `SavedPresence.cur_scene` (none: `WorldState.main_scene`). A dungeon
  is never resumed: the player goes to `prev_scene` at `prev_pos` (official dungeons return to
  the previous big-world point). The same holds while `resume_at_prev` is set (033's move from a
  home to a big-world point, through `set_return_location`). A `prev_scene` of the other world
  kind is skipped: a relogin inside the own home stays in its home scene, as official
  `reloginInHomeWorld` re-enters the current home scene, and the big-world point waits for the
  move out of the home. Otherwise the last valid position
  and rotation (official `Scene::getPlayerLocation`): live from `PlayerLocation` while the player
  is still in that scene, else from `OwnedScene.owner_location`; missing or outside the layout
  falls back to `Born` (agent).
- Every variant: the scene row must exist (`INVALID_SCENE_ID`) and its kind be supported
  (`FAIL`). A scene of the other world kind (home from a big world, or the reverse) resolves to
  `OtherWorld` with the world's owner (the player for its own home).

`enter_type` (agent, following Grasscutter's `World.transferPlayerToScene` and the official enum):

- `Arrival` into the own big world: `ENTER_JUMP` from the own home, else `ENTER_BACK`, whatever
  the reason (official `jumpToScene` reads `cur_world_owner_uid_`, the world being left).
- `Login` or any other `Arrival`: own world `ENTER_SELF` (home kinds `ENTER_SELF_HOME`), another's
  `ENTER_OTHER` (`ENTER_OTHER_HOME`).
- `InWorld`: into a dungeon from outside one `ENTER_DUNGEON`; the same scene `ENTER_GOTO`;
  otherwise `ENTER_JUMP`.

### Starting a transfer (`transfer.rs`)

```rust
pub enum TransferStart { Started(EnterToken), OtherWorld }

/// In a scene and no transfer running: CUR_SCENE_IS_NULL or IN_TRANSFER otherwise.
pub fn can_transfer(world: &World, player: Entity) -> Result<(), Retcode>;
pub fn begin_transfer(world: &mut World, player: Entity, dest: TransferDest,
    reason: TransferReason) -> Result<TransferStart, Retcode>;
/// Which unfinished entry a replacing transfer takes over.
pub enum Replace { Unfinished, Unanswered }
/// `can_transfer`, except an entry `replace` takes over does not count.
pub fn can_transfer_replacing(world: &World, player: Entity, replace: Replace)
    -> Result<(), Retcode>;
/// Official `beginEnterScene` only warns about an unfinished entry and replaces it.
pub fn begin_transfer_replacing(world: &mut World, player: Entity, dest: TransferDest,
    reason: TransferReason, replace: Replace) -> Result<TransferStart, Retcode>;

pub struct LoginEnter { pub kind: LoginEnterKind }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum LoginEnterKind { Fresh, Relogin }
/// A transfer out of this world is under way; the game removes it if that move fails.
#[derive(Component, Clone, Copy, Debug)] pub struct LeavingWorld;
pub fn begin_login_enter(world: &mut World, player: Entity, login: LoginEnter)
    -> Result<EnterToken, Retcode>;

pub struct Arrival { pub dest: TransferDest, pub reason: TransferReason, pub from: ArrivalFrom }
/// What an arrival leaves; only an arrival in the own big world reads it.
pub enum ArrivalFrom { OwnHome, Elsewhere }
pub fn begin_arrival(world: &mut World, player: Entity, arrival: Arrival)
    -> Result<EnterToken, Retcode>;

/// Re-enters the current scene where the player stands; None when skipped mid-entry.
pub fn jump_in_place(world: &mut World, player: Entity) -> Result<Option<EnterToken>, Retcode>;

pub fn can_change_team(world: &World, player: Entity) -> Result<(), Retcode>;
pub fn can_change_equip(world: &World, avatar: Entity) -> Result<(), Retcode>;
/// `Entering` or `LeavingWorld` present.
pub fn is_entering(world: &World, player: Entity) -> bool;
/// In a scene of the world this player owns, of kind big world.
pub fn in_own_main_world(world: &World, player: Entity) -> bool;
/// In a scene of kind dungeon.
pub fn in_dungeon(world: &World, player: Entity) -> bool;
/// Overwrites `SavedPresence.prev_*` and sets `resume_at_prev`: the next `Resume` goes there.
pub fn set_return_location(world: &mut World, player: Entity, scene_id: SceneId, pos: Vec3,
    rot: Vec3);
```

`begin_transfer`:

1. `can_transfer`.
2. `resolve`. `OtherWorld`: insert `LeavingWorld`, emit `CrossWorldTransfer { uid, dest,
   reason }` and return `OtherWorld`; 033 saves, moves and calls `begin_arrival` in the target
   world, and removes `LeavingWorld` if the move fails. Until then every transfer is
   `IN_TRANSFER`.
3. Spawn the destination scene if it is not running (official creates it before the notify,
   which names its begin time); a refusal answers with the scene error's retcode.
4. Insert `Entering { state: Notified, token, .. }` with `Origin::InWorld` from
   `ScenePresence` and `PlayerLocation`.
5. Push `PlayerEnterSceneNotify` to the player.

`begin_transfer_replacing` is for callers whose official path reaches `beginEnterScene` without
an `isInTransfer` check (050's dungeon entry, official `enterDungeon`). The entry `replace` takes
over is taken off, `begin_transfer` runs, and on success the old destination scene goes under the
`WhileOccupied` rule below; a refusal puts the old entry back. `Replace::Unfinished` (official,
human answer 11-28-2026, q188) takes any state and logs a warning for one past `Notified`, as
official's "with last one not finish"; `Replace::Unanswered`, the stricter rule, takes only
`Notified` (the client never answered the notify) and answers the rest `IN_TRANSFER`. A player
with no current scene (a `Ready` entry into another scene has left the old one) is
`CUR_SCENE_IS_NULL` under both, as official; `LeavingWorld` is still `IN_TRANSFER`. 050's dungeon
entry, a console `tp` and a quest transmit all pick the rule by `[game.dungeon]
refuse_unfinished_entry` (050's `replace_rule`, human 12-07-2026).

`begin_login_enter` and `begin_arrival` skip step 1 (the player is in no scene yet) and use
`Origin::Login` or `Origin::Arrival`; `begin_login_enter` resolves `Resume`. A player who has
`Entering` or `LeavingWorld` already gets `IN_TRANSFER`, except on a relogin: that starts over, as
official `beginEnterScene` only warns "beginEnterScene with last one not finish". The new `Resume`
entry is resolved and its scene spawned first; only once it starts does it replace both, and the
scene the old entry headed for then goes under the `WhileOccupied` rule below. A refused relogin
keeps the old entry.

`jump_in_place` is official `PlayerSceneComp::jumpInplace`, which 033 calls for the host when the
first guest arrives and the world turns multiplayer. Without `ScenePresence` it is
`CUR_SCENE_IS_NULL`. With `Entering` present (official enter state other than none or post) it
logs at `debug!` and returns `Ok(None)`, as official skips with "beginEnterScene with last one
not finish". Otherwise it is `begin_transfer(world, player, TransferDest::Pos { scene_id: the
current scene, pos: PlayerLocation.pos, rot: Some(PlayerLocation.rot) }, HostFromSingleToMp)`
(official `jumpToScene` with `getPlayerLocation`): a same-scene `ENTER_GOTO` through the full
handshake, which makes the host's client reload as a multiplayer world.

`can_change_team` and `can_change_equip` require `ScenePresence` and no `Entering` (official
`isCurAvatarOnScene` plus the in-transfer guard); a player in a dungeon with a fixed team is 050's
extra check.

`PlayerEnterSceneNotify` fields (`notify.rs`): `scene_id`, `pos`, `prev_scene_id` and `prev_pos`
(origin `InWorld`), `type`, `enter_reason = reason.code()`, `target_uid = WorldState.owner`,
`world_level` (owner's `WorldLevel`), `enter_scene_token`, `scene_begin_time` and
`scene_transaction` from the destination's `SceneStamp` (official `Scene::getBeginTime` and
`getSceneTransaction`, one pair per scene instance, set when it spawns),
`scene_tag_id_list = active_scene_tags(dest)`, `is_first_login_enter_scene` (official
`!old_token`: the player has no previous token since it was loaded, so a fresh login's first
entry only; `LastEnterToken` is per world task, so the flag also needs `Origin::Login`, as an
arrival's player keeps its official token across the move), `dungeon_id`, `world_type` 1 for big worlds and 2 for homes (official
`PlayerWorld::getWorldType` and `HomeWorld::getWorldType`). `dungeon_id` is the destination
scene's live instance, asked through `InfoHooks::dungeon_id` (050 answers from `DungeonScene`),
for every enter into it whatever the destination, as official `beginEnterScene` reads
`DungeonScene::getDungeonId`; `Destination.dungeon` only when no hook answers. A teleport or
`ENTER_GOTO` inside a domain otherwise sends 0 and the 7.2 client opens no statue dialog. `scene_transaction` is
`"{scene_id}-{owner_uid}-{unix_seconds}-{n}"` with `n` a random five-digit number (official's
shape; its last part is a counter). 7.2 field masks are applied by the codec, not here.

### The four handlers (`handlers.rs`)

All four are `on_request` handlers registered by this crate: they touch only the world side.
Each starts with `advance` on the player's `Entering`; an error returns the response with
`retcode = err.retcode()` and the server token, and does nothing else.

`EnterSceneReadyReq { enter_scene_token }` to `EnterSceneReadyRsp`:

1. If the player has `ScenePresence`: for `SameScene::Yes`, the current avatar disappears to its
   viewers with `VISION_MISS` and `reset_view` misses the rest of the view to the player (official
   `Player::disappearInCurScene`, whose `resetPlayerViewMgr` sends `disappearAllViewEntities`);
   otherwise `leave_scene(world, player, LeaveCause::Transfer)` with the transfer's vision
   (official `leaveCurScene`).
2. Push `EnterScenePeerNotify { dest_scene_id, peer_id, host_peer_id, enter_scene_token }`.
3. Response.

`SceneInitFinishReq { enter_scene_token }` to `SceneInitFinishRsp`:

1. `join_scene(world, player)`: below.
2. `scene_init_burst(world, player)`: below.
3. Emit `SceneInitFinished { uid, scene_id }`.
4. Response, after everything the event's subscribers pushed (030 response rule).

`EnterSceneDoneReq { enter_scene_token }` to `EnterSceneDoneRsp`:

1. `activate_view(world, player, Some((current_avatar, entering.vision)))` (040): the own avatar
   appears to every active viewer and the player, then the MEET notify.
2. `SceneAreaWeatherNotify` to the player (official `notifyCurrentWeather`), empty while the
   player has no weather area (039).
3. If the world has other players: `WorldPlayerLocationNotify` and `ScenePlayerLocationNotify`
   to the player (AstaPS sends them here).
4. Emit `SceneEnterDone { uid, scene_id }` (046 sends `GroupSuiteNotify` from it, official
   `notifyGroupSuiteToClient` in `Player::enterSceneDone`).
5. Response.

`PostEnterSceneReq { enter_scene_token }` to `PostEnterSceneRsp`:

1. Remove `Entering`, then fit the field to `ActiveTeam` as `sync_scene_team` would, since that
   skipped the player while the entry ran.
2. Unless `SameScene::Yes`: emit `EnteredScene { uid, scene_id, kind, owner_uid }`. Always, same
   scene included: emit `TransferFinished { uid, scene_id, reason }`.
3. A guest pushes `GuestPostEnterSceneNotify { scene_id, uid }` to the owner (official).
4. Response, after the event's subscribers (official `Player::postEnterScene` notifies the enter
   events before sending the Rsp).

### Joining and leaving (`membership.rs`)

```rust
pub(crate) fn join_scene(world: &mut World, player: Entity) -> Result<Entity, SceneError>;
pub(crate) fn leave_scene(world: &mut World, player: Entity, vision: VisionContext);
/// PlayerPhase::Leaving hook.
pub fn leave_world(world: &mut World, player: Entity);
```

`join_scene`:

1. `get_or_spawn_scene(dest.scene_id)`; `ensure_mp_level(scene)`. Then the fallible part of
   step 3, so a refused join leaves no team entity, field avatar or reserved weapon id behind and
   the client can retry `SceneInitFinishReq`.
2. Insert `ScenePresence`, then 039's `place_player` at the destination (location, last valid and
   speed samples, for every entry and transfer; `place_entering`, also the done step's placement:
   with `[game.world] keep_last_valid_across_console_tp` on, off by default and looser than
   official, a console teleport (the transfer whose token the game's `tp` marked with
   `ConsoleTeleport`; other `TransferReason::Gm` jumps such as 039's safe point return are not one)
   whose last valid position belongs to the destination scene keeps that position and rotation, so an abyss drop after a console teleport returns to
   where the player last stood), `CurrentArea` cleared on a scene change only
   (official never clears it, and the 7.2 client keeps its area over a same-scene jump, reporting
   only a change), and on a login entry set again by 039's `login_area` from the destination
   (the 7.2 client mostly reports no area after a relog to a held player); own world:
   `SavedPresence.cur_scene`, `prev_*` (the last valid position and rotation left, as official
   `getMyPrevSceneInfo`) when going from a big world into a non-big-world scene, and
   `resume_at_prev` cleared on entering a big-world scene.
3. Scene team: `spawn_team_entity`, then the on-field avatars (team section) get `InScene` with
   fresh ids, `Transform` at the destination and `OnField`, all `Visibility::Hidden`; the current
   one gets `CurrentAvatar`. Nothing is shown yet: `activate_view` turns the current avatar `Always`
   at `EnterSceneDoneReq`. For `SameScene::Yes` the team entity and every avatar's and weapon's
   `InScene` stay as they are and only `Transform` moves (official `Scene::addAvatarAndWeaponEntity`
   allocates an id only for an avatar not already in that scene), but the field is still fitted to
   `ActiveTeam` and the player count: kept avatars keep their ids, new ones get ids, dropped ones
   leave hidden; `place_player` resets the speed samples. Then every other field in that scene
   past the new `allowed_avatars` is cut (`resize_fields`, official `SceneTeam::resizeAvatarTeam`,
   which `setPlayerAvatarTeam` runs from `Scene::playerEnter`): `resized_field` keeps the current
   avatar first and the rest in field order up to the count, the dropped ones leave hidden and
   `SceneTeamChanged { uid }` is emitted; the burst's `SceneTeamUpdateNotify` to the world carries
   the cut. A player mid-entry is skipped, since its own entry or post-enter sync fits it, and so
   is one in another scene (official deletes entities only where `isPlayerSceneTeamIdenticalToThis`
   holds); that field keeps its size through switches until its own next entry fits it.
   In multiplayer mode the entry keeps the player's share (`entry_field`): the field held in
   this scene (a revive, a same-map waypoint), else `WorldShare`, the field held in the last
   non-dungeon scene left, when it is at least the share size and every avatar in it is on
   `ActiveTeam`. It leads with the current avatar if the share holds it, else with its first
   (official `appear_avatar` falls back to `vec[0]`), and `resized_field` cuts it to `allowed`;
   otherwise the team fields by `field_avatars`. A lead other than `ActiveTeam`'s takes
   `CurrentAvatar`, and the seam's `joined` hook hands it to player-core with `replace_current`,
   so the post-enter sync keeps the share. Official `initEnterSceneAvatar` takes the player's
   avatars in the destination's scene team before the selected team in mp mode; a world's scene
   team serves all its non-dungeon scenes from `PlayerWorld` join to leave, and a dungeon has its
   own, empty at entry, so a domain entry ignores `WorldShare` and fields the team, and leaving
   the domain brings the share back. Only `DungeonScene` overrides `Scene::findSceneTeam`:
   `PlayerRoomScene` reads the `PlayerWorld`'s team and `HomeWorldScene` and `HomeRoomScene` the
   `HomeWorld`'s, so a Room entry reads the big world's record and a home its own (a home is
   another world here, and `leave_world` drops the record on the way in).
4. `set_anchor(world, player, scene, dest.pos)` (040).

`leave_scene`:

1. `reset_view`, so the leaver gets one `VISION_MISS` disappear of its old view (official
   `leaveCurScene` resets the view the same way); `DelTeamEntityNotify {
   scene_id, del_entity_id_list: [team entity] }` to every player of the scene, the leaver
   included, even when alone (official `delAvatarTeamEntity` and `notifyDelTeamEntity`, which
   tells the whole scene before `playerLeave` drops the leaver).
2. Despawn from sight, with `vision`, every on-field avatar (disappear to current viewers of the
   current one), every `PlayerOwned(uid)` entity of the scene, and the team entity; then 039's
   `InfoHooks::player_leaving` on the player, while the avatars still hold the field (official
   `Scene::playerLeave` runs `Player::onLeaveScene` after deleting the avatar entities, and
   048's vehicle exit reads the current avatar's guid there); avatars only lose `InScene`,
   `OnField`, `CurrentAvatar`. Remove `LoadAnchor` and `ScenePresence`. Leaving a non-dungeon
   scene writes the field left as `WorldShare` in multiplayer mode and removes it solo.
3. Own world: write `PlayerLocation` into `OwnedScene.owner_location`.
4. `refresh_authority` for entities the player held.
5. `ScenePlayerInfoNotify` to the remaining players of the scene (official `playerLeave` sends no
   `SyncTeamEntityNotify`), emit `LeftScene { uid, scene_id }`, and despawn the scene when its
   lifetime is `WhileOccupied`, nobody is left and no player's `Entering` heads there.

`leave_world` (logout, kick, transfer out): `leave_scene` with `VISION_REMOVE` if in a scene, drop
`Entering`, `LeavingWorld` and `WorldShare` (then the scene it headed for goes under the same rule), then (039)
`release_peer`; to remaining players `WorldPlayerInfoNotify`, then `SceneTeamUpdateNotify`
without the leaver (official `PlayerWorld::playerLeave`: the player list, then
`SceneTeam::onPlayerLeave`). Once the leaver is gone, 033's `coop::left` calls `grow_field` for
each remaining player (official `PlayerAvatarComp::onWorldPlayerChangeEvent`).

Same-scene transfers (`ENTER_GOTO`: a waypoint in the same map, a revive) run the full four-step
handshake, as the client shows a loading screen, but the player stays a member of the scene, as
official: at Ready the current avatar disappears, then the rest of the view misses; at InitFinish the
avatars, their weapons and the team entity keep their ids, and the burst sends rows 11 to 14 only,
because official `Scene::playerEnter` skips `notifySceneAndHostData` and
`notifyPlayerEnterSceneInfo` when the destination is the current scene and the entry is not a
relogin; `LeftScene` and `EnteredScene` are not emitted. Official turns a trans-point goto into
`ENTER_GOTO_RECREATE` (the full path) after its data version changed mid-session; the pack never
changes under a running game server (016), so Open Shen never sends it.

### The scene init burst (`burst.rs`)

Pushed by `scene_init_burst` in this order; the list and order are AstaPS's 7.2
`HandlerSceneInitFinishReq`, which matches the official `Scene::playerEnter` content
(`notifySceneAndHostData`, `notifyPlayerEnterSceneInfo`, `notifyAllPlayerInfo`,
`notifySceneTeamUpdate`, `notifyAllTeamEntity`, `notifyAllPlayTeamEntity`). To the entering
player unless marked:

| # | Message | Content |
|---|---|---|
| 1 | `ServerTimeNotify` | `WallClock::now` |
| 2 | `WorldPlayerInfoNotify` | every world player, peer order (`players.rs`) |
| 3 | `WorldDataNotify` | prop 1 world level, prop 2 multiplayer flag (Grasscutter) |
| 4 | `PlayerWorldSceneInfoListNotify` | big world only: each big-world scene by id, tags, `is_locked` |
| 4a | `LevelTagDataNotify` | big world only: 039's `current_level_tags`, the owner's changed level tags then each untouched subgroup's initial tag (official `notifyWorldAndOwnerData`, `getCurLevelTagIdVec`) |
| 5 | `SceneForceUnlockNotify` | world-scene's `scene_forces`: the owner's `SceneUnlockFacts` in a world or room scene, the scene's `InstanceForces` otherwise; `is_add` unset (official `notifyAllUnlockedForce`) |
| 6 | `HostPlayerNotify` | owner uid, host peer |
| 7 | `SceneDataNotify` | active scene tags, empty level config names |
| 8 | `SceneTimeNotify` | scene id, scene clock, paused flag |
| 9 | `PlayerGameTimeNotify` | game minutes, owner uid (official `notifyGameTime`), `is_home` |
| 10 | `PlayerEnterSceneInfoNotify` | team section |
| 11 | `ScenePlayerInfoNotify` | to every player of the scene, new player included |
| 12 | `SceneTeamUpdateNotify` | to every player of the world |
| 13 | `SyncTeamEntityNotify` | one per player of the scene, without the receiver's own team |
| 14 | `SyncScenePlayTeamEntityNotify` | scene id, empty list (scene plays are stub-only, 051) |

Then subscribers of `SceneInitFinished` push theirs, then `SceneInitFinishRsp`. A same-scene
transfer sends rows 11 to 14 only (above). Row 4 follows official
`fillPlayerWorldSceneInfoListNotify`: every `SCENE_WORLD` row of the scene table, ascending, locked
unless it is the world's main scene (official `PlayerWorld::init` unlocks scene 3) or in the
owner's `SceneUnlockFacts.unlocked_scenes`, tags from `active_scene_tags`. Official `HomeWorld::notifyWorldData` also
sends row 4 in a home world, with the visitor's own big-world list (`getMyPlayerWorld`); the home
builds it from the visitor: `default_main_scene` unlocked, its own `SceneUnlockFacts`, and its own
big world's tag ops from `own_world_tags`: its `OwnedWorld` where it has one (a home owner),
else `OwnWorldTags`, which the Player-scope presence save carries (written the same way). A home
sends no `LevelTagDataNotify`, as official. `SceneAreaWeatherNotify`, AstaPS's row
between 10 and 11, goes at `EnterSceneDoneReq` instead, where official `notifyCurrentWeather`
sends it. The 7.2 `SceneDataNotify` has no scene id field, so AstaPS's `scene_id` is not sent.
AstaPS sends two team counter notifies (`TeamMoonPhaseChangeNotify`,
`TeamHexenzirkelChangeNotify`) between 10 and 11; they count player-side avatar facts, so they
belong to 057 as `SceneInitFinished` subscribers and arrive after 14 (agent; the burst in-game
check with a team holding one of those characters confirms the client accepts the later slot).

### Scene team (`team/`)

```rust
/// On the shared avatar entity while it is in its owner's scene team.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnField { pub slot: u8, pub weapon_id: EntityId }

/// The avatar the player controls: the only one placed in sight.
#[derive(Component)] pub struct CurrentAvatar;

/// On a scene entity: replaces a player's `ActiveTeam` there (050's trial avatars, tower halves).
#[derive(Component, Clone, Debug, Default)]
pub struct TeamOverride(pub BTreeMap<Uid, Vec<Entity>>);
pub fn set_team_override(world: &mut World, scene: Entity, uid: Uid, avatars: Vec<Entity>);
pub fn clear_team_override(world: &mut World, scene: Entity, uid: Uid);

#[derive(Component, Clone, Copy, Debug)] pub struct TeamEntity { pub owner: Uid }
#[derive(Component)] pub struct MpLevelEntity;

/// Official SceneTeam::getAllowAvatarNum: 1 player 10 (room for quest trials past the four),
/// 2 players 2 each, 3 players host 2 and guests 1, 4 players 1 each.
pub const fn allowed_avatars(players: u32, host: Host) -> u32;

/// On a co-op guest from its arrival (033) until its `join_scene`, which removes it first.
#[derive(Component, Clone, Copy, Debug)] pub struct Unentered;
/// The `players` every field size reads: `PlayerIndex` without the `Unentered` guests.
pub fn field_players(world: &World) -> u32;
/// `field_players` with `player` counted even while `Unentered`: a player's own share.
pub fn field_players_counting(world: &World, player: Entity) -> u32;
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Host { Yes, No }

/// Team order truncated to `allowed`; when the current avatar falls outside, it replaces the
/// last kept one. Pure.
pub fn field_avatars(team: &[Entity], current: Entity, allowed: u32) -> Vec<Entity>;

/// The field kept in order, topped up from `team` to `allowed`; never shrinks. Pure.
pub fn grown_field(field: &[Entity], team: &[Entity], allowed: u32) -> Vec<Entity>;

/// Official resizeAvatarTeam: past `allowed`, the current avatar first, then the rest in field
/// order; a field within `allowed` is kept as it is. Pure.
pub fn resized_field(field: &[Entity], current: Entity, allowed: u32) -> Vec<Entity>;

/// Official onWorldPlayerChangeEvent after a player left: in multiplayer mode, not mid-entry,
/// not in a dungeon, current avatar on the field; topped up from `team` (033 passes the selected
/// preset), joiners as step 2 below, then one SceneTeamUpdateNotify; the grown field, if any.
pub fn grow_field(world: &mut World, player: Entity, team: &[Entity]) -> Option<Vec<Entity>>;

/// React schedule, Phase::World.
pub fn sync_scene_team(world: &mut World);
```

The weapon gadget's entity id is allocated here with the avatar (`EntityCategory::Weapon`), as the
official `Scene::addAvatarAndWeaponEntity` does, so the burst can name it; 048 spawns the gadget
under that id from `OnField.weapon_id`.

`sync_scene_team` runs for players with `ScenePresence` whose `ActiveTeam` changed and for the
players of a scene whose `TeamOverride` changed. A player count change never runs it: arrivals
cut fields through `join_scene`'s `resize_fields`, and leaves grow them back through `grow_field`.

Every field size counts `field_players`, not `PlayerIndex.len()` (033 open question 4, human
answer "Leave guest out"): a guest that arrived but has not reached its `join_scene` is left out,
as official `getTeamPlayerNum` counts only the scene team's players and official's world enter
precedes the scene join. `join_scene` takes `Unentered` off before its own sizes, so the guest
counts at its own join and cuts the others there, as today; it is taken off only after the scene,
its mp level and the scene team spawn, and put back when the team or field spawn fails, so a
refused join (retried by the client) leaves the guest out until one succeeds. A guest that leaves
before then cut nothing, so the host's field needs no growing back. 033's seam team share
(`ChangeMpTeamAvatarReq`) reads `field_players_counting`, the same count with the requester
itself counted while it loads, so a loading guest beside its host gets 2, not 10 (fix review).

1. `team` is the scene's `TeamOverride` entry for the player, else `active.avatars`; `desired =
   field_avatars(team, current, allowed_avatars(..))`, with `current` the first of `team` when
   `active.current` is not in it. In multiplayer mode (a guest, or the host of a `Multi` world, as
   `grow_field` decides) a field that still holds `current`, only members of `team` and at least
   `min(allowed, team.len())` avatars stays as it is, members and order, so a switch inside a cut,
   grown or other-scene field is a pure switch (official `onChangeAvatarReq` only moves the lead,
   and `setUpAvatarTeam` leaves the scene team alone in multiplayer mode). Solo, the field
   follows the team order.
2. Avatars joining: allocate ids, insert `InScene`, `OnField`, `Transform` and `Motion` copied from
   the current avatar, `Visibility::Hidden`.
3. Current changed: remove the old current from sight, move `CurrentAvatar` and
   `Visibility::Always`, place the new one at the old one's `Transform` with `param` = the old
   entity id; emit `AvatarSwitched { uid, from: Guid, to: Guid }`. A pure switch uses
   `VISION_REPLACE` (official `changeCurAvatar(guid, true)`, AstaPS `replaceEntity`); inside a
   member change it uses `VISION_REPLACE_NO_NOTIFY`, so nothing is pushed (official
   `setSceneTeamAndAddToScene` calls `changeCurAvatar(guid, false)`).
4. Members changed: avatars leaving the field (the old current among them) lose `OnField`, then
   `SceneTeamUpdateNotify` (the final field, the new current marked) goes to every world player
   and `SceneTeamChanged { uid }` is emitted; the leavers are then despawned (`InScene` removed,
   ids freed), as official deletes them after `notifySceneTeamUpdate`.

Every team change sends one `SceneTeamUpdateNotify`, resonances included, as official
`onSceneTeamChange` runs `refreshTeamResonances` and its ability guard before
`notifySceneTeamUpdate` (`setPlayerAvatarTeamAndAddToScene`, `onPlayerLeave`, `playerEnter`):

```rust
/// Run before a team change's `SceneTeamUpdateNotify` is built, as official `onSceneTeamChange`.
pub team_changed: Vec<fn(&mut World)>, // on InfoHooks
/// The hooks, then the update to the world bar `except`; its avatars' lists are marked shown.
pub(crate) fn send_team_change(world: &mut World, except: Option<Uid>);
```

- Step 4, `grow_field` and `leave_world` send through `send_team_change`; `SceneInitFinishReq`
  runs the hooks after `join_scene` and before the burst, so the burst's update (a co-op join
  included) carries them too. Each listed avatar's `ShownResonances` is then set to its list, so
  `sync_team_resonance` sends no second update for the same change. It still resends for a list
  that changes without a team change (a depot or promote change).
- The game seam registers the one hook: it refreshes `FieldAvatars`, runs 057's resonance
  `rebuild`, then 044's `sync_field_grants` over the field, official's `RefreshAbilityGuard`:
  every field avatar's embryos and talent effects are rebuilt, and a client-initialised one in
  the scene whose embryos or talent effects changed gets its `AbilityChangeNotify` there, before
  the update. The update so carries every avatar's current embryos, the only source other players
  have, and an avatar the client has not initialised (a joiner, the fishing traveler, a co-op
  guest's own) gets them in it. The react pass sends nothing more for the same change.
- Tests: world-scene's single update per path with a stand-in hook (member change, a direct
  `sync_player_team`, a co-op join's burst, a co-op leave); world-ability's notify before the
  update, the update carrying every embryo and a later group attach's notifies as the only
  others; the game's real hook on a resonance-changing fishing swap (notifies to the avatars that
  stay, one update, the pool group's notifies, nothing after) and on a co-op join (the host's
  avatars' entries carry the new resonance).

Order to the switching player for a pure switch: disappear (replace), appear (replace), then 032's
`ChangeAvatarRsp`. For a team change: `SceneTeamUpdateNotify` alone, then `SetUpAvatarTeamRsp`;
the client takes the new current from the notify (official 3.4; Starlight (kitkat-multiverse) on
7.0 and AstaPS on 7.2 send a replace pair after it instead). A switch to a dead avatar
is refused before this by 032 through 043's life state.

`SceneTeamUpdateNotify { is_in_mp, scene_team_avatar_list }`: per world player in peer order, per
on-field avatar in slot order: `player_uid`, `avatar_guid`, `scene_id`, `entity_id`,
`weapon_guid` (from `Equipment.weapon`'s `ObjectGuid`), `weapon_entity_id`, `is_player_cur_avatar`
(the current avatar), `is_on_scene` (official `Entity::isOnScene`: placed in sight, so the current
avatar except from a transfer's ready to its done), `scene_entity_info = build_entity_info`;
in multiplayer also `scene_avatar_info` from `AvatarSceneInfo` (AstaPS sets the two only in co-op).
`is_in_mp`, and with it both avatar infos, follows official `SceneTeam::isInMpMode`: a guest in
the world or its host away, not `WorldMode` (a host alone stays in a multiplayer world until it
asks for single mode, 033).
`InfoHooks::team_avatar` fill the rest: ability blocks (044) and `avatar_info`, which is player
data: the game seam registers that hook, reading player-core (reconcile with 032).

`PlayerEnterSceneInfoNotify`: `cur_avatar_entity_id`, `enter_scene_token`, `team_enter_info`
(`team_entity_id` plus `InfoHooks::team_enter`), `mp_level_entity_info` (`entity_id`,
`authority_peer_id` = host peer), and per on-field avatar `avatar_enter_info` (`avatar_guid`,
`avatar_entity_id`, `weapon_guid`, `weapon_entity_id`, plus `InfoHooks::avatar_enter`). Every
ability block (`team_ability_info`, `ability_control_block`, the mp level's `ability_info`,
`avatar_ability_info`, `weapon_ability_info`) is sent empty, as AstaPS does, until 044's hooks
fill it.

`SyncTeamEntityNotify { scene_id, team_entity_info_list }`, built per receiver (official
`notifyAllTeamEntity`): one entry per other player of the scene, ascending uid, never the
receiver's own: `team_entity_id`, `authority_peer_id` = its owner's peer, `team_ability_info`
copied from the same `team_enter` hooks.

An avatar's appear info carries its weapon under `OnField.weapon_id` when the player side filled
`AvatarSceneInfo.weapon` (055 and 048's seam).

The team entity (`EntityCategory::Team`, `Visibility::Hidden`, `AuthorityRule::Owner`) is spawned
per player per scene entry; the mp level entity (`EntityCategory::MpLevel`, `Hidden`,
`AuthorityRule::Host`) once per scene, despawned with it. Both carry abilities through 044:
`spawn_team_entity` and `ensure_mp_level` run 039's `InfoHooks::spawned` (`ServerEntity::Team`,
`ServerEntity::MpLevel`) right after the spawn, before the burst names them.

### World and scene player lists (`players.rs`)

```rust
pub(crate) fn world_player_info(world: &World) -> WorldPlayerInfoNotify;
pub(crate) fn scene_player_info(world: &World, scene: Entity) -> ScenePlayerInfoNotify;
pub(crate) fn host_player(world: &World) -> HostPlayerNotify;
```

- `WorldPlayerInfoNotify`: `player_uid_list` and `player_info_list` (each `PlayerCard`) in peer
  order; `player_widget_info_list` empty until 072.
- `ScenePlayerInfoNotify`: per player of the scene: `uid`, `peer_id`, `name` (the card's
  nickname), `scene_id`, `is_connected = true` (agent: a held session is still a member),
  `online_player_info`.
- `on_join_world` for a guest (official `PlayerWorld::playerEnter`): `WorldPlayerInfoNotify` to
  every world player, the joiner included (official `World::notifyAllPlayerInfo`). Built by the
  game's co-op admission (`notify_world_players` at the guest's `SceneInitFinishReq`), so this crate
  has no `on_join_world`. Their fields are not touched here: the joiner's `join_scene` cuts them
  (`resize_fields`, current avatar kept, no replace notifies) and `grow_field` grows them back on
  a leave. `WorldMode` is set by 033, not here.

### Trans points and revive (`points.rs`)

```rust
/// Metres from a trans point within which unlocking is accepted (agent; the official check reads
/// a distance from server config that is not in the data). Refusals log the distance for tuning.
pub const POINT_REACH: f32 = 20.0;

/// The point exists, is a SceneTransPoint or VirtualTransPoint, and the current avatar is within
/// POINT_REACH of its `pos`; POINT_TOO_FAR or NOT_FOUND_CONFIG else. Official
/// `onUnlockTransPointReq` checks only that distance; `[game.world] strict_point_scene` (off by
/// default) also requires `ScenePresence.scene_id == scene_id`.
pub fn check_point_reach(world: &World, player: Entity, scene_id: SceneId, point_id: PointId)
    -> Result<(), Retcode>;
/// Emits TransPointUnlocked; 032's UnlockTransPointReq transaction calls it after its checks.
pub fn announce_point_unlock(world: &mut World, player: Entity, scene_id: SceneId,
    point_id: PointId);

/// On a scene entity, set by a higher crate (050, 051).
#[derive(Component, Clone, Copy, Debug)]
pub struct ReviveOverride { pub pos: Vec3, pub rot: Vec3, pub slot: ReviveSlot }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviveSlot {
    /// Official transfer guard and multistage play positions: before the last valid position.
    BeforeLastValid,
    /// Official mp play and gallery reborn points: after it.
    AfterLastValid,
}

/// On a scene entity, set by 051: scene play reborn points, before `AfterLastValid`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct NearestReborn(pub Vec<(Vec3, Vec3)>);

/// How the team fell, from 043: the die type of the last avatar and whether the team may revive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamDeath { pub die_type: PlayerDieType, pub revivable_after_all_dead: bool }

/// Nearest point by horizontal distance; ties go to the lower id. Pure.
pub fn nearest_point(points: &[(PointId, Vec3)], from: Vec3) -> Option<PointId>;
pub fn revive_destination(world: &World, player: Entity, death: TeamDeath,
    unlocked: &dyn Fn(PointId) -> bool) -> Result<TransferDest, Retcode>;
```

`revive_destination` follows the official `PlayerAvatarComp::findRebornPositionRotation`, first
hit wins:

1. The scene's `ReviveOverride` with `BeforeLastValid`.
2. A no-hurt death (`PLAYER_DIE_DRAWN` or `PLAYER_DIE_ABYSS`, official `isNoHurtDie`) of a team
   that may revive after all died (`PlayerAvatarComp::isRevivableAfterAllDead`, 043):
   `PlayerLocation.last_valid_pos` and `last_valid_rot`, unless that position is outside the
   scene layout or within 0.1 m of the current position.
3. The scene's `NearestReborn` point nearest `PlayerLocation.pos`, a tie to the first listed
   (`PlayerScenePlayComp::findNearestRebornPosRot`, 051's scene play battles).
4. The scene's `ReviveOverride` with `AfterLastValid`.
5. In any scene kind, the nearest unlocked trans point of the scene from `PlayerLocation.pos`
   (`PlayerSceneComp::getNearestUnlockedSceneTransPoint`): a `SceneTransPoint`,
   `VirtualTransPoint` or `DungeonEntry` (the classes deriving from `data::SceneTransPoint`) of
   type `NORMAL` or `TOWER`, unlocked by its config (`unlocked`) or by `unlocked`.
6. `Born`: the scene layout's born position.

`unlocked` comes from player-core and `death` from 043, both through 032's
`WorldPlayerReviveReq` transaction; the transfer reason is `Revival`.

### Point-array moves (`avatar_route.rs`)

Scripts move a player's current avatar along points of a scene point array (053's
`MoveAvatarByPointArray`, 59 call sites in the 7.1-era scripts, and
`MoveAvatarByPointArrayWithTemplate`, 3). Official `ScriptLib::internalMoveAvatarByPointArray`
serves both:

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct PointArrayMove {
    pub uid: Uid,
    pub point_array_id: u32,
    pub points: Vec<u32>,         // point ids of the array, in travel order
    pub speed: f32,               // `speed` of the script's param table
    pub template_id: u32,         // 0 for MoveAvatarByPointArray
    pub client_params: String,    // empty for the template variant
}

pub fn move_avatar_by_point_array(world: &mut World, scene: Entity, mv: PointArrayMove)
    -> Result<(), Retcode>;
```

1. The player of `uid` is in `scene` and has a current avatar on the field; else `FAIL`, logged
   with uid and point array id (official `findPlayer`, `getCurAvatar`).
2. The scene's point array, 017's `ScenePointArrays::get(scene_id, point_array_id)` (official
   `JsonConfigMgr::findScenePointArray`), exists, each selected id resolves through
   `PointArray::point(id)` to a `PlatformPoint { point_id, position, rotation, velocity }`, and the
   selected points are neither empty nor past the official length cap; else `FAIL`. An array id
   the table lacks answers `FAIL`.
3. The route runs from the avatar's position through the selected points (official
   `PlatformRoute::initByPointArray`, a one-way base `Route`). Before each array point goes a lead
   point at the previous position (the avatar's for the first), velocity 1, arrive range 2; both
   take the facing of the step towards the array point, and a non-zero `speed` replaces the array
   point's velocity. The facing is official `directionToRotation(dir, false)` in radians: for the
   unit step `t` (zero when the step is no longer than `f32::EPSILON`, official
   `Vector3::unitize`), `(-atan2(t.y * t.z, t.x * t.x + t.y * t.y), -asin(t.z * -t.x),
   -atan2(t.y, t.x))`. It is not a look rotation; it is copied as official computes it.
4. `AvatarFollowRouteNotify { entity_id, route, client_params, start_scene_time_ms, template_id }`
   goes to every viewer of the avatar, the owner included (official `notifyViewingPlayers`), with
   the scene time plus the player's round trip time, capped at 999 ms (official
   `internalMoveAvatarByPointArray`), as start. The round trip is the ECS `PlayerRtt`, the gate's
   KCP round trip from the last `PingReq` or `SceneInitFinishReq` (013's `RTT` flag); none yet is
   0. The client moves the avatar and reports the moves through 039's movement path;
   the server does not move it.

`template_id` names a `ConfigAvatarMoveByPointArrayData` entry (effects and play mode), which only
the client reads.

### Fixed-rate work and timers

Only the react system `sync_scene_team`. No transfer timeout here (agent): a client that never
finishes a handshake disconnects, and 031 owns timeouts of sessions and cross-server transfers.

## Persistence

None of its own. `Entering`, `ScenePresence`, `OnField`, team and mp level entities are runtime.
Scene changes write 039's `SavedPresence` and `OwnedScene.owner_location`, saved by 039's parts.

## Events and intents

Emitted (mechanism 1; types in 039's `events.rs`):

- `EnteredScene { uid, scene_id, kind, owner_uid }` and `LeftScene { uid, scene_id }`, the names
  032 routes to facts, quests and watchers.
- `SceneInitFinished { uid, scene_id }`, `SceneEnterDone { uid, scene_id }`: burst and
  group-suite hooks for same-side and player-side subscribers.
- `TransferFinished { uid, scene_id, reason: TransferReason }`: every finished transfer, same
  scene included (059's `ANY_MANUAL_TRANSPORT`).
- `CrossWorldTransfer { uid, dest: CrossWorldDest, reason }`: the game (033) executes it.
- `TransPointUnlocked { uid, scene_id, point_id }`: 032 routes it to player-core.
- `AvatarSwitched { uid, from, to }`, `SceneTeamChanged { uid }`.

Executed for others: 032's `TransferToScenePoint` executor calls `begin_transfer` (054's
`TransferPlayer` has no executor yet). Transactions in 032 call `can_transfer`, `can_change_team`, `can_change_equip`,
`check_point_reach`, `revive_destination` (mechanism 5); 033 calls `is_entering`,
`in_own_main_world`, `in_dungeon` and `jump_in_place`; 053 calls `move_avatar_by_point_array`.
Higher world crates call `set_team_override`, `clear_team_override` and `set_return_location`
(050). Shared components read (mechanism 3): `ActiveTeam`,
`Equipment`, `AvatarSceneInfo`, `PlayerCard`, `WorldLevel`.

## Packets

Handled: `EnterSceneReadyReq`, `SceneInitFinishReq`, `EnterSceneDoneReq`, `PostEnterSceneReq`.

Sent: `PlayerEnterSceneNotify`, `EnterScenePeerNotify`, the burst table,
`GuestPostEnterSceneNotify`, `SceneTeamUpdateNotify`, `PlayerEnterSceneInfoNotify`,
`SyncTeamEntityNotify`, `SyncScenePlayTeamEntityNotify`, `WorldPlayerInfoNotify`,
`ScenePlayerInfoNotify`, `HostPlayerNotify`, `WorldPlayerLocationNotify`,
`ScenePlayerLocationNotify`, `AvatarFollowRouteNotify`, and appear and disappear notifies through
039 and 040.

Orderings the client depends on, per receiver:

```
transfer start:   ... PlayerEnterSceneNotify, [caller's Rsp, e.g. SceneTransToPointRsp]
ready:            [disappear to old viewers], EnterScenePeerNotify, EnterSceneReadyRsp
init:             burst 1..14 (11..14 in the same scene), [SceneInitFinished subscribers],
                  SceneInitFinishRsp
done:             own avatar appear, MEET notify, SceneAreaWeatherNotify, [locations],
                  [SceneEnterDone subscribers], EnterSceneDoneRsp
post:             [team fit after the entry], [EnteredScene subscribers],
                  [GuestPostEnterSceneNotify to owner], PostEnterSceneRsp
leave:            DelTeamEntityNotify (whole scene), [disappears],
                  ScenePlayerInfoNotify (remaining players)
switch:           disappear (replace), appear (replace), ChangeAvatarRsp
team change:      SceneTeamUpdateNotify, SetUpAvatarTeamRsp
```

## Data

- `SceneExcelConfigData` (present): scene kind for every destination.
- `BinOutput/Scene/Point` (present in 7.2, hashed file names normalised by 018): `$type` counts in
  7.2 are 999 `SceneTransPoint`, 289 `VirtualTransPoint`, 149 `PersonalSceneJumpPoint`, 474
  `DungeonEntry`, 391 `DungeonExit`, plus dungeon way, quit and slip revive points used by 050.
- Scene layouts (`born_pos`, `born_rot`) from the 7.1-era scene Lua through 039; scenes new in 7.2
  have none, so `Born` into them is refused (blocked on data).
- The burst's world level and avatar data come from shared components, not tables.
- Scene point arrays for point-array moves: 017's `ScenePointArrays`, a `PointArray {
  point_array_id, platform_point_list: Vec<PlatformPoint> }` per array, from 018's
  `BinOutput/Scene/PointArray` (the 7.1-era set, 86 scenes; the 7.2 point binout holds points
  only).
- `BinOutput/CharacterMiscs/MoveByPointArray/ConfigAvatarMoveByPointArrayData.json` (present in
  7.2, 14 templates): client-side only, not loaded.

## Tests

Unit tests:

- `state.rs`: `the_four_steps_advance_in_order_and_finish`,
  `a_wrong_token_is_reported_before_the_state`, `a_repeated_step_is_out_of_order`,
  `token_mismatch_maps_to_enter_scene_token_invalid`,
  `generated_tokens_stay_in_range_and_differ_from_the_previous`.
- `dest.rs`: `a_point_resolves_to_its_transfer_position`,
  `a_personal_scene_jump_point_goes_to_its_target_scene`,
  `resume_from_a_dungeon_returns_to_the_previous_big_world_point`,
  `resume_outside_the_layout_falls_back_to_born`, `a_home_scene_from_a_big_world_is_other_world`,
  `a_relogin_inside_the_own_home_resumes_there_not_at_the_big_world_return_point`,
  `a_dummy_point_resolves_to_its_pos_and_rot_and_a_missing_one_is_not_found_config`,
  `an_unknown_scene_is_invalid_scene_id`, `enter_type_is_goto_in_the_same_scene`,
  `enter_type_is_dungeon_when_entering_a_dungeon`, `enter_type_is_other_for_a_guest_arrival`,
  `reason_codes_match_the_enter_reason_values`.
- `transfer.rs`: `a_transfer_during_a_transfer_is_in_transfer`,
  `begin_transfer_pushes_player_enter_scene_notify_with_the_new_token`,
  `a_cross_world_destination_emits_once_and_holds_off_another_transfer`,
  `a_relogin_mid_entry_replaces_the_old_entry_and_finishes`,
  `a_refused_relogin_keeps_the_old_entry`,
  `only_the_first_entry_of_a_session_is_a_first_login_enter`,
  `an_arrival_is_not_a_first_login_enter`,
  `entries_into_one_scene_share_its_begin_time_and_transaction`,
  `the_enter_notify_names_the_active_tags_of_the_destination`,
  `scene_transaction_has_four_dash_separated_parts`,
  `jump_in_place_reenters_the_current_scene_at_the_current_position`,
  `jump_in_place_uses_host_from_single_to_mp`, `jump_in_place_mid_entry_is_skipped`.
- `handlers.rs` (state, not packet order):
  `a_same_scene_transfer_emits_neither_left_nor_entered_scene`,
  `a_same_scene_transfer_keeps_avatar_weapon_and_team_entity_ids`,
  `a_same_scene_ready_misses_the_current_avatar_then_the_rest_of_the_view`,
  `every_finished_transfer_emits_transfer_finished`,
  `a_failed_step_answers_with_the_server_token_and_changes_nothing`,
  `a_guest_post_enter_notifies_the_owner`, `done_sends_the_player_its_weather`.
- `burst.rs`: `scene_init_burst_returns_the_table_kinds_in_order` (the builder's `Vec` as data;
  whether the client accepts that order is the in-game login check),
  `a_same_scene_burst_has_only_the_scene_rows`,
  `each_scene_player_gets_the_team_entities_of_the_others`,
  `scene_data_carries_the_active_tags_of_the_scene`.
- `transfer.rs`: `is_entering_follows_the_entering_component`,
  `set_return_location_is_where_resume_from_a_dungeon_goes`,
  `a_return_location_set_from_a_home_is_where_resume_goes`,
  `a_big_world_entry_clears_the_resume_flag`.
- `membership.rs`: `leaving_despawns_player_owned_entities_and_the_team_entity`,
  `the_last_player_leaving_a_dungeon_despawns_it`, `leaving_the_world_releases_the_peer`,
  `leaving_writes_the_owner_location`, `the_leaving_player_misses_its_old_view_once`,
  `a_failed_join_leaves_nothing_behind_and_a_retry_joins_once`,
  `a_dungeon_stays_while_a_player_is_on_the_way_in`,
  `a_same_scene_entry_refits_the_field_to_the_player_count`,
  `a_team_change_late_in_an_entry_lands_once_the_entry_ends`,
  `leaving_tells_the_others_to_drop_the_team_entity`,
  `a_player_alone_is_told_to_drop_its_own_team_entity`.
- `team/mod.rs`: `allowed_avatars_matches_the_official_table`,
  `field_avatars_keeps_the_current_avatar_when_truncating`,
  `switching_sends_replace_disappear_then_appear_with_the_old_id`,
  `a_pure_switch_sends_no_scene_team_update`, `a_member_change_sends_one_scene_team_update`,
  `removing_the_current_avatar_sends_one_scene_team_update_without_it`,
  `a_team_change_switches_the_current_avatar_without_replace_notifies`,
  `a_guest_joining_shrinks_the_host_team_to_two`,
  `resized_field_leads_with_the_current_avatar_only_past_the_cut`,
  `a_field_mid_entry_is_left_for_its_own_entry_to_fit`,
  `a_field_in_another_scene_is_left_for_its_own_entry_to_fit`,
  `a_switch_in_a_cut_field_keeps_its_members_and_order`,
  `a_switch_in_a_grown_field_keeps_its_order`,
  `a_switch_in_another_scene_keeps_a_field_past_the_count`,
  `next_field_keeps_the_held_field_in_multiplayer_and_follows_the_team_solo`,
  `weapon_ids_are_allocated_with_avatars`,
  `grown_field_keeps_the_field_order_and_tops_up_from_the_team`,
  `a_cut_field_grows_back_from_the_team_once_the_others_have_left`,
  `a_field_stays_cut_mid_entry_or_outside_multiplayer_mode`,
  `a_team_override_replaces_the_field_team`,
  `a_switch_in_a_room_scene_keeps_the_room_of_the_old_avatar`.
- `team/notify.rs`: `enter_info_carries_empty_ability_blocks_until_a_hook_fills_them`.
- `players.rs`: `world_player_info_lists_players_in_peer_order`,
  `scene_player_info_lists_only_that_scene`.
- `points.rs`: `nearest_point_breaks_ties_by_lower_id`, `check_point_reach_refuses_far_points`,
  `a_point_of_another_scene_is_refused_only_with_strict_point_scene`,
  `revive_prefers_the_scene_override`, `revive_uses_the_nearest_unlocked_trans_point`,
  `a_drowned_team_revives_at_its_last_valid_position`,
  `a_last_valid_position_at_the_current_position_falls_through`,
  `an_after_last_valid_override_loses_to_a_no_hurt_death`,
  `with_no_unlocked_point_revive_uses_the_born_position`.
- `avatar_route.rs`: `a_point_array_move_sends_one_follow_route_notify_to_viewers`,
  `the_route_starts_at_the_avatar_and_follows_the_listed_points`,
  `a_script_speed_overrides_each_array_points_velocity`,
  `facing_is_the_direction_to_rotation_in_radians`,
  `an_unknown_point_array_or_point_is_refused`, `an_empty_or_overlong_point_list_is_refused`,
  `a_player_outside_the_scene_is_refused`.

In-game checks live in `docs/CATALOGUE.md` (2, World: scenes, sight and movement) under the
feature each proves:

- `handlers.rs`: WLD-1, WLD-2, WLD-3, WLD-6, WLD-13, WLD-14.
- `area.rs`: WLD-77.
- `burst.rs`: WLD-5.
- `dest.rs`: WLD-19.
- `team/mod.rs`: WLD-30, WLD-31, WLD-32, WLD-33.
- `membership.rs`: WLD-25, WLD-27.
- `transfer.rs`: WLD-8, WLD-17.
- `avatar_route.rs`: WLD-102.
- `points.rs`: WLD-15, WLD-20, WLD-21.

## References

- hk4e-sources: `gameserver/src/player/player.cpp` (`Player::enterSceneReady`, `preEnterScene`,
  `markDestination`, `sceneInitFinish`, `playerEnterScene`, `enterSceneDone`, `postEnterScene`,
  `leaveCurScene`, `disappearInCurScene`, `initEnterSceneAvatar`),
  `gameserver/src/handler/scene_handler.cpp` (`onEnterSceneReadyReq`, `onSceneInitFinishReq`,
  `onEnterSceneDoneReq`, `onPostEnterSceneReq`, `onSceneTransToPointReq`, `onWorldPlayerReviveReq`),
  `gameserver/src/scene/scene.cpp` (`Scene::playerPreEnter`, `playerEnter`,
  `notifySceneAndHostData`, `addAvatarAndWeaponEntity`, `addAvatarTeamEntity`,
  `getOrCreateMPLevelEntity`, `notifyAllPlayerInfo`, `notifyAllTeamEntity`),
  `gameserver/src/scene/scene_team.cpp` (`SceneTeam::getAllowAvatarNum`, `onPlayerEnter`,
  `notifySceneTeamUpdate`), `gameserver/src/scene/player_world.cpp` (`PlayerWorld::playerEnter`,
  `notifyWorldAndOwnerData`), `gameserver/src/scene/world.cpp` (`World::notifyAllPlayerInfo`),
  `gameserver/src/scene/player_scene_comp.cpp` (enter state and token, destination,
  `getNearestUnlockedSceneTransPoint`, `jumpInplace`),
  `gameserver/src/script/script_lib.cpp` (`MoveAvatarByPointArray`,
  `MoveAvatarByPointArrayWithTemplate`, `internalMoveAvatarByPointArray`),
  `gameserver/src/player/avatar/player_avatar_comp.cpp` (`rebornTeam`,
  `findRebornPositionRotation`, `isRevivableAfterAllDead`),
  `gameserver/src/player/avatar/avatar.cpp` (`isNoHurtDie`), `gameserver/src/player/player.cpp`
  (`disappearInCurScene`, `modifyEnterTypeIfDataVersionChanged`),
  `gameserver/src/scene/play_team_entity.cpp`.
- AstaPS: `src/main/java/emu/grasscutter/server/packet/recv/HandlerEnterSceneReadyReq.java`,
  `HandlerSceneInitFinishReq.java`, `HandlerEnterSceneDoneReq.java`,
  `HandlerPostEnterSceneReq.java`, `HandlerSceneTransToPointReq.java`,
  `HandlerChangeAvatarReq.java`, `HandlerWorldPlayerReviveReq.java` (same folder);
  `src/main/java/emu/grasscutter/server/packet/send/PacketPlayerEnterSceneNotify.java`,
  `PacketSceneTeamUpdateNotify.java`; `src/main/java/emu/grasscutter/game/world/World.java`
  (`transferPlayerToScene`); `src/main/java/emu/grasscutter/game/player/TeamManager.java`
  (`changeAvatar`, `respawnTeam`); `src/main/java/emu/grasscutter/game/props/EnterReason.java`.
- Grasscutter: `src/main/java/emu/grasscutter/server/packet/send/PacketWorldDataNotify.java`,
  `PacketPlayerEnterSceneNotify.java` (`world_type` 1 and 64),
  `src/main/java/emu/grasscutter/game/world/World.java`,
  `src/main/java/emu/grasscutter/game/player/TeamManager.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_scene.proto` (`PlayerEnterSceneNotify`,
  `EnterSceneReadyReq` to `PostEnterSceneRsp`, `EnterScenePeerNotify`,
  `PlayerEnterSceneInfoNotify`, `ScenePlayerInfoNotify`, `WorldPlayerInfoNotify`,
  `AvatarFollowRouteNotify`, `EnterType`, `VisionType`), `define.proto` (`EnterReason`, `Route`),
  `cmd_avatar.proto` (`SceneTeamUpdateNotify`, `SceneTeamAvatar`),
  `cmd_fight.proto` (`SyncTeamEntityNotify`, `HostPlayerNotify`), `retcode.proto`.
- animegamedata2: `BinOutput/Scene/Point`, `ExcelBinOutput/SceneExcelConfigData.json`,
  `BinOutput/CharacterMiscs/MoveByPointArray/ConfigAvatarMoveByPointArrayData.json`.

## Tasks

- [x] `enter/state.rs`: transition and token tests, then the types and `advance`.
- [x] `enter/dest.rs`: resolution and enter type tests on fixture points and layouts, then
  `resolve`, `enter_type`, reason codes.
- [x] `enter/transfer.rs` and `notify.rs`: tests, then `Entering`, `can_transfer`,
  `begin_transfer`, `begin_login_enter`, `begin_arrival`, `jump_in_place`, the notify builder.
- [x] `team/entities.rs` and `team/mod.rs`: `allowed_avatars` and `field_avatars` tests, then
  team and mp level entities, on-field markers.
- [x] `enter/membership.rs`: join and leave tests, then implementation; wire 039's `Spawned` and
  `Leaving` hooks.
- [x] `players.rs` and `team/notify.rs`: builder tests, then builders.
- [x] `enter/burst.rs` and `enter/handlers.rs`: the burst kinds test and state tests red, then the
  four handlers.
- [x] `team/mod.rs` `sync_scene_team`: switch and member change tests, then the react system.
- [x] `players.rs`: `on_join_world` (the game's co-op admission sends it; see the design).
- [x] `enter/points.rs`: tests, then reach check and unlock announcement.
- [x] `enter/points.rs`: revive tests, then `revive_destination` and its types.
- [x] `avatar_route.rs` (M5): tests, then `move_avatar_by_point_array`; copy the point list length
  cap from `internalMoveAvatarByPointArray`, and the route building from
  `PlatformRoute::initByPointArray`. Tell 053 the function (M5).
- [x] `avatar_route.rs`: add `min(rtt, 999)` ms to the start once a seam hands the world task the
  player's round trip time.
- [x] Tell 031, 032 and 033 the final names (`LoginEnter`, `TransferDest`, `CrossWorldTransfer`,
  `begin_arrival`, `TransferFinished`, `is_entering`, `in_own_main_world`, `in_dungeon`) in their
  plans' progress logs: 031 maps `LoginKind` to `LoginEnter`, 033 subscribes to
  `CrossWorldTransfer` and calls `begin_arrival`.
- [x] Record the in-game items in `INDEX.md`; full gate. M1 needs every task except co-op
  resizing and revive.
- [x] `team/mod.rs`: `Unentered` and `field_players` for every field size (033 open question 4,
  human answer), the test seen failing first.

## Open questions

- ~~Official `internalMoveAvatarByPointArray` turns each lead point and array point to face the
  step through `directionToRotation(dir, false)`; is its decompiled body a register misread?~~
  Closed (11-27-2026): no. The dataflow of the decompiled `directionToRotation` reads reliably,
  the calling convention fixes its argument order, and its only caller (`script_lib.cpp:24049`)
  passes the value raw to `ArrayRoutePoint::toClient`, so the body is read as written and
  `avatar_route.rs` copies it (step 3 of "Point-array moves"). Those radians land in
  `RoutePoint.rotation`, a field the server otherwise fills with degrees from data. Official's
  `rotationToDirection` does not invert it, so the facing does not round-trip; the in-game check
  on `avatar_route.rs` (WLD-103) shows what the 7.2 client makes of it.

## Progress

- [11-18-2026] (03:08:16) From 039 (world-scene core): `place_player(world, player, scene, pos,
  rot)` is the entry seam. Call it in `join_scene` step 2 for every entry and transfer, a
  same-scene one included, instead of writing `PlayerLocation` and resetting the speed samples
  here; without it a bounds drag-back is skipped. The speed check already ignores moves without
  `ScenePresence` and restarts its samples on the first move in another scene. The burst rows for
  scene tags and weather wait for the 017 rows (`feat/resources-player-rows`).
- [11-18-2026] (04:00:54) M1 slice built on `feat/world-scene-enter`: the token state machine,
  destinations and enter types, `begin_transfer`, `begin_login_enter`, `begin_arrival`,
  `jump_in_place`, the guards and `set_return_location`, `PlayerEnterSceneNotify`, the four
  handlers, join and leave with 039's `place_player` on every entry and transfer, `leave_world` on
  `PlayerPhase::Leaving`, the init burst, the scene team (on-field avatars with weapon ids, team and
  mp level entities, switches and member changes in `sync_scene_team`), the world and scene player
  lists, the trans point reach check and unlock event, and the events in `events.rs`. Scene kinds
  come from the 017 `SceneRow` type. Not built: burst rows 4 and 11 and the scene tag lists, which
  need 039's `active_scene_tags`, `SceneUnlockFacts` writer and `weather_notify` (041 runs without
  them, so they stay 039's); the co-op resize trigger on a player count change and `on_join_world`
  (co-op resizing, not M1); `TeamOverride` (050); `revive_destination` and its types (revive, not
  M1); `avatar_route.rs` (M5). Choices: `LeaveCause` dropped, since no step differed by it; a
  `SceneInitFinishReq` whose join fails answers with that error and leaves the state at ready;
  `Resume` from another player's world is `FAIL`; an other-world destination names the player as the
  owner both ways; a player with `Entering` is skipped by `sync_scene_team` (032 refuses team
  changes mid-transfer); weapon ids are reserved with the avatar and released when it leaves the
  field. Report: 039's 10 s `PlayerGameTimeNotify` carries the receiver's uid where official and
  this burst carry the owner's. The in-game checks are on the crate `INDEX.md`, except the two
  revive checks and the point array one, whose code is not built.
- [11-18-2026] (12:13:57) Review fixes on `feat/world-scene-enter`: a refused join is undone
  (team entity, field avatars, weapon ids) so a retry joins once; the field is fitted to the team
  and player count on every entry, a same-scene one included, and again at `PostEnterSceneReq`;
  a relogin replaces an unfinished entry; `LeavingWorld` holds off transfers while one leaves the
  world; the destination scene spawns at transfer start and carries one `SceneStamp` (begin time,
  transaction) per instance; a `WhileOccupied` scene stays while a player heads there;
  `is_first_login_enter_scene` follows official `!old_token`, so `FirstEnter` is gone;
  `SyncTeamEntityNotify` is per receiver without its own team, and leaving sends
  `DelTeamEntityNotify` instead; empty ability blocks; the field weapon id in appear info; home
  `world_type` 2; the trans point check requires the player's scene; burst row 4 and the tags in
  row 7 and `PlayerEnterSceneNotify` are built (039's `active_scene_tags` and the scene list,
  built here), and the weather moved to `EnterSceneDoneReq` (empty until 039's `PlayerWeather`);
  040's sight group members, rooms, view reset and eye fixes. Rejected with official evidence: a
  `jump_in_place` mid-entry stays skipped (official `jumpInplace` only logs), and client
  `is_force_set` and the silent locked `setGameTime` stay. The 7.2 `SceneDataNotify` has no scene
  id field. New in-game checks: weather after login, the scene list lock, relogin mid-loading.
- [11-18-2026] (12:31:40) Second review round on `feat/world-scene-enter`, official 3.4 checked:
  a relogin replaces the old entry only once the new one starts (a refusal keeps it) and then
  despawns the scene the old entry headed for if unused; `is_first_login_enter_scene` also needs
  `Origin::Login`, so arrivals send false; every `isDefaultValid` scene tag is on, cond or not
  (official `isSceneTagValid`); `DelTeamEntityNotify` on leave goes to the whole scene, the leaver
  included; the trans point scene check is behind `strict_point_scene`, off by default, as official
  checks only the distance. Skipped: row 4 in a home world (official sends the visitor's own list;
  needs its big world's unlocks, 033 and 052). Report to 022 and 030: map `[game.world]
  strict_point_scene` to `WorldSceneConfig.strict_point_scene`.
- [11-18-2026] (13:11:45) From 031 and 032 (`feat/game-seam-login`): the login calls
  `begin_login_enter(world, player, LoginEnter { kind })` after the burst, `Fresh` from
  `enter_world` and the born handler, `Relogin` from `rebind`; a refused entry answers its retcode
  and kicks. `begin_arrival` has no caller until 033. `InfoHooks::team_avatar` is registered by the
  seam (`avatar_info`, multiplayer only, as official).
- [11-18-2026] (13:45:52) From 055 (`feat/resources-weapon-gadget`): `AvatarSceneInfo.weapon` now carries
  `gadget_id` and empty `ability_info` and `renderer_changed_info`; world-scene still sets only
  the weapon's `entity_id` from `OnField.weapon_id`, so no world-scene change.
- [11-18-2026] (15:55:00) From 039 (`feat/world-scene-area-weather`): the `SceneAreaWeatherNotify`
  at `EnterSceneDoneReq` is now 039's `weather_notify`, the player's weather area once a script or
  quest sets one, and still empty before that.
- [11-18-2026] (18:30:00) From 039's review fixes (`feat/world-scene-area-weather`): row 4a,
  `LevelTagDataNotify` with the owner's active level tags, is built after the scene list, where
  official `notifyWorldAndOwnerData` sends it. Open for this plan: row 5 sets `is_add = true`,
  while official `notifyAllUnlockedForce` leaves it false for the full list.
- [11-18-2026] (21:16:17) Saved position fix (`fix/world-scene-saved-position`), test first. A
  relogin inside the reconnect hold spawned at the location of the connection before: `Resume` read
  `OwnedScene.owner_location`, which is written only when the player leaves a scene, while the held
  player never left. `Resume` now follows official `Scene::getPlayerLocation`: the last valid
  position and rotation, taken live from `PlayerLocation` while the player is still in the current
  scene, else from `owner_location`; outside the layout it is still `Born`. Unit tests cover two
  relogins in a row while in the scene and a save, restore and resume; one unticked in-game check
  under `dest.rs`. Not run in-game.
- [11-18-2026] (21:29:33) Saved position review fix: `prev_pos`/`prev_rot` now take the last
  valid position and rotation the player left (official `getMyPrevSceneInfo` reads
  `getPlayerLocation`), not the raw position at `begin_transfer`, so a relogin from a dungeon
  also lands on the last ground spot. `Resume` and `join_scene` design text updated to match.
- [11-19-2026] (04:51:14) Revive slice built on `feat/world-combat-revive`: `TeamDeath`, `is_no_hurt_die`,
  `ReviveOverride`, `ReviveSlot`, `nearest_point` and `revive_destination` in `points.rs`, as
  designed; `on_field` is public, and `InfoHooks::joined` runs at the end of `join_scene` for
  043's entry revive (official `initEnterSceneAvatar` runs inside `playerEnterScene`). Nothing
  sets `ReviveOverride` yet. Not run in-game.
- [11-19-2026] (05:39:35) Revive review fix: the revive point filter follows official
  `getNearestUnlockedSceneTransPoint` (trans point classes, `NORMAL` or `TOWER`, config-unlocked
  points too) with no scene kind gate; 017's `ScenePoint` reads `type` and `unlocked`.
- [11-19-2026] (15:05:17) On `feat/script-m5-scene-calls`: `TransferReason::LuaSkipUi` (official
  `ENTER_REASON_LUA_SKIP_UI`) for 053's `TransPlayerToPos` with `is_skip_ui`. `avatar_route.rs`
  is still not built, so 053's `MoveAvatarByPointArray` and its template variant stay unbound.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#server-group-block-and-scene-lua`, `079#scene-point-arrays`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the scene meta
  file `scene<id>.lua` (`begin_pos`, `size`, `born_pos`, `born_rot`, `die_y`) for scenes new in 7.2,
  as in 039's line; recovered by extracting it from the 7.2 client's Lua assets.
- [11-20-2026] (01:58:03) On `feat/world-scene-terrain-reload`: `DummyPoint` resolves through
  039's `SceneDummyPoints` (the 7.2 pack's `scene<s>_dummy_points.lua`); test
  `a_dummy_point_resolves_to_its_pos_and_rot_and_a_missing_one_is_not_found_config`, seen
  failing first. 060's `TRANS_SCENE_DUMMY_POINT` still waits on its own ungating.
- [11-20-2026] (08:03:13) On `fix/world-scene-removed-current-team-notify`: a member change that
  dropped the current avatar (a quest removing a leading trial avatar) sent a
  `SceneTeamUpdateNotify` still listing it as current, since the notify was built before the
  switch took it off the field; the 7.2 client kept its party slot. Now official 3.4's
  `setSceneTeamAndAddToScene` order: the switch inside a member change is silent
  (`VISION_REPLACE_NO_NOTIFY`), the leavers lose `OnField`, the notify carries the final field
  with the new current marked, then the leavers are despawned (Scene team). Tests
  `removing_the_current_avatar_sends_one_scene_team_update_without_it` and
  `a_team_change_switches_the_current_avatar_without_replace_notifies`, both seen failing first.
- [11-20-2026] (08:40:05) Contract note from `feat/player-quest-slice-b-part-2`:
  `TransferReason::TalkExec` (official `ENTER_REASON_TALK_EXEC_TRANSFER`, 78, default
  `VISION_TRANSPORT`) for 060's talk exec `TRANS_SCENE_DUMMY_POINT`, whose seam executor calls
  `begin_transfer` with a `DummyPoint` or a `Pos`; `reason_codes_match_the_enter_reason_values`
  pins 78.
- [11-20-2026] (16:07:45) From 039's second level tag review fixes
  (`feat/script-level-tag-and-reminders`): row 4a lists 039's `current_level_tags`, so a fresh
  account logs in with each series' initial tag, as official `getCurLevelTagIdVec`.
- [11-20-2026] (16:50:10) On `fix/world-scene-stale-entities-and-server-card`: a same-scene goto
  and a scene leave now miss the player's old view through 040's `reset_view`, as official
  `disappearInCurScene` and `leaveCurScene` do; the plan said the view dropped silently, and the
  7.2 client kept a revive's old entities, so a reloaded investigate point showed twice. Tests
  `a_same_scene_ready_misses_the_current_avatar_then_the_rest_of_the_view` and
  `the_leaving_player_misses_its_old_view_once` replace the two that asserted no disappear, seen
  failing first. Not run in-game.
- [11-20-2026] (18:44:50) On `fix/world-scene-coop-field-on-arrival`: a player arriving in a
  world already multiplayer cut no field, since the only cut ran in the host's jump in place.
  `join_scene` now runs `resize_fields` after placing the joiner's field (official
  `resizeAvatarTeam`; new pure `resized_field`, current avatar first), so the host drops to two on
  any guest's arrival and the burst's one `SceneTeamUpdateNotify` carries it. The joiner's own
  field was already sized as official `setPlayerAvatarTeam` (team order, current replacing the
  last kept). Tests `resized_field_leads_with_the_current_avatar_only_past_the_cut`,
  `a_guest_joining_shrinks_the_host_team_to_two` and
  `a_field_mid_entry_is_left_for_its_own_entry_to_fit`, seen failing first. Not run in-game.
- [11-20-2026] (19:32:57) On `fix/world-scene-coop-field-on-arrival`, review fixes: the
  count-change cut is `resize_fields` alone, so the `sync_scene_team` count trigger is dropped
  from the design and the open task narrows to `on_join_world`. `resize_fields` now cuts only
  fields in the entered scene, so a guest arriving in the big world leaves a dungeon field
  alone, and `sync_player_team` keeps a cut field's members and order on a switch inside it
  (private `next_field`), so it goes out as a pure replace pair. Tests
  `a_field_in_another_scene_is_left_for_its_own_entry_to_fit`,
  `a_switch_in_a_cut_field_keeps_its_members_and_order` and
  `next_field_keeps_a_cut_field_and_follows_the_team_otherwise`, seen failing first. Not run
  in-game.
- [11-20-2026] (19:54:49) On `fix/world-scene-coop-field-on-arrival`, second review fixes:
  `next_field` keeps the held field on a switch whenever the player is in multiplayer mode and
  the field holds `current`, only team members and at least `min(allowed, team.len())`
  avatars, so a grown field keeps its order and a dungeon field past the count is no longer cut
  by its next switch; solo still follows the team order. Tests
  `a_switch_in_a_grown_field_keeps_its_order`,
  `a_switch_in_another_scene_keeps_a_field_past_the_count` and
  `next_field_keeps_the_held_field_in_multiplayer_and_follows_the_team_solo`, seen failing
  first. Not run in-game.
- [11-20-2026] (22:55:56) On `feat/world-scene-aoi-eye-vision`: the player count trigger was already
  dropped; `on_join_world` is ticked against the game's co-op admission, which sends official
  `notifyAllPlayerInfo` to every world player. `avatar_route.rs` not built: the facing rotation of
  official's lead points is not recovered (Open questions).
- [11-20-2026] (23:40:00) Review fixes on `feat/world-scene-aoi-eye-vision`: `avatar_route.rs`
  built (`PointArrayMove`, `move_avatar_by_point_array`, a lead point before each array point,
  the script speed over each point's velocity, `AvatarFollowRouteNotify` to the avatar's
  viewers), with the facing as a look rotation (Open questions) and the start at the bare scene
  time, as no round trip time reaches the world (open task). 053 binds both script calls. The
  enter path now spawns scenes through 039's `get_or_spawn_scene`. Tests seen failing first; the
  in-game check on `avatar_route.rs` is unticked. Not run in-game.
- [11-21-2026] (19:44:39) `InfoHooks::joining` (`fn(&mut World, Entity, SceneId)`) runs in
  `join_scene` at `SceneInitFinishReq`, after `ensure_mp_level` and before the field is placed;
  player-core's `specified::enter_scene` is its first user (044's 19:20:00 design).
- [11-21-2026] (20:11:55) `InfoHooks::may_enter` (`fn(&World, Entity, SceneId) -> bool`) runs in
  `begin_transfer` after `resolve` gives a scene in this world; any false refuses with `FAIL` and
  no `Entering`. Player-core's `specified::may_enter` is its first user (044's 20:11:55 line).
- [11-21-2026] (22:09:24) Row 5 reads world-scene's `scene_forces` (053's "Forces") and leaves
  `is_add` unset, as official `notifyAllUnlockedForce` does; this closes the 18:30:00 note.
  `a_dungeon_entry_burst_carries_the_instance_forces` asserts both. In-game check on the big-world
  relog under `enter/burst.rs`, unticked.
- [11-22-2026] (05:13:48) On `fix/world-group-dungeon-group-load`: `EnterSceneDoneReq` puts the
  current avatar back on the destination (position, rotation, last valid, speed samples), as
  official `Player::enterSceneDone` does before the avatar appears. A client move sent before the
  goto and read between init finish and done otherwise dragged the avatar back, and the eye and
  load anchor with it, so 046 never loaded the groups at the destination (char amusement 51008).
  Test `done_puts_the_current_avatar_back_on_the_destination_after_a_stale_move`.
- [11-22-2026] (11:01:28) From 072 (`feat/game-widget-use`): `TransferReason::AnchorPoint`
  (official `ENTER_REASON_ANCHOR_POINT`, 60, default `VISION_TRANSPORT`) for a teleport to a
  portable waypoint; `reason_codes_match_the_enter_reason_values` pins 60.
- [11-22-2026] (16:17:00) On `fix/world-scene-dungeon-id-on-enter`: `PlayerEnterSceneNotify`
  asks `InfoHooks::dungeon_id` (`fn(&World, Entity) -> Option<DungeonId>`) for the destination
  scene before `Destination.dungeon`, so a teleport inside a domain keeps its dungeon id; the
  `dungeon_id` paragraph above says so. Test
  `a_teleport_inside_the_dungeon_keeps_its_dungeon_id_in_the_enter_notify` (world-dungeon's
  `enter.rs`). In-game check under `enter/notify.rs`, unticked.
- [11-22-2026] (19:47:16) `allowed_avatars` follows official `getAllowAvatarNum` for a solo world: 10, not
  4. Capping at the preset size made a quest trial avatar push the party's fourth member off the
  field; in game Diluc replaced Amber at the Fatui hideout.
- [11-22-2026] (23:36:15) From 050 (`feat/world-dungeon-candidate-team-entry`):
  `TransferReason::DungeonInviteAccept` (official `ENTER_REASON_DUNGEON_INVITE_ACCEPT`, 55, default
  `VISION_TRANSPORT`) for a candidate team member's move to the domain entrance on accept;
  `reason_codes_match_the_enter_reason_values` pins 55.
- [11-23-2026] (02:48:00) On `fix/multi-mp-listing-version`, 033's open question 4 (human answer
  "Leave guest out", 11-23-2026): `team::Unentered` and `field_players`, read by `sync_player_team`,
  `grow_field`, `resize_fields` and `place_field_avatars`; `join_scene` removes the marker before
  its sizes. `a_guest_on_its_way_in_cuts_no_field_until_its_scene_join` seen failing first. In-game
  check on `team/mod.rs` added, not run.
- [11-23-2026] (03:55:00) Fix review on `fix/multi-mp-listing-version`: `join_scene` takes
  `Unentered` off only after the scene and its mp level are there, and puts it back when the
  scene team or field spawn fails (`a_refused_scene_join_leaves_the_guest_unentered`, seen
  failing first); `field_players_counting` for a player's own share (033's seam); and
  `a_guest_that_leaves_before_its_scene_join_cuts_no_field` pins the early leave. Not run in-game.
- [11-23-2026] (05:42:19) M7 exit fix (`fix/game-m6-m7-exit-findings`): the 7.2 client sits on
  the match host's jump in place (`HostFromSingleToMp`) while its domain panel is open, so the
  host's start was refused `IN_TRANSFER`. Official 3.4 `beginEnterScene` only warns "with last one
  not finish" and gives the new entry `old token + 100`; `jumpInplace` itself skips mid-entry and
  nothing times a transfer out. New `can_transfer_replacing` and `begin_transfer_replacing`
  replace an entry still `Notified`; every other caller keeps `can_transfer`. Tests against
  `todo!()` stubs: `a_replacing_transfer_takes_over_an_unanswered_jump_in_place`,
  `an_answered_entry_still_holds_off_a_replacing_transfer`,
  `a_refused_replacing_transfer_keeps_the_unanswered_entry`. Agent pick: only the unanswered
  state is replaced, not `Ready` and later, as above. Not run in-game.
- [11-23-2026] (07:42:00) On `fix/game-tester-archive-aranyaka-realm`, the tester's relog inside
  the own home (kicked with -1-4302): the reconnect hold rebinds in the home world, whose `Resume`
  took the big-world `prev_scene` set on entering the home and resolved to another world. `resume`
  now skips a `prev_scene` of the other world kind, so the relogin stays in the home scene at its
  last valid spot (official `reloginInHomeWorld`); a fresh login still enters the big world at
  `prev_*`. Test `a_relogin_inside_the_own_home_resumes_there_not_at_the_big_world_return_point`;
  two in-game checks on `dest.rs`, not run.
- [11-23-2026] (08:09:04) Integration M review, disputed: a reviewer asked that
  `can_transfer_replacing` also require an `Origin::InWorld` entry, so a held player's unanswered
  relogin entry (`Origin::Login(Relogin)`) could not be swapped for a dungeon entry. Not built:
  official 3.4 `beginEnterScene` replaces any unfinished entry, login entries included, and a rule
  stricter than official would have to sit behind an off-by-default switch; the window (a dungeon
  entry raised between `begin_login_enter` and the client's answer) was not reproduced.
- [11-24-2026] (00:02:18) In-game T2-8 on `fix/game-ingame-t2-gacha-face-fails`: after a console
  `tp` inside area 2, the client sent only the level 2 `EnterWorldAreaReq` (201) a second after
  scene init, while `join_scene` had already dropped `CurrentArea`, so `CreateMonsterFaceAvatar`
  in the region's enter event read area 0 and refused. `join_scene` now keeps `CurrentArea` on a
  same-scene entry and clears it only on a scene change; official keeps `level1_area_id_` across
  every entry, and every reader looks zones up by the current scene, so the scene-change clear is
  not observable.
- [11-24-2026] (23:16:36) R13-1 (033): `Origin::Arrival` carries an `ArrivalFrom`, set from the
  new `Arrival.from`, and `enter_type` drops its `reason`: an arrival in the own big world is
  `ENTER_JUMP` from the own home and `ENTER_BACK` from elsewhere, as official `jumpToScene` reads
  `cur_world_owner_uid_`, where it was `ENTER_BACK` only for `TeamBack`. `TransferReason::from_code`
  decodes a cross-world move's reason off the tunnel. The `dest.rs` in-game check now expects
  `TransPoint` (42) and `ENTER_JUMP` out of the realm, unticked.
- [11-25-2026] (23:41:54) In-game L12-3 (a visitor's console `relog` in an offline friend's
  realm logged back into that realm) on `fix/game-login-never-resumes-other-home`: no code change.
  The `relog` is a relogin within the reconnect hold, which rebinds in the world the player is
  held in; official 3.4 does the same (`disconnectClientAndLogin` logs a player still in memory in
  with `is_relogin`, and `reloginInHomeWorld` re-enters the current home world without checking
  its owner), as MP-18 already does for a co-op guest. A fresh login always enters the own big
  world, and `join_scene` and `leave_scene` write `SavedPresence` and the owner location only in
  the own world (official `Scene::playerEnter` sets `setMyCurSceneId` only when the scene's owner
  is the player), so a visit is never the login location. New test
  `a_guests_moves_in_another_players_world_never_touch_its_saved_login_location`, seen failing
  with either own-world guard removed. In-game checks on WLD-9 and HOM-64 unticked, not run.
- [11-26-2026] (06:26:24] on `fix/world-scene-m6-leftovers` (WLD-12): the route start is the scene time
  plus `min(PlayerRtt, 999)` ms. Official gate stamps its KCP rtt on `PingReq` and
  `SceneInitFinishReq` only and the game keeps a non-zero one (`Player::setRtt`); here the gate
  sets 013's new `RTT` tunnel flag on those two, the game's dispatch inserts `PlayerRtt` (ECS seam
  component) before the handler runs. Tests in world-scene, gate, transport and game, seen failing
  first. WLD-12's in-game check stays unticked, not run.
- [11-26-2026] (18:00:19) On `fix/world-home-owner-guest-list`: L18-3. The realm owner's map
  guest list stayed empty with a visitor inside although both got `WorldPlayerInfoNotify`
  [owner, visitor]. The burst's `WorldDataNotify` (row 3) said not multiplayer in a home world
  (prop 2 = 0, plus prop 1 world level); official 3.4 `HomeWorld::isInMpMode` always answers true
  and `HomeWorld::notifyAllWorldPropData` sends prop 2 = 1 alone, at every home world enter. Row 3
  now does that in a home world; a big world is unchanged. `WorldState::mode` stays `Single` in a
  home world, so the server-side multiplayer checks (field placement, gallery `is_single`, the
  clock pause, script `IsInMpMode`) still treat a lone owner as solo, unlike official. Test
  `a_home_world_entry_is_multiplayer_and_carries_no_world_level`, seen failing first. In-game
  check under HOM-70, not run.
- [11-26-2026] (17:36:24) On `fix/world-scene-single-team-update-with-resonance`: a team change
  sent `SceneTeamUpdateNotify` twice while a resonance was active, since 057's rebuild ran in a
  later react pass and `sync_team_resonance` resent the scene team, every ability embryo with it
  (the fishing traveler's pool groups included). Official 3.4 `onSceneTeamChange` rebuilds the
  resonances before `notifySceneTeamUpdate`, so every team change now runs
  `InfoHooks::team_changed` first (step 4, `grow_field`, `leave_world`, the init burst) and marks
  the lists it sent shown; the game seam's hook refreshes `FieldAvatars`, runs 057's `rebuild`
  and 044's `sync_uninitialised_grants`. The fishing swap's update stays in place, before the
  pool's groups attach. Tests `a_member_change_sends_one_update_carrying_the_rebuilt_resonances`,
  `a_direct_team_sync_sends_its_one_update_in_place_with_the_resonances`,
  `a_guest_joining_sends_one_update_carrying_the_rebuilt_resonances`,
  `a_guest_leaving_sends_the_rest_one_update_carrying_the_rebuilt_resonances` (world-scene) and
  `a_team_change_carries_a_joiners_new_embryos_and_tells_the_initialised_avatar_once`
  (world-ability), all seen failing first. Still not official: an initialised avatar's new
  resonance embryos follow the update as `AbilityChangeNotify` (official's guard sends it first),
  and a co-op leave still sends `leave_world`'s update and then `grow_field`'s. WLD-37's check is
  reworded and unticked, not run.
- [11-26-2026] (18:18:39) Review fixes on `fix/world-scene-single-team-update-with-resonance`:
  the hook synced only avatars the client had not initialised, so an initialised avatar's new
  resonance embryos never reached other players (the update is their only source), and a group
  attach between the hook and the react pass (the fishing swap), or a co-op leave then
  `grow_field`, left a second, identical `AbilityChangeNotify`. The hook now runs 044's
  `sync_field_grants` over the whole field, which notifies a loaded avatar before the update as
  official's guard, and both syncs send only when the embryos or the talent effects changed. The
  init burst marks the lists shown only when it built an update. Tests
  `a_swap_that_changes_the_resonance_tells_the_stayers_then_updates_once_then_attaches` and
  `a_guests_join_update_carries_the_hosts_new_resonance_embryos` (game, the real hook),
  `a_team_change_tells_the_loaded_avatar_first_and_its_update_carries_every_new_embryo`
  (world-ability), seen failing first. ACC-190's and CMB-152's ticked checks are unticked, their
  delivery changed.
- [11-26-2026] (22:57:15) On `fix/game-team-resonance-swap-order`: in-game L19-1. A second Pyro
  swapped in showed the resonance, but the three stayers' client added `TeamResonance_Fire_Lv2`
  with `AttackRatio` 0 (only the new avatar's carried 0.25): their `AbilityChangeNotify` went out
  before the `SceneTeamUpdateNotify` holding [10101], so the 7.2 client added the ability before
  it knew the avatar's resonance. Official 3.4 `onSceneTeamChange` sends
  `TeamResonanceChangeNotify` (each avatar's added and removed ids) from `refreshTeamResonances`
  before its `RefreshAbilityGuard` ends, then the caller's `notifySceneTeamUpdate`; 7.2 trims that
  notify's lists, so the update is where the client reads the resonance and now goes first, as
  R01-6's fishing swap. 044's `sync_field_grants` still rebuilds every field avatar's grants
  before the update (so it carries every new embryo) but only marks the changed ones; world-scene's
  new `InfoHooks::team_updated`, run right after `send_team_change`'s update and after the init
  burst, has world-ability send each marked, loaded avatar its `AbilityChangeNotify`. The server
  map was already right (each stayer's `TeamResonance_Fire_Lv2_AttackRatio` 0.25). Tests
  `a_second_pyro_swapped_in_updates_first_then_tells_each_stayer_its_quarter_attack` (game, new),
  `a_team_change_updates_first_carrying_every_new_embryo_then_tells_the_loaded_avatar`
  (world-ability),
  `a_swap_that_changes_the_resonance_updates_once_then_tells_the_stayers_then_attaches` and
  `a_guests_join_update_carries_the_hosts_new_resonance_embryos` (game), reordered and seen
  failing first. ACC-190's check gets a FAIL line; CMB-152's two ticked co-op checks are unticked,
  the host's delivery changed.
- [11-27-2026] (12:29:35) On `fix/world-scene-route-facing` (WLD-103): `avatar_route.rs` faces each
  lead and array point with official `directionToRotation(dir, false)` as decompiled, replacing
  the look rotation; the open question is closed. Tests
  `facing_is_the_direction_to_rotation_in_radians` and the two-point route test were seen
  failing first. Not run in-game.
- [11-27-2026] (23:15:00) V9-1 on `fix/world-scene-area-after-relog` (WLD-407): after a relog to a
  held player the 7.2 client mostly sends no `EnterWorldAreaReq`, so the cleared `CurrentArea`
  left env animals, random tasks and the face-avatar ambush on area 0 until an area line was
  crossed. `join_scene` now restores the area on an `Origin::Login` entry through `login_area`
  (039, Areas): the first enterable level 1 polygon holding the destination, else the held area
  of the same scene when no polygon rules it out. Official 3.4 `playerLeaveScene` zeroes the area
  and waits for the report; the restore is the orchestrator's assumption for this run, emits no
  `WorldAreaEntered` and is replaced by the client's next report. Every reader (`spawn_near`,
  `rand_task`, `CreateMonsterFaceAvatar`) reads only `level1` against the current scene's zones.
  Tests seen failing first. Not run in-game.
- [11-28-2026] On `feat/recovered-id-behaviours`: `TransferReason::GalleryBack` (official
  `ENTER_REASON_GALLERY_BACK`, 83, vision TRANSPORT) for 051's `BackRebornGalleryReq`; the reason
  code test gained its row and was seen failing on `todo!()` first.
- [11-28-2026] (08:31:42) Coverage sweep of the 20 open items against main
  (`docs/plan-sweep-074-041-055-054-076-057`). No item is a GAP, so no code changed.
  - STALE, all 20 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-1 to WLD-102, where their state lives (most are ticked there). Two copies
    predate an official correction: a party change fields the avatar the client names, not the
    first member (WLD-31), and the last guest leaving keeps the host in co-op, so the host's
    party bar stays cut until Return to Single-Player (WLD-27). The list now names the catalogue
    features per file.
- [11-28-2026] L25-4 on `fix/game-coop-reborn-keeps-mp-team` (MP-24): a co-op revive refielded
  the first avatars of the selected team, as every entry fitted the field with `field_avatars`.
  Official 3.4's `initEnterSceneAvatar` takes the player's avatars in the destination's scene
  team first in mp mode, and a world's scene team keeps them from world join to leave, so
  `place_field_avatars` now keeps the share by `next_field`'s rule and cuts it with
  `resized_field`: the field held in the scene, else `WorldShare`, written by `leave_scene` for a
  non-dungeon scene (removed there solo and by `leave_world`). A domain entry still fields the
  team, as a dungeon's scene team starts empty. Tests
  `a_co_op_revive_in_the_same_scene_keeps_the_share`,
  `a_co_op_move_to_another_world_scene_keeps_the_share` and
  `a_co_op_domain_fields_the_team_and_leaving_it_brings_the_share_back` were seen failing first.
  WLD-14, CMB-136 and DUN-48's co-op entry checks are unticked. Not run in-game.
- [11-28-2026] L25-4 review fixes on `fix/game-coop-reborn-keeps-mp-team`: the entry keeps the
  share when the current avatar is outside it and leads with its first, as official
  `initEnterSceneAvatar` does (`entry_field`), and the game seam's `joined` hook moves the team's
  lead there; a domain entered without the candidate lock and switched inside now brings the
  share back. Room, HomeWorld and HomeRoom entries were checked against official
  `findSceneTeam`: one team per world, as built. Not built: a quest lock or specified team held
  over a co-op entry, where official still fields the share; player-core's `ActiveTeam` shows
  the lock's list there, so the share fails the team check and the entry fields the lock. Tests
  `an_entry_keeps_the_share_led_by_its_first_when_the_current_avatar_is_outside_it`,
  `a_co_op_entry_keeps_the_share_led_by_its_first_when_the_lead_is_outside_it` and
  `an_entry_led_by_a_share_without_the_teams_lead_hands_the_lead_to_it` were seen failing first;
  `a_co_op_host_revived_after_its_share_died_fields_the_share_again` (a real wipe and revive,
  host side), the candidate lock, third player, `leave_world` and solo-fallback tests cover the
  rest. Not run in-game.
- [11-28-2026] (11:27:00) L25-4 follow-up on `fix/player-core-mp-team-over-quest-lock` (057, same
  date): the quest lock held over a co-op entry, listed above as not built, is built in
  player-core. `ActiveTeam` now shows the held share before the quest lock in co-op, so the entry
  keeps it by `entry_field`'s rule; a lock taken in co-op, or held by the host when its world
  turns co-op, is the share, as official (a joining guest's lock is not kept, 057's entry). A
  specified team still wins: official checks a scene's specified avatars before
  the share. A trial made lead in co-op while the player is between scenes: official writes no
  scene team then (no current scene), so the entry keeps the old share, as here; official leads
  it with the unchanged current avatar, here with the share's first avatar, since `lead_with`
  already moved the lead to the trial. That lead difference is not built (057's entry). Not run
  in-game.
- [11-29-2026] L29-1 on `fix/world-team-share-after-leave` (033's 11-29 entry): `grow_field`
  takes the list it tops up from and returns the grown field, and leaves a dungeon field alone
  (official `isPlayerSceneTeamIdenticalToThis`). 033's leave passes the selected preset and makes
  the grown field the share, so the L25-4 entry rule keeps the four after a guest leaves; hide and
  seek's end still passes `ActiveTeam`. Not run in-game.
- [12-03-2026] (04:20:00) WLD-420 on `feat/world-play-reborn-point` (051): `NearestReborn` on the
  scene, read by `revive_destination` between the last valid position and the `AfterLastValid`
  override; the nearest point wins. Not run in-game.
- [12-03-2026] On `feat/world-scene-home-row-four` (WLD-77): row 4 in a home world. Official
  `HomeWorld::notifyWorldData` sends each entering player `notifyPlayerWorldSceneInfoList` of its
  own `PlayerWorld`. Design: `OwnWorldTags(BTreeMap<SceneId, Vec<SceneTagOp>>)` on the player,
  saved in `ScenePresenceCompBin.own_world_tag_ops` (field 8): taken from `OwnedWorld` (without a
  transient dungeon's ops) when the player has one, else the loaded copy, and the presence part
  is dirtied by an `OwnedWorld` change too. `own_scene_info_list(world, player)` builds the list
  from `default_main_scene`, the player's `SceneUnlockFacts` and `own_world_tags` (its
  `OwnedWorld` when it has one, else `OwnWorldTags`); the burst sends
  it in a home world where the big world sends `world_scene_info_list`. Tests seen failing first:
  world-scene `a_home_world_entry_sends_the_visitor_its_own_big_world_scene_list`,
  `presence_carries_the_owned_worlds_tag_ops_without_a_transient_dungeons`,
  `presence_keeps_the_loaded_own_world_tags_while_a_guest`,
  `a_home_owner_gets_the_tags_of_its_owned_world`. In-game: one WLD-77 check, unticked.
- [12-04-2026] (02:18:47) WLD-428 on `fix/world-scene-same-scene-goto`. R-6 saw a console `tp`
  in the same scene go unanswered for 76 s: the 7.2 client held the `PlayerEnterSceneNotify`
  while a panel was open (it had just been raised from adventure rank 12 to 25) and sent
  `EnterSceneReadyReq` with that token right after its dialog closed (`ClientLockGameTimeNotify`),
  as the M7 domain panel did; the notify matched the answered ones field for field, so nothing on
  the wire needs changing. Meanwhile `NpcTalkReq` answered -1, stricter than official: official
  `onNpcTalkReq` and the giving handlers check `getCurScene`, and `isCurAvatarOnScene` reads the
  avatar's `isOnScene`, and both hold the old scene until `enterSceneReady` (`disappearInCurScene`
  or `leaveCurScene` run there). Fix: `past_enter_ready(world, player)` (an entry past `Notified`,
  or `LeavingWorld`) replaces `is_entering` in the seam's `cur_avatar_on_scene`, and player-quest's
  `WorldReads` gains `cur_scene` (the `ScenePresence` scene, official `getCurScene`) for the talk
  and giving checks. `location` keeps reading nowhere mid-transfer, as official
  `isNotInSceneRange` checks `isInTransfer`. Tests seen failing first: world-scene
  `an_unanswered_goto_is_not_past_ready_until_the_client_answers`,
  `a_move_out_of_the_world_is_past_ready`; player-quest
  `npc_talk_during_an_unanswered_entry_is_answered_in_the_old_scene`,
  `a_giving_during_an_unanswered_entry_is_taken_in_the_old_scene`. In-game: one WLD-428 check,
  unticked.
- [12-06-2026] (03:05:00) B-63 on `fix/world-coop-team-wipe-statue` (MP-24): a co-op guest whose
  whole team died beside the host's statue was revived in place. The server matches official
  3.4, so no code changed: `checkAvatarState` runs `reviveAllAvatarByFirstTransPoint` each second
  while the current avatar is within 30 m of an unlocked statue, reviving every dead avatar but
  the current one, so `procAfterAvatarDie` at the die animation's end finds one alive and calls
  `replaceWithAliveAvatar`; the former current avatar is revived on the next tick. 3.4 has no
  server-side co-op wait: `rebornTeam` runs from `WorldPlayerReviveReq`, and `MP_REVIVE_WAIT`
  stays our stand-in for the 7.2 down screen's missing button. MP-24's feature and its statue
  check are reworded to match.
- [12-06-2026] (10:50:00) MP-24 on `fix/world-solo-revive-after-coop`: a host whose guests had all
  left saw no Revive button when its team died and was revived 5 s later. That is official 3.4,
  so no code changed: `onWorldPlayerChangeEvent` leaves the world multiplayer when the last guest
  goes unless the host already asked for single mode, so the world keeps prop 2 at 1 and the
  7.2 client keeps its co-op down screen; `WorldMode` stays `Multi` until Return to Single-Player
  or the host's relog, and `MP_REVIVE_WAIT` is what revives it. MP-24 now says so and carries one
  unticked check for the lone host.
- [12-06-2026] (16:30:00) B-69 and B-70 on `fix/world-coop-return-single-player` (MP-24, MP-29).
  The 10:50 note is wrong about the button: the lone host's 7.2 down screen
  (`InLevelReviveMPDialog`) offers Revive, and official `onWorldPlayerReviveReq` runs `rebornTeam`
  in any world mode, as ours does; MP-24 now expects the button, and `MP_REVIVE_WAIT` still
  revives a host that leaves it alone. B-70's reconnect after co-op deaths loaded at quest 351's
  rewind point because the login rollback (official `tryRollbackAllParentQuest` with the deferred
  move, applied on every login) moved it there; the server's replies up to `EnterSceneDone` match
  the Return to Single-Player reconnects that posted, so no server change was made and MP-29
  carries an unticked check to rerun. D19's `JoinPlayerSceneRsp` 509 is official
  `onJoinPlayerSceneReq`'s other-thread answer (`JOIN_OTHER_WAIT`), which every join here takes.
- [12-07-2026] (19:58:07) On `feat/game-answered-gameplay-decisions-2`: q188 answered (human,
  11-28-2026: official warning, strict refusal as an off-by-default switch). `Replace` picks what
  `can_transfer_replacing` and `begin_transfer_replacing` take over: `Unfinished`, official, any
  entry with a warning past `Notified`; `Unanswered`, the old rule. 050's dungeon entry reads
  `[game.dungeon] refuse_unfinished_entry`; the console `tp` and quest transmit stay on
  `Unanswered`. Tests `a_ready_entry_is_replaced_as_official_and_held_off_only_under_the_strict_rule`,
  `a_ready_entry_into_another_scene_refuses_a_replacing_transfer_as_cur_scene_null`,
  `an_initialized_entry_is_replaced_as_official` and
  `only_an_unanswered_entry_is_replaced_under_the_strict_rule`. DUN-45's two-client check is
  unticked for a rerun.
- [12-07-2026] (20:08:00) On `feat/game-answered-gameplay-decisions-2`: the human chose
  "Add an off-by-default 'keep last valid pos across console tp'" (q137, CMB-40, answered
  11-28-2026). 039's `WorldSceneConfig.keep_last_valid_across_console_tp` (`[game.world]`,
  default false): `place_entering`, the join's and the done step's placement, keeps a same-scene
  last valid position across a `Gm` transfer. Tests
  `a_console_teleport_makes_its_destination_the_last_valid_position_as_official` and
  `the_keep_switch_holds_the_last_valid_position_across_a_console_teleport`. In-game check under
  CMB-40, not run.
- [12-07-2026] (20:45:00) On `feat/game-answered-gameplay-decisions-2`: the keep switch now holds
  only for the console's `tp`, which marks its transfer token with `ConsoleTeleport`; 039's safe
  point return, also a `Gm` transfer, sets the last valid position as official. Test
  `the_safe_point_return_sets_the_last_valid_position_with_the_keep_switch_on`.
- [12-07-2026] (21:10:00) On `feat/game-answered-gameplay-decisions-2`: the console `tp` and quest
  transmit follow q188 too (human, 12-07-2026): both take world-dungeon's `replace_rule`, so they
  replace an unfinished entry by default and only an unanswered one under `[game.dungeon]
  refuse_unfinished_entry`. Tests `a_teleport_replaces_a_ready_entry_as_official` (seen failing
  first) and `the_strict_switch_refuses_a_teleport_over_a_ready_entry`.
- [12-12-2026] (01:09:03) On `fix/world-scene-no-teleport-mid-entry`, design: a `QuestTransmitReq`
  over an entry the client has done (`EnterSceneDoneReq`) but not posted is held, not replacing
  it. Seen in-game 12-12: two rewind transmits 30 ms apart in a login burst, the first replacing
  the login entry at `Done` ("replaces an unfinished entry at Done"), left the client on the
  loading screen. Per source:
  - quest transmit (`QuestTransmitReq`, rewinds included, client-sent): held at `Done`; a later
    one replaces the held one, so the last destination wins. Other states keep `replace_rule`
    (q188): `Notified` is still replaced, so the 12-07 "client never answered" checks hold.
  - quest exec and server rewind moves (`TalkExec`, the `TransferPlayer` intent): already
    `begin_transfer`, refused with `IN_TRANSFER` mid-entry; unchanged.
  - console `tp` and dungeon entry: unchanged, official replace (q188), tests
    `a_teleport_replaces_a_ready_entry_as_official`,
    `a_second_teleport_replaces_an_entry_the_client_never_answered`.

  Types: `QueuedTransfer { dest, reason }` (runtime component on the player);
  `begin_transfer_or_queue(world, player, dest, reason, replace) -> Result<(), Retcode>` holds the
  move when `Entering.state == Done`, else `begin_transfer_replacing`. `on_post_enter_scene`
  schedules a zero-delay one-shot timer when one is held, so its `PlayerEnterSceneNotify` follows
  the `PostEnterSceneRsp`; the timer takes the held move and calls `begin_transfer`. `start`
  drops a held move, so any newer entry (a console `tp` over the done entry, a relogin) wins.
  Unit tests (world-scene): two transmits in one login burst run one entry at a time and the
  later wins; a transmit over a done in-world entry waits; a newer entry drops the held move.
  In-game (QST-82, unticked): a login whose quests rewind-transmit twice leaves no stuck loading
  screen and one `PlayerEnterSceneNotify` at a time.
- [12-12-2026] (01:32:21) On `fix/world-scene-no-teleport-mid-entry`, rework (NAVIGATOR_FIX section 10): uid 75's two
  login transmits come 20 ms apart; the first replaces the login entry, the second replaced the
  first while still `Notified`, so the first flow's `EnterSceneReadyReq` got 521 and the client
  hit `LOGIN_TASK_TIMEOUT` (-1-4308) after 61 s. The hold now keys on the running entry's reason,
  not on `Done`: `begin_transfer_or_queue` holds a move while an entry of the same reason runs
  (any state), so a transmit waits behind a transmit-started entry and runs after it posts, the
  latest held one winning. A transmit over the login entry or any other kind still follows
  `replace_rule` (q188, official). A resend to the running entry's own spot still replaces it,
  keeping `a_second_transmit_replaces_an_entry_the_client_never_answered` and QST-82's ticked
  200908 check. Tests `two_transmits_in_one_login_burst_run_one_entry_at_a_time_and_the_later_wins`
  (both handshakes answer 0), `a_transmit_over_a_done_transmit_entry_waits_for_its_post`,
  `a_transmit_still_replaces_an_unfinished_entry_of_another_kind_as_official`,
  `a_resent_transmit_replaces_the_entry_its_client_never_answered`,
  `a_newer_entry_drops_a_held_transmit`.
- [12-12-2026] (02:31:28) On `fix/world-scene-no-teleport-mid-entry`: regression on the dev server, uid 75, 07:23Z.
  A rewind transmit replaced the login entry at `Done`, the login `PostEnterSceneReq` got 521 and
  the client never readied the new entry (white loading screen). Both holds now apply: a move is
  held while any entry is at `Done` (login included), or while an entry of the same reason runs
  at any state, unless it resends that entry's own spot. A transmit over the login entry at
  `Initialized` still replaces it (q188); at `Notified` and `Ready` a fresh login has no
  `ScenePresence` yet, so the transmit answers `CUR_SCENE_IS_NULL`. Corrected below: the
  `Initialized` case is now held too. Test
  `a_transmit_over_the_done_login_entry_waits_for_its_post` (seen failing first); the login burst
  test now starts from an initialized login entry.
- [12-12-2026] (03:04:45) On `fix/world-scene-no-teleport-mid-entry`, review fixes. A transmit
  over a login entry at `Initialized` replaced it, so the login's `EnterSceneDoneReq` got 521.
  `begin_transfer_or_queue` now holds a move behind any login entry (a fresh login before init
  finish still answers `CUR_SCENE_IS_NULL`, no presence yet), any `Done` entry, and any entry of
  the same reason; a same-spot resend replaces only a `Notified` entry (the 12-07 case). Before
  holding it runs the request-time checks (`can_transfer_replacing`, the guards, `may_enter`,
  the scene enter checks, `get_or_spawn_scene`, split out of `begin_transfer` as `vet`) and
  answers their retcode. The held move carries a `still_wanted` check from the caller (quest
  transmit: the parent still runs, a dungeon point is in the current scene), run at release;
  a refusal there warns. A release timer that finds a newer entry running leaves the move held
  for that entry's post. A move held behind a `Notified` entry replaces it once that entry has
  not moved for 30 s. Tests (seen failing first):
  `two_transmits_in_one_login_burst_wait_for_the_login_and_the_later_wins` (both handshakes
  answer 0), `a_move_held_behind_a_newer_entry_waits_for_that_entry_to_post`,
  `a_held_move_answers_a_refusing_check_at_once`,
  `a_held_transmit_replaces_a_transmit_entry_left_unanswered_too_long`,
  `a_held_move_no_longer_wanted_when_it_runs_is_dropped`,
  `a_resent_transmit_waits_behind_the_entry_its_client_answered`; passing from the start:
  `a_transmit_before_the_login_entry_joins_its_scene_is_cur_scene_null`,
  `a_held_transmit_keeps_waiting_behind_an_entry_its_client_answered`.
- [01-01-2027] Underground-map submission design: read `MapLayerGroupRow.default_floor_id`
  from `LMOGFEEGKLA` or `mapFloorId`. `include_area_layers(&SceneTables, SceneId,
  &ScenePoints, &mut SceneUnlockFacts)` extends explicit unlocks with the revealed area's
  groups, their floors and a shared default floor, without writing discovery or quest state.
  Test that calculation and the resource field before restoring the implementation.
  `world_map_layers(&World, SceneId) -> Option<MapLayerInfo>` reads the owner's cached facts
  for the entry notify, initialization scene data and scene-tag updates. That wiring gets
  an unticked WLD-95 client check. The server PR leaves the protocol URL and pin unchanged;
  its description names the missing base entry field and the existing v73 field 601.
  Limit this change to the map display, at most 16 files and about 400 added lines.
