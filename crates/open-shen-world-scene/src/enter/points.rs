use open_shen_ecs::prelude::*;
use open_shen_resources::ScenePointKind;
use open_shen_types::{PointId, Retcode, SceneId};
use tracing::debug;

use crate::config::WorldSceneConfig;
use crate::enter::ScenePresence;
use crate::entity::Transform;
use crate::events::TransPointUnlocked;
use crate::team::current_avatar;

/// Unlock reach in metres; official reads it from server config.
pub const POINT_REACH: f32 = 20.0;

/// A trans point with the current avatar within `POINT_REACH`; its scene only if strict.
pub fn check_point_reach(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    point_id: PointId,
) -> Result<(), Retcode> {
    let here = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    if world.resource::<WorldSceneConfig>().strict_point_scene && here != Some(scene_id) {
        debug!("{player} in {here:?} reaches for point {point_id} of scene {scene_id}");
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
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

/// The game's `UnlockTransPointReq` transaction calls this once its own checks pass.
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
    fn a_point_of_another_scene_is_refused_only_with_strict_point_scene() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let dungeon = crate::enter::TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::new(95.0, 200.0, 300.0),
            rot: None,
        };
        harness.transfer(owner, dungeon, crate::enter::TransferReason::DungeonEnter);
        assert_eq!(
            check_point_reach(&harness.world, owner, SceneId(3), testing::WAYPOINT),
            Ok(())
        );

        harness.world.insert_resource(WorldSceneConfig {
            strict_point_scene: true,
            ..WorldSceneConfig::default()
        });

        assert_eq!(
            check_point_reach(&harness.world, owner, SceneId(3), testing::WAYPOINT),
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
