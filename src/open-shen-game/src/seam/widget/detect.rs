//! The world side of the detector and camera widgets: the gather point search, scans, refusals.

use std::collections::{BTreeSet, HashMap};
use std::f32::consts::TAU;

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::config::WidgetConfig;
use open_shen_feature_widget::report::on_gather_collected;
use open_shen_feature_widget::state::DetectorHint;
use open_shen_feature_widget::use_plan::WidgetUsePlan;
use open_shen_feature_widget::widgets::detect::{GatherAnswer, GatherFound, apply_gather_search};
use open_shen_lua::ScriptEvent;
use open_shen_types::{ConfigId, EntityId, GroupId, Retcode, SceneId, Uid, Vec3};
use open_shen_world_gadget::gadget::death::GadgetDied;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::monster::Monster;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::scripts::oneoff_gather::{OneoffGatherPoint, dead_oneoff_gadgets};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::world::WorldState;

use super::avatar_pos;

/// The main world scene, whose point count says when every point is got.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// A one-off gather point detector's quick use, searched here and settled by feature-widget.
pub(super) fn find_gather_point(
    world: &mut World,
    player: Entity,
    in_own_world: bool,
    plan: WidgetUsePlan,
) -> GatherAnswer {
    let data = world.resource::<GameData>().0.clone();
    let found = match WidgetConfig::find(&data, plan.material) {
        Some(config) => look_for_gather_point(world, player, in_own_world, &config),
        None => GatherFound::NotFound,
    };

    apply_gather_search(world, player, plan, found)
}

/// The refusals in order, then the nearest available one-off gather point.
fn look_for_gather_point(
    world: &mut World,
    player: Entity,
    in_own_world: bool,
    config: &WidgetConfig,
) -> GatherFound {
    if !in_own_world {
        return GatherFound::NotOwnWorld;
    }

    let Some(from) = avatar_pos(world, player) else {
        return GatherFound::NoAvatar;
    };

    let Some(scripts) = world.get_resource::<SceneScripts>().cloned() else {
        return GatherFound::NotFound;
    };
    let mut dead = DeadOneoffs::default();
    if every_point_got(world, &scripts, config.gather_point_type, &mut dead) {
        return GatherFound::AllCollected;
    }

    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene_id) else {
        return GatherFound::NotFound;
    };

    nearest_hint(world, &scripts, scene, from, config, &mut dead)
}

/// The nearest live point in the grid search range, hinted at a scattered spot around it.
fn nearest_hint(
    world: &mut World,
    scripts: &SceneScripts,
    scene: SceneId,
    from: Vec3,
    config: &WidgetConfig,
    dead: &mut DeadOneoffs,
) -> GatherFound {
    let Some(groups) = scripts.0.get(&scene) else {
        return GatherFound::NotFound;
    };

    let range = config.grid_search_range;
    let near = groups
        .oneoff_gathers
        .near(&groups.load_mesh, from, range, config.gather_point_type);
    let live = near
        .into_iter()
        .filter(|point| !dead.holds(world, scene, point));
    let point = match nearest(from, config.nearby_radius, live) {
        Nearest::Nearby => return GatherFound::Nearby,
        Nearest::None => return GatherFound::NotFound,
        Nearest::Found(point) => *point,
    };

    let mut rng = world.resource_mut::<WorldRng>();
    let (turn, reach) = (unit(&mut rng), unit(&mut rng));
    let hint = DetectorHint {
        scene,
        centre: scatter(point.pos, config.hint_radius, turn, reach),
        group: point.group.0,
        config: point.config.0,
    };

    GatherFound::Found(hint)
}

/// Each group's dead one-offs, read once per search since a saved group decodes its state.
#[derive(Default)]
pub(super) struct DeadOneoffs(HashMap<(SceneId, GroupId), BTreeSet<ConfigId>>);

impl DeadOneoffs {
    pub(super) fn holds(
        &mut self,
        world: &World,
        scene: SceneId,
        point: &OneoffGatherPoint,
    ) -> bool {
        self.got(world, scene, point.group, point.config)
    }

    /// Whether a held hint's one-off point is already got.
    pub(super) fn holds_hint(&mut self, world: &World, hint: &DetectorHint) -> bool {
        let (group, config) = (GroupId(hint.group), ConfigId(hint.config));
        self.got(world, hint.scene, group, config)
    }

    fn got(&mut self, world: &World, scene: SceneId, group: GroupId, config: ConfigId) -> bool {
        self.0
            .entry((scene, group))
            .or_insert_with(|| dead_oneoff_gadgets(world, scene, group))
            .contains(&config)
    }
}

/// Counts the points got anywhere against the main world's.
pub(super) fn every_point_got(
    world: &World,
    scripts: &SceneScripts,
    point_type: u32,
    dead: &mut DeadOneoffs,
) -> bool {
    let main = scripts.0.get(&MAIN_WORLD_SCENE);
    let total = main.map(|groups| groups.oneoff_gathers.of_type(point_type).len());
    let mut got = BTreeSet::new();

    for (&scene, groups) in scripts.0.iter() {
        for point in groups.oneoff_gathers.of_type(point_type) {
            if dead.holds(world, scene, point) {
                got.insert((point.group, point.config));
            }
        }
    }

    all_got(total, got.len())
}

