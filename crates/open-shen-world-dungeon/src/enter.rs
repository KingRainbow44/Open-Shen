//! Entering, quitting and restarting a dungeon, the world half of official `PlayerDungeonComp`.

use open_shen_ecs::prelude::*;
use open_shen_types::{DungeonId, LifeState, PointId, Retcode, SceneId, SceneType, Vec3};
use open_shen_world_combat::Life;
use open_shen_world_scene::enter::{
    Entering, ScenePresence, TransferDest, TransferReason, begin_transfer, can_transfer,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::location::PlayerLocation;
use open_shen_world_scene::scene::{
    despawn_scene, get_or_spawn_scene_of_kind, players_in_scene, scene_entity,
};
use open_shen_world_scene::team::on_field;
use tracing::{debug, warn};

use crate::def::{DungeonDef, DungeonKind, Involve};
use crate::error::DungeonError;
use crate::events::DungeonLeft;
use crate::instance::{DungeonPhase, DungeonScene, create, dungeon_of, reset};
use crate::settle::{DungeonOutcome, FailReason, settle};

/// Where a quit without a `ReturnPoint` lands, with a warning.
const FALLBACK_SCENE: SceneId = SceneId(3);

#[derive(Clone, Debug, PartialEq)]
pub struct EnterPlan {
    pub dungeon_id: DungeonId,
    /// The entrance's scene and point; its `tranPos` is where quit and a logout return to.
    pub entry_point: Option<(SceneId, PointId)>,
    /// The first is the creator.
    pub players: Vec<Entity>,
}

/// Runtime only: where `quit` sends the player. The saved return is 041's `SavedPresence.prev_*`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ReturnPoint {
    pub scene_id: SceneId,
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitReason {
    Client,
    /// The all-dead prompt's give up.
    DieOption,
    CountdownElapsed,
}

/// Base `DungeonRestartReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartReason {
    DieRetry,
    DailyRestart,
}

/// World-side checks only: the def exists, the world allows the involve type, all can transfer.
pub fn check_enter(world: &World, plan: &EnterPlan) -> Result<(), DungeonError> {
    let id = plan.dungeon_id;
    let refuse = |retcode| Err(DungeonError::Refused(id, retcode));
    let def = DungeonDef::resolve(world.resource::<GameData>(), id)?;
    if plan.players.is_empty() || !is_dungeon_scene(world, def.scene_id) {
        return refuse(Retcode::DUNGEON_ENTER_FAIL);
    }
    if def.involve == Involve::OnlySingle && world.resource::<PlayerIndex>().len() > 1 {
        return match def.kind {
            DungeonKind::Plot => refuse(Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP),
            _ => refuse(Retcode::DUNGEON_ENTER_FAIL),
        };
    }
    let busy = scene_entity(world, def.scene_id)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .is_some_and(|instance| instance.def.id != id);
    if busy {
        return refuse(Retcode::DUNGEON_ENTER_FAIL);
    }

    for player in &plan.players {
        if dungeon_of(world, *player).is_some() {
            return refuse(Retcode::DUNGEON_ENTER_FAIL);
        }
        if let Err(retcode) = can_transfer(world, *player) {
            return refuse(retcode);
        }
    }
    Ok(())
}

fn is_dungeon_scene(world: &World, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    data.scene()
        .scenes
        .get(scene_id)
        .is_some_and(|row| row.scene_type == SceneType::Dungeon)
}

/// An instance already running joins the players; returns the dungeon's scene entity.
pub fn enter(world: &mut World, plan: EnterPlan) -> Result<Entity, DungeonError> {
    check_enter(world, &plan)?;
    let id = plan.dungeon_id;
    let def = DungeonDef::resolve(world.resource::<GameData>(), id)?;
    let scene_id = def.scene_id;
    let scene = get_or_spawn_scene_of_kind(world, scene_id, SceneKind::Dungeon)
        .map_err(|error| DungeonError::Refused(id, error.retcode()))?;
    let created = world.get::<DungeonScene>(scene).is_none();
    if created {
        let creator = world
            .get::<PlayerUid>(plan.players[0])
            .map(|uid| uid.0)
            .unwrap_or_default();
        create(world, scene, def, creator, plan.entry_point);
    }

    let mut refused = None;
    for player in &plan.players {
        if let Err(retcode) = enter_one(world, *player, scene, &plan) {
            debug!("{player} cannot enter dungeon {id}: {retcode:?}");
            refused = Some(retcode);
        }
    }
    let joined = world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| !instance.players.is_empty());
    if joined {
        return Ok(scene);
    }

    if created {
        drop_unused(world, scene);
    }
    Err(DungeonError::Refused(
        id,
        refused.unwrap_or(Retcode::DUNGEON_ENTER_FAIL),
    ))
}

