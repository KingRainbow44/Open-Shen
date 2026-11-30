//! The light stone's quick use: the energy it spends and the sky crystal search.

use std::f32::consts::TAU;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::regional_play::{set_var, var_value};
use open_shen_feature_widget::config::WidgetConfig;
use open_shen_feature_widget::light_stone::{SkyCrystalFound, check_charge, level, settle_search};
use open_shen_feature_widget::state::{DetectorHint, WidgetState};
use open_shen_feature_widget::use_plan::{WidgetUsePlan, apply_use};
use open_shen_proto::game::SkyCrystalDetectorQuickUseResult;
use open_shen_resources::RegionalPlayVarType::LightStoneEnergy;
use open_shen_types::{Retcode, Vec3};
use open_shen_world_group::oneoff_gather::OneoffGatherPoint;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_scene::enter::ScenePresence;
use tracing::debug;

use super::avatar_pos;
use super::detect::{DeadOneoffs, every_point_got, unit};

/// Official `WidgetLightStone::onQuickUse` past the cooldown; the search's retcode rides the Rsp.
pub(super) fn use_light_stone(
    world: &mut World,
    player: Entity,
    in_own_world: bool,
    plan: WidgetUsePlan,
) -> Result<Option<SkyCrystalDetectorQuickUseResult>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, plan.material).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let level = level(world, player, &config);
    let energy = var_value(world, player, LightStoneEnergy);
    let left = check_charge(&config, level, in_own_world, energy)?;
    set_var(world, player, LightStoneEnergy, left).map_err(|refused| {
        debug!("light stone energy not spent: {refused:?}");
        Retcode::FAIL
    })?;
    apply_use(world, player, plan);

    if level < config.detector_open_level {
        return Ok(None);
    }
    let found = look_for_sky_crystal(world, player, &config);

    Ok(Some(settle_search(world, player, found)))
}

/// Official `doSkyCrystalDetector` up to the find, in its order.
fn look_for_sky_crystal(
    world: &mut World,
    player: Entity,
    config: &WidgetConfig,
) -> SkyCrystalFound {
    let Some(scripts) = world.get_resource::<SceneScripts>().cloned() else {
        return SkyCrystalFound::NotFound;
    };
    let mut dead = DeadOneoffs::default();
    let held = world
        .get::<WidgetState>(player)
        .and_then(|state| state.sky_crystal);
    if held.is_some_and(|hint| !dead.holds_hint(world, &hint)) {
        return SkyCrystalFound::HintStanding;
    }
    if every_point_got(world, &scripts, config.gather_point_type, &mut dead) {
        return SkyCrystalFound::AllCollected;
    }
    let Some(from) = avatar_pos(world, player) else {
        return SkyCrystalFound::NoAvatar;
    };

    let scene = world.get::<ScenePresence>(player).map(|at| at.scene_id);
    let Some(groups) = scene.and_then(|scene| scripts.0.get(&scene)) else {
        return SkyCrystalFound::NotFound;
    };
    let scene = scene.unwrap_or_default();
    let range = config.grid_search_range;
    let near = groups
        .oneoff_gathers
        .near(&groups.load_mesh, from, range, config.gather_point_type);
    let live = near
        .into_iter()
        .filter(|point| !dead.holds(world, scene, point));
    let Some(point) = nearest_above(from, config.nearby_radius, live).copied() else {
        return SkyCrystalFound::NotFound;
    };

    let mut rng = world.resource_mut::<WorldRng>();
    let (turn, reach) = (unit(&mut rng), unit(&mut rng));
    let hint = DetectorHint {
        scene,
        centre: scatter_sky(point.pos, config.hint_radius, turn, reach),
        group: point.group.0,
        config: point.config.0,
    };

    SkyCrystalFound::Found(hint)
}

/// Official: heights from the avatar's up to `nearby_radius` above it, the nearest within it.
fn nearest_above<'a>(
    from: Vec3,
    nearby_radius: u32,
    points: impl IntoIterator<Item = &'a OneoffGatherPoint>,
) -> Option<&'a OneoffGatherPoint> {
    let radius = nearby_radius as f32;
    let mut best: Option<(f32, &OneoffGatherPoint)> = None;
    for point in points {
        let above = point.pos.y - from.y;
        let distance = from.distance(point.pos);
        if !(0.0..radius).contains(&above) || distance >= radius {
            continue;
        }
        if best.is_none_or(|(closest, _)| distance < closest) {
            best = Some((distance, point));
        }
    }

    best.map(|(_, point)| point)
}

/// Official moves the hint on x and height, not z, by up to half `hintRadius`.
fn scatter_sky(centre: Vec3, hint_radius: u32, turn: f32, reach: f32) -> Vec3 {
    let angle = turn * TAU;
    let distance = hint_radius as f32 * reach / 2.0;
    let x = centre.x + angle.cos() * distance;
    let y = centre.y + angle.sin() * distance;

    Vec3::new(x, y, centre.z)
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ConfigId, GroupId};
    use open_shen_world_scene::aoi::Cell;

    use super::*;

    fn point(config: u32, pos: Vec3) -> OneoffGatherPoint {
        OneoffGatherPoint {
            group: GroupId(7),
            config: ConfigId(config),
            pos,
            cell: Cell::default(),
        }
    }

    #[test]
    fn a_sky_crystal_is_searched_above_the_avatar_only() {
        let from = Vec3::new(0.0, 100.0, 0.0);
        let points = [
            point(1, Vec3::new(0.0, 99.0, 1.0)),
            point(2, Vec3::new(0.0, 160.0, 300.0)),
            point(3, Vec3::new(500.0, 150.0, 0.0)),
            point(4, Vec3::new(0.0, 1101.0, 0.0)),
            point(5, Vec3::new(990.0, 100.0, 0.0)),
        ];

        let found = nearest_above(from, 1000, &points);
        let level = nearest_above(from, 1000, &points[4..]);

        assert_eq!(found, Some(&points[1]));
        assert_eq!(level, Some(&points[4]));
        assert_eq!(nearest_above(from, 1000, &points[..1]), None);
        assert_eq!(nearest_above(from, 1000, &points[3..4]), None);
    }

    #[test]
    fn the_sky_crystal_hint_moves_on_x_and_height() {
        let centre = Vec3::new(100.0, 300.0, 200.0);

        let quarter_turn = scatter_sky(centre, 80, 0.25, 1.0);
        let unmoved = scatter_sky(centre, 80, 0.9, 0.0);
        let mut rng = WorldRng::from_seed(7);
        let drawn: Vec<Vec3> = (0..64)
            .map(|_| scatter_sky(centre, 80, unit(&mut rng), unit(&mut rng)))
            .collect();

        assert!((quarter_turn.x - 100.0).abs() < 1e-3);
        assert!((quarter_turn.y - 340.0).abs() < 1e-3);
        assert_eq!(quarter_turn.z, centre.z);
        assert_eq!(unmoved, centre);
        assert!(drawn.iter().all(|at| at.distance(centre) <= 40.0 + 1e-3));
    }
}
