//! Death zones, the zone half of official `PlayerRegionalPlayComp`: which zones are open.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DeathZoneInfo, DeathZoneInfoNotify};
use open_shen_resources::{
    CommonPolygon, CommonPolygons, DeathRegionLevelRow, DeathZoneConfig, PolygonKind, Table,
};
use open_shen_types::{GroupId, Vec3};
use tracing::debug;

/// Zone id to `is_open`; scripts read and switch the world owner's.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct DeathZones(pub BTreeMap<u32, bool>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Unchanged,
    Changed,
}

/// The zone configs the map and the scripts read; absent, the pack's overlay is read.
#[derive(Resource, Clone, Debug)]
pub struct DeathZoneConfigs(pub Arc<Table<DeathZoneConfig>>);

/// One scene's zones, and its death field groups inside no polygon or several.
#[derive(Debug, Default, PartialEq)]
pub struct MatchedZones {
    pub zones: Vec<DeathZoneConfig>,
    pub unmatched: Vec<GroupId>,
}

/// Each `DeathZone` polygon as a closed level 0 zone over the groups inside it and no other.
pub fn match_zones(polygons: &CommonPolygons, groups: &[(GroupId, Vec3)]) -> MatchedZones {
    let death: Vec<&CommonPolygon> = polygons
        .polygons
        .iter()
        .filter(|polygon| polygon.kind == PolygonKind::DeathZone)
        .collect();
    let mut zones: Vec<DeathZoneConfig> = death
        .iter()
        .map(|polygon| DeathZoneConfig {
            id: polygon.id,
            polygon_list: vec![polygon.id],
            ..DeathZoneConfig::default()
        })
        .collect();
    let mut unmatched = Vec::new();

    for &(group, pos) in groups {
        let mut holding = death
            .iter()
            .enumerate()
            .filter(|(_, polygon)| polygon.contains(pos));
        match (holding.next(), holding.next()) {
            (Some((index, _)), None) => zones[index].group_list.push(group),
            _ => unmatched.push(group),
        }
    }

    MatchedZones { zones, unmatched }
}

/// Official `getPolygonIdByPos`: the first polygon holding `pos`, 0 for none.
pub fn polygon_at(polygons: &CommonPolygons, pos: Vec3) -> u32 {
    let mut all = polygons.polygons.iter();
    all.find(|polygon| polygon.contains(pos))
        .map_or(0, |polygon| polygon.id)
}

/// Reads `DeathZoneConfigs`, or the pack's overlay without it.
pub fn with_configs<R>(world: &World, read: impl FnOnce(&Table<DeathZoneConfig>) -> R) -> R {
    if let Some(configs) = world.get_resource::<DeathZoneConfigs>() {
        return read(&configs.0);
    }

    read(&world.resource::<GameData>().0.exploration().death_zones)
}

/// Official `findDeathZoneIdByPolygonId`, 0 for none.
pub fn zone_of_polygon(world: &World, polygon: u32) -> u32 {
    with_configs(world, |configs| {
        let mut zones = configs.iter();
        zones
            .find(|zone| zone.polygon_list.contains(&polygon))
            .map_or(0, |zone| zone.id)
    })
}

/// Official `findDeathZoneIdByGroupId`; neither source lists a group in two zones.
pub fn zone_of_group(world: &World, group: GroupId) -> Option<u32> {
    with_configs(world, |configs| {
        let mut zones = configs.iter();
        zones
            .find(|zone| zone.group_list.contains(&group))
            .map(|zone| zone.id)
    })
}

/// Official `findDeathZoneData`: `None` for a zone the owner's map lacks.
pub fn is_open(world: &World, owner: Entity, zone_id: u32) -> Option<bool> {
    world.get::<DeathZones>(owner)?.0.get(&zone_id).copied()
}