fn enter_one(
    world: &mut World,
    player: Entity,
    scene: Entity,
    plan: &EnterPlan,
) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let scene_id = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.scene_id)
        .ok_or(Retcode::FAIL)?;
    let back = return_point(world, player, plan.entry_point)?;
    let dest = TransferDest::Dungeon {
        scene_id,
        dungeon_id: plan.dungeon_id,
        at: None,
    };
    begin_transfer(world, player, dest, TransferReason::DungeonEnter)?;

    world.entity_mut(player).insert(back);
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene)
        && !instance.players.contains(&uid)
    {
        instance.players.push(uid);
    }
    Ok(())
}

/// The entrance's `tranPos` when given, else where the player stands.
fn return_point(
    world: &World,
    player: Entity,
    entry_point: Option<(SceneId, PointId)>,
) -> Result<ReturnPoint, Retcode> {
    if let Some((scene_id, point_id)) = entry_point {
        let data = &world.resource::<GameData>().0;
        let point = data
            .scene()
            .points
            .get(&scene_id)
            .and_then(|points| points.get(point_id))
            .ok_or(Retcode::NOT_FOUND_CONFIG)?;
        let (pos, rot) = if point.tran_pos == Vec3::ZERO {
            (point.pos, point.rot)
        } else {
            (point.tran_pos, point.tran_rot)
        };
        return Ok(ReturnPoint { scene_id, pos, rot });
    }
    let scene_id = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::CUR_SCENE_IS_NULL)?
        .scene_id;
    let location = world
        .get::<PlayerLocation>(player)
        .copied()
        .unwrap_or_default();
    Ok(ReturnPoint {
        scene_id,
        pos: location.last_valid_pos,
        rot: location.last_valid_rot,
    })
}

/// A scene this call spawned for nobody goes again, as 039 drops an unused one.
fn drop_unused(world: &mut World, scene: Entity) {
    let Some(scene_id) = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.scene_id)
    else {
        return;
    };
    let mut entering = world.query::<&Entering>();
    let heading = entering
        .iter(world)
        .any(|entering| entering.dest.scene_id == scene_id);
    if heading || !players_in_scene(world, scene).is_empty() {
        world.entity_mut(scene).remove::<DungeonScene>();
        return;
    }
    despawn_scene(world, scene);
}

/// A lone player leaving a running instance settles it first: a cancel, or a fail on giving up.
pub fn quit(world: &mut World, player: Entity, reason: QuitReason) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let (id, phase, alone) = (instance.def.id, instance.phase, instance.players == [uid]);
    if phase == DungeonPhase::Running && alone {
        let outcome = match reason {
            QuitReason::DieOption => DungeonOutcome::Fail(FailReason::Quit),
            QuitReason::Client | QuitReason::CountdownElapsed => DungeonOutcome::Cancel,
        };
        settle(world, scene, outcome);
    }

    let back = world.get::<ReturnPoint>(player).copied();
    let dest = match back {
        Some(back) => TransferDest::Pos {
            scene_id: back.scene_id,
            pos: back.pos,
            rot: Some(back.rot),
        },
        None => {
            warn!("{uid} quits dungeon {id} without a return point, sent to the born point");
            TransferDest::Born {
                scene_id: FALLBACK_SCENE,
            }
        }
    };
    begin_transfer(world, player, dest, TransferReason::DungeonQuit)
        .map_err(|retcode| DungeonError::Refused(id, retcode))?;

    world.entity_mut(player).remove::<ReturnPoint>();
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.players.retain(|other| *other != uid);
    }
    emit(
        world,
        DungeonLeft {
            uid,
            dungeon_id: id,
            reason,
        },
    );
    Ok(())
}

/// Official `checkRestartDungeon`'s world checks, then the instance resets in place.
pub fn restart(
    world: &mut World,
    player: Entity,
    reason: RestartReason,
) -> Result<Entity, DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let (id, scene_id) = (instance.def.id, instance.def.scene_id);
    if let Err(retcode) = may_restart(world, player, instance, reason) {
        return Err(DungeonError::Refused(id, retcode));
    }
    let players = instance.players.clone();

    reset(world, scene);
    for uid in players {
        let Some(member) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        let dest = TransferDest::Dungeon {
            scene_id,
            dungeon_id: id,
            at: None,
        };
        if let Err(retcode) = begin_transfer(world, member, dest, TransferReason::DungeonEnter) {
            warn!("{uid} is not moved by the restart of dungeon {id}: {retcode:?}");
        }
    }
    Ok(scene)
}

