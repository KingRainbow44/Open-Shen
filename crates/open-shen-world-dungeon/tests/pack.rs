use std::collections::BTreeSet;

use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{DungeonId, PointId, QuestId, SceneId};
use open_shen_world_dungeon::enter::entry::{
    Progress, daily_entrances, dungeon_exists, dungeons_at, quest_dungeons, recommend,
};

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, areas).unwrap())
}

fn closed(_: u32) -> BTreeSet<DungeonId> {
    BTreeSet::new()
}

const NOTHING_PASSED: &BTreeSet<DungeonId> = &BTreeSet::new();

fn fresh(level: u32) -> Progress<'static> {
    Progress { level, passed: NOTHING_PASSED }
}

/// Roster 1's first weekly pool, standing in for player-core's `roster_dungeons`.
fn first_pool(roster: u32) -> BTreeSet<DungeonId> {
    match roster {
        1 => [113, 110, 112, 111].map(DungeonId).into(),
        _ => BTreeSet::new(),
    }
}

#[test]
fn the_valley_of_remembrance_lists_its_five_difficulties_and_recommends_by_level() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon]) else {
        return;
    };

    let listed = dungeons_at(&data, SceneId(3), PointId(42), 1, closed).unwrap();

    let expected = [5008, 5009, 5010, 5011, 5012].map(DungeonId);
    assert_eq!(listed, expected);
    assert_eq!(recommend(&data, &listed, 1), Some(DungeonId(5008)));
    assert_eq!(recommend(&data, &listed, 40), Some(DungeonId(5011)));
}

#[test]
fn a_daily_domain_lists_the_days_four_difficulties_and_every_series_on_sunday() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon]) else {
        return;
    };

    let on = |week_day| dungeons_at(&data, SceneId(3), PointId(131), week_day, closed).unwrap();

    assert_eq!(on(1), [5254, 5255, 5256, 5257].map(DungeonId));
    assert_eq!(on(6), [5262, 5263, 5264, 5265].map(DungeonId));
    assert_eq!(on(7).len(), 4 + 4 + 3 + 1);
    assert_eq!(recommend(&data, &on(1), 40), Some(DungeonId(5256)));
}

#[test]
fn the_handbook_lists_its_fifty_one_entrances_and_recommends_by_level() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon]) else {
        return;
    };

    let listed =
        daily_entrances(&data, SceneId(3), 1, fresh(40), |_| true, |_| false, closed).unwrap();

    assert_eq!(listed.len(), by_client(&data, 51, 53));
    let daily_domain = listed.iter().find(|daily| daily.config_id == 11).unwrap();
    assert_eq!(daily_domain.point_id, PointId(131));
    assert_eq!(daily_domain.recommend, Some(DungeonId(5256)));
}

#[test]
fn every_handbook_entrance_is_explorable_at_level_10_and_only_the_default_open_ones_below() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon]) else {
        return;
    };

    let explorable = |level| {
        daily_entrances(
            &data,
            SceneId(3),
            1,
            fresh(level),
            |_| true,
            |_| false,
            closed,
        )
        .unwrap()
        .iter()
        .filter(|daily| daily.explorable)
        .map(|daily| daily.config_id)
        .collect::<Vec<_>>()
    };

    assert_eq!(explorable(10).len(), by_client(&data, 51, 53));
    let below = explorable(9);
    assert_eq!(below.len(), by_client(&data, 14, 15));
    assert!(below.contains(&1) && below.iter().all(|&config| config == 1 || config > 1000));
}

#[test]
fn ambers_door_takes_the_temple_domain_of_quest_30602() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon, Area::Quest]) else {
        return;
    };

    let quests = quest_dungeons(&data, SceneId(3), PointId(20));

    assert_eq!(quests.get(&DungeonId(1001)), Some(&vec![QuestId(30602)]));
    assert_eq!(
        dungeons_at(&data, SceneId(3), PointId(20), 1, closed).unwrap(),
        [DungeonId(4010)]
    );
}

#[test]
fn an_entrance_admits_its_own_difficulties_and_a_live_quests_domain() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon, Area::Quest]) else {
        return;
    };

    let live = |quest: QuestId| (quest == QuestId(30602)).then_some(100);
    let idle = |_: QuestId| None::<u32>;
    let exists = |point, dungeon, started: &dyn Fn(QuestId) -> Option<u32>| {
        dungeon_exists(
            &data,
            SceneId(3),
            PointId(point),
            DungeonId(dungeon),
            1,
            started,
            closed,
        )
    };

    assert!(exists(42, 5008, &idle));
    assert!(!exists(42, 5256, &idle));
    assert!(exists(131, 5256, &idle));
    assert!(exists(20, 1001, &live));
    assert!(!exists(20, 1001, &idle));
}

#[test]
fn the_weekly_trial_lists_and_admits_roster_ones_open_pool() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon, Area::Quest]) else {
        return;
    };

    let idle = |_: QuestId| None::<u32>;
    let admits = |dungeon, roster: &dyn Fn(u32) -> BTreeSet<DungeonId>| {
        dungeon_exists(
            &data,
            SceneId(3),
            PointId(271),
            DungeonId(dungeon),
            1,
            idle,
            roster,
        )
    };

    let listed = dungeons_at(&data, SceneId(3), PointId(271), 1, first_pool).unwrap();

    assert_eq!(listed, [110, 111, 112, 113].map(DungeonId));
    assert_eq!(
        dungeons_at(&data, SceneId(3), PointId(271), 1, closed),
        Some(Vec::new())
    );
    assert!(admits(110, &first_pool));
    assert!(!admits(110, &closed));
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
