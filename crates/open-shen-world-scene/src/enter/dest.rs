use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{EnterReason, EnterType, VisionType};
use open_shen_resources::ScenePointKind;
use open_shen_types::{DungeonId, PointId, Retcode, SceneId, Uid, Vec3};

use crate::enter::ScenePresence;
use crate::enter::transfer::{ArrivalFrom, Origin, SameScene};
use crate::kind::SceneKind;
use crate::location::{PlayerLocation, SavedPresence};
use crate::scene::{DummyPoint, SceneBornPoints, SceneLayout, SceneLayouts, dummy_point};
use crate::world::{WorldState, owned_world};

#[derive(Clone, Debug, PartialEq)]
pub enum TransferDest {
    Point {
        scene_id: SceneId,
        point_id: PointId,
    },
    Pos {
        scene_id: SceneId,
        pos: Vec3,
        rot: Option<Vec3>,
    },
    Born {
        scene_id: SceneId,
    },
    Dungeon {
        scene_id: SceneId,
        dungeon_id: DungeonId,
        at: Option<(Vec3, Vec3)>,
    },
    /// A named point of the scene's `SceneDummyPoints`.
    DummyPoint {
        scene_id: SceneId,
        name: Arc<str>,
    },
    /// The saved location: login, and returning to one's own world.
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferReason {
    Login,
    DungeonReviveOnWaypoint,
    DungeonEnter,
    DungeonQuit,
    Gm,
    QuestRollback,
    Revival,
    PersonalScene,
    TransPoint,
    ClientTransmit,
    ForceDragBack,
    TeamKick,
    TeamJoin,
    TeamBack,
    DungeonInviteAccept,
    Lua,
    LuaSkipUi,
    HostFromSingleToMp,
    AnchorPoint,
    ReloadTerrain,
    EnterHome,
    ExitHome,
    ChangeHomeModule,
    Gallery,
    HomeSceneJump,
    TalkExec,
    HideAndSeek,
    DraftTransfer,
    TransClimate,
    TsurumiMistClimate,
    TsurumiRegionalMistClimate,
    ChallengeInterruptBack,
    GalleryBack,
    VintageHunting,
    IrodoriMaster,
    ForceQuitScene,
    FungusFighter,
    MpPlay,
}

impl TransferReason {
    const ALL: [Self; 38] = [
        Self::Login,
        Self::DungeonReviveOnWaypoint,
        Self::DungeonEnter,
        Self::DungeonQuit,
        Self::Gm,
        Self::QuestRollback,
        Self::Revival,
        Self::PersonalScene,
        Self::TransPoint,
        Self::ClientTransmit,
        Self::ForceDragBack,
        Self::TeamKick,
        Self::TeamJoin,
        Self::TeamBack,
        Self::DungeonInviteAccept,
        Self::Lua,
        Self::LuaSkipUi,
        Self::HostFromSingleToMp,
        Self::AnchorPoint,
        Self::ReloadTerrain,
        Self::EnterHome,
        Self::ExitHome,
        Self::ChangeHomeModule,
        Self::Gallery,
        Self::HomeSceneJump,
        Self::TalkExec,
        Self::HideAndSeek,
        Self::DraftTransfer,
        Self::TransClimate,
        Self::TsurumiMistClimate,
        Self::TsurumiRegionalMistClimate,
        Self::ChallengeInterruptBack,
        Self::GalleryBack,
        Self::VintageHunting,
        Self::IrodoriMaster,
        Self::ForceQuitScene,
        Self::FungusFighter,
        Self::MpPlay,
    ];

