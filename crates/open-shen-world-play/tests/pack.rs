use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_world_play::GalleryKind;
use open_shen_world_play::gallery::kinds::luminance::LuminanceStone;

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, areas).unwrap())
}

#[test]
fn every_gallery_type_in_the_pack_maps_to_a_kind() {
    let Some(data) = real_pack(&[Area::Dungeon]) else {
        return;
    };

    let galleries = &data.dungeon().galleries;
    let unknown: Vec<&str> = galleries
        .iter()
        .filter(|row| GalleryKind::from_name(&row.gallery_type) == GalleryKind::Unknown)
        .map(|row| row.gallery_type.as_str())
        .collect();

    assert_eq!(galleries.len(), by_client(&data, 1649, 1683));
    assert!(unknown.is_empty(), "{unknown:?}");
}

#[test]
fn the_luminance_stone_row_parses_its_scores() {
    let Some(data) = real_pack(&[Area::Dungeon]) else {
        return;
    };

    let row = data.dungeon().galleries.get(19001).unwrap();

    assert!(LuminanceStone::from_param(&row.param).is_some());
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
