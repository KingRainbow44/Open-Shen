//! The item limit type a gadget's or a monster's drop counts under.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ChestDrops, MonsterDropTagLimits, MonsterTables};
use open_shen_types::{DropId, ItemLimitType};
use open_shen_world_scene::kind::SceneDungeon;

use crate::monster::Monster;

/// What spawned a gadget, as official `getGadgetItemLimitType` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnedBy {
    /// A group script entry, with its `isOneoff`.
    Script { is_oneoff: bool },
    /// Official `is_by_quest_`: a quest's `QuestCreateEntityReq`.
    Quest,
    /// A console or client spawn; official's `GM` for a console one is just as uncapped.
    Other,
}

/// Official `LuaConfigMgr::getGadgetItemLimitType`: the script's tag row's, else the scene's.
pub(crate) fn gadget_limit(
    spawned_by: SpawnedBy,
    drop_tag: Option<&str>,
    level: u32,
    chest_drops: &ChestDrops,
    dungeon: bool,
) -> ItemLimitType {
    let is_oneoff = match spawned_by {
        SpawnedBy::Other => return ItemLimitType::NONE,
        SpawnedBy::Quest => true,
        SpawnedBy::Script { is_oneoff } => {
            if let Some(tag) = drop_tag.filter(|tag| !tag.is_empty()) {
                return chest_drops
                    .find(tag, level)
                    .map_or(ItemLimitType::NONE, |row| ItemLimitType(row.source_type));
            }
            is_oneoff
        }
    };

    scene_limit(is_oneoff, dungeon)
}

/// Official `Monster::getMonsterItemLimitType`; `script_oneoff` is `None` without a script.
pub(crate) fn monster_limit(
    script_oneoff: Option<bool>,
    drop: Option<DropId>,
    drop_tag: Option<&str>,
    tag_limits: &MonsterDropTagLimits,
    dungeon: bool,
) -> ItemLimitType {
    let tag = drop_tag.filter(|tag| !tag.is_empty());
    match (drop, script_oneoff, tag) {
        (None, _, tag) => tag.map_or(ItemLimitType::NONE, |tag| tag_limits.get(tag)),
        (Some(_), Some(_), Some(tag)) => tag_limits.get(tag),
        (Some(_), oneoff, _) => scene_limit(oneoff.unwrap_or(false), dungeon),
    }
}

/// Official `getCurrentMonsterDropTag` at the death: a tagged poly drop type takes its overload's.
pub(crate) fn death_drop(
    tables: &MonsterTables,
    monster: &Monster,
    value: impl FnOnce(&str) -> Option<f32>,
) -> (Option<String>, ItemLimitType) {
    let held = (monster.drop_tag.clone(), monster.drop_limit);
    if monster.drop_tag.as_deref().is_none_or(str::is_empty) {
        return held;
    }
    let Some(tag) = tables.poly_drop_tag(monster.monster_id, value) else {
        return held;
    };

    let limit = match monster.drop {
        Some(_) => monster.drop_limit,
        None => tables.drop_tag_limits.get(tag),
    };
    (Some(tag.to_owned()), limit)
}

/// Official `getSceneItemLimitType`.
fn scene_limit(is_oneoff: bool, dungeon: bool) -> ItemLimitType {
    match (dungeon, is_oneoff) {
        (true, true) => ItemLimitType::ONEOFF_DUNGEON_DROP,
        (true, false) => ItemLimitType::DAILY_DUNGEON_DROP,
        (false, true) => ItemLimitType::ONEOFF_BIG_WORLD_DROP,
        (false, false) => ItemLimitType::DAILY_BIG_WORLD_DROP,
    }
}

