//! The 7.2 pack's monster embryos on the real ability plugin.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::{MonsterId, SceneId, Uid, UnixMillis, Vec2, Vec3};
use open_shen_world_ability::{
    Abilities, InstancedAbilityId, MonsterEmbryos, init_monster_abilities,
};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};

const HILICHURL: MonsterId = MonsterId(21010101);
/// Its config repeats four sleep and sit entries, which the 7.2 client builds once.
const ICE_HILICHURL: MonsterId = MonsterId(21010901);

#[test]
fn a_7_2_hilichurl_gets_the_non_humanoid_list_then_its_config_abilities() {
    let Some(data) = test_pack() else {
        return;
    };

    let mut world = new_world(&data);
    let monster = world.spawn_empty().id();

    let embryos = MonsterEmbryos {
        monster_id: HILICHURL,
        affixes: &[],
        is_elite: false,
        is_light_config: false,
    };

    init_monster_abilities(&mut world, monster, &embryos);

    let config = data
        .monster()
        .monsters
        .get(HILICHURL)
        .and_then(|row| data.path_hashes().path(row.combat_config_hash))
        .and_then(|path| data.ability().entities.get(path))
        .unwrap();
    let mut expected = vec!["Unique_AbilityCrash"];
    expected.extend(
        config
            .abilities
            .iter()
            .map(|ability| ability.ability_name.as_str()),
    );
    let abilities = world.get::<Abilities>(monster).unwrap();
    let held: Vec<&str> = abilities
        .iter()
        .map(|instance| instance.config.name.as_str())
        .collect();
    assert_eq!(held, expected);
}

#[test]
fn an_ice_hilichurl_holds_its_elite_set_at_the_id_its_7_2_client_names() {
    let Some(data) = test_pack() else {
        return;
    };

    let mut world = new_world(&data);
    let monster = world.spawn_empty().id();

    let embryos = MonsterEmbryos {
        monster_id: ICE_HILICHURL,
        affixes: &[],
        is_elite: false,
        is_light_config: false,
    };

    init_monster_abilities(&mut world, monster, &embryos);

    let abilities = world.get::<Abilities>(monster).unwrap();
    let elite_set = abilities.get(InstancedAbilityId(20)).unwrap();
    assert_eq!(elite_set.config.name, "Monster_Hili_Ice_EliteSet");
    assert_eq!(
        elite_set.config.modifier(0).unwrap().name,
        "UNIQUE_MonsterEliteAffix_DefaultState"
    );
}

fn test_pack() -> Option<Arc<ResourcePack>> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let pack = PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap();
    let areas = [
        Area::Ability,
        Area::Avatar,
        Area::Item,
        Area::Monster,
        Area::Gadget,
        // The world-scene plugin reads the default world's main scene at init.
        Area::Scene,
    ];

    Some(Arc::new(ResourcePack::load_from(&pack, &areas).unwrap()))
}

fn new_world(data: &Arc<ResourcePack>) -> World {
    let mut registrar = Registrar::new();
    registrar.add(open_shen_world_ability::PLUGIN);
    let registry = Arc::new(registrar.finish().unwrap());
    let init = WorldInit {
        owner: Uid(1),
        kind: WorldKind::Big,
        seed: 7,
        data: Arc::clone(data),
        now: UnixMillis(1_700_000_000_000),
    };

    let layout = SceneLayout {
        begin: Vec2::new(-1000.0, -1000.0),
        size: Vec2::new(2000.0, 2000.0),
        born_pos: Vec3::ZERO,
        born_rot: Vec3::ZERO,
        die_y: -500.0,
    };

    let parts = registry.new_world(&init, &|world| {
        world.insert_resource(SceneLayouts(Arc::new([(SceneId(3), layout)].into())));
    });

    parts.world
}
