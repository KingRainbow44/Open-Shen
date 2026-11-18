use open_shen_ecs::prelude::*;
use open_shen_resources::ScenePointKind;
use open_shen_types::{PointId, Retcode, SceneId};
use tracing::debug;

use crate::entity::Transform;
use crate::events::TransPointUnlocked;
use crate::team::current_avatar;

/// Unlock reach in metres; official reads it from server config.
pub const POINT_REACH: f32 = 20.0;

/// The point exists, is a trans point, and the current avatar stands within `POINT_REACH` of it.
pub fn check_point_reach(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    point_id: PointId,
) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let point = data
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .filter(|point| {
            matches!(
                point.kind,
                ScenePointKind::SceneTransPoint | ScenePointKind::VirtualTransPoint
            )
        })
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let at = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map(|transform| transform.pos)
        .ok_or(Retcode::FAIL)?;
    let distance = at.distance(point.pos);
    if distance > POINT_REACH {
        debug!("point {point_id} of scene {scene_id} is {distance} m from {player}");
        return Err(Retcode::POINT_TOO_FAR);
    }
    Ok(())
}

/// 032's `UnlockTransPointReq` transaction calls this after its own checks.
pub fn announce_point_unlock(
    world: &mut World,
    player: Entity,
    scene_id: SceneId,
    point_id: PointId,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    emit(
        world,
        TransPointUnlocked {
            uid,
            scene_id,
            point_id,
        },
    );
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing;

    #[test]
    fn check_point_reach_refuses_far_points() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let scene = SceneId(3);
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, testing::WAYPOINT),
            Err(Retcode::POINT_TOO_FAR)
        );
        let avatar = current_avatar(&harness.world, owner).unwrap();
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = Vec3::new(95.0, 210.0, 315.0);
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, testing::WAYPOINT),
            Ok(())
        );
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, testing::JUMP_POINT),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, PointId(404)),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn announcing_an_unlock_emits_trans_point_unlocked() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        announce_point_unlock(&mut harness.world, owner, SceneId(3), testing::WAYPOINT);
        harness.settle();
        assert_eq!(
            harness.events::<TransPointUnlocked>(),
            [TransPointUnlocked {
                uid: harness.owner,
                scene_id: SceneId(3),
                point_id: testing::WAYPOINT,
            }]
        );
    }
}