/// Official reads the scene excel's type; every scene a world runs has one.
pub(crate) fn in_dungeon(world: &World, scene: Entity) -> bool {
    world.get::<SceneDungeon>(scene).is_some()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::MonsterBornType;
    use open_shen_resources::{
        ChestDropRow, MonsterPolyDrops, MonsterRelOverloadRow, MonsterRelationshipRow,
    };
    use open_shen_types::MonsterId;

    use super::*;
    use crate::monster::MonsterKind;

    const SCRIPT: SpawnedBy = SpawnedBy::Script { is_oneoff: false };
    const ONEOFF_SCRIPT: SpawnedBy = SpawnedBy::Script { is_oneoff: true };

    fn chest_drops() -> ChestDrops {
        let row = |min_level, source_type| ChestDropRow {
            drop_tag: "puzzle".into(),
            min_level,
            drop_id: DropId(1),
            drop_count: 1,
            source_type,
        };
        ChestDrops::from_rows("chest drops", vec![row(1, 24), row(30, 19)]).unwrap()
    }

    fn tag_limits() -> MonsterDropTagLimits {
        let row = MonsterRelationshipRow {
            tag_str: "slime".into(),
            monster_rarity: "MONSTER_RARITY_SMALL_MONSTER".into(),
            ..MonsterRelationshipRow::default()
        };
        MonsterDropTagLimits::from_rows("relationships", vec![row]).unwrap()
    }

    #[test]
    fn a_script_gadget_with_a_drop_tag_takes_its_rows_source_type_at_its_level() {
        let drops = chest_drops();
        let limit = |level| gadget_limit(ONEOFF_SCRIPT, Some("puzzle"), level, &drops, true);

        assert_eq!(limit(1), ItemLimitType(24));
        assert_eq!(limit(40), ItemLimitType(19));
        assert_eq!(limit(0), ItemLimitType::NONE);
        let unlisted = gadget_limit(SCRIPT, Some("unlisted"), 1, &drops, false);
        assert_eq!(unlisted, ItemLimitType::NONE);
    }

    #[test]
    fn a_script_gadget_without_a_drop_tag_takes_the_scenes_limit_by_its_oneoff() {
        let drops = chest_drops();
        let limit = |by, tag, dungeon| gadget_limit(by, tag, 1, &drops, dungeon);

        assert_eq!(
            limit(SCRIPT, None, false),
            ItemLimitType::DAILY_BIG_WORLD_DROP
        );
        assert_eq!(
            limit(ONEOFF_SCRIPT, Some(""), false),
            ItemLimitType::ONEOFF_BIG_WORLD_DROP
        );
        assert_eq!(limit(SCRIPT, None, true), ItemLimitType::DAILY_DUNGEON_DROP);
        assert_eq!(
            limit(ONEOFF_SCRIPT, None, true),
            ItemLimitType::ONEOFF_DUNGEON_DROP
        );
    }

    #[test]
    fn a_quest_gadget_takes_the_one_off_scene_limit_and_any_other_none() {
        let drops = chest_drops();
        let limit = |by, dungeon| gadget_limit(by, Some("puzzle"), 1, &drops, dungeon);

        assert_eq!(
            limit(SpawnedBy::Quest, false),
            ItemLimitType::ONEOFF_BIG_WORLD_DROP
        );
        assert_eq!(
            limit(SpawnedBy::Quest, true),
            ItemLimitType::ONEOFF_DUNGEON_DROP
        );
        assert_eq!(limit(SpawnedBy::Other, false), ItemLimitType::NONE);
    }

    #[test]
    fn a_monster_with_a_drop_id_takes_its_script_tags_limit_else_the_scenes() {
        let tags = tag_limits();
        let drop = Some(DropId(1));
        let limit = |oneoff, tag, dungeon| monster_limit(oneoff, drop, tag, &tags, dungeon);

        assert_eq!(
            limit(Some(false), Some("slime"), false),
            ItemLimitType::SMALL_MONSTER_DIE
        );
        assert_eq!(
            limit(Some(true), None, false),
            ItemLimitType::ONEOFF_BIG_WORLD_DROP
        );
        assert_eq!(
            limit(Some(false), None, true),
            ItemLimitType::DAILY_DUNGEON_DROP
        );
        assert_eq!(
            limit(None, None, false),
            ItemLimitType::DAILY_BIG_WORLD_DROP
        );
    }

    #[test]
    fn a_monster_without_a_drop_id_takes_its_tags_limit_or_none() {
        let tags = tag_limits();
        let limit = |tag| monster_limit(Some(true), None, tag, &tags, true);

        assert_eq!(limit(Some("slime")), ItemLimitType::SMALL_MONSTER_DIE);
        assert_eq!(limit(Some("unlisted")), ItemLimitType::NONE);
        assert_eq!(limit(None), ItemLimitType::NONE);
    }

    const FUNGUS: MonsterId = MonsterId(26090101);

    fn fungus_tables() -> MonsterTables {
        let relationships: Vec<MonsterRelationshipRow> = serde_json::from_str(
            r#"[{"LOLEANKNHEC": true, "id": 60901, "monsterRarity": "MONSTER_RARITY_SMALL_MONSTER",
                 "tagStr": "蕈兽"}]"#,
        )
        .unwrap();
        let overloads: Vec<MonsterRelOverloadRow> = serde_json::from_str(
            r#"[{"FMFBICLMFGM": "MONSTER_POLY_DROP_GV", "PMBGKPBBFKO": "_MONSTER_FUNGUSSTATE_",
                 "id": 60901, "LHLKAEFEFNK": [{"OIMJONFKJDG": "异化蕈兽",
                 "monsterRarity": "MONSTER_RARITY_ELITE_MONSTER", "paramList": [1, 2]}]}]"#,
        )
        .unwrap();
        let poly_drops = MonsterPolyDrops::from_rows("rel", &relationships, &overloads).unwrap();
        let mut drop_tag_limits = MonsterDropTagLimits::from_rows("rel", relationships).unwrap();
        drop_tag_limits
            .add_overloads("overload", &overloads)
            .unwrap();

        MonsterTables {
            poly_drops,
            drop_tag_limits,
            ..MonsterTables::default()
        }
    }

    fn monster(monster_id: MonsterId, drop: Option<DropId>, drop_tag: Option<&str>) -> Monster {
        Monster {
            monster_id,
            kind: MonsterKind::Ordinary,
            born: MonsterBornType::DEFAULT,
            level: 1,
            pose_id: 0,
            init_pose_id: 0,
            affixes: Vec::new(),
            is_elite: false,
            title_id: 0,
            special_name_id: 0,
            ai_config_id: 0,
            drop,
            drop_tag: drop_tag.map(str::to_owned),
            drop_limit: ItemLimitType::SMALL_MONSTER_DIE,
            weapons: Vec::new(),
        }
    }

    #[test]
    fn a_tagged_poly_drop_monster_dies_with_the_tag_and_limit_its_value_picks() {
        let tables = fungus_tables();
        let fungus = monster(FUNGUS, None, Some("蕈兽"));

        let picked = death_drop(&tables, &fungus, |_| Some(2.0));
        let unset = death_drop(&tables, &fungus, |_| None);

        assert_eq!(
            picked,
            (
                Some("异化蕈兽".to_owned()),
                ItemLimitType::ELITE_MONSTER_DIE
            )
        );
        assert_eq!(
            unset,
            (Some("蕈兽".to_owned()), ItemLimitType::SMALL_MONSTER_DIE)
        );
    }

    #[test]
    fn a_poly_drop_monster_with_a_drop_id_keeps_its_spawn_limit() {
        let tables = fungus_tables();
        let fungus = monster(FUNGUS, Some(DropId(1)), Some("蕈兽"));

        let died = death_drop(&tables, &fungus, |_| Some(1.0));

        assert_eq!(
            died,
            (
                Some("异化蕈兽".to_owned()),
                ItemLimitType::SMALL_MONSTER_DIE
            )
        );
    }

    #[test]
    fn an_untagged_or_plain_monster_keeps_its_spawn_tag_and_limit() {
        let tables = fungus_tables();
        let untagged = monster(FUNGUS, None, None);
        let plain = monster(MonsterId(21010101), None, Some("丘丘人"));

        let untagged = death_drop(&tables, &untagged, |_| Some(1.0));
        let plain = death_drop(&tables, &plain, |_| Some(1.0));

        assert_eq!(untagged, (None, ItemLimitType::SMALL_MONSTER_DIE));
        assert_eq!(
            plain,
            (Some("丘丘人".to_owned()), ItemLimitType::SMALL_MONSTER_DIE)
        );
    }
}