/// Official `setDeathZoneSwitch` without the plays; `None` for a zone the config or map lacks.
pub fn set_switch(world: &mut World, owner: Entity, zone_id: u32, is_open: bool) -> Option<Switch> {
    if !with_configs(world, |configs| configs.contains(zone_id)) {
        debug!("death zone {zone_id} has no config, not switched");
        return None;
    }
    let Some(held) = self::is_open(world, owner, zone_id) else {
        debug!("death zone {zone_id} is not in the owner's map, not switched");
        return None;
    };
    if held == is_open {
        return Some(Switch::Unchanged);
    }

    if let Some(mut zones) = world.get_mut::<DeathZones>(owner) {
        zones.0.insert(zone_id, is_open);
    }
    let notify = world_notify(world, owner);
    send(world, Recipient::World { except: None }, notify);

    Some(Switch::Changed)
}

/// Slot 0 is the erosion limit, slot 1 the erosion per level (`getDeathZonePerLevelErosion`).
pub const EROSION_LIMIT: &str = "CONST_VALUE_DEATH_ZONE_PARAM";

/// Official death zone play var: the zone level's base erosion.
pub const BASE_EROSION_VAR: u32 = 3000;
/// Official death zone play var: what the timer grows on top of the base.
pub const EXTRA_EROSION_VAR: u32 = 3001;

/// One `DeathRegionLevelExcelConfigData` row's erosion; `rate` is per timer tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Erosion {
    pub base: f32,
    pub rate: f32,
}

/// Official `getDeathZoneErosionConfig`: the zone's level row, `None` without zone or row.
pub fn erosion_config(
    zones: &Table<DeathZoneConfig>,
    levels: &Table<DeathRegionLevelRow>,
    zone_id: u32,
) -> Option<Erosion> {
    let level = zones.get(zone_id)?.level;
    let row = levels.get(level)?;

    Some(Erosion {
        base: row.base_erosion,
        rate: row.erosion_rate,
    })
}

/// Official `getMaxVarValue`: the base up to `limit`, the extra up to what the base leaves.
pub fn erosion_var_max(var: u32, base: f32, limit: f32) -> f32 {
    match var {
        BASE_EROSION_VAR => limit,
        EXTRA_EROSION_VAR if limit >= base => limit - base,
        _ => 0.0,
    }
}

/// Official `updateBaseErosionVar` past its lookups: the new base and extra, `None` if unchanged.
pub fn base_erosion_update(
    config_base: f32,
    base: f32,
    extra: f32,
    limit: f32,
) -> Option<(f32, f32)> {
    if (config_base - base).abs() <= f32::EPSILON {
        return None;
    }

    let extra = if config_base + extra > limit {
        limit - config_base
    } else {
        extra
    };
    Some((config_base, extra))
}

/// Official `updateExtraErosionVarOnTimer` past its lookups: the extra after one tick.
pub fn extra_erosion_tick(rate: f32, base: f32, extra: f32, limit: f32, stopped: bool) -> f32 {
    let max = erosion_var_max(EXTRA_EROSION_VAR, base, limit);
    if rate > 0.0 && !stopped && max > extra {
        return (extra + rate).min(max);
    }
    if rate < 0.0 {
        return (extra + rate).max(0.0);
    }

    extra
}

/// Official `tryInitDeathZoneData`, in the owner's own world: a missing zone starts at its default.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if uid != Some(world.resource::<WorldOwner>().uid) {
        return;
    }

    let defaults: Vec<(u32, bool)> = with_configs(world, |configs| {
        let zones = configs.iter();
        zones.map(|zone| (zone.id, zone.is_default_open)).collect()
    });
    let held = world.get::<DeathZones>(player).cloned().unwrap_or_default();
    let mut seeded = held.clone();
    for (id, is_default_open) in defaults {
        seeded.0.entry(id).or_insert(is_default_open);
    }
    if seeded != held {
        world.entity_mut(player).insert(seeded);
    }
}