/// No main world scene is never all got, as there is no scene to count.
fn all_got(main_total: Option<usize>, got: usize) -> bool {
    main_total.is_some_and(|total| got >= total)
}

#[derive(Debug, PartialEq)]
enum Nearest<'a> {
    Nearby,
    Found(&'a OneoffGatherPoint),
    None,
}

/// On the plane.
///
/// A point closer than `nearby_radius` ends the search.
fn nearest<'a>(
    from: Vec3,
    nearby_radius: u32,
    points: impl IntoIterator<Item = &'a OneoffGatherPoint>,
) -> Nearest<'a> {
    let mut best: Option<(f32, &OneoffGatherPoint)> = None;
    for point in points {
        let distance = from.xz().distance(point.pos.xz());
        if distance < nearby_radius as f32 {
            return Nearest::Nearby;
        }
        if best.is_none_or(|(closest, _)| distance < closest) {
            best = Some((distance, point));
        }
    }

    best.map_or(Nearest::None, |(_, point)| Nearest::Found(point))
}

/// A random angle and `sqrt(reach) * hint_radius / 2` from the point, height kept.
fn scatter(centre: Vec3, hint_radius: u32, turn: f32, reach: f32) -> Vec3 {
    let angle = turn * TAU;
    let distance = reach.sqrt() * hint_radius as f32 / 2.0;
    let x = centre.x + angle.cos() * distance;
    let z = centre.z + angle.sin() * distance;

    Vec3::new(x, centre.y, z)
}