    pub const fn code(self) -> u32 {
        let reason = match self {
            Self::Login => EnterReason::LOGIN,
            Self::DungeonReviveOnWaypoint => EnterReason::DUNGEON_REVIVE_ON_WAYPOINT,
            Self::DungeonEnter => EnterReason::DUNGEON_ENTER,
            Self::DungeonQuit => EnterReason::DUNGEON_QUIT,
            Self::Gm => EnterReason::GM,
            Self::QuestRollback => EnterReason::QUEST_ROLLBACK,
            Self::Revival => EnterReason::REVIVAL,
            Self::PersonalScene => EnterReason::PERSONAL_SCENE,
            Self::TransPoint => EnterReason::TRANS_POINT,
            Self::ClientTransmit => EnterReason::CLIENT_TRANSMIT,
            Self::ForceDragBack => EnterReason::FORCE_DRAG_BACK,
            Self::TeamKick => EnterReason::TEAM_KICK,
            Self::TeamJoin => EnterReason::TEAM_JOIN,
            Self::TeamBack => EnterReason::TEAM_BACK,
            Self::DungeonInviteAccept => EnterReason::DUNGEON_INVITE_ACCEPT,
            Self::Lua => EnterReason::LUA,
            Self::LuaSkipUi => EnterReason::LUA_SKIP_UI,
            Self::HostFromSingleToMp => EnterReason::HOST_FROM_SINGLE_TO_MP,
            Self::AnchorPoint => EnterReason::ANCHOR_POINT,
            Self::ReloadTerrain => EnterReason::RELOAD_TERRAIN,
            Self::EnterHome => EnterReason::ENTER_HOME,
            Self::ExitHome => EnterReason::EXIT_HOME,
            Self::ChangeHomeModule => EnterReason::CHANGE_HOME_MODULE,
            Self::Gallery => EnterReason::GALLERY,
            Self::HomeSceneJump => EnterReason::HOME_SCENE_JUMP,
            Self::TalkExec => EnterReason::TALK_EXEC_TRANSFER,
            Self::HideAndSeek => EnterReason::HIDE_AND_SEEK,
            Self::DraftTransfer => EnterReason::DRAFT_TRANSFER,
            Self::TransClimate => EnterReason::TRANS_CLIMATE,
            Self::TsurumiMistClimate => EnterReason::TSURUMI_MIST_CLIMATE,
            Self::TsurumiRegionalMistClimate => EnterReason::TSURUMI_REGIONAL_MIST_CLIMATE,
            Self::ChallengeInterruptBack => EnterReason::CHALLENGE_INTERRUPT_BACK,
            Self::GalleryBack => EnterReason::GALLERY_BACK,
            Self::VintageHunting => EnterReason::VINTAGE_HUNTING_TRANSFER,
            Self::IrodoriMaster => EnterReason::IRODORI_MASTER_TRANSFER,
            Self::ForceQuitScene => EnterReason::FORCE_QUIT_SCENE,
            Self::FungusFighter => EnterReason::FUNGUS_FIGHTER_TRANSFER,
            Self::MpPlay => EnterReason::MP_PLAY,
        };
        reason.0 as u32
    }

