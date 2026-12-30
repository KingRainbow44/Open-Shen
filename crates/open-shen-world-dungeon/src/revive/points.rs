//! Way points and slip revive points players pass, and the spot a quest's transmit sets.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonSlipRevivePointActivateReq, DungeonSlipRevivePointActivateRsp,
    DungeonWayPointActivateReq, DungeonWayPointActivateRsp, DungeonWayPointNotify,
};
use open_shen_resources::ScenePointKind;
use open_shen_types::{DungeonId, PointId, Retcode, SceneId, Uid, Vec3};
use open_shen_world_scene::scene::scene_entity;

use crate::error::DungeonError;
use crate::instance::{DungeonScene, dungeon_of};

/// Where a quest wants the fallen back up, instead of at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StoryRevive {
    pub pos: Vec3,
    pub rot: Vec3,
}

/// The spot a player's running quest step names in the dungeon.
pub type StepRevive = fn(&World, Entity, DungeonId) -> Option<StoryRevive>;

/// Set by the game seam, which alone reaches the quests.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StepReviveHook(pub Option<StepRevive>);

/// Remembers the spot on the scene's running dungeon, for a quest that sent the player there.
///
/// It ends at the next new point, or with the visit.
pub fn set_story_revive(world: &mut World, scene_id: SceneId, story: StoryRevive) {
    let instance =
        scene_entity(world, scene_id).and_then(|scene| world.get_mut::<DungeonScene>(scene));
    if let Some(mut instance) = instance {
        instance.story_revive = Some(story);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PointList {
    Way,
    SlipRevive,
}

impl PointList {
    const fn kind(self) -> ScenePointKind {
        match self {
            Self::Way => ScenePointKind::DungeonWayPoint,
            Self::SlipRevive => ScenePointKind::DungeonSlipRevivePoint,
        }
    }

    /// Marks the list's newest point as reached, which ends the story's spot.
    fn stamp(self, instance: &mut DungeonScene, now_s: u64) {
        instance.story_revive = None;
        match self {
            Self::Way => instance.way_stamp = now_s,
            Self::SlipRevive => instance.slip_stamp = now_s,
        }
    }
}

const RESET_BANNED: &str = "way points wait for an arrival after a reset";

/// Appends the point once, true when it is new.
fn activate(
    world: &mut World,
    player: Entity,
    point_id: PointId,
    list: PointList,
) -> Result<(Entity, bool), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let scene_id = world
        .get::<DungeonScene>(scene)
        .map_or(SceneId::default(), |instance| instance.def.scene_id);
    if point_kind(world, scene_id, point_id) != Some(list.kind()) {
        return Err(DungeonError::BadPoint(point_id, scene_id));
    }

    let now_s = world.resource::<WallClock>().now().as_secs();
    let mut instance = world
        .get_mut::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    if list == PointList::Way && instance.reset_ban {
        return Err(DungeonError::Rejected(RESET_BANNED));
    }

    let points = match list {
        PointList::Way => &mut instance.way_points,
        PointList::SlipRevive => &mut instance.slip_points,
    };

    let added = !points.contains(&point_id);
    if added {
        points.push(point_id);
        list.stamp(&mut instance, now_s);
    }

    Ok((scene, added))
}

/// `DungeonWayPointNotify` goes to every player of the instance before the response.
pub(crate) fn on_way_point_activate(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonWayPointActivateReq,
) -> DungeonWayPointActivateRsp {
    let point_id = PointId(req.way_point_id);
    let retcode = match activate(world, ctx.player, point_id, PointList::Way) {
        Ok((scene, added)) => {
            if added {
                broadcast_new_point(world, scene, point_id);
            }
            Retcode::SUCC
        }
        Err(error) => error.retcode(),
    };

    DungeonWayPointActivateRsp {
        retcode: retcode.0,
        way_point_id: req.way_point_id,
        ..DungeonWayPointActivateRsp::default()
    }
}

pub(crate) fn on_slip_revive_point_activate(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonSlipRevivePointActivateReq,
) -> DungeonSlipRevivePointActivateRsp {
    let point_id = PointId(req.slip_revive_point_id);
    let retcode = match activate(world, ctx.player, point_id, PointList::SlipRevive) {
        Ok(_) => Retcode::SUCC,
        Err(error) => error.retcode(),
    };

    DungeonSlipRevivePointActivateRsp {
        retcode: retcode.0,
        slip_revive_point_id: req.slip_revive_point_id,
        ..DungeonSlipRevivePointActivateRsp::default()
    }
}

/// Lua `ActivateDungeonCheckPoint`: activations with repeats allowed, keyed by scene.
pub fn activate_check_point(
    world: &mut World,
    scene: Entity,
    point_id: PointId,
) -> Result<(), DungeonError> {
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let (scene_id, banned) = (instance.def.scene_id, instance.reset_ban);
    let list = match point_kind(world, scene_id, point_id) {
        Some(ScenePointKind::DungeonWayPoint) => PointList::Way,
        Some(ScenePointKind::DungeonSlipRevivePoint) => PointList::SlipRevive,
        _ => return Err(DungeonError::BadPoint(point_id, scene_id)),
    };

    if list == PointList::Way && banned {
        return Err(DungeonError::Rejected(RESET_BANNED));
    }

    let now_s = world.resource::<WallClock>().now().as_secs();
    let mut instance = world
        .get_mut::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let points = match list {
        PointList::Way => &mut instance.way_points,
        PointList::SlipRevive => &mut instance.slip_points,
    };

    let known = points.contains(&point_id);
    // A known point is stamped again, which makes it the newest.
    points.retain(|point| *point != point_id);
    points.push(point_id);
    list.stamp(&mut instance, now_s);
    if list == PointList::Way && !known {
        broadcast_new_point(world, scene, point_id);
    }

    Ok(())
}

fn point_kind(world: &World, scene_id: SceneId, point_id: PointId) -> Option<ScenePointKind> {
    world
        .resource::<GameData>()
        .0
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .map(|point| point.kind)
}

fn broadcast_new_point(world: &mut World, scene: Entity, point_id: PointId) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };

    let notify = DungeonWayPointNotify {
        active_way_point_list: vec![point_id.0],
        is_add: true,
        ..DungeonWayPointNotify::default()
    };

    let players = instance.players.clone();
    send(world, Recipient::Players(players), notify);
}

