use open_shen_feature_tower::record::{schedule, skip};
use open_shen_feature_tower::settle::reward;
use open_shen_feature_tower::{OPEN_STATE, TowerFloorId, TowerScheduleId};
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_resources::{Area, LocalTime, ResourcePack, ResourcesConfig};
use open_shen_types::TimeZone;

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, areas).unwrap())
}

#[test]
fn the_7_2_open_states_have_no_tower_row_so_the_tower_is_open() {
    let Some(data) = real_pack(&[Area::Avatar]) else {
        return;
    };

    assert!(data.avatar().open_states.get(OPEN_STATE.0).is_none());
}

#[test]
fn the_7_2_schedule_on_2026_11_19_is_125_with_its_spire_floors() {
    let Some(data) = real_pack(&[Area::Tower]) else {
        return;
    };

    let tables = data.tower();
    let rules = DailyRules::default();
    let now = LocalTime::parse("2026-11-19 12:00:00")
        .unwrap()
        .in_zone(TimeZone::default());

    let sched = schedule::current(tables, rules, now).unwrap();

    assert_eq!(sched.id(), TowerScheduleId(125));
    let entrance = schedule::entrance(tables);
    assert_eq!(entrance.len(), 8);
    let lineup = schedule::lineup(&entrance, Some(&sched));
    let spire: Vec<_> = lineup[8..].iter().map(|floor| floor.0).collect();
    assert_eq!(spire, [1134, 1135, 1142, 1143]);
    assert_eq!(sched.last_open_index(&entrance), 12);
    let close = LocalTime::parse("2026-12-16 03:59:59")
        .unwrap()
        .in_zone(TimeZone::default());
    assert_eq!(schedule::next_change(tables, rules, now), Some(close));
    for floor in &lineup {
        let row = tables.floors.get(floor.0).unwrap();
        assert_eq!(
            schedule::level_count(tables, row.level_group_id),
            3,
            "{floor:?}"
        );
        for tier in reward::STAR_TIERS {
            let chest = reward::star_reward(tables, sched.row, row, tier);
            assert!(chest.is_some(), "{floor:?} {tier}");
        }
    }

    assert_eq!(schedule::floor_index(&lineup, TowerFloorId(1143)), Some(12));
}

#[test]
fn the_7_2_skip_rows_skip_floor_9_after_floor_11_and_floors_9_and_10_after_floor_12() {
    let Some(data) = real_pack(&[Area::Tower]) else {
        return;
    };

    let tables = data.tower();

    let skips: Vec<_> = (1..=12)
        .map(|best| skip::skip_floor_index(tables, best))
        .collect();

    assert_eq!(skips, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 10]);
}

#[test]
fn the_7_2_schedules_switch_the_floor_skip_on_from_96() {
    let Some(data) = real_pack(&[Area::Tower]) else {
        return;
    };

    let schedules = &data.tower().schedules;

    assert_eq!(schedules.get(95).unwrap().floor_skip, 0);
    assert_eq!(schedules.get(96).unwrap().floor_skip, 1);
}
