//! `WidgetReportReq` and the world's answers to detectors: hints, misses, collected points.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item;
use open_shen_proto::game::{
    ClientCollectorData, ClientCollectorDataNotify, OneoffGatherPointDetectorData,
    OneoffGatherPointDetectorDataNotify, SkyCrystalDetectorData,
    SkyCrystalDetectorDataUpdateNotify, WidgetReportReq,
};
use open_shen_types::{ItemId, Retcode};

use crate::config::WidgetConfig;
use crate::kind::WidgetKind;
use crate::send_to;
use crate::slot::WidgetSlots;
use crate::state::{DetectorHint, WidgetState};
use crate::use_plan::on_detect_failed;

/// The world's answer to `FindGatherPoint` or `FindSkyCrystal`; `None` is a miss.
pub fn on_gather_hint(
    world: &mut World,
    player: Entity,
    material: ItemId,
    hint: Option<DetectorHint>,
) {
    let Some(hint) = hint else {
        on_detect_failed(world, player, material);
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(config) = WidgetConfig::find(&data, material) else {
        return;
    };

    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    match config.kind {
        Some(WidgetKind::OneoffGatherPointDetector) => {
            state.detectors.insert(material, hint);
            notify_detectors(world, player, &BTreeMap::new());
        }
        Some(WidgetKind::LightStone) => {
            state.sky_crystal = Some(hint);
            notify_sky_crystal(world, player);
        }
        _ => {}
    }
}

/// Official `onOneoffGatherCollected`: a hint that pointed at the collected point goes.
pub fn on_gather_collected(world: &mut World, player: Entity, group: u32, config: u32) {
    let collected = |hint: &DetectorHint| hint.group == group && hint.config == config;
    let pointed = world.get::<WidgetState>(player).is_some_and(|state| {
        state.detectors.values().any(collected) || state.sky_crystal.as_ref().is_some_and(collected)
    });
    if !pointed {
        return;
    }

    let Some(mut state) = world.get_mut::<WidgetState>(player) else {
        return;
    };
    let cleared: BTreeMap<_, _> = state
        .detectors
        .extract_if(.., |_, hint| collected(hint))
        .collect();
    let sky_changed = state.sky_crystal.as_ref().is_some_and(collected);
    if sky_changed {
        state.sky_crystal = None;
    }

    if !cleared.is_empty() {
        notify_detectors(world, player, &cleared);
    }
    if sky_changed {
        notify_sky_crystal(world, player);
    }
}

/// Official `onClientReport` of the material's own kind; other kinds' flags are ignored.
pub fn report(world: &mut World, player: Entity, req: &WidgetReportReq) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let material = ItemId(req.material_id);
    let config = WidgetConfig::find(&data, material).ok_or(Retcode::INVALID_WIDGET_MATERIAL_ID)?;
    let kind = config.kind.ok_or(Retcode::INVALID_WIDGET_MATERIAL_ID)?;

    match kind {
        WidgetKind::ClientCollector => report_collect(world, player, req, &config),
        WidgetKind::OneoffGatherPointDetector if req.is_clear_hint => {
            let mut state = world.get_mut::<WidgetState>(player);
            let hint = state
                .as_mut()
                .and_then(|state| state.detectors.remove(&material))
                .ok_or(Retcode::WIDGET_DETECTOR_NO_HINT_TO_CLEAR)?;

            notify_detectors(world, player, &BTreeMap::from([(material, hint)]));
            Ok(())
        }
        WidgetKind::LightStone if req.is_clear_sky_crystal_hint => {
            let mut state = world.get_mut::<WidgetState>(player);
            state
                .as_mut()
                .and_then(|state| state.sky_crystal.take())
                .ok_or(Retcode::WIDGET_SKY_CRYSTAL_NO_HINT_TO_CLEAR)?;

            notify_sky_crystal(world, player);
            Ok(())
        }
        WidgetKind::WeatherWizard => {
            if req.weather_wizard_shield_value > config.shield_max {
                return Err(Retcode::FAIL);
            }

            let mut entity = world.entity_mut(player);
            entity.entry::<WidgetState>().or_default().into_mut().shield =
                req.weather_wizard_shield_value;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Official `WidgetClientCollector::onClientReport`: slotted, then owned.
fn report_collect(
    world: &mut World,
    player: Entity,
    req: &WidgetReportReq,
    config: &WidgetConfig,
) -> Result<(), Retcode> {
    if !req.is_client_collect {
        return Err(Retcode::FAIL);
    }

    let slots = world.get::<WidgetSlots>(player);
    if slots.and_then(|slots| slots.quick_use) != Some(config.material) {
        return Err(Retcode::WIDGET_NOT_SET_QUICK_USE);
    }
    if item::count(world, player, config.material) == 0 {
        return Err(Retcode::INVALID_WIDGET_MATERIAL_ID);
    }

    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    collect(&mut state, config);
    let notify = ClientCollectorDataNotify {
        client_collector_data_list: vec![collector_to_client(&state, config)],
        ..ClientCollectorDataNotify::default()
    };

    send_to(world, player, notify);
    Ok(())
}

/// A collector gains its `rechargePoints`, never past `maxPoints`.
pub fn collect(state: &mut WidgetState, config: &WidgetConfig) {
    let points = state.collectors.entry(config.material).or_default();
    *points = points
        .saturating_add(config.recharge_points)
        .min(config.max_points);
}

pub(crate) fn points(world: &World, player: Entity, material: ItemId) -> u32 {
    let state = world.get::<WidgetState>(player);
    state.map_or(0, |state| {
        state.collectors.get(&material).copied().unwrap_or(0)
    })
}

/// Official `WidgetClientCollector::onQuickUse`: one point per use.
pub(crate) fn spend(state: &mut WidgetState, material: ItemId) {
    if let Some(points) = state.collectors.get_mut(&material) {
        *points = points.saturating_sub(1);
    }
}

/// The quick use's `client_collector_data`; `None` for no collector.
pub fn collector_data(
    world: &World,
    player: Entity,
    material: ItemId,
) -> Option<ClientCollectorData> {
    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, material)?;
    if config.kind != Some(WidgetKind::ClientCollector) {
        return None;
    }
    let state = world
        .get::<WidgetState>(player)
        .cloned()
        .unwrap_or_default();

    Some(collector_to_client(&state, &config))
}

pub(crate) fn collector_to_client(
    state: &WidgetState,
    config: &WidgetConfig,
) -> ClientCollectorData {
    ClientCollectorData {
        material_id: config.material.0,
        curr_points: state.collectors.get(&config.material).copied().unwrap_or(0),
        max_points: config.max_points,
        ..ClientCollectorData::default()
    }
}

pub(crate) fn detectors_to_client(
    world: &World,
    hints: &BTreeMap<ItemId, DetectorHint>,
) -> Vec<OneoffGatherPointDetectorData> {
    let data = world.resource::<GameData>().0.clone();
    let radius =
        |material| WidgetConfig::find(&data, material).map_or(0, |config| config.hint_radius);
    hints
        .iter()
        .map(|(&material, hint)| detector_data(material, Some(hint), radius(material)))
        .collect()
}

/// Official `fillClientData`; no hint leaves the centre, group and config at zero.
pub(crate) fn detector_data(
    material: ItemId,
    hint: Option<&DetectorHint>,
    hint_radius: u32,
) -> OneoffGatherPointDetectorData {
    let Some(hint) = hint else {
        return OneoffGatherPointDetectorData {
            material_id: material.0,
            hint_radius,
            ..OneoffGatherPointDetectorData::default()
        };
    };
    OneoffGatherPointDetectorData {
        material_id: material.0,
        hint_center_pos: Some(to_vector(hint.centre)),
        group_id: hint.group,
        config_id: hint.config,
        is_hint_valid: true,
        hint_radius,
        scene_id: hint.scene.0,
        ..OneoffGatherPointDetectorData::default()
    }
}

pub(crate) fn sky_crystal_to_client(state: &WidgetState) -> SkyCrystalDetectorData {
    let Some(hint) = state.sky_crystal else {
        return SkyCrystalDetectorData::default();
    };
    SkyCrystalDetectorData {
        hint_center_pos: Some(to_vector(hint.centre)),
        group_id: hint.group,
        config_id: hint.config,
        is_hint_valid: true,
        ..SkyCrystalDetectorData::default()
    }
}

/// Official `notifyAllOneoffGatherPointDetectorData`; 7.2 keeps any circle not sent back invalid.
pub fn notify_detectors(
    world: &mut World,
    player: Entity,
    cleared: &BTreeMap<ItemId, DetectorHint>,
) {
    let state = world
        .get::<WidgetState>(player)
        .cloned()
        .unwrap_or_default();
    let mut list = detectors_to_client(world, &state.detectors);
    list.extend(invalid_to_client(world, cleared));

    let notify = OneoffGatherPointDetectorDataNotify {
        oneoff_gather_point_detector_data_list: list,
        ..OneoffGatherPointDetectorDataNotify::default()
    };
    send_to(world, player, notify);
}

fn invalid_to_client(
    world: &World,
    cleared: &BTreeMap<ItemId, DetectorHint>,
) -> Vec<OneoffGatherPointDetectorData> {
    let invalid = |data| OneoffGatherPointDetectorData {
        is_hint_valid: false,
        ..data
    };

    detectors_to_client(world, cleared)
        .into_iter()
        .map(invalid)
        .collect()
}

fn notify_sky_crystal(world: &mut World, player: Entity) {
    let state = world
        .get::<WidgetState>(player)
        .cloned()
        .unwrap_or_default();
    let notify = SkyCrystalDetectorDataUpdateNotify {
        sky_crystal_detector_data: Some(sky_crystal_to_client(&state)),
        ..SkyCrystalDetectorDataUpdateNotify::default()
    };
    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::QuickUseWidgetReq;
    use open_shen_types::{PermissionSet, SceneId, Vec3};

    use super::*;
    use crate::testing::*;
    use crate::use_plan::{UseContext, apply_use, check_quick_use};

    fn hint(group: u32, config: u32) -> DetectorHint {
        DetectorHint {
            scene: SceneId(3),
            centre: Vec3::new(100.0, 0.0, 200.0),
            group,
            config,
        }
    }

    fn report_req(material: ItemId) -> WidgetReportReq {
        WidgetReportReq {
            material_id: material.0,
            ..WidgetReportReq::default()
        }
    }

    #[test]
    fn collector_points_stop_at_max_points() {
        let config = WidgetConfig::find(&test_pack(), COLLECTOR).unwrap();
        let mut state = WidgetState::default();

        for _ in 0..7 {
            collect(&mut state, &config);
        }

        assert_eq!(state.collectors[&COLLECTOR], 5);
    }

    #[test]
    fn a_client_collect_report_adds_points_and_notifies() {
        let mut harness = Harness::new();
        harness.give(COLLECTOR, 1);
        harness.slot(COLLECTOR);
        let req = WidgetReportReq {
            is_client_collect: true,
            ..report_req(COLLECTOR)
        };

        let reported = report(&mut harness.world, harness.player, &req);

        assert_eq!(reported, Ok(()));
        let notify = harness.sent_of::<ClientCollectorDataNotify>();
        let data = &notify[0].client_collector_data_list[0];
        assert_eq!(
            (data.material_id, data.curr_points, data.max_points),
            (COLLECTOR.0, 1, 5)
        );
    }

    #[test]
    fn a_collect_report_needs_the_collector_slotted_then_owned() {
        let mut harness = Harness::new();
        let collect = WidgetReportReq {
            is_client_collect: true,
            ..report_req(COLLECTOR)
        };

        let unslotted = report(&mut harness.world, harness.player, &collect);
        harness.slot(COLLECTOR);
        let unowned = report(&mut harness.world, harness.player, &collect);

        assert_eq!(unslotted, Err(Retcode::WIDGET_NOT_SET_QUICK_USE));
        assert_eq!(unowned, Err(Retcode::INVALID_WIDGET_MATERIAL_ID));
        assert!(harness.state().collectors.is_empty());
    }

    #[test]
    fn a_hint_left_by_the_last_detector_can_still_be_cleared() {
        let mut harness = Harness::new();
        harness.give(DETECTOR, 1);
        harness.slot(DETECTOR);
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            avatar_pos: Vec3::default(),
            avatar_rot: Vec3::default(),
            in_own_world: true,
            permissions: &permissions,
        };
        let req = QuickUseWidgetReq::default();
        let plan = check_quick_use(&harness.world, harness.player, &req, &cx).unwrap();
        apply_use(&mut harness.world, harness.player, plan);
        let (world, player) = (&mut harness.world, harness.player);
        on_gather_hint(world, player, DETECTOR, Some(hint(9, 1)));
        let clear = WidgetReportReq {
            is_clear_hint: true,
            ..report_req(DETECTOR)
        };

        let cleared = report(&mut harness.world, harness.player, &clear);

        assert_eq!(harness.count(DETECTOR), 0);
        assert_eq!(cleared, Ok(()));
        assert!(harness.state().detectors.is_empty());
    }

    #[test]
    fn a_shield_value_past_the_maximum_is_refused() {
        let mut harness = Harness::new();
        harness.give(WEATHER_WIZARD, 1);
        let shield = |value| WidgetReportReq {
            weather_wizard_shield_value: value,
            ..report_req(WEATHER_WIZARD)
        };

        let (world, player) = (&mut harness.world, harness.player);
        let over = report(world, player, &shield(4));
        let full = report(world, player, &shield(3));

        assert_eq!((over, full), (Err(Retcode::FAIL), Ok(())));
        assert_eq!(harness.state().shield, 3);
    }

    #[test]
    fn clearing_a_missing_hint_is_refused() {
        let mut harness = Harness::new();
        harness.give(DETECTOR, 1);
        let clear = WidgetReportReq {
            is_clear_hint: true,
            ..report_req(DETECTOR)
        };
        let clear_sky = WidgetReportReq {
            is_clear_sky_crystal_hint: true,
            ..report_req(LIGHT_STONE)
        };

        let (world, player) = (&mut harness.world, harness.player);
        let missing = report(world, player, &clear);
        let missing_sky = report(world, player, &clear_sky);
        on_gather_hint(world, player, DETECTOR, Some(hint(9, 1)));
        let cleared = report(world, player, &clear);

        assert_eq!(missing, Err(Retcode::WIDGET_DETECTOR_NO_HINT_TO_CLEAR));
        assert_eq!(
            missing_sky,
            Err(Retcode::WIDGET_SKY_CRYSTAL_NO_HINT_TO_CLEAR)
        );
        assert_eq!(cleared, Ok(()));
        assert!(harness.state().detectors.is_empty());
        let unknown = report(&mut harness.world, harness.player, &report_req(ItemId(1)));
        assert_eq!(unknown, Err(Retcode::INVALID_WIDGET_MATERIAL_ID));
    }

    #[test]
    fn a_flag_meant_for_another_kind_is_ignored() {
        let mut harness = Harness::new();
        harness.give(COLLECTOR, 1);
        harness.slot(COLLECTOR);
        let (world, player) = (&mut harness.world, harness.player);
        on_gather_hint(world, player, DETECTOR, Some(hint(9, 1)));
        on_gather_hint(world, player, LIGHT_STONE, Some(hint(8, 1)));
        harness.sent();
        let on_detector = WidgetReportReq {
            is_client_collect: true,
            is_clear_sky_crystal_hint: true,
            ..report_req(DETECTOR)
        };
        let on_collector = WidgetReportReq {
            is_clear_hint: true,
            is_clear_sky_crystal_hint: true,
            ..report_req(COLLECTOR)
        };
        let on_light_stone = WidgetReportReq {
            is_client_collect: true,
            is_clear_hint: true,
            ..report_req(LIGHT_STONE)
        };

        let (world, player) = (&mut harness.world, harness.player);
        let detector = report(world, player, &on_detector);
        let collector = report(world, player, &on_collector);
        let light_stone = report(world, player, &on_light_stone);

        assert_eq!(
            (detector, collector, light_stone),
            (Ok(()), Err(Retcode::FAIL), Ok(()))
        );
        let state = harness.state();
        assert_eq!(state.detectors[&DETECTOR], hint(9, 1));
        assert_eq!(state.sky_crystal, Some(hint(8, 1)));
        assert!(state.collectors.is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_light_stone_clears_its_sky_crystal_hint() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        on_gather_hint(world, player, LIGHT_STONE, Some(hint(8, 1)));
        harness.sent();
        let clear = WidgetReportReq {
            is_clear_sky_crystal_hint: true,
            ..report_req(LIGHT_STONE)
        };

        let cleared = report(&mut harness.world, harness.player, &clear);

        assert_eq!(cleared, Ok(()));
        assert_eq!(harness.state().sky_crystal, None);
        let notify = harness.sent_of::<SkyCrystalDetectorDataUpdateNotify>();
        assert_eq!(notify.len(), 1);
    }

    #[test]
    fn the_weather_wizard_sets_its_shield_whatever_flags_ride_along() {
        let mut harness = Harness::new();
        let req = WidgetReportReq {
            is_client_collect: true,
            is_clear_hint: true,
            is_clear_sky_crystal_hint: true,
            weather_wizard_shield_value: 2,
            ..report_req(WEATHER_WIZARD)
        };

        let reported = report(&mut harness.world, harness.player, &req);

        assert_eq!(reported, Ok(()));
        assert_eq!(harness.state().shield, 2);
    }

    #[test]
    fn a_hint_is_stored_and_sent_with_its_radius() {
        let mut harness = Harness::new();

        on_gather_hint(
            &mut harness.world,
            harness.player,
            DETECTOR,
            Some(hint(9, 1)),
        );

        assert_eq!(harness.state().detectors[&DETECTOR], hint(9, 1));
        let notify = harness.sent_of::<OneoffGatherPointDetectorDataNotify>();
        let data = &notify[0].oneoff_gather_point_detector_data_list[0];
        assert_eq!(
            (data.material_id, data.group_id, data.config_id),
            (DETECTOR.0, 9, 1)
        );
        assert!(data.is_hint_valid);
        assert_eq!(data.hint_radius, 160);
    }

    #[test]
    fn a_hint_is_sent_with_the_scene_it_was_found_in() {
        let mut harness = Harness::new();

        on_gather_hint(
            &mut harness.world,
            harness.player,
            DETECTOR,
            Some(hint(9, 1)),
        );

        let notify = harness.sent_of::<OneoffGatherPointDetectorDataNotify>();
        let data = &notify[0].oneoff_gather_point_detector_data_list[0];
        assert_eq!(data.scene_id, 3);
    }

    #[test]
    fn collecting_the_hinted_point_clears_the_hint() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        on_gather_hint(world, player, DETECTOR, Some(hint(9, 1)));
        harness.sent();

        on_gather_collected(&mut harness.world, harness.player, 9, 2);
        assert_eq!(harness.state().detectors.len(), 1);
        on_gather_collected(&mut harness.world, harness.player, 9, 1);

        assert!(harness.state().detectors.is_empty());
        let notify = harness.sent_of::<OneoffGatherPointDetectorDataNotify>();
        let [sent] = notify.try_into().unwrap();
        let [data] = sent
            .oneoff_gather_point_detector_data_list
            .try_into()
            .unwrap();
        assert_eq!(
            (data.material_id, data.group_id, data.config_id),
            (DETECTOR.0, 9, 1)
        );
        assert!(!data.is_hint_valid);
    }

    #[test]
    fn a_reported_clear_sends_the_hint_back_invalid() {
        let mut harness = Harness::new();
        harness.give(DETECTOR, 1);
        let (world, player) = (&mut harness.world, harness.player);
        on_gather_hint(world, player, DETECTOR, Some(hint(9, 1)));
        harness.sent();
        let clear = WidgetReportReq {
            is_clear_hint: true,
            ..report_req(DETECTOR)
        };

        let cleared = report(&mut harness.world, harness.player, &clear);

        assert_eq!(cleared, Ok(()));
        let notify = harness.sent_of::<OneoffGatherPointDetectorDataNotify>();
        let [sent] = notify.try_into().unwrap();
        let [data] = sent
            .oneoff_gather_point_detector_data_list
            .try_into()
            .unwrap();
        assert_eq!((data.material_id, data.hint_radius), (DETECTOR.0, 160));
        assert!(!data.is_hint_valid);
    }
}
