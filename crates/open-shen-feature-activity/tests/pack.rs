use open_shen_feature_activity::ids::{ActivityCondId, ActivityId};
use open_shen_feature_activity::index::ActivityIndex;
use open_shen_resources::{Area, ResourcePack, ResourcesConfig, TypeName};
use open_shen_types::GroupId;

fn real_pack() -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, &[Area::Activity, Area::Exploration]).unwrap())
}

#[test]
fn the_7_2_activity_tables_load_with_their_scrambled_cond_params() {
    let Some(data) = real_pack() else {
        return;
    };

    let tables = data.activity();
    let unknown = tables
        .activities
        .iter()
        .filter(|row| matches!(row.activity_type, TypeName::Unknown(_)));

    assert_eq!(tables.activities.len(), by_client(&data, 409, 415));
    assert_eq!(tables.conds.len(), by_client(&data, 3063, 3107));
    assert_eq!(tables.watchers.len(), by_client(&data, 4740, 4811));
    assert_eq!(tables.score_rewards.len(), by_client(&data, 238, 244));
    assert_eq!(tables.push_tips.len(), 226);
    assert_eq!(tables.treasure_seelie_regions.len(), 6);
    assert_eq!(unknown.count(), by_client(&data, 176, 181));

    // The scrambled key defaults to group 0 if a later pack renames it.
    let seelie = tables.treasure_seelie_regions.get(1).unwrap();
    let regions = tables.treasure_seelie_regions.iter();
    let ungrouped = regions.filter(|row| row.chest_group_id == GroupId(0));
    assert_eq!(
        (seelie.chest_group_id, seelie.open_day),
        (GroupId(133315072), 1)
    );
    assert_eq!(ungrouped.count(), 0);

    // Post-3.4 play-level conds carry play names, so only 3.4 types must be numeric.
    let items = tables.conds.iter().flat_map(|row| row.items.iter());
    let known = items.filter(|item| matches!(item.cond_type, TypeName::Known(_)));
    let unparsed =
        known.filter(|item| (0..item.params.len()).any(|slot| item.param(slot).is_none()));
    assert_eq!(unparsed.count(), 0);
}

#[test]
fn activity_5049_reads_its_bundle_finish_cond_through_the_3_4_group_row() {
    let Some(data) = real_pack() else {
        return;
    };

    let row = data.activity().activities.get(5049).unwrap();
    let index = ActivityIndex::build(&data);
    let conds = index.activity_conds(ActivityId(5049));
    let bundle_finish = ActivityCondId(50490402);

    assert_eq!(row.cond_group, [504901]);
    assert!(conds.contains(&bundle_finish));
    assert_eq!(index.cond(bundle_finish), [ActivityId(5049)]);
}

#[test]
fn the_7_2_sign_in_and_op_activity_rows_load_and_gate_only_on_player_level() {
    let Some(data) = real_pack() else {
        return;
    };

    let op = &data.activity().op;
    let conds = op.sign_in_conds.iter().flat_map(|row| row.cond_list.iter());
    let unknown = conds.filter(|cond| matches!(cond.kind, TypeName::Unknown(_)));
    let configs = op.sign_in_conds.iter().map(|row| row.config_id);
    let short = configs.filter(|&config| op.sign_in_days.get(config).len() != 7);

    assert_eq!(op.sign_in_conds.len(), 21);
    assert_eq!(op.sign_in_days.len(), 105);
    assert_eq!(op.op_activities.len(), 13);
    assert_eq!(op.op_activities.get(201).unwrap().bonus_value, 3);
    assert_eq!(unknown.count(), 0);
    assert_eq!(short.count(), 6);
}

#[test]
fn the_7_2_web_event_rows_load_and_list_their_watchers() {
    let Some(data) = real_pack() else {
        return;
    };

    let h5 = &data.activity().h5;
    let watchers = |event| h5.activities.get(event).unwrap().watcher_ids.clone();

    assert_eq!(h5.activities.len(), 36);
    assert_eq!(h5.watchers.len(), 229);
    assert_eq!(watchers(1002), (5_002_001..=5_002_007).collect::<Vec<_>>());
    assert!(watchers(1003).contains(&5_003_020));
}

#[test]
fn the_7_2_bonus_activity_rows_load_and_gate_only_on_player_level_10() {
    let Some(data) = real_pack() else {
        return;
    };

    let bonuses = &data.activity().op.bonus_activities;
    let levels: Vec<(u32, Vec<u32>)> = bonuses
        .iter()
        .map(|row| {
            let params = row.cond_list.iter().map(|cond| cond.param_list[0]);
            (row.id, params.collect())
        })
        .collect();

    assert_eq!(
        levels,
        [(50_001, vec![10]), (50_002, vec![10]), (50_003, vec![10])]
    );
    assert!(
        bonuses
            .iter()
            .flat_map(|row| &row.cond_list)
            .all(|cond| cond.kind.known().is_some())
    );
    let rewards: Vec<(u32, u32)> = bonuses
        .iter()
        .flat_map(|row| &row.reward_item_list)
        .map(|line| (line.item.0, line.count))
        .collect();
    assert_eq!(rewards, [(1023, 1), (1014, 1), (1067, 1)]);
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
