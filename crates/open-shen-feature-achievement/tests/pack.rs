use std::collections::HashSet;

use open_shen_feature_achievement::codex::index::CodexIndex;
use open_shen_feature_achievement::{CodexInput, CodexType};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::MonsterId;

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
    let Some(data) = real_pack(&[Area::Achievement, Area::Monster]) else {
        return;
    };
    let tables = data.achievement();
    let index = CodexIndex::build(tables);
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

    assert_eq!(known(CodexType::Animal, animals), 583);
    assert_eq!(known(CodexType::Weapon, weapons), 252);
    assert_eq!(known(CodexType::Material, materials), 1184);
    assert_eq!(known(CodexType::Quest, quests), 496);
    assert_eq!(known(CodexType::View, views), 275);
    assert_eq!(known(CodexType::Pushtips, tips), 776);
    let slime = CodexInput::MonsterKilled {
        monster_id: MonsterId(20_011_201),
    };
    let unlocked = index.unlock(data.monster(), &slime);
    assert_eq!(unlocked, Some((CodexType::Animal, 20_011_201)));
    let kill = |id| CodexInput::MonsterKilled {
        monster_id: MonsterId(id),
    };
    let archdeacon = index.unlock(data.monster(), &kill(22_100_101));
    let crane = index.unlock(data.monster(), &kill(28_030_107));
    assert_eq!(archdeacon, Some((CodexType::Animal, 22_100_501)));
    assert_eq!(crane, Some((CodexType::Animal, 28_030_101)));
}
