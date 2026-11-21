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

    let listed = dungeons_at(&data, SceneId(3), PointId(42)).unwrap();

    let expected = [5008, 5009, 5010, 5011, 5012].map(DungeonId);
    assert_eq!(listed, expected);
    assert_eq!(recommend(&data, &listed, 1), Some(DungeonId(5008)));
    assert_eq!(recommend(&data, &listed, 40), Some(DungeonId(5011)));
}
