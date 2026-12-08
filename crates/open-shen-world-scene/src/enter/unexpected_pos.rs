//! A player off its scene's open area jumps home.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::SceneTables;
use open_shen_types::{SceneId, Vec3};
use tracing::{debug, warn};

use crate::config::WorldSceneConfig;
use crate::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer, is_entering};
use crate::entity::Transform;
use crate::kind::SceneKind;
use crate::team::current_avatar;

/// How often each player is checked.
pub(crate) const UNEXPECTED_POS_PERIOD: Duration = Duration::from_secs(15);

/// A scene without an open area file holds everything.
pub fn in_open_area(tables: &SceneTables, scene: SceneId, pos: Vec3) -> bool {
    tables
        .open_areas
        .get(&scene)
        .is_none_or(|area| area.contains(pos))
}

/// The scene row's `safePoint`, a trans point: its `tranPos`, else its own pose when that is zero.
pub fn safe_spot(tables: &SceneTables, scene: SceneId) -> Option<(Vec3, Vec3)> {
    let point = tables.scenes.get(scene)?.safe_point;
    let point = tables.points.get(&scene)?.get(point)?;
    if !point.kind.is_trans_point() {
        return None;
    }

    if point.tran_pos == Vec3::ZERO {
        Some((point.pos, point.rot))
    } else {
        Some((point.tran_pos, point.tran_rot))
    }
}

pub(crate) fn on_unexpected_pos_timer(world: &mut World, _: Fired) {
    if !world.resource::<WorldSceneConfig>().check_unexpected_pos {
        return;
    }

    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        check_unexpected_pos(world, player);
    }
}

/// A world scene only, the current avatar's position, never mid-transfer.
///
/// The jump is a GM one.
fn check_unexpected_pos(world: &mut World, player: Entity) {
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return;
    };

    if presence.kind != SceneKind::BigWorld || is_entering(world, player) {
        return;
    }

    let Some(pos) = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map(|transform| transform.pos)
    else {
        return;
    };

    let tables = world.resource::<GameData>().0.scene();
    let scene = presence.scene_id;
    if in_open_area(tables, scene, pos) {
        return;
    }

    let Some((pos, rot)) = safe_spot(tables, scene) else {
        warn!("{player} is off scene {scene}'s open area, which has no safe point");
        return;
    };

    let dest = TransferDest::Pos { scene_id: scene, pos, rot: Some(rot) };
    match begin_transfer(world, player, dest, TransferReason::Gm) {
        Ok(_) => debug!("{player} was off scene {scene}'s open area, sent to its safe point"),
        Err(retcode) => warn!("{player} off scene {scene}'s open area stays: {retcode:?}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use open_shen_resources::{
        AreaPolygon, SceneOpenArea, ScenePoint, ScenePointKind, ScenePoints, SceneRow, Table,
    };
    use open_shen_types::PointId;

    use super::*;
    use crate::movement::location::PlayerLocation;
    use crate::testing;

    const SCENE: SceneId = SceneId(3);

    fn tables(safe_point: Option<u32>, open_area: Option<Vec<Vec3>>) -> SceneTables {
        let statue = ScenePoint {
            kind: ScenePointKind::SceneTransPoint,
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
            tran_pos: Vec3::new(4.0, 5.0, 6.0),
            tran_rot: Vec3::new(0.0, 180.0, 0.0),
            ..ScenePoint::default()
        };

        let bare = ScenePoint {
            kind: ScenePointKind::SceneTransPoint,
            pos: Vec3::new(7.0, 0.0, 0.0),
            rot: Vec3::new(0.0, 45.0, 0.0),
            ..ScenePoint::default()
        };

        let jump = ScenePoint {
            kind: ScenePointKind::PersonalSceneJumpPoint,
            tran_pos: Vec3::new(8.0, 0.0, 0.0),
            ..ScenePoint::default()
        };

        let points = BTreeMap::from([
            (PointId(15), statue),
            (PointId(16), bare),
            (PointId(17), jump),
        ]);
        let rows = safe_point.map(|point| SceneRow {
            id: SCENE,
            safe_point: PointId(point),
            ..SceneRow::default()
        });

        let open_areas =
            open_area.map(|road_points| (SCENE, SceneOpenArea(AreaPolygon { road_points })));

        SceneTables {
            scenes: Table::from_rows("scenes", rows.into_iter().collect()).unwrap(),
            points: HashMap::from([(SCENE, ScenePoints { points })]),
            open_areas: open_areas.into_iter().collect(),
            ..SceneTables::default()
        }
    }

    #[test]
    fn the_safe_spot_is_the_trans_spot_else_the_points_own_pose() {
        let spot = |point| safe_spot(&tables(Some(point), None), SCENE);

        assert_eq!(
            spot(15),
            Some((Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.0, 180.0, 0.0)))
        );
        assert_eq!(
            spot(16),
            Some((Vec3::new(7.0, 0.0, 0.0), Vec3::new(0.0, 45.0, 0.0)))
        );
        assert_eq!(spot(17), None);
        assert_eq!(spot(99), None);
        assert_eq!(safe_spot(&tables(None, None), SCENE), None);
    }

    #[test]
    fn only_a_scene_with_an_open_area_file_has_an_outside() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let square = square.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
        let fenced = tables(None, Some(square));
        let open = tables(None, None);

        assert!(in_open_area(&fenced, SCENE, Vec3::new(5.0, 0.0, 5.0)));
        assert!(!in_open_area(&fenced, SCENE, Vec3::new(50.0, 0.0, 5.0)));
        assert!(in_open_area(&open, SCENE, Vec3::new(50.0, 0.0, 5.0)));
    }

    #[test]
    fn the_safe_point_return_sets_the_last_valid_position_with_the_keep_switch_on() {
        let mut harness = testing::harness();
        let config = WorldSceneConfig {
            check_unexpected_pos: true,
            keep_last_valid_across_console_tp: true,
            ..WorldSceneConfig::default()
        };
        harness.world.insert_resource(config);
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let off_area = Vec3::new(500.0, 0.0, 500.0);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = off_area;
        harness
            .world
            .get_mut::<PlayerLocation>(owner)
            .unwrap()
            .last_valid_pos = off_area;

        check_unexpected_pos(&mut harness.world, owner);
        harness.ready_and_init(harness.owner);
        harness.done_and_post(harness.owner);

        let tables = harness.world.resource::<GameData>().0.scene();
        let (safe, _) = safe_spot(tables, SCENE).unwrap();
        let location = harness.world.get::<PlayerLocation>(owner).unwrap();
        assert_eq!(location.last_valid_pos, safe);
    }
}
