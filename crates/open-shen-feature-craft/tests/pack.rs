use open_shen_ecs::prelude::{Resource, World};
use open_shen_feature_craft::{combine, cook, forge};
use open_shen_resources::{Area, OpenStateCondType, ResourcePack, ResourcesConfig};
use open_shen_types::QuestId;

#[test]
fn open_state_ids_match_the_7_2_open_state_rows() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Avatar]).unwrap();
    let open_states = &data.avatar().open_states;

    let cooking = open_states.get(cook::OPEN_STATE.0).unwrap();
    assert!(cooking.default_state && cooking.allow_client_open);
    for id in [combine::OPEN_STATE, forge::OPEN_STATE] {
        let first = &open_states.get(id.0).unwrap().cond[0];
        let opened_at = (first.cond_type, first.param);
        assert_eq!(opened_at, (OpenStateCondType::PlayerLevel, 2), "{id:?}");
    }
}

#[derive(Resource, Default)]
struct Steps {
    started: Vec<QuestId>,
    ended: Vec<QuestId>,
}

#[test]
fn the_quest_combines_open_between_their_pack_steps() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Craft]).unwrap();
    let combines = &data.craft().combines;

    let mut world = World::new();
    let player = world.spawn_empty().id();
    world.insert_resource(combine::CombineQuestReads {
        started: |world, _, quest| world.resource::<Steps>().started.contains(&quest),
        ended: |world, _, quest| world.resource::<Steps>().ended.contains(&quest),
    });

    let mut open = |id: u32, started: &[u32], ended: &[u32]| {
        let steps = Steps {
            started: started.iter().copied().map(QuestId).collect(),
            ended: ended.iter().copied().map(QuestId).collect(),
        };
        world.insert_resource(steps);

        combine::is_unlocked(&world, player, combines.get(id).unwrap())
    };

    assert!(!open(16003, &[], &[]));
    assert!(!open(16003, &[101215], &[]));
    assert!(open(16003, &[101210], &[]));
    assert!(open(16003, &[101210, 101215], &[]));
    assert!(!open(16003, &[101210, 101215], &[101215]));
    assert!(!open(16006, &[], &[]));
    assert!(open(16006, &[2250006], &[]));
    assert!(!open(16006, &[2250006], &[2250006]));
}
