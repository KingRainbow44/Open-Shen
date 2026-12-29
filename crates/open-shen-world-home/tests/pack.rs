use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{GroupId, ItemId, SceneId, Vec3};
use open_shen_world_group::is_piece_group;
use open_shen_world_home::ArrangementFacts;
use open_shen_world_home::arrangement::SceneArrangement;
use open_shen_world_home::arrangement::validate::{furniture_needed, validate};
use open_shen_world_home::groups::{GroupRecordType, record_type};
use open_shen_world_home::module::ModuleState;

fn real_pack() -> Option<ResourcePack> {
    let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: path.into() };

    Some(ResourcePack::load(&config, &[Area::Home, Area::Scene]).unwrap())
}

#[test]
fn the_home_tables_match_the_7_2_data() {
    let Some(data) = real_pack() else {
        return;
    };

    let home = data.home();

    let module = home.modules.get(1).unwrap();
    assert_eq!(home.modules.len(), by_client(&data, 8, 9));
    assert_eq!(
        (module.world_scene_id, module.default_room_scene_id),
        (SceneId(2001), SceneId(2201))
    );
    assert_eq!(home.max_level(), 10);
    assert_eq!(home.levels.get(1).unwrap().limit_shop_goods_count, 6);
    let level_one: u32 = home.least_shop.get(1).iter().map(|row| row.count).sum();
    assert_eq!(level_one, 6);
    let plant = home.plants.get(ItemId(130001)).unwrap();
    assert_eq!(
        (plant.field_id, plant.sprout_secs, plant.grow_secs),
        (ItemId(372502), 86_400, 252_000)
    );
    assert_eq!(plant.home_gathers.len(), 1);
    assert_eq!(home.default_saves.len(), by_client(&data, 14, 16));
    let frame = home.furniture.get(ItemId(364501)).unwrap();
    assert_eq!(frame.special_furniture_type, "CoopPictureFrame");
    let house = home.furniture.get(ItemId(375101)).unwrap();
    assert_eq!(house.room_scene_id, SceneId(2201));
    let limited = home.furniture.iter().filter(|row| row.arrange_limit > 0);
    assert_eq!(limited.count(), 60);
}

#[test]
fn the_7_2_ponds_take_their_fish_and_hold_five() {
    let Some(data) = real_pack() else {
        return;
    };

    let home = data.home();

    let takes = |pond: &str| {
        let row = home.raise_fish.iter().find(|row| row.pond_type == pond);
        row.map(|row| row.fish_types.clone())
    };

    assert_eq!(takes("Fishpond"), Some(vec!["Fish".to_owned()]));
    assert_eq!(takes("LavaFishpond"), Some(vec!["LavaFish".to_owned()]));
    if home.fishponds.is_empty() {
        return eprintln!("skipped: the pack predates format 2.11's fishponds");
    }

    assert_eq!(home.fishponds[&ItemId(373601)].max_fish_count, 5);
    assert_eq!(home.fishponds[&ItemId(373603)].max_fish_count, 5);
}

#[test]
fn every_default_arrangement_passes_validation() {
    let Some(data) = real_pack() else {
        return;
    };

    let home = data.home();

    // The 7.2 data has no default save for module 8's scene 2008.
    let modules: Vec<ModuleState> = home
        .modules
        .iter()
        .filter_map(|row| ModuleState::new(home, row.id, home.max_level()).ok())
        .collect();
    assert_eq!(modules.len(), by_client(&data, 7, 8));

    for module in &modules {
        let exterior = &module.scenes[&module.exterior];
        let blocks = |scene: &SceneArrangement| scene.blocks.keys().copied().collect();
        let entered = module
            .scenes
            .iter()
            .map(|(&id, scene)| (id, blocks(scene)))
            .collect();
        let owned = furniture_needed(home, module, exterior, &entered);
        let house = exterior.main_house.unwrap().furniture_id;
        assert_eq!(owned[&house], 1, "module {}", module.module_id);
        let facts = ArrangementFacts {
            owned_furniture: owned,
            home_level: home.max_level(),
            entered_scenes: entered,
            ..ArrangementFacts::default()
        };

        for scene in module.scenes.values() {
            let result = validate(home, data.scene(), module, scene, scene, &facts);
            let at = (module.module_id, scene.scene_id);
            assert_eq!(result, Ok(()), "{at:?}");
        }
    }
}

#[test]
fn the_balloon_gallery_names_its_exterior_groups_and_record_type() {
    let Some(data) = real_pack() else {
        return;
    };

    let home = data.home();

    let config = &home.furniture_groups[&ItemId(376151)];
    assert_eq!(config.scene_groups[&SceneId(2001)], GroupId(420010006));
    assert_eq!(config.units[&ItemId(376152)], 6001);
    let record = record_type(home, GroupId(420010006));
    assert_eq!(record, GroupRecordType::Balloon);
    assert_eq!(home.block_centers.len(), 10);
}

#[test]
fn the_sub_space_waypoint_sends_two_metres_ahead_turned_45_degrees() {
    let Some(data) = real_pack() else {
        return;
    };

    let offset = data.home().transfer_offsets[&ItemId(373501)];

    assert_eq!(offset.pos, Vec3::new(0.0, 0.0, 2.0));
    assert_eq!(offset.yaw, 45.0);
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}

#[test]
fn every_group_a_piece_names_has_a_number_kept_for_pieces() {
    let Some(data) = real_pack() else {
        return;
    };

    let pieces = data.home().furniture_groups.values();
    let mut named = pieces.flat_map(|piece| piece.scene_groups.values());

    assert!(named.all(|group| is_piece_group(*group)));
    assert!(!is_piece_group(GroupId(420_075_000)));
}
