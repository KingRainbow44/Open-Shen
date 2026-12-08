//! The light stone's quick use: the energy it spends and the sky crystal search.

use std::f32::consts::TAU;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::open_world::regional_play::{
    light_stone_slot_changed, set_var, var_value,
};
use open_shen_feature_widget::config::WidgetConfig;
use open_shen_feature_widget::state::{DetectorHint, WidgetState};
use open_shen_feature_widget::use_plan::{WidgetUsePlan, apply_use};
use open_shen_feature_widget::widgets::light_stone::{
    SkyCrystalFound, check_charge, group_effect, level, settle_search, slotted_group_effect,
};
use open_shen_feature_widget::{ApplyWidgetEffect, LightStoneSlotChanged};
use open_shen_proto::game::SkyCrystalDetectorQuickUseResult;
use open_shen_resources::RegionalPlayVarType::LightStoneEnergy;
use open_shen_types::{Retcode, Vec3};
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::scripts::oneoff_gather::OneoffGatherPoint;
use open_shen_world_scene::enter::ScenePresence;
use tracing::debug;

use super::avatar_pos;
use super::detect::{DeadOneoffs, every_point_got, unit};

/// Updates the play's variables when a stone is slotted or cleared, then its ability group.
pub(super) fn slot_changed(world: &mut World, event: &LightStoneSlotChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let enabled = light_stone_slot_changed(world, player, event.slotted);
    let data = world.resource::<GameData>().0.clone();
    let Some(config) = WidgetConfig::find(&data, event.material) else {
        return;
    };

    if let Some(effect) = group_effect(&config, event.slotted, enabled) {
        request(world, ApplyWidgetEffect { uid: event.uid, effect });
    }
}

/// The slotted stone's group follows the light stone play being enabled or disabled.
pub(crate) fn play_status_changed(world: &mut World, player: Entity, enabled: bool) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    if let Some(effect) = slotted_group_effect(world, player, enabled) {
        request(world, ApplyWidgetEffect { uid, effect });
    }
}

/// Spends the stone's energy, then searches for a sky crystal.
///
/// Runs after the cooldown.
///
/// An error is the response's retcode.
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

/// The sky crystal search up to the find: old hint, collected points, avatar, nearest point.
fn look_for_sky_crystal(
    world: &mut World,
    player: Entity,
    config: &WidgetConfig,
) -> SkyCrystalFound {
    let mut dead = DeadOneoffs::default();
    let held = world
        .get::<WidgetState>(player)
        .and_then(|state| state.sky_crystal);
    if held.is_some_and(|hint| !dead.holds_hint(world, &hint)) {
        return SkyCrystalFound::HintStanding;
    }

    let Some(scripts) = world.get_resource::<SceneScripts>().cloned() else {
        return SkyCrystalFound::NotFound;
    };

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
    let Some(point) = nearest_within(from, config.nearby_radius, live).copied() else {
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

/// The nearest point closer than `nearby_radius` in 3D, whatever its height.
fn nearest_within<'a>(
    from: Vec3,
    nearby_radius: u32,
    points: impl IntoIterator<Item = &'a OneoffGatherPoint>,
) -> Option<&'a OneoffGatherPoint> {
    let radius = nearby_radius as f32;
    let mut best: Option<(f32, &OneoffGatherPoint)> = None;
    for point in points {
        let distance = from.distance(point.pos);
        if distance >= radius {
            continue;
        }

        if best.is_none_or(|(closest, _)| distance < closest) {
            best = Some((distance, point));
        }
    }

    best.map(|(_, point)| point)
}

