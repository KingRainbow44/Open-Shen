use open_shen_feature_home::{OPEN_STATE, OPEN_STATE_AVATAR, OPEN_STATE_ENTER};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};

fn pack() -> Option<ResourcePack> {
    let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: path.into() };

    Some(ResourcePack::load(&config, &[Area::Avatar, Area::Item, Area::Home]).unwrap())
}

#[test]
fn the_home_open_states_exist_in_7_2() {
    let Some(data) = pack() else { return };

    for id in [OPEN_STATE, OPEN_STATE_ENTER, OPEN_STATE_AVATAR] {
        assert!(data.avatar().open_states.get(id.0).is_some(), "{id:?}");
    }
}

#[test]
fn every_trust_rank_names_its_craft_slot_count() {
    let Some(data) = pack() else { return };

    let levels = &data.home().levels;
    assert!(levels.len() >= 10);

    for row in levels.iter() {
        let slots = row.furniture_make_slot_count;
        assert!(slots.is_some_and(|slots| slots > 0), "level {}", row.level);
    }
}

#[test]
fn the_currency_and_craft_constants_have_their_slots() {
    let Some(data) = pack() else { return };

    let consts = &data.item().const_values;
    let interval = "CONST_VALUE_HOME_RESOURCE_PRODUCE_INTERVAL";
    assert!(consts.u32_at(interval, 1).is_some_and(|secs| secs > 0));
    assert!(consts.u32("CONST_VALUE_HOME_RESOURCE_BASE_VALUE").is_some());
    let accelerate = "CONST_VALUE_HOME_ACCELERATE_PARAM";
    assert!(consts.u32_at(accelerate, 2).is_some_and(|item| item > 0));
    let home = data.home();
    assert!(home.comfort_levels.iter().any(|row| row.comfort == 0));
    assert!(home.furniture_makes.iter().all(|row| row.make_secs > 0));
}

#[test]
fn the_blueprint_slot_table_has_twenty_slots() {
    let Some(data) = pack() else { return };

    let slots = &data.home().blueprint_slots;
    assert_eq!(slots.len(), 20);
    assert!((1..=20).all(|slot| slots.get(slot).is_some()));
}

#[test]
fn every_wood_has_an_exchange_limit_and_a_material() {
    let Some(data) = pack() else { return };

    let woods = &data.home().woods;
    assert!(!woods.is_empty());

    for row in woods.iter() {
        assert!(row.exchange_limit > 0, "wood {:?}", row.wood_id);
        assert!(!row.material_list.is_empty(), "wood {:?}", row.wood_id);
    }
}