pub(super) fn unit(rng: &mut WorldRng) -> f32 {
    (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
}

/// The target's group hears the scan before the cooldown.
pub(super) fn scan(
    world: &mut World,
    player: Entity,
    uid: Uid,
    plan: &WidgetUsePlan,
    entity_id: u32,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let camera = WidgetConfig::find(&data, plan.material).map_or(0, |config| config.camera_id);
    let scene = world.get::<ScenePresence>(player).map(|at| at.scene);
    let scene = scene.ok_or(Retcode::FAIL)?;
    let id = EntityId::from_raw(entity_id);
    let target = entity_by_id(world, scene, id).ok_or(Retcode::ENTITY_NOT_EXIST)?;
    let config_id = config_id_of(world, target);
    let scan_id = data
        .widget()
        .camera_scan(camera, config_id)
        .ok_or(Retcode::WIDGET_CAMERA_SCAN_ID_ERROR)?;
    let from = world.get::<FromGroup>(target).copied();
    let from = from.ok_or(Retcode::GROUP_NOT_EXIST)?;

    let evt = ScriptEvent {
        param1: camera.into(),
        param2: scan_id.into(),
        param3: config_id.into(),
        source_eid: Some(id),
        uid: Some(uid),
        ..ScriptEvent::default()
    };

    let target = GroupTarget::Group(from.group);
    raise_now(
        world,
        GroupEvent::new(EventType::UseWidgetToyFoxCamera, target, evt),
    );

    Ok(())
}

/// The avatar, monster or gadget id, else 0.
fn config_id_of(world: &World, entity: Entity) -> u32 {
    if let Some(avatar) = world.get::<Avatar>(entity) {
        return avatar.avatar_id.0;
    }
    if let Some(monster) = world.get::<Monster>(entity) {
        return monster.monster_id.0;
    }

    let gadget = world.get::<open_shen_world_gadget::Gadget>(entity);

    gadget.map_or(0, |gadget| gadget.gadget_id.0)
}

#[derive(Clone, Copy, Debug)]
struct TreasureCheck {
    in_scene: bool,
    in_own_world: bool,
    has_avatar: bool,
}

/// The refusals first, then the activity's search.
pub(super) fn detect_treasure(
    world: &mut World,
    player: Entity,
    in_own_world: bool,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    let from = avatar_pos(world, player);
    let check = TreasureCheck {
        in_scene: world.get::<ScenePresence>(player).is_some(),
        in_own_world,
        has_avatar: from.is_some(),
    };
    treasure_refusal(check)?;
    let from = from.ok_or(Retcode::AVATAR_NOT_ON_SCENE)?;

    search_treasure(world, player, from, plan)
}

fn treasure_refusal(check: TreasureCheck) -> Result<(), Retcode> {
    if !check.in_scene {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }
    if !check.in_own_world {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    if !check.has_avatar {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }

    Ok(())
}

/// The cooldown group starts on either outcome, after a find's spots and play team entity.
#[cfg(feature = "feature-activity")]
fn search_treasure(
    world: &mut World,
    player: Entity,
    from: Vec3,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    use open_shen_feature_activity::activities::treasure_map::{self, Probe};
    use open_shen_feature_widget::cooldown::{self, UseOutcome};
    use open_shen_proto::game::TreasureMapDetectorDataNotify;

    use super::treasure_detector;

    if treasure_map::opening_treasure_map(world, player).is_none() {
        return Err(Retcode::ACTIVITY_CLOSE);
    }

    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, plan.material).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let probe = Probe {
        radius: config.radius_succ,
        range: config.detect_range,
    };

    treasure_detector::kill(world, player, plan.material);

    let found = treasure_map::detect(world, player, from, probe).map(|data| {
        let notify = TreasureMapDetectorDataNotify {
            data: Some(data),
            ..TreasureMapDetectorDataNotify::default()
        };
        send(world, Recipient::World { except: None }, notify);
        let gadget = config.gadget.unwrap_or_default();
        treasure_detector::place(world, player, plan.material, gadget, config.gadget_duration);
    });
    let outcome = match found {
        Ok(()) => UseOutcome::Success,
        Err(_) => UseOutcome::Fail,
    };
    cooldown::start_and_notify(world, player, plan.group, outcome);

    found
}

#[cfg(not(feature = "feature-activity"))]
fn search_treasure(_: &mut World, _: Entity, _: Vec3, _: WidgetUsePlan) -> Result<(), Retcode> {
    Err(Retcode::ACTIVITY_CLOSE)
}

/// The one-off record, so the hint it clears, is the world owner's.
pub(super) fn gathered(world: &mut World, event: &Gathered) {
    clear_owner_hint(world, event.group_id, event.config_id);
}

pub(super) fn gadget_died(world: &mut World, event: &GadgetDied) {
    clear_owner_hint(world, event.group_id, event.config_id);
}

fn clear_owner_hint(world: &mut World, group: GroupId, config: ConfigId) {
    let owner = world.resource::<WorldState>().owner;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    on_gather_collected(world, player, group.0, config.0);
}

#[cfg(test)]
mod tests {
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
    fn a_point_inside_the_nearby_radius_ends_the_search() {
        let points = [
            point(1, Vec3::new(200.0, 0.0, 0.0)),
            point(2, Vec3::new(0.0, 0.0, 79.0)),
            point(3, Vec3::new(100.0, 0.0, 0.0)),
        ];

        let found = nearest(Vec3::default(), 80, &points);

        assert_eq!(found, Nearest::Nearby);
    }

    #[test]
    fn the_nearest_point_past_the_nearby_radius_is_found() {
        let points = [
            point(1, Vec3::new(200.0, 0.0, 0.0)),
            point(2, Vec3::new(0.0, 500.0, 120.0)),
            point(3, Vec3::new(-150.0, 0.0, 0.0)),
        ];
        let edge = [point(4, Vec3::new(80.0, 0.0, 0.0))];

        let found = nearest(Vec3::default(), 80, &points);
        let on_the_radius = nearest(Vec3::default(), 80, &edge);

        assert_eq!(found, Nearest::Found(&points[1]));
        assert_eq!(on_the_radius, Nearest::Found(&edge[0]));
        assert_eq!(nearest(Vec3::default(), 80, &[]), Nearest::None);
    }

    #[test]
    fn the_hint_centre_lands_within_half_the_hint_radius() {
        let centre = Vec3::new(100.0, 30.0, 200.0);

        let quarter_turn = scatter(centre, 160, 0.25, 1.0);
        let unmoved = scatter(centre, 160, 0.9, 0.0);
        let mut rng = WorldRng::from_seed(7);
        let drawn: Vec<Vec3> = (0..64)
            .map(|_| scatter(centre, 160, unit(&mut rng), unit(&mut rng)))
            .collect();

        assert!((quarter_turn.x - 100.0).abs() < 1e-3);
        assert!((quarter_turn.z - 280.0).abs() < 1e-3);
        assert_eq!(quarter_turn.y, centre.y);
        assert_eq!(unmoved, centre);
        let reach = |at: &Vec3| at.xz().distance(centre.xz());
        assert!(drawn.iter().all(|at| reach(at) <= 80.0 + 1e-3));
    }

    #[test]
    fn every_point_is_got_only_against_the_main_world_count() {
        assert!(all_got(Some(3), 3));
        assert!(all_got(Some(3), 4));
        assert!(all_got(Some(0), 0));
        assert!(!all_got(Some(3), 2));
        assert!(!all_got(None, 5));
    }

    #[test]
    fn the_treasure_detector_is_refused_in_check_order() {
        let open = TreasureCheck {
            in_scene: true,
            in_own_world: true,
            has_avatar: true,
        };

        let nowhere = TreasureCheck {
            in_scene: false,
            in_own_world: false,
            has_avatar: false,
        };

        let away = TreasureCheck { in_own_world: false, has_avatar: false, ..open };
        let no_avatar = TreasureCheck { has_avatar: false, ..open };

        assert_eq!(treasure_refusal(nowhere), Err(Retcode::AVATAR_NOT_ON_SCENE));
        assert_eq!(treasure_refusal(away), Err(Retcode::NOT_IN_SELF_SCENE));
        assert_eq!(
            treasure_refusal(no_avatar),
            Err(Retcode::AVATAR_NOT_ON_SCENE)
        );
        assert_eq!(treasure_refusal(open), Ok(()));
    }
}