/// Sends the whole list at the scene init, not an add.
pub(crate) fn notify_way_points(world: &mut World, scene: Entity, uid: Uid) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let notify = DungeonWayPointNotify {
        active_way_point_list: instance.way_points.iter().map(|point| point.0).collect(),
        is_add: false,
        ..DungeonWayPointNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enter::{RestartReason, restart};
    use crate::instance::pass::PassInput;
    use crate::instance::pass_input;
    use crate::testing::*;

    fn activate_way(harness: &mut Harness, point: PointId) -> DungeonWayPointActivateRsp {
        let req = DungeonWayPointActivateReq {
            way_point_id: point.0,
            ..DungeonWayPointActivateReq::default()
        };
        harness.request(OWNER, req)
    }

    #[test]
    fn an_arrival_gets_the_whole_way_point_list() {
        let mut harness = Harness::new();

        harness.enter(OWNER, FIGHT);

        let sent = harness.sent::<DungeonWayPointNotify>();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].1.active_way_point_list.is_empty());
        assert!(!sent[0].1.is_add);
    }

    #[test]
    fn a_new_way_point_is_announced_to_the_instance() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.sent::<DungeonWayPointNotify>();

        let rsp = activate_way(&mut harness, WAY_POINT);
        let again = activate_way(&mut harness, WAY_POINT);

        assert_eq!((rsp.retcode, again.retcode), (0, 0));
        let sent = harness.sent::<DungeonWayPointNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(sent[0].1.active_way_point_list, [WAY_POINT.0]);
        assert!(sent[0].1.is_add);
        assert_eq!(harness.instance().way_points, [WAY_POINT]);
    }

    #[test]
    fn a_point_of_another_kind_is_refused() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let rsp = activate_way(&mut harness, SLIP_POINT);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.instance().way_points.is_empty());
    }

    fn activate_by_script(harness: &mut Harness, point: PointId) -> Result<(), DungeonError> {
        let scene = harness.dungeon_scene().unwrap();
        let activated = activate_check_point(&mut harness.world, scene, point);
        harness.settle();

        activated
    }

    #[test]
    fn a_script_activation_announces_a_new_way_point_once() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.sent::<DungeonWayPointNotify>();

        activate_by_script(&mut harness, WAY_POINT).unwrap();
        activate_by_script(&mut harness, WAY_POINT).unwrap();

        let sent = harness.sent::<DungeonWayPointNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(sent[0].1.active_way_point_list, [WAY_POINT.0]);
        assert!(sent[0].1.is_add);
        assert_eq!(harness.instance().way_points, [WAY_POINT]);
    }

    #[test]
    fn a_script_activation_of_a_known_point_makes_it_the_newest() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        activate_by_script(&mut harness, WAY_POINT).unwrap();
        activate_by_script(&mut harness, LATER_WAY_POINT).unwrap();
        activate_by_script(&mut harness, WAY_POINT).unwrap();

        assert_eq!(harness.instance().way_points, [LATER_WAY_POINT, WAY_POINT]);
    }

    #[test]
    fn a_script_activation_takes_a_slip_point_and_refuses_any_other_point() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.sent::<DungeonWayPointNotify>();

        activate_by_script(&mut harness, SLIP_POINT).unwrap();
        let unknown = activate_by_script(&mut harness, PointId(99));

        assert!(matches!(unknown, Err(DungeonError::BadPoint(..))));
        assert_eq!(harness.instance().slip_points, [SLIP_POINT]);
        assert!(harness.instance().way_points.is_empty());
        assert!(harness.sent::<DungeonWayPointNotify>().is_empty());
    }

    #[test]
    fn a_script_way_point_after_a_reset_waits_for_an_arrival() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        let player = harness.player(OWNER);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();
        restart(&mut harness.world, player, RestartReason::DailyRestart).unwrap();
        harness.settle();

        let banned = activate_by_script(&mut harness, WAY_POINT);
        let slip = activate_by_script(&mut harness, SLIP_POINT);
        harness.arrive(OWNER);
        let arrived = activate_by_script(&mut harness, WAY_POINT);

        assert!(banned.is_err());
        assert!(slip.is_ok());
        assert!(arrived.is_ok());
        assert_eq!(harness.instance().way_points, [WAY_POINT]);
    }

    #[test]
    fn a_client_way_point_after_a_reset_waits_for_an_arrival() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        let player = harness.player(OWNER);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();
        restart(&mut harness.world, player, RestartReason::DailyRestart).unwrap();
        harness.settle();

        let banned = activate_way(&mut harness, WAY_POINT);
        harness.arrive(OWNER);
        let arrived = activate_way(&mut harness, WAY_POINT);

        assert_eq!(banned.retcode, Retcode::FAIL.0);
        assert_eq!(arrived.retcode, 0);
        assert_eq!(harness.instance().way_points, [WAY_POINT]);
    }

    #[test]
    fn a_script_activation_off_an_instance_is_not_in_a_dungeon() {
        let mut harness = Harness::new();
        let big_world = harness
            .world
            .get::<open_shen_world_scene::enter::ScenePresence>(harness.player(OWNER));
        let scene = big_world.unwrap().scene;

        let activated = activate_check_point(&mut harness.world, scene, WAY_POINT);

        assert!(matches!(activated, Err(DungeonError::NotInDungeon)));
    }

    #[test]
    fn a_slip_revive_point_is_kept_apart() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let req = DungeonSlipRevivePointActivateReq {
            slip_revive_point_id: SLIP_POINT.0,
            ..DungeonSlipRevivePointActivateReq::default()
        };

        let rsp: DungeonSlipRevivePointActivateRsp = harness.request(OWNER, req);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(harness.instance().slip_points, [SLIP_POINT]);
        assert!(harness.instance().way_points.is_empty());
    }
}
