//! Dungeon way points and slip revive points the client activates as players pass them.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonSlipRevivePointActivateReq, DungeonSlipRevivePointActivateRsp,
    DungeonWayPointActivateReq, DungeonWayPointActivateRsp, DungeonWayPointNotify,
};
use open_shen_resources::ScenePointKind;
use open_shen_types::{PointId, Retcode, SceneId, Uid};

use crate::error::DungeonError;
use crate::instance::{DungeonScene, dungeon_of};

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
}

/// Appends the point once; true when it is new.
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
    let kind = world
        .resource::<GameData>()
        .0
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .map(|point| point.kind);
    if kind != Some(list.kind()) {
        return Err(DungeonError::BadPoint(point_id, scene_id));
    }

    let mut instance = world
        .get_mut::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let points = match list {
        PointList::Way => &mut instance.way_points,
        PointList::SlipRevive => &mut instance.slip_points,
    };
    let added = !points.contains(&point_id);
    if added {
        points.push(point_id);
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

/// Official `notifyActivatedWayPoints` on arrival: the whole list, not an add.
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
