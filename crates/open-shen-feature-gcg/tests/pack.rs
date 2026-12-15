use std::collections::BTreeSet;

use open_shen_feature_gcg::deck::items::face_type;
use open_shen_feature_gcg::deck::try_unlock_slots;
use open_shen_feature_gcg::duel::{DUEL_DUNGEON, StartError, quest_level};
use open_shen_feature_gcg::model::{GameId, GcgDeckSystem, GcgTavern};
use open_shen_feature_gcg::tavern::{sit_point, stand_point};
use open_shen_resources::{Area, GcgTables, ResourcePack, ResourcesConfig};
use open_shen_types::{QuestId, Retcode};

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, areas).unwrap())
}

#[test]
fn every_7_2_face_row_is_one_face_type_of_its_card_gold_1_and_platinum_2() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let faces = &data.gcg().card_faces;

    let mut seen = BTreeSet::new();
    for row in faces.iter() {
        assert!(
            seen.insert((row.card_id, row.card_face_type.as_str())),
            "{row:?}"
        );
        match row.card_face_type.as_str() {
            "GCG_CARD_FACE_GOLD" => assert_eq!(face_type(&row.card_face_type), Some(1)),
            "GCG_CARD_FACE_PLATINUM" => assert_eq!(face_type(&row.card_face_type), Some(2)),
            other => panic!("face row {} has type {other}", row.id),
        }
    }

    assert_eq!(seen.len(), by_client(&data, 1274, 1284));
}

#[test]
fn the_7_2_deck_slots_unlock_four_at_once_and_the_other_sixteen_by_duel_level() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let storages = &data.gcg().deck_storages;
    let mut sys = GcgDeckSystem::default();

    let at_once = try_unlock_slots(&mut sys, storages, 0);
    let leveled = try_unlock_slots(&mut sys, storages, u32::MAX);

    assert_eq!(at_once.len(), 4);
    assert_eq!(leveled.len(), 16);
}

#[test]
fn every_duel_kind_plays_in_the_one_card_game_dungeon_the_7_2_const_lists() {
    let Some(data) = real_pack(&[Area::Item, Area::Dungeon]) else {
        return;
    };

    let values = &data.item().const_values;
    let dungeons = &data.dungeon().dungeons;

    let listed: Vec<u32> = (0..3)
        .filter_map(|slot| values.u32_at("CONST_VALUE_GCG_DUNGEON_ID", slot))
        .collect();
    let kind = |id: u32| {
        let row = dungeons.iter().find(|row| row.id.0 == id);
        row.map(|row| row.dungeon_type.as_str())
    };

    assert_eq!(listed, [DUEL_DUNGEON.0, 2163, 2164]);
    assert_eq!(kind(DUEL_DUNGEON.0), Some("DUNGEON_GCG"));
    assert_eq!(kind(2163), Some("DUNGEON_GCG_REPLAY"));
    assert_eq!(kind(2164), Some("DUNGEON_GCG_WATCH"));
}

#[test]
fn the_7_2_const_pairs_the_7_2_clients_tavern_sit_point_with_a_stand_point() {
    let Some(data) = real_pack(&[Area::Gcg, Area::Item]) else {
        return;
    };

    let seating = data.gcg().scene_distributions.iter().next().unwrap();
    let mut tavern = GcgTavern::default();
    tavern.scene.distribution_id = seating.id;

    let sit = sit_point(&tavern, &data, None);
    let stand = stand_point(&data.item().const_values, sit);

    assert_eq!(sit, 8);
    assert_ne!(stand, 0, "the tavern point const pairs no stand with {sit}");
}

#[test]
fn both_7_2_arena_tables_load_with_rows_and_the_value_row_holds_the_run_limits() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let gcg = data.gcg();

    let value = gcg.arena_values.get(1).unwrap();

    assert!(!gcg.arena_schedules.is_empty());
    assert_eq!((value.fail_limit, value.win_limit), (3, 5));
    assert!(gcg.matches.get(value.match_id).is_some());
}

