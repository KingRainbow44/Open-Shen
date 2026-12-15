use open_shen_feature_match::draft::DraftExec;
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::GroupId;

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, areas).unwrap())
}

#[test]
fn the_7_2_punish_table_bans_a_first_force_quit_for_a_minute() {
    let Some(data) = real_pack(&[Area::Dungeon]) else {
        return;
    };

    let punishes = &data.dungeon().match_punishes;

    assert_eq!(punishes.get(1).unwrap().punish_secs, 60);
    assert_eq!(punishes.get(2).unwrap().punish_secs, 180);
    assert_eq!(punishes.get(10).unwrap().punish_secs, 86_400);
}

#[test]
fn the_7_2_drafts_run_eleven_galleries_and_the_rest_are_activities() {
    let Some(data) = real_pack(&[Area::Dungeon]) else {
        return;
    };

    let drafts = &data.dungeon().drafts;

    let galleries = drafts
        .iter()
        .filter(|row| DraftExec::of(row) != DraftExec::Activity)
        .count();
    assert_eq!(
        (drafts.len(), galleries),
        by_client(&data, (148, 11), (152, 11))
    );
    let first = drafts.get(1001).unwrap();
    assert_eq!(DraftExec::of(first), DraftExec::Gallery);
    assert!(first.need_twice_confirm && !drafts.get(4001).unwrap().need_twice_confirm);
    assert_eq!((first.min_player_count, first.confirm_secs), (2, 20));
    assert_eq!(first.transfer_config.len(), 4);
    assert!(
        first
            .transfer_config
            .iter()
            .all(|at| at.group_id == GroupId(133003788))
    );
    assert!(drafts.get(35001).unwrap().transfer_config.is_empty());
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