    /// The reason whose `code` this is; carries a cross-world move's reason across the gate.
    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.code() == code)
    }

    /// Vision of the arriving avatar.
    pub const fn vision(self) -> VisionType {
        match self {
            Self::Login
            | Self::TeamJoin
            | Self::TeamBack
            | Self::TeamKick
            | Self::ForceDragBack => VisionType::MEET,
            Self::Revival | Self::DungeonReviveOnWaypoint => VisionType::REBORN,
            _ => VisionType::TRANSPORT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Destination {
    pub scene_id: SceneId,
    pub kind: SceneKind,
    pub pos: Vec3,
    pub rot: Vec3,
    pub dungeon: Option<DungeonId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Resolved {
    Here(Destination),
    OtherWorld(CrossWorldDest),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrossWorldDest {
    pub kind: WorldKind,
    pub owner: Uid,
    pub dest: TransferDest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnWorld {
    Yes,
    No,
}

/// The scene row must exist (`INVALID_SCENE_ID`) and its type be one this server runs (`FAIL`).
pub(crate) fn scene_kind(world: &World, scene_id: SceneId) -> Result<SceneKind, Retcode> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .scene()
        .scenes
        .get(scene_id)
        .ok_or(Retcode::INVALID_SCENE_ID)?;
    SceneKind::from_type(scene_id, row.scene_type).map_err(|_| Retcode::FAIL)
}

fn layout(world: &World, scene_id: SceneId) -> Option<SceneLayout> {
    world.resource::<SceneLayouts>().0.get(&scene_id).copied()
}

fn born(world: &World, scene_id: SceneId) -> Result<(Vec3, Vec3), Retcode> {
    let layout = layout(world, scene_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if let Some(point) = dungeon_born_point(world, scene_id) {
        return Ok((point.pos, point.rot));
    }

    Ok((layout.born_pos, layout.born_rot))
}

/// Official `DungeonScene::getBornPoint`; its co-op turn through the list is not built.
fn dungeon_born_point(world: &World, scene_id: SceneId) -> Option<DummyPoint> {
    if scene_kind(world, scene_id) != Ok(SceneKind::Dungeon) {
        return None;
    }

    let points = world.get_resource::<SceneBornPoints>()?;
    points.0.get(&scene_id).copied()
}

/// `tran_pos` and `tran_rot` when the point has them, else `pos` and `rot`.
fn point(
    world: &World,
    scene_id: SceneId,
    point_id: PointId,
) -> Result<(SceneId, Vec3, Vec3), Retcode> {
    let data = &world.resource::<GameData>().0;
    let point = data
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let target = if point.kind == ScenePointKind::PersonalSceneJumpPoint
        && point.tran_scene_id != SceneId::default()
    {
        point.tran_scene_id
    } else {
        scene_id
    };
    if point.tran_pos == Vec3::ZERO {
        Ok((target, point.pos, point.rot))
    } else {
        Ok((target, point.tran_pos, point.tran_rot))
    }
}

/// Last valid spot (official `getPlayerLocation`); a dungeon or return takes this world's `prev_*`.
fn resume(world: &World, player: Entity) -> Result<(SceneId, Vec3, Vec3), Retcode> {
    let saved = world
        .get::<SavedPresence>(player)
        .copied()
        .unwrap_or_default();
    let main_scene = world.resource::<WorldState>().main_scene;
    let mut current = saved.cur_scene.or(main_scene).ok_or(Retcode::FAIL)?;
    let kind = scene_kind(world, current);
    let in_dungeon = kind == Ok(SceneKind::Dungeon);
    let world_kind = world.resource::<WorldOwner>().kind;
    // A save made inside a home names a home scene, which no big world can resume in.
    let other_world = kind.is_ok_and(|kind| kind.world_kind() != world_kind);
    // Official `reloginInHomeWorld` stays in the home; the big-world point waits for leaving it.
    let prev_here = saved
        .prev_scene
        .filter(|prev| scene_kind(world, *prev).is_ok_and(|kind| kind.world_kind() == world_kind));
    if let Some(prev) = prev_here
        && (saved.resume_at_prev || in_dungeon)
    {
        return Ok((prev, saved.prev_pos, saved.prev_rot));
    }
    if other_world {
        current = main_scene.ok_or(Retcode::FAIL)?;
    }
    let saved_at = live_last_valid(world, player, current)
        .or_else(|| {
            owned_world(world)
                .and_then(|owned| owned.scenes.get(&current))
                .and_then(|scene| scene.owner_location)
                .map(|location| (location.last_valid_pos, location.last_valid_rot))
        })
        .filter(|(pos, _)| layout(world, current).is_none_or(|layout| layout.contains(*pos)));
    match saved_at {
        Some((pos, rot)) => Ok((current, pos, rot)),
        None => {
            let (pos, rot) = born(world, current)?;
            Ok((current, pos, rot))
        }
    }
}

/// A reconnect finds the player still in the scene; `owner_location` is only written on leaving.
fn live_last_valid(world: &World, player: Entity, scene_id: SceneId) -> Option<(Vec3, Vec3)> {
    let presence = world.get::<ScenePresence>(player)?;
    if presence.scene_id != scene_id {
        return None;
    }
    let location = world.get::<PlayerLocation>(player)?;
    Some((location.last_valid_pos, location.last_valid_rot))
}

pub fn resolve(world: &World, player: Entity, dest: &TransferDest) -> Result<Resolved, Retcode> {
    let (scene_id, pos, rot, dungeon) = match dest {
        TransferDest::Point { scene_id, point_id } => {
            let (target, pos, rot) = point(world, *scene_id, *point_id)?;
            (target, pos, rot, None)
        }
        TransferDest::Pos { scene_id, pos, rot } => {
            (*scene_id, *pos, rot.unwrap_or_default(), None)
        }
        TransferDest::Born { scene_id } => {
            scene_kind(world, *scene_id)?;
            if let Some(other) = other_world(world, player, *scene_id, dest)? {
                return Ok(other);
            }
            let (pos, rot) = born(world, *scene_id)?;
            (*scene_id, pos, rot, None)
        }
        TransferDest::Dungeon {
            scene_id,
            dungeon_id,
            at,
        } => {
            scene_kind(world, *scene_id)?;
            let (pos, rot) = match at {
                Some(at) => *at,
                None => born(world, *scene_id)?,
            };
            (*scene_id, pos, rot, Some(*dungeon_id))
        }
        TransferDest::DummyPoint { scene_id, name } => {
            scene_kind(world, *scene_id)?;
            let point = dummy_point(world, *scene_id, name).ok_or(Retcode::NOT_FOUND_CONFIG)?;
            (*scene_id, point.pos, point.rot, None)
        }
        TransferDest::Resume => {
            if own(world, player) == OwnWorld::No {
                return Err(Retcode::FAIL);
            }
            let (scene_id, pos, rot) = resume(world, player)?;
            (scene_id, pos, rot, None)
        }
    };
    let kind = scene_kind(world, scene_id)?;
    if let Some(other) = other_world(world, player, scene_id, dest)? {
        return Ok(other);
    }
    Ok(Resolved::Here(Destination {
        scene_id,
        kind,
        pos,
        rot,
        dungeon,
    }))
}

fn own(world: &World, player: Entity) -> OwnWorld {
    let owner = world.resource::<WorldState>().owner;
    match world.get::<PlayerUid>(player) {
        Some(uid) if uid.0 == owner => OwnWorld::Yes,
        _ => OwnWorld::No,
    }
}

/// A scene of the other world kind belongs to the player's own world of that kind.
fn other_world(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    dest: &TransferDest,
) -> Result<Option<Resolved>, Retcode> {
    let kind = scene_kind(world, scene_id)?.world_kind();
    if kind == world.resource::<WorldOwner>().kind {
        return Ok(None);
    }
    let owner = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    Ok(Some(Resolved::OtherWorld(CrossWorldDest {
        kind,
        owner,
        dest: dest.clone(),
    })))
}

/// Grasscutter's `transferPlayerToScene` choice; official `jumpToScene`'s for the own big world.
pub fn enter_type(origin: &Origin, to: SceneKind, own_world: OwnWorld) -> EnterType {
    let home = to.world_kind() == WorldKind::Home;
    match origin {
        Origin::Arrival(ArrivalFrom::OwnHome) if own_world == OwnWorld::Yes && !home => {
            EnterType::ENTER_JUMP
        }
        Origin::Arrival(ArrivalFrom::Elsewhere) if own_world == OwnWorld::Yes && !home => {
            EnterType::ENTER_BACK
        }
        // Official `beginEnterScene` types a relogin by its scene alone, owner or guest.
        Origin::Arrival(ArrivalFrom::Relogin) if home => EnterType::ENTER_SELF_HOME,
        Origin::Login(_) | Origin::Arrival(_) => match (own_world, home) {
            (OwnWorld::Yes, false) => EnterType::ENTER_SELF,
            (OwnWorld::Yes, true) => EnterType::ENTER_SELF_HOME,
            (OwnWorld::No, false) => EnterType::ENTER_OTHER,
            (OwnWorld::No, true) => EnterType::ENTER_OTHER_HOME,
        },
        Origin::InWorld { same_scene, .. } => {
            if to == SceneKind::Dungeon && *same_scene == SameScene::No {
                EnterType::ENTER_DUNGEON
            } else if *same_scene == SameScene::Yes {
                EnterType::ENTER_GOTO
            } else {
                EnterType::ENTER_JUMP
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::location::SavedPresence;
    use crate::testing::{self, Harness};
    use crate::world::{OwnedScene, SceneLocation, owned_world_mut};

    fn here(resolved: Resolved) -> Destination {
        match resolved {
            Resolved::Here(dest) => dest,
            Resolved::OtherWorld(other) => panic!("resolved to another world: {other:?}"),
        }
    }

    fn with_layout(harness: &mut Harness) {
        harness.set_layout(SceneId(3), testing::layout());
    }

    #[test]
    fn a_point_resolves_to_its_transfer_position() {
        let harness = testing::harness();
        let owner = harness.player(harness.owner);
        let point = TransferDest::Point {
            scene_id: SceneId(3),
            point_id: testing::WAYPOINT,
        };
        let dest = here(resolve(&harness.world, owner, &point).unwrap());
        assert_eq!(dest.scene_id, SceneId(3));
        assert_eq!(dest.kind, SceneKind::BigWorld);
        assert_eq!(dest.pos, Vec3::new(100.0, 200.0, 300.0));
        assert_eq!(dest.rot, Vec3::new(0.0, 90.0, 0.0));
        let missing = TransferDest::Point {
            scene_id: SceneId(3),
            point_id: PointId(999),
        };
        assert_eq!(
            resolve(&harness.world, owner, &missing),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn a_personal_scene_jump_point_goes_to_its_target_scene() {
        let harness = testing::harness();
        let owner = harness.player(harness.owner);
        let jump = TransferDest::Point {
            scene_id: SceneId(3),
            point_id: testing::JUMP_POINT,
        };
        let dest = here(resolve(&harness.world, owner, &jump).unwrap());
        assert_eq!(dest.scene_id, testing::DUNGEON);
        assert_eq!(dest.kind, SceneKind::Dungeon);
        assert_eq!(dest.pos, Vec3::new(5.0, 6.0, 7.0));
    }

    #[test]
    fn resume_from_a_dungeon_returns_to_the_previous_big_world_point() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(SavedPresence {
            cur_scene: Some(testing::DUNGEON),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(1.0, 2.0, 3.0),
            prev_rot: Vec3::new(0.0, 45.0, 0.0),
            resume_at_prev: false,
        });
        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());
        assert_eq!(
            (dest.scene_id, dest.pos, dest.rot),
            (
                SceneId(3),
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.0, 45.0, 0.0)
            )
        );
    }

    #[test]
    fn resume_from_a_home_scene_returns_to_the_previous_big_world_point() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(SavedPresence {
            cur_scene: Some(testing::HOME),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(1.0, 2.0, 3.0),
            prev_rot: Vec3::new(0.0, 45.0, 0.0),
            resume_at_prev: true,
        });

        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());

        let expected = (
            SceneId(3),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 45.0, 0.0),
        );
        assert_eq!((dest.scene_id, dest.pos, dest.rot), expected);
    }

    #[test]
    fn resume_from_a_home_scene_without_a_previous_point_goes_to_the_main_scene() {
        let mut harness = testing::harness();
        with_layout(&mut harness);
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(SavedPresence {
            cur_scene: Some(testing::HOME),
            ..SavedPresence::default()
        });

        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());

        assert_eq!(
            (dest.scene_id, dest.pos),
            (SceneId(3), testing::layout().born_pos)
        );
    }

    #[test]
    fn resume_from_a_home_scene_ignores_a_stale_previous_point() {
        let mut harness = testing::harness();
        with_layout(&mut harness);
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(SavedPresence {
            cur_scene: Some(testing::HOME),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(70.0, 8.0, 90.0),
            prev_rot: Vec3::new(0.0, 45.0, 0.0),
            resume_at_prev: false,
        });

        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());

        assert_eq!(
            (dest.scene_id, dest.pos),
            (SceneId(3), testing::layout().born_pos)
        );
    }

    #[test]
    fn a_relogin_inside_the_own_home_resumes_there_not_at_the_big_world_return_point() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;
        harness.world.resource_mut::<WorldState>().main_scene = None;
        harness.world.entity_mut(owner).insert(SavedPresence {
            cur_scene: Some(testing::HOME),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(1.0, 2.0, 3.0),
            prev_rot: Vec3::new(0.0, 45.0, 0.0),
            resume_at_prev: true,
        });
        let in_home = SceneLocation {
            last_valid_pos: Vec3::new(10.0, 0.0, 10.0),
            last_valid_rot: Vec3::new(0.0, 30.0, 0.0),
            ..SceneLocation::default()
        };
        let in_home_scene = OwnedScene {
            owner_location: Some(in_home),
            ..OwnedScene::default()
        };
        let mut owned = owned_world_mut(&mut harness.world).unwrap();
        owned.scenes.insert(testing::HOME, in_home_scene);

        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());

        let expected = (
            testing::HOME,
            in_home.last_valid_pos,
            in_home.last_valid_rot,
        );
        assert_eq!((dest.scene_id, dest.pos, dest.rot), expected);
    }

    #[test]
    fn resume_goes_to_the_last_valid_location_inside_the_layout_else_born() {
        let mut harness = testing::harness();
        with_layout(&mut harness);
        let owner = harness.player(harness.owner);
        let inside_pos = Vec3::new(10.0, 0.0, 10.0);
        let outside_pos = Vec3::new(9000.0, 0.0, 9000.0);
        let outside = SceneLocation {
            pos: inside_pos,
            last_valid_pos: outside_pos,
            ..SceneLocation::default()
        };
        owned_world_mut(&mut harness.world).unwrap().scenes.insert(
            SceneId(3),
            OwnedScene {
                owner_location: Some(outside),
                ..OwnedScene::default()
            },
        );
        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());
        assert_eq!(dest.scene_id, SceneId(3));
        assert_eq!(dest.pos, testing::layout().born_pos);

        let inside = SceneLocation {
            pos: outside_pos,
            rot: Vec3::new(0.0, 90.0, 0.0),
            last_valid_pos: inside_pos,
            last_valid_rot: Vec3::new(0.0, 30.0, 0.0),
        };
        let mut owned = owned_world_mut(&mut harness.world).unwrap();
        owned.scenes.get_mut(&SceneId(3)).unwrap().owner_location = Some(inside);
        let dest = here(resolve(&harness.world, owner, &TransferDest::Resume).unwrap());
        assert_eq!(
            (dest.pos, dest.rot),
            (inside.last_valid_pos, inside.last_valid_rot)
        );
    }

    #[test]
    fn a_home_scene_from_a_big_world_is_other_world() {
        let harness = testing::harness();
        let owner = harness.player(harness.owner);
        let home = TransferDest::Born {
            scene_id: testing::HOME,
        };
        assert_eq!(
            resolve(&harness.world, owner, &home),
            Ok(Resolved::OtherWorld(CrossWorldDest {
                kind: WorldKind::Home,
                owner: harness.owner,
                dest: home.clone(),
            }))
        );
    }

    #[test]
    fn a_dummy_point_resolves_to_its_pos_and_rot_and_a_missing_one_is_not_found_config() {
        let harness = testing::harness();
        let owner = harness.player(harness.owner);
        let dummy = |name: &str| TransferDest::DummyPoint {
            scene_id: SceneId(3),
            name: Arc::from(name),
        };

        let dest = here(resolve(&harness.world, owner, &dummy(testing::DUMMY_POINT)).unwrap());
        let point = testing::dummy_point();
        assert_eq!(
            (dest.scene_id, dest.pos, dest.rot),
            (SceneId(3), point.pos, point.rot)
        );
        assert_eq!(
            resolve(&harness.world, owner, &dummy("Qixing_01")),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn a_dungeon_is_born_at_its_first_script_born_point_and_a_room_at_its_born_pos() {
        let mut harness = testing::harness();
        harness.set_layout(testing::DUNGEON, testing::layout());
        harness.set_layout(testing::ROOM, testing::layout());
        let first = DummyPoint {
            pos: Vec3::new(518.625, 74.161, 494.55),
            rot: Vec3::new(0.0, 180.0, 0.0),
        };
        let points = [(testing::DUNGEON, first), (testing::ROOM, first)];
        harness
            .world
            .insert_resource(SceneBornPoints(Arc::new(points.into())));
        let owner = harness.player(harness.owner);

        let entry = TransferDest::Dungeon {
            scene_id: testing::DUNGEON,
            dungeon_id: DungeonId(1),
            at: None,
        };
        let revive = TransferDest::Born {
            scene_id: testing::DUNGEON,
        };
        for dest in [entry, revive] {
            let dest = here(resolve(&harness.world, owner, &dest).unwrap());
            assert_eq!((dest.pos, dest.rot), (first.pos, first.rot));
        }
        let room = TransferDest::Born {
            scene_id: testing::ROOM,
        };
        let dest = here(resolve(&harness.world, owner, &room).unwrap());
        let layout = testing::layout();
        assert_eq!((dest.pos, dest.rot), (layout.born_pos, layout.born_rot));
    }

    #[test]
    fn an_unknown_scene_is_invalid_scene_id() {
        let harness = testing::harness();
        let owner = harness.player(harness.owner);
        let unknown = TransferDest::Born {
            scene_id: SceneId(404),
        };
        assert_eq!(
            resolve(&harness.world, owner, &unknown),
            Err(Retcode::INVALID_SCENE_ID)
        );
        let born_without_layout = TransferDest::Born {
            scene_id: SceneId(3),
        };
        assert_eq!(
            resolve(&harness.world, owner, &born_without_layout),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    fn in_world(same_scene: SameScene) -> Origin {
        Origin::InWorld {
            scene_id: SceneId(3),
            pos: Vec3::ZERO,
            same_scene,
        }
    }

    #[test]
    fn enter_type_is_goto_in_the_same_scene() {
        let origin = in_world(SameScene::Yes);
        let to = SceneKind::BigWorld;
        assert_eq!(
            enter_type(&origin, to, OwnWorld::Yes),
            EnterType::ENTER_GOTO
        );
        let elsewhere = in_world(SameScene::No);
        assert_eq!(
            enter_type(&elsewhere, to, OwnWorld::Yes),
            EnterType::ENTER_JUMP
        );
    }

    #[test]
    fn enter_type_is_dungeon_when_entering_a_dungeon() {
        let origin = in_world(SameScene::No);
        assert_eq!(
            enter_type(&origin, SceneKind::Dungeon, OwnWorld::Yes),
            EnterType::ENTER_DUNGEON
        );
    }

    #[test]
    fn enter_type_is_other_for_a_guest_arrival() {
        let arrival = Origin::Arrival(ArrivalFrom::Elsewhere);
        let big = SceneKind::BigWorld;
        assert_eq!(
            enter_type(&arrival, big, OwnWorld::No),
            EnterType::ENTER_OTHER
        );
        assert_eq!(
            enter_type(&arrival, SceneKind::HomeWorld, OwnWorld::No),
            EnterType::ENTER_OTHER_HOME
        );
        let login = Origin::Login(crate::enter::LoginEnterKind::Fresh);
        assert_eq!(
            enter_type(&login, big, OwnWorld::Yes),
            EnterType::ENTER_SELF
        );
        assert_eq!(
            enter_type(&login, SceneKind::HomeWorld, OwnWorld::Yes),
            EnterType::ENTER_SELF_HOME
        );
    }

    #[test]
    fn a_relogin_into_a_home_is_self_home_even_for_a_guest() {
        let relogin = Origin::Arrival(ArrivalFrom::Relogin);
        assert_eq!(
            enter_type(&relogin, SceneKind::HomeWorld, OwnWorld::No),
            EnterType::ENTER_SELF_HOME
        );
        assert_eq!(
            enter_type(&relogin, SceneKind::BigWorld, OwnWorld::No),
            EnterType::ENTER_OTHER
        );
    }

    #[test]
    fn the_own_big_world_is_a_jump_from_the_own_home_and_a_return_from_elsewhere() {
        let big = SceneKind::BigWorld;
        let from_home = Origin::Arrival(ArrivalFrom::OwnHome);
        assert_eq!(
            enter_type(&from_home, big, OwnWorld::Yes),
            EnterType::ENTER_JUMP
        );
        let from_elsewhere = Origin::Arrival(ArrivalFrom::Elsewhere);
        assert_eq!(
            enter_type(&from_elsewhere, big, OwnWorld::Yes),
            EnterType::ENTER_BACK
        );
        assert_eq!(
            enter_type(&from_home, SceneKind::HomeWorld, OwnWorld::Yes),
            EnterType::ENTER_SELF_HOME
        );
    }

    #[test]
    fn every_reason_comes_back_from_its_code() {
        for reason in TransferReason::ALL {
            assert_eq!(TransferReason::from_code(reason.code()), Some(reason));
        }
        assert_eq!(TransferReason::from_code(0), None);
        assert_eq!(TransferReason::from_code(9999), None);
    }

    #[test]
    fn reason_codes_match_the_enter_reason_values() {
        use TransferReason::*;
        let codes = [
            (Login, 1),
            (DungeonReviveOnWaypoint, 12),
            (DungeonEnter, 13),
            (DungeonQuit, 14),
            (Gm, 21),
            (QuestRollback, 31),
            (Revival, 32),
            (PersonalScene, 41),
            (TransPoint, 42),
            (ClientTransmit, 43),
            (ForceDragBack, 44),
            (TeamKick, 51),
            (TeamJoin, 52),
            (TeamBack, 53),
            (DungeonInviteAccept, 55),
            (Lua, 56),
            (HostFromSingleToMp, 58),
            (AnchorPoint, 60),
            (ReloadTerrain, 62),
            (EnterHome, 64),
            (ExitHome, 65),
            (ChangeHomeModule, 66),
            (Gallery, 67),
            (HomeSceneJump, 68),
            (TalkExec, 78),
            (IrodoriMaster, 82),
            (GalleryBack, 83),
            (VintageHunting, 87),
            (FungusFighter, 88),
        ];
        for (reason, code) in codes {
            assert_eq!(reason.code(), code, "{reason:?}");
        }
    }
}
