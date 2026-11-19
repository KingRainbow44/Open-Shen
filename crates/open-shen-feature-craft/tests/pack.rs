use open_shen_feature_craft::{combine, cook, forge};
use open_shen_resources::{Area, OpenStateCondType, ResourcePack, ResourcesConfig};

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
