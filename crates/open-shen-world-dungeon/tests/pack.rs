use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{DungeonId, PointId, SceneId};
use open_shen_world_dungeon::entry::{dungeons_at, recommend};

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };
    let config = ResourcesConfig { path: pack.into() };
    Some(ResourcePack::load(&config, areas).unwrap())
}

#[test]
fn the_valley_of_remembrance_lists_its_five_difficulties_and_recommends_by_level() {
    let Some(data) = real_pack(&[Area::Scene, Area::Dungeon]) else {
        return;
    };

    let listed = dungeons_at(&data, SceneId(3), PointId(42), 1).unwrap();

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
    let on = |week_day| dungeons_at(&data, SceneId(3), PointId(131), week_day).unwrap();

    assert_eq!(on(1), [5254, 5255, 5256, 5257].map(DungeonId));
    assert_eq!(on(6), [5262, 5263, 5264, 5265].map(DungeonId));
    assert_eq!(on(7).len(), 4 + 4 + 3 + 1);
    assert_eq!(recommend(&data, &on(1), 40), Some(DungeonId(5256)));
}