fn may_restart(
    world: &World,
    player: Entity,
    instance: &DungeonScene,
    reason: RestartReason,
) -> Result<(), Retcode> {
    if instance.phase == DungeonPhase::Closing {
        return Err(Retcode::DUNGEON_IN_FORCE_QUIT);
    }
    let owner = world.resource::<WorldOwner>().uid;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return Err(Retcode::FAIL);
    }
    match reason {
        RestartReason::DailyRestart => {
            let daily = matches!(
                instance.def.kind,
                DungeonKind::DailyFight
                    | DungeonKind::BlitzRush
                    | DungeonKind::MiniEldritch
                    | DungeonKind::SummerV2
                    | DungeonKind::WindField
            );
            let succeeded = instance.phase == DungeonPhase::Settled(DungeonOutcome::Success);
            if !daily || !succeeded || instance.def.forbid_restart {
                return Err(Retcode::FAIL);
            }
        }
        RestartReason::DieRetry => {
            let all_dead = instance.players.iter().all(|uid| {
                world
                    .resource::<PlayerIndex>()
                    .get(*uid)
                    .is_some_and(|member| team_dead(world, member))
            });
            if !all_dead {
                return Err(Retcode::DUNGEON_REPLAY_NEED_ALL_PLAYER_DIE);
            }
        }
    }
    Ok(())
}

pub(crate) fn team_dead(world: &World, player: Entity) -> bool {
    let field = on_field(world, player);
    !field.is_empty()
        && field.iter().all(|avatar| {
            world
                .get::<Life>(*avatar)
                .is_some_and(|life| life.state == LifeState::Dead)
        })
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::location::SavedPresence;

    use super::*;
    use crate::testing::*;

    fn plan(harness: &Harness, dungeon_id: DungeonId) -> EnterPlan {
        EnterPlan {
            dungeon_id,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            players: vec![harness.player(OWNER)],
        }
    }

    #[test]
    fn an_entry_point_with_tran_pos_sets_the_return_location() {
        let mut harness = Harness::new();

        harness.enter(OWNER, FIGHT);

        let player = harness.player(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
        let saved = harness.world.get::<SavedPresence>(player).copied().unwrap();
        assert_eq!(saved.prev_scene, Some(BIG_WORLD));
        assert_eq!(saved.prev_pos, ENTRANCE_TRAN_POS);
        assert!(saved.resume_at_prev);
    }

    #[test]
    fn quit_goes_back_to_the_return_point() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        assert_eq!(entering.dest.pos, ENTRANCE_TRAN_POS);
        assert!(harness.world.get::<ReturnPoint>(player).is_none());
    }

    #[test]
    fn a_single_player_dungeon_is_refused_in_co_op() {
        let mut harness = Harness::new();
        harness.add_guest();

        let fight = check_enter(&harness.world, &plan(&harness, FIGHT));
        let plot = check_enter(&harness.world, &plan(&harness, PLOT));
        let daily = check_enter(&harness.world, &plan(&harness, DAILY));

        let code = |checked: Result<(), DungeonError>| checked.map_err(|error| error.retcode());
        assert_eq!(code(fight), Err(Retcode::DUNGEON_ENTER_FAIL));
        assert_eq!(code(plot), Err(Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP));
        assert_eq!(code(daily), Ok(()));
    }

    #[test]
    fn an_unknown_dungeon_is_refused_without_a_scene() {
        let mut harness = Harness::new();
        let unknown = plan(&harness, DungeonId(404));

        let entered = enter(&mut harness.world, unknown);

        assert!(matches!(entered, Err(DungeonError::UnknownDungeon(_))));
        assert_eq!(harness.dungeon_scene(), None);
    }

    #[test]
    fn a_player_in_a_dungeon_cannot_enter_another() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let again = check_enter(&harness.world, &plan(&harness, FIGHT));

        assert!(matches!(again, Err(DungeonError::Refused(_, _))));
    }

    #[test]
    fn the_quit_request_answers_success() {
        use open_shen_proto::game::{PlayerQuitDungeonReq, PlayerQuitDungeonRsp};

        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let req = PlayerQuitDungeonReq {
            point_id: ENTRANCE.0,
            ..PlayerQuitDungeonReq::default()
        };
        let rsp: PlayerQuitDungeonRsp = harness.request(OWNER, req);

        assert_eq!((rsp.retcode, rsp.point_id), (0, ENTRANCE.0));
    }
}