#[test]
fn every_7_2_pve_challenge_offers_three_levels_that_are_games_and_two_affix_lists() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let gcg = data.gcg();

    assert!(!gcg.pve_challenges.is_empty());

    for challenge in gcg.pve_challenges.iter() {
        let games = challenge.level_list.iter().map(|level| level.id);
        let unknown: Vec<u32> = games
            .filter(|game| gcg.games.get(*game).is_none())
            .collect();

        assert_eq!(challenge.level_list.len(), 3, "{}", challenge.id);
        assert!(unknown.is_empty(), "{}: {unknown:?}", challenge.id);
        assert_eq!(challenge.affix_lists.len(), 2, "{}", challenge.id);
    }
}

#[test]
fn every_7_2_endless_swarm_and_puzzle_stage_plays_a_game_and_each_swarm_game_scores() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let gcg = data.gcg();

    assert!(!gcg.pve_infinite_stages.is_empty());
    assert!(!gcg.pve_puzzle_stages.is_empty());
    let stages = gcg
        .pve_infinite_stages
        .iter()
        .chain(gcg.pve_puzzle_stages.iter());
    for stage in stages {
        assert!(gcg.games.get(stage.game_id).is_some(), "{}", stage.id);
    }

    for stage in gcg.pve_infinite_stages.iter() {
        let mut scores = gcg.pve_infinite_scores.iter();
        let scored = scores.any(|row| row.game_id == stage.game_id && row.score > 0);
        assert!(scored, "{}", stage.id);
    }
}

#[test]
fn every_7_2_pve_level_and_offered_affix_scores_above_zero() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let gcg = data.gcg();

    assert!(!gcg.pve_affixes.is_empty());

    for challenge in gcg.pve_challenges.iter() {
        for level in &challenge.level_list {
            assert!(level.base_score > 0, "{}: {}", challenge.id, level.id);
        }

        for affix in challenge.affix_lists.iter().flatten() {
            let score = gcg.pve_affixes.get(*affix).map(|row| row.score);
            assert!(
                score.is_some_and(|score| score > 0),
                "{}: {affix}",
                challenge.id
            );
        }
    }
}

#[test]
fn every_7_2_pve_affix_is_a_skill_or_names_a_challenge_row() {
    let Some(data) = real_pack(&[Area::Gcg]) else {
        return;
    };

    let gcg = data.gcg();
    for row in gcg.pve_affixes.iter() {
        match row.affix_type.as_str() {
            "GCG_AFFIX_CHALLENGE" => assert!(gcg.challenges.get(row.param).is_some(), "{row:?}"),
            "GCG_AFFIX_SKILL" => {}
            other => panic!("affix {} has type {other}", row.id),
        }
    }
}

#[test]
fn every_7_2_quest_level_row_is_its_quest_s_win_step_and_only_7052604_s_level_is_added() {
    let Some(data) = real_pack(&[Area::Gcg, Area::Quest]) else {
        return;
    };

    let (tables, subs) = (data.gcg(), &data.quest().subs);
    let quest = |id: u32| subs.get(QuestId(id));
    let no_rows = GcgTables::default();
    let start = |id| {
        let level = quest_level(tables, id, quest(id));
        level
            .ok_or(StartError::UnknownQuest(id))
            .map_err(|error| error.retcode())
    };

    let rows: BTreeSet<_> = tables
        .quest_levels
        .iter()
        .map(|row| (row.quest_id, row.level_id))
        .collect();
    let known = [
        (7066507, 30111),
        (7066516, 30112),
        (7066602, 20001),
        (7066702, 20002),
        (7066803, 20003),
        (7066903, 20004),
    ];
    assert!(rows.is_superset(&BTreeSet::from(known)), "{rows:?}");
    for (quest_id, level_id) in rows {
        let fallback = quest_level(&no_rows, quest_id, quest(quest_id));
        assert_eq!(fallback, Some(GameId(level_id)), "{quest_id}");
    }

    assert_eq!(start(7052604), Ok(GameId(30111)));
    assert_eq!(start(7066511), Err(Retcode::GCG_QUEST_ID_ERROR));
    assert_eq!(start(7066519), Err(Retcode::GCG_QUEST_ID_ERROR));
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
