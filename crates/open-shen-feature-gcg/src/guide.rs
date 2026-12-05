//! The card game guide: tutorial level groups and the player's place in each.

use std::collections::BTreeMap;

use open_shen_resources::{GcgTables, QuestContentType, SubQuestRow};

use crate::model::GameId;

/// The group a quest's `GCG_GUIDE_PROGRESS` step counts; official reads a server-only quest list.
pub(crate) fn group_of_quest(quest: &SubQuestRow) -> Option<u32> {
    let mut steps = quest.finish_cond.iter();
    let step = steps.find(|step| step.kind.known() == Some(QuestContentType::GcgGuideProgress))?;
    u32::try_from(*step.params.first()?).ok()
}

pub(crate) fn group_of_level(tables: &GcgTables, level: GameId) -> Option<u32> {
    let mut groups = tables.game_groups.iter();
    let group = groups.find(|group| group.level_list.contains(&level.0))?;
    Some(group.id)
}

/// Official `getGuideLevel`: the group's first level not yet won, none once every one is.
pub(crate) fn current_level(
    progress: &BTreeMap<u32, u32>,
    tables: &GcgTables,
    group: u32,
) -> Option<GameId> {
    let levels = &tables.game_groups.get(group)?.level_list;
    let place = progress.get(&group).copied().unwrap_or(0);
    let level = levels.get(usize::try_from(place).ok()?)?;
    Some(GameId(*level))
}

/// Official `onGuideLevelSettle`: only a win of the group's current level moves it on.
pub(crate) fn on_settle(
    progress: &mut BTreeMap<u32, u32>,
    tables: &GcgTables,
    level: GameId,
    won: bool,
) {
    if !won {
        return;
    }

    let Some(group) = group_of_level(tables, level) else {
        return;
    };
    if current_level(progress, tables, group) == Some(level) {
        *progress.entry(group).or_default() += 1;
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgGameGroupRow, QuestContent, Table, TypeName};

    use super::*;

    const GROUP: u32 = 1;

    fn tables() -> GcgTables {
        let group = GcgGameGroupRow {
            id: GROUP,
            level_list: vec![30101, 30102, 30104, 30105],
        };

        GcgTables {
            game_groups: Table::from_rows("groups", vec![group]).unwrap(),
            ..GcgTables::default()
        }
    }

    fn quest(contents: &[(QuestContentType, i64)]) -> SubQuestRow {
        let content = |&(kind, group): &(QuestContentType, i64)| QuestContent {
            kind: TypeName::Known(kind),
            params: vec![group, 0],
            count: 4,
            ..QuestContent::default()
        };

        SubQuestRow {
            finish_cond: contents.iter().map(content).collect(),
            ..SubQuestRow::default()
        }
    }

    #[test]
    fn a_quest_belongs_to_the_group_its_guide_progress_step_counts() {
        let guide = QuestContentType::GcgGuideProgress;
        let talk = QuestContentType::CompleteTalk;

        assert_eq!(group_of_quest(&quest(&[(guide, 1)])), Some(1));
        assert_eq!(group_of_quest(&quest(&[(talk, 2), (guide, 3)])), Some(3));
        assert_eq!(group_of_quest(&quest(&[(talk, 1)])), None);
    }

    #[test]
    fn a_level_belongs_to_the_group_listing_it() {
        let tables = tables();

        assert_eq!(group_of_level(&tables, GameId(30104)), Some(GROUP));
        assert_eq!(group_of_level(&tables, GameId(30111)), None);
    }

    #[test]
    fn the_current_level_is_the_first_one_not_won_and_none_past_the_last() {
        let tables = tables();
        let at = |place| BTreeMap::from([(GROUP, place)]);

        assert_eq!(
            current_level(&BTreeMap::new(), &tables, GROUP),
            Some(GameId(30101))
        );
        assert_eq!(current_level(&at(2), &tables, GROUP), Some(GameId(30104)));
        assert_eq!(current_level(&at(4), &tables, GROUP), None);
        assert_eq!(current_level(&BTreeMap::new(), &tables, GROUP + 1), None);
    }

    #[test]
    fn only_a_won_current_level_moves_its_group_on() {
        let tables = tables();
        let mut progress = BTreeMap::new();

        on_settle(&mut progress, &tables, GameId(30101), false);
        assert!(progress.is_empty());
        on_settle(&mut progress, &tables, GameId(30102), true);
        assert!(progress.is_empty());
        on_settle(&mut progress, &tables, GameId(30101), true);
        assert_eq!(progress, BTreeMap::from([(GROUP, 1)]));
        on_settle(&mut progress, &tables, GameId(30101), true);
        assert_eq!(progress, BTreeMap::from([(GROUP, 1)]));
        on_settle(&mut progress, &tables, GameId(20001), true);
        assert_eq!(progress, BTreeMap::from([(GROUP, 1)]));
    }
}