/// Moves the hint on x and height, not z, by up to half the hint radius.
fn scatter_sky(centre: Vec3, hint_radius: u32, turn: f32, reach: f32) -> Vec3 {
    let angle = turn * TAU;
    let distance = hint_radius as f32 * reach / 2.0;
    let x = centre.x + angle.cos() * distance;
    let y = centre.y + angle.sin() * distance;

    Vec3::new(x, y, centre.z)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_feature_exploration::open_world::regional_play::{LightStoneLimit, enter_scene};
    use open_shen_feature_widget::cooldown::Cooldowns;
    use open_shen_feature_widget::slot::WidgetSlots;
    use open_shen_feature_widget::use_plan::{UseContext, check_quick_use};
    use open_shen_feature_widget::widgets::light_stone::slotted_energy_limit;
    use open_shen_player_core::item::{self, ActionReason};
    use open_shen_player_core::scene_progress::GadgetChains;
    use open_shen_proto::game::{ActionReasonType, QuickUseWidgetReq};
    use open_shen_resources::{
        AvatarTables, CdGroupRow, ExplorationTables, ItemTables, MaterialRow, RegionalPlayConfig,
        RegionalPlayConfigs, RegionalPlayType, RegionalPlayVar, ResourcePack, Table, WeaponTables,
        WidgetOccupyTag, WidgetRow, WidgetTables,
    };
    use open_shen_types::{
        ConfigId, GroupId, ItemCount, ItemId, ItemType, PermissionSet, SceneId, Uid, UnixMillis,
    };
    use open_shen_world_scene::aoi::Cell;

    use super::*;

    const UID: Uid = Uid(10001);
    const SCENE: SceneId = SceneId(3);
    const LIGHT_STONE: ItemId = ItemId(220006);
    const CHAIN: u32 = 100003;

    /// Groups 25, 25, 27 and caps 1, 3, 4 for levels 0 to 2, and the search opens at 2.
    fn light_stone_pack() -> ResourcePack {
        let row = WidgetRow {
            material: LIGHT_STONE,
            type_name: "OBFUSCATED".to_owned(),
            legacy_type: Some("ConfigWidgetLightStone".to_owned()),
            tags: vec![WidgetOccupyTag::ActionPanel],
            gadget_chain_id: CHAIN,
            level_cd_group_id_array: vec![25, 25, 27],
            level_energy_limit_array: vec![1, 3, 4],
            quick_use_open_level: 1,
            sky_crystal_detector_open_level: 2,
            ..WidgetRow::default()
        };

        let mut widgets: WidgetTables = [row].into_iter().collect();
        let group = CdGroupRow {
            success_s: 10.0,
            fail_s: 0.0,
            is_under_time_scale: false,
        };

        widgets.cd_groups.extend([(25, group), (27, group)]);
        let material = MaterialRow {
            id: LIGHT_STONE,
            item_type: ItemType::Material,
            stack_limit: 1,
            ..MaterialRow::default()
        };

        let play = RegionalPlayConfig {
            name: "LightStone".to_owned(),
            play_type: RegionalPlayType::LightStone,
            bind_scene: SCENE,
            ability_group_name_list: Vec::new(),
            is_team: true,
            var_list: vec![RegionalPlayVar {
                var_type: LightStoneEnergy,
                init_value: 0.0,
                is_can_be_reset_after_respawn: false,
            }],
            offering_id: 0,
            sgvs: Default::default(),
        };

        let plays = BTreeMap::from([("LightStone".to_owned(), play)]);
        let exploration = ExplorationTables {
            regional_plays: RegionalPlayConfigs::new("plays", plays).unwrap(),
            ..ExplorationTables::default()
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![material]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_widget(widgets);
        pack.set_exploration(exploration);

        pack
    }

    /// The owner holding the slotted light stone at chain `level` with `energy`, in scene 3.
    fn charged(level: u32, energy: f32) -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_feature_widget::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(light_stone_pack()),
            now: UnixMillis(1_795_003_200_000),
        };

        let mut world = registry.new_world(&init, &|_| {}).world;
        world.insert_resource(LightStoneLimit(slotted_energy_limit));
        let save = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, UID, &save, WorldRole::Owner)
            .unwrap();
        let stone = ItemCount { item: LIGHT_STONE, count: 1 };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut world, player, &[stone], reason);
        let slots = WidgetSlots {
            quick_use: Some(LIGHT_STONE),
            ..WidgetSlots::default()
        };

        let chains = GadgetChains(BTreeMap::from([(CHAIN, level)]));
        world.entity_mut(player).insert((slots, chains));
        enter_scene(&mut world, player, SCENE, |_, _| {});
        set_var(&mut world, player, LightStoneEnergy, energy).unwrap();

        (world, player)
    }

    fn quick_use(
        world: &mut World,
        player: Entity,
    ) -> Result<Option<SkyCrystalDetectorQuickUseResult>, Retcode> {
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SCENE,
            avatar_pos: Vec3::default(),
            avatar_rot: Vec3::default(),
            in_own_world: true,
            permissions: &permissions,
        };

        let req = QuickUseWidgetReq::default();
        let plan = check_quick_use(world, player, &req, &cx)?;

        use_light_stone(world, player, true, plan)
    }

    fn cooling(world: &World, player: Entity) -> Vec<u32> {
        let cooldowns = world.get::<Cooldowns>(player).cloned().unwrap_or_default();
        cooldowns.groups.keys().map(|group| group.0).collect()
    }

    fn point(config: u32, pos: Vec3) -> OneoffGatherPoint {
        OneoffGatherPoint {
            group: GroupId(7),
            config: ConfigId(config),
            pos,
            cell: Cell::default(),
        }
    }

    #[test]
    fn a_sky_crystal_is_found_at_any_height_within_the_nearby_radius() {
        let from = Vec3::new(0.0, 100.0, 0.0);
        let points = [
            point(1, Vec3::new(0.0, 99.0, 1.0)),
            point(2, Vec3::new(0.0, 160.0, 300.0)),
            point(3, Vec3::new(0.0, -850.0, 0.0)),
            point(4, Vec3::new(0.0, 1101.0, 0.0)),
            point(5, Vec3::new(990.0, 100.0, 0.0)),
        ];

        let found = nearest_within(from, 1000, &points);
        let below = nearest_within(from, 1000, &points[2..4]);
        let level = nearest_within(from, 1000, &points[3..]);

        assert_eq!(found, Some(&points[0]));
        assert_eq!(below, Some(&points[2]));
        assert_eq!(level, Some(&points[4]));
        assert_eq!(nearest_within(from, 1000, &points[3..4]), None);
    }

    #[test]
    fn below_the_search_level_a_quick_use_only_spends_and_starts_its_group() {
        let (mut world, player) = charged(1, 3.0);

        let used = quick_use(&mut world, player);

        assert_eq!(used, Ok(None));
        assert_eq!(var_value(&world, player, LightStoneEnergy), 2.0);
        assert_eq!(cooling(&world, player), [25]);
    }

    #[test]
    fn a_search_that_finds_nothing_still_answers_the_quick_use() {
        let (mut world, player) = charged(2, 4.0);

        let used = quick_use(&mut world, player).unwrap();

        let result = used.expect("the search opens at level 2");
        assert_eq!(result.retcode, Retcode::WIDGET_SKY_CRYSTAL_NOT_FOUND.0);
        assert_eq!(var_value(&world, player, LightStoneEnergy), 3.0);
        assert_eq!(cooling(&world, player), [27]);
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
