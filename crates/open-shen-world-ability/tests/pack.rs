//! The 7.2 pack's monster embryos on the real ability plugin.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_types::{AbilityHash, MonsterId, SceneId, Uid, UnixMillis, Vec2, Vec3};
use open_shen_world_ability::{
    Abilities, InstancedAbilityId, MonsterEmbryos, init_monster_abilities,
};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};

const HILICHURL: MonsterId = MonsterId(21010101);
/// Its config repeats four sleep and sit entries, which the 7.2 client builds once.
const ICE_HILICHURL: MonsterId = MonsterId(21010901);

const SAURIAN_TRANSFER: &str = "TeamAbility_Natsaurus_Transfer_Vehicle_Skill";
/// Natlan's dungeons and rooms where a soul turns the player into a saurian.
const SAURIAN_SCENES: [u32; 28] = [
    1095, 1099, 1100, 1200, 1201, 20227, 20228, 20229, 20230, 20232, 20234, 20237, 20238, 20240,
    20241, 20242, 20243, 20245, 20247, 20250, 20254, 20265, 20267, 20274, 20393, 20403, 51061,
    51375,
];
/// Natlan's story, race and game dungeons, a domain, the abyss, a trial, Theater, a home, 20389.
const NO_SAURIAN_SCENES: [u32; 12] = [
    20239, 20263, 20269, 20381, 51171, 40799, 33914, 49013, 48001, 2001, 20260, 20389,
];

const FRIGID_COLD: &str = "SceneObj_Area_Zd_SnezhnayaFrigid_TeamAbility_Basic";
const FRIGID_WARMTH: &str = "SceneObj_Area_Zd_SnezhnayaFrigid_TeamAbility_WarmArea";
/// Frigid scenes and a spot in each where the player must not freeze.
const WARM_SPOTS: [(u32, Vec3); 10] = [
    (1164, Vec3::new(85.0, 10.6, 105.5)),
    (20363, Vec3::new(500.0, 325.0, 185.0)),
    (20366, Vec3::new(380.0, 203.0, 595.0)),
    (20367, Vec3::new(465.5, 219.8, 564.4)),
    (20373, Vec3::new(480.0, 205.0, 740.0)),
    (20383, Vec3::new(9550.711, 229.983, 7596.816)),
    (20402, Vec3::new(9732.2, 246.8, 4092.1)),
    (51327, Vec3::new(498.0, -826.0, -951.0)),
    (51327, Vec3::new(472.0, -782.0, -461.0)),
    (51331, Vec3::new(9414.8, 159.6, 7241.7)),
];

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

#[test]
fn every_saurian_scene_lends_the_team_the_transfer_skill() {
    let Some(data) = pack_with_scene_groups() else {
        return;
    };

    let missing = SAURIAN_SCENES.map(SceneId).into_iter().filter(|&scene| {
        let lent = lent_team_abilities(&data, scene, Vec3::ZERO);
        !lent.contains(&SAURIAN_TRANSFER)
    });
    assert_eq!(missing.collect::<Vec<_>>(), []);

    let lending = NO_SAURIAN_SCENES
        .map(SceneId)
        .into_iter()
        .filter(|&scene| !lent_team_abilities(&data, scene, Vec3::ZERO).is_empty());
    assert_eq!(lending.collect::<Vec<_>>(), []);
}

#[test]
fn a_scene_crossing_regions_lends_the_transfer_skill_only_in_its_natlan_part() {
    let Some(data) = pack_with_scene_groups() else {
        return;
    };

    let lends = |scene, pos| {
        let lent = lent_team_abilities(&data, SceneId(scene), pos);
        lent.contains(&SAURIAN_TRANSFER)
    };
    assert!(lends(20366, Vec3::new(665.0, -280.0, 360.0)));
    assert!(!lends(20366, Vec3::new(375.0, 200.0, 600.0)));
    assert!(lends(20374, Vec3::new(-2005.0, 175.0, 9635.0)));
    assert!(lends(20374, Vec3::new(-1347.6, 164.5, 7651.6)));
    assert!(!lends(20374, Vec3::new(9650.0, 400.0, 6600.0)));
}

#[test]
fn a_frigid_scene_is_cold_and_warm_where_the_player_must_not_freeze() {
    let Some(data) = pack_with_scene_groups() else {
        return;
    };

    let lacks = |&(scene, pos): &(u32, Vec3)| {
        let scene = SceneId(scene);
        let is_cold = lent_team_abilities(&data, scene, pos).contains(&FRIGID_COLD);
        let zones = data.scene().team_ability_zones.abilities_at(scene, pos);
        !is_cold || !zones.contains(&FRIGID_WARMTH)
    };
    assert_eq!(WARM_SPOTS.into_iter().filter(lacks).collect::<Vec<_>>(), []);
}

#[test]
fn the_space_dungeons_level_config_leaves_the_sorush_alone() {
    let Some(data) = pack_with_scene_groups() else {
        return;
    };

    let levels = &data.ability().level_entities;
    let level = levels.get("Level_SpaceIntelligence_Dungeon").unwrap();
    let names: Vec<&str> = level
        .team_abilities
        .iter()
        .map(|ability| ability.ability_name.as_str())
        .collect();
    assert_eq!(names, ["TMHY_SpaceIntelligence_Controller"]);
}

#[test]
fn every_scene_group_of_the_pack_gives_abilities_the_pack_defines() {
    let Some(data) = pack_with_scene_groups() else {
        return;
    };

    for scene in data.scene().scenes.iter().map(|row| row.id) {
        for row in data.scene().scene_ability_groups.of_scene(scene) {
            for name in row.team.iter().chain(&row.avatars) {
                let group = data.avatar().ability_groups.get(name);
                let group = group.unwrap_or_else(|| panic!("{scene}: no ability group {name}"));
                for ability in &group.target_abilities {
                    let hash = AbilityHash::of(&ability.ability_name);
                    let config = data.ability().configs.by_hash(hash);
                    assert!(config.is_some(), "{name}: no {}", ability.ability_name);
                }
            }
        }
    }
}

fn pack_with_scene_groups() -> Option<Arc<ResourcePack>> {
    let data = test_pack()?;
    if data.scene().scene_ability_groups.is_empty() {
        eprintln!("skipped: the pack has no Server/SceneAbilityGroup.json");
        return None;
    }

    Some(data)
}

fn lent_team_abilities(data: &ResourcePack, scene: SceneId, pos: Vec3) -> Vec<&str> {
    let rows = data.scene().scene_ability_groups.of_scene(scene);
    rows.iter()
        .filter(|row| row.holds(pos))
        .flat_map(|row| &row.team)
        .filter_map(|name| data.avatar().ability_groups.get(name))
        .flat_map(|group| &group.target_abilities)
        .map(|ability| ability.ability_name.as_str())
        .collect()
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