/// Official `fillDeathZoneDataNotify`, for the seam to send on each scene entry and world join.
pub fn world_notify(world: &World, owner: Entity) -> DeathZoneInfoNotify {
    let zones = world.get::<DeathZones>(owner).map(|zones| &zones.0);
    let info = |(&id, &is_open): (&u32, &bool)| DeathZoneInfo {
        id,
        is_open,
        ..DeathZoneInfo::default()
    };

    DeathZoneInfoNotify {
        death_zone_info_list: zones.into_iter().flatten().map(info).collect(),
        ..DeathZoneInfoNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::AreaPolygon;
    use open_shen_types::Uid;

    use super::*;
    use crate::testing::{CLOSED_ZONE, Harness, OPEN_ZONE, ZONE_GROUP};

    fn zones(harness: &Harness) -> Vec<(u32, bool)> {
        let zones = harness.world.get::<DeathZones>(harness.player).unwrap();
        zones
            .0
            .iter()
            .map(|(&id, &is_open)| (id, is_open))
            .collect()
    }

    fn listed(notify: &DeathZoneInfoNotify) -> Vec<(u32, bool)> {
        let infos = notify.death_zone_info_list.iter();
        infos.map(|info| (info.id, info.is_open)).collect()
    }

    #[test]
    fn the_owner_starts_with_each_zone_at_its_default() {
        let harness = Harness::new();

        assert_eq!(zones(&harness), [(OPEN_ZONE, true), (CLOSED_ZONE, false)]);
    }

    #[test]
    fn a_held_zone_keeps_its_state_and_a_missing_one_is_added_at_login() {
        let mut harness = Harness::new();
        let held = DeathZones(BTreeMap::from([(OPEN_ZONE, false), (1, true)]));
        harness.world.entity_mut(harness.player).insert(held);

        harness.relogin();

        let expected = [(1, true), (OPEN_ZONE, false), (CLOSED_ZONE, false)];
        assert_eq!(zones(&harness), expected);
    }

    #[test]
    fn a_guest_in_the_owners_world_is_not_seeded() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));

        on_login(&mut harness.world, guest);

        assert!(harness.world.get::<DeathZones>(guest).is_none());
    }

    #[test]
    fn a_switch_tells_the_world_once_and_a_repeat_changes_nothing() {
        let mut harness = Harness::new();
        let owner = harness.player;

        let switched = set_switch(&mut harness.world, owner, OPEN_ZONE, false);
        let [notify] = &harness.sent_of::<DeathZoneInfoNotify>()[..] else {
            panic!("one notify expected");
        };
        let repeated = set_switch(&mut harness.world, owner, OPEN_ZONE, false);

        assert_eq!(switched, Some(Switch::Changed));
        assert_eq!(listed(notify), [(OPEN_ZONE, false), (CLOSED_ZONE, false)]);
        assert_eq!(repeated, Some(Switch::Unchanged));
        assert!(harness.sent_of::<DeathZoneInfoNotify>().is_empty());
        assert_eq!(is_open(&harness.world, owner, OPEN_ZONE), Some(false));
    }

    #[test]
    fn a_zone_the_config_or_the_owners_map_lacks_is_refused() {
        let mut harness = Harness::new();
        let owner = harness.player;
        let held = DeathZones(BTreeMap::from([(OPEN_ZONE, true), (1, true)]));
        harness.world.entity_mut(owner).insert(held);

        let unconfigured = set_switch(&mut harness.world, owner, 1, false);
        let unheld = set_switch(&mut harness.world, owner, CLOSED_ZONE, true);

        assert_eq!((unconfigured, unheld), (None, None));
        assert!(harness.sent_of::<DeathZoneInfoNotify>().is_empty());
        assert_eq!(is_open(&harness.world, owner, 1), Some(true));
        assert_eq!(is_open(&harness.world, owner, CLOSED_ZONE), None);
    }

    #[test]
    fn zone_of_group_reads_the_group_lists() {
        let harness = Harness::new();

        assert_eq!(zone_of_group(&harness.world, ZONE_GROUP), Some(OPEN_ZONE));
        assert_eq!(zone_of_group(&harness.world, GroupId(1)), None);
    }

    fn square(id: u32, kind: PolygonKind, (low, high): (f32, f32)) -> CommonPolygon {
        let corners = [(low, low), (high, low), (high, high), (low, high)];
        let road_points = corners.map(|(x, z)| Vec3::new(x, 0.0, z));

        CommonPolygon {
            id,
            kind,
            shape: AreaPolygon {
                road_points: road_points.to_vec(),
            },
            heights: None,
        }
    }

    /// 1 and 2 overlap on 5 to 10, 3 is bordered 0 to 50 high, 4 is not a death zone.
    fn polygons() -> CommonPolygons {
        let bordered = CommonPolygon {
            heights: Some((0.0, 50.0)),
            ..square(3, PolygonKind::DeathZone, (30.0, 40.0))
        };
        let polygons = vec![
            square(1, PolygonKind::DeathZone, (0.0, 10.0)),
            square(2, PolygonKind::DeathZone, (5.0, 20.0)),
            bordered,
            square(4, PolygonKind::Other, (50.0, 60.0)),
        ];

        CommonPolygons { polygons }
    }

    fn zone_groups(matched: &MatchedZones) -> Vec<(u32, Vec<GroupId>)> {
        let zones = matched.zones.iter();
        zones
            .map(|zone| (zone.id, zone.group_list.clone()))
            .collect()
    }

    fn levels() -> Table<DeathRegionLevelRow> {
        let row = |death_zone_level, base_erosion, erosion_rate| DeathRegionLevelRow {
            death_zone_level,
            base_erosion,
            erosion_rate,
        };
        let rows = vec![row(0, 0.0, -30.0), row(1, 20.0, 0.0), row(3, 40.0, 1.0)];
        Table::from_rows("levels", rows).unwrap()
    }

    #[test]
    fn erosion_config_reads_the_zones_level_row() {
        let zone = |id, level| DeathZoneConfig {
            id,
            level,
            ..DeathZoneConfig::default()
        };
        let zones = Table::from_rows("zones", vec![zone(1, 3), zone(2, 0), zone(3, 2)]).unwrap();

        let levels = levels();

        let config = |zone_id| erosion_config(&zones, &levels, zone_id);
        assert_eq!(
            config(1),
            Some(Erosion {
                base: 40.0,
                rate: 1.0
            })
        );
        assert_eq!(
            config(2),
            Some(Erosion {
                base: 0.0,
                rate: -30.0
            })
        );
        assert_eq!(config(3), None);
        assert_eq!(config(9), None);
    }

    #[test]
    fn the_extra_var_tops_out_at_what_the_base_leaves_under_the_limit() {
        assert_eq!(erosion_var_max(BASE_EROSION_VAR, 40.0, 100.0), 100.0);
        assert_eq!(erosion_var_max(EXTRA_EROSION_VAR, 40.0, 100.0), 60.0);
        assert_eq!(erosion_var_max(EXTRA_EROSION_VAR, 120.0, 100.0), 0.0);
        assert_eq!(erosion_var_max(4100, 40.0, 100.0), 0.0);
    }

    #[test]
    fn a_new_base_cuts_the_extra_to_stay_under_the_limit() {
        assert_eq!(base_erosion_update(40.0, 40.0, 70.0, 100.0), None);
        assert_eq!(
            base_erosion_update(40.0, 20.0, 50.0, 100.0),
            Some((40.0, 50.0))
        );
        assert_eq!(
            base_erosion_update(40.0, 20.0, 70.0, 100.0),
            Some((40.0, 60.0))
        );
    }

    #[test]
    fn the_timer_grows_the_extra_to_its_max_and_wears_it_off_to_0() {
        assert_eq!(extra_erosion_tick(1.0, 40.0, 10.0, 100.0, false), 11.0);
        assert_eq!(extra_erosion_tick(1.0, 40.0, 59.5, 100.0, false), 60.0);
        assert_eq!(extra_erosion_tick(1.0, 40.0, 60.0, 100.0, false), 60.0);
        assert_eq!(extra_erosion_tick(1.0, 40.0, 10.0, 100.0, true), 10.0);
        assert_eq!(extra_erosion_tick(0.0, 20.0, 10.0, 100.0, false), 10.0);
        assert_eq!(extra_erosion_tick(-30.0, 0.0, 10.0, 100.0, true), 0.0);
        assert_eq!(extra_erosion_tick(-30.0, 0.0, 50.0, 100.0, false), 20.0);
    }

    fn configs(zones: Vec<DeathZoneConfig>) -> DeathZoneConfigs {
        DeathZoneConfigs(Arc::new(Table::from_rows("matched", zones).unwrap()))
    }

    #[test]
    fn each_death_zone_polygon_becomes_a_closed_zone_at_level_0() {
        let matched = match_zones(&polygons(), &[]);
        let closed = |id| DeathZoneConfig {
            id,
            is_default_open: false,
            level: 0,
            group_list: Vec::new(),
            polygon_list: vec![id],
        };

        assert_eq!(matched.zones, [closed(1), closed(2), closed(3)]);
        assert!(matched.unmatched.is_empty());
    }

    #[test]
    fn a_group_inside_one_polygon_joins_it_and_one_in_none_or_two_stays_unmatched() {
        let groups = [
            (GroupId(11), Vec3::new(2.0, 0.0, 2.0)),
            (GroupId(12), Vec3::new(7.0, 0.0, 7.0)),
            (GroupId(13), Vec3::new(100.0, 0.0, 100.0)),
            (GroupId(14), Vec3::new(15.0, 0.0, 15.0)),
            (GroupId(15), Vec3::new(55.0, 0.0, 55.0)),
        ];

        let matched = match_zones(&polygons(), &groups);

        let expected = [
            (1, vec![GroupId(11)]),
            (2, vec![GroupId(14)]),
            (3, Vec::new()),
        ];
        assert_eq!(zone_groups(&matched), expected);
        assert_eq!(matched.unmatched, [GroupId(12), GroupId(13), GroupId(15)]);
    }

    #[test]
    fn the_height_border_keeps_a_group_out() {
        let groups = [
            (GroupId(21), Vec3::new(35.0, 60.0, 35.0)),
            (GroupId(22), Vec3::new(35.0, 10.0, 35.0)),
        ];

        let matched = match_zones(&polygons(), &groups);

        assert_eq!(matched.zones[2].group_list, [GroupId(22)]);
        assert_eq!(matched.unmatched, [GroupId(21)]);
    }

    #[test]
    fn polygon_at_reads_the_first_polygon_holding_the_position() {
        let polygons = polygons();
        let at = |x, y| polygon_at(&polygons, Vec3::new(x, y, x));

        assert_eq!(at(7.0, 0.0), 1);
        assert_eq!(at(15.0, 0.0), 2);
        assert_eq!(at(35.0, 60.0), 0);
        assert_eq!(at(55.0, 0.0), 4);
        assert_eq!(at(100.0, 0.0), 0);
    }

    #[test]
    fn zone_of_polygon_reads_the_polygon_lists_and_0_for_none() {
        let mut world = World::new();
        let zone = DeathZoneConfig {
            id: 7,
            polygon_list: vec![70, 71],
            ..DeathZoneConfig::default()
        };
        world.insert_resource(configs(vec![zone]));

        assert_eq!(zone_of_polygon(&world, 71), 7);
        assert_eq!(zone_of_polygon(&world, 72), 0);
    }

    #[test]
    fn matched_configs_replace_the_packs_empty_overlay() {
        let mut harness = Harness::new();
        let matched = DeathZoneConfig {
            id: 7,
            group_list: vec![GroupId(5)],
            polygon_list: vec![7],
            ..DeathZoneConfig::default()
        };
        harness.world.insert_resource(configs(vec![matched]));

        harness.relogin();

        let owner = harness.player;
        assert_eq!(zone_of_group(&harness.world, GroupId(5)), Some(7));
        assert_eq!(zone_of_group(&harness.world, ZONE_GROUP), None);
        assert_eq!(is_open(&harness.world, owner, 7), Some(false));
        assert_eq!(
            set_switch(&mut harness.world, owner, OPEN_ZONE, false),
            None
        );
    }

    #[test]
    fn the_world_notify_lists_the_owners_map_and_nothing_for_a_player_without_one() {
        let mut harness = Harness::new();

        let notify = world_notify(&harness.world, harness.player);
        let stranger = harness.world.spawn_empty().id();
        let empty = world_notify(&harness.world, stranger);

        assert_eq!(listed(&notify), [(OPEN_ZONE, true), (CLOSED_ZONE, false)]);
        assert!(empty.death_zone_info_list.is_empty());
    }
}
