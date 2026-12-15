use std::collections::HashSet;

use open_shen_feature_achievement::codex::index::CodexIndex;
use open_shen_feature_achievement::{CodexInput, CodexType};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{ItemId, MonsterId};

fn real_pack(areas: &[Area]) -> Option<ResourcePack> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };

    Some(ResourcePack::load(&config, areas).unwrap())
}

#[test]
fn the_7_2_codex_index_knows_every_live_entry_and_the_slime() {
    let Some(data) = real_pack(&[Area::Achievement, Area::Item, Area::Monster]) else {
        return;
    };

    let tables = data.achievement();
    let index = CodexIndex::build(tables, &data.item().reliquaries);
    let known = |kind, ids: Vec<u32>| {
        let ids: HashSet<u32> = ids
            .into_iter()
            .filter(|id| index.knows(kind, *id))
            .collect();
        ids.len()
    };

    let animals = tables.animal_codex.iter().map(|row| row.id).collect();
    let weapons = tables.weapon_codex.iter().map(|row| row.id).collect();
    let materials = tables.material_codex.iter().map(|row| row.id).collect();
    let quests = tables.quest_codex.iter().map(|row| row.id).collect();
    let views = tables.view_codex.iter().map(|row| row.id).collect();
    let tips = tables.push_tips_codex.iter().map(|row| row.id).collect();
    let books = tables.books_codex.iter().map(|row| row.id).collect();
    let sets = tables.reliquary_codex.iter().map(|row| row.id).collect();

    assert_eq!(
        known(CodexType::Animal, animals),
        by_client(&data, 583, 585)
    );
    assert_eq!(
        known(CodexType::Weapon, weapons),
        by_client(&data, 252, 255)
    );
    assert_eq!(
        known(CodexType::Material, materials),
        by_client(&data, 1184, 1197)
    );
    assert_eq!(known(CodexType::Quest, quests), by_client(&data, 496, 501));
    assert_eq!(known(CodexType::View, views), 275);
    assert_eq!(known(CodexType::Pushtips, tips), by_client(&data, 776, 778));
    assert_eq!(known(CodexType::Books, books), 280);
    assert_eq!(
        known(CodexType::Reliquary, sets),
        by_client(&data, 129, 133)
    );

    let slime = CodexInput::MonsterKilled { monster_id: MonsterId(20_011_201) };
    let unlocked = index.unlock(data.monster(), &slime);
    assert_eq!(unlocked, Some((CodexType::Animal, 20_011_201)));

    let kill = |id| CodexInput::MonsterKilled { monster_id: MonsterId(id) };
    let archdeacon = index.unlock(data.monster(), &kill(22_100_101));
    let crane = index.unlock(data.monster(), &kill(28_030_107));

    assert_eq!(archdeacon, Some((CodexType::Animal, 22_100_501)));
    assert_eq!(crane, Some((CodexType::Animal, 28_030_101)));
}

#[test]
fn a_7_2_artifact_set_needs_every_slot_its_rank_has() {
    let Some(data) = real_pack(&[Area::Achievement, Area::Item, Area::Monster]) else {
        return;
    };

    let index = CodexIndex::build(data.achievement(), &data.item().reliquaries);
    let obtained = |item| CodexInput::ItemObtained { item: ItemId(item) };
    let held = |ids: &[u32]| {
        let ids = ids.to_vec();
        move |item: ItemId| ids.contains(&item.0)
    };

    let flower = index.unlock(data.monster(), &obtained(60_140));
    let circlet = index.unlock(data.monster(), &obtained(83_330));

    assert_eq!(flower, Some((CodexType::Reliquary, 30_106_001)));
    assert_eq!(circlet, Some((CodexType::Reliquary, 30_108_303)));

    let five = [60_110, 60_120, 60_130, 60_140, 60_150];
    assert!(index.suit_complete(30_106_001, held(&five)));
    assert!(!index.suit_complete(30_106_001, held(&five[1..])));
    assert!(index.suit_complete(30_108_303, held(&[83_330])));
}

#[test]
fn the_seven_grouped_7_2_tutorials_share_one_recent_slot() {
    let Some(data) = real_pack(&[Area::Achievement, Area::Item, Area::Watcher]) else {
        return;
    };

    let index = CodexIndex::build(data.achievement(), &data.item().reliquaries)
        .with_push_tip_groups(&data.watcher().push_tips);

    let group = index.push_tip_group(60_400_004);
    let limit = data
        .item()
        .const_values
        .u32_at("CONST_VALUE_CODEX_GUIDE_PAPAM", 1);

    assert_eq!(group, (60_400_004..=60_400_010).collect());
    assert_eq!(limit, Some(5));
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
