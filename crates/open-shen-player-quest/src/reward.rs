//! Official `ParentQuest::finish`'s reward grant.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{MainQuestRow, reward};
use open_shen_types::{ItemLimitType, MainQuestId};
use tracing::warn;

use crate::state::QuestBook;
use crate::tables;

/// The main's `rewardIdList[reward_index]`; an index past the list or a zero id grants nothing.
pub(crate) fn grant(world: &mut World, player: Entity, main: MainQuestId) {
    let data = tables(world);
    let Some(row) = data.quest().mains.get(main) else {
        return;
    };
    let Some(index) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.parent(main))
        .map(|parent| parent.reward_index)
    else {
        return;
    };
    if row.reward_id_list.is_empty() {
        return;
    }
    let Some(&reward_id) = row.reward_id_list.get(index as usize) else {
        warn!(
            "parent {main}: reward index {index} past {:?}",
            row.reward_id_list
        );
        return;
    };
    if reward_id.0 == 0 {
        return;
    }

    match reward::items(&data, reward_id) {
        Ok(items) => {
            let reason = ActionReason {
                quest_id: main.0,
                ..ActionReason::limited(ActionReasonType::QUEST_REWARD, item_limit(row))
            };
            if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
                item::grant(world, player, &items, reason);
            }
        }
        Err(error) => warn!("parent {main}: {error}"),
    }
}

/// Official `getParentQuestItemLimitType` without its activity type, a column 7.2 mains lack.
fn item_limit(row: &MainQuestRow) -> ItemLimitType {
    if row.repeatable {
        ItemLimitType::REPEATABLE_QUEST_REWARD
    } else {
        ItemLimitType::QUEST
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item;
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{ActionReasonType, ItemAddHintNotify};
    use open_shen_resources::MainQuestRow;
    use open_shen_types::{ItemId, ItemLimitType};

    use super::item_limit;
    use crate::ops::QuestOp;
    use crate::testing::{Harness, MAIN, NEXT, QUEST, REWARD_MORA, kinds};

    const MORA: ItemId = ItemId(202);

    fn mora(harness: &Harness) -> u32 {
        item::count(&harness.world, harness.player, MORA)
    }

    #[test]
    fn finish_parent_grants_the_reward_once() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        assert_eq!(mora(&harness), REWARD_MORA);

        harness.push(QuestOp::FinishParent { main: MAIN });
        assert_eq!(mora(&harness), REWARD_MORA);
    }

    #[test]
    fn the_finished_parent_update_goes_out_before_the_reward_items() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();

        harness.push(QuestOp::Finish { quest: NEXT });

        let sent = kinds(&harness.sent());
        let at = |kind| sent.iter().position(|&sent| sent == kind).unwrap();
        let parent = at(MessageKind::FinishedParentQuestUpdateNotify);
        assert!(parent < at(MessageKind::PlayerPropNotify), "{sent:?}");
        assert!(parent < at(MessageKind::ItemAddHintNotify), "{sent:?}");
    }

    #[test]
    fn the_reward_hint_names_its_parent_quest() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();

        harness.push(QuestOp::Finish { quest: NEXT });

        let hint = harness
            .sent()
            .into_iter()
            .find(|packet| packet.kind() == MessageKind::ItemAddHintNotify)
            .map(|packet| ItemAddHintNotify::try_from(packet).unwrap())
            .unwrap();
        assert_eq!(hint.reason, ActionReasonType::QUEST_REWARD.0 as u32);
        assert_eq!(hint.quest_id, MAIN.0);
        // Official 3.4 hides it only for a gadget's general reward, never for a quest's.
        assert!(!hint.is_general_reward_hidden);
    }

    #[test]
    fn a_reward_index_past_the_list_grants_nothing() {
        let mut harness = Harness::with_live_quest();
        let mut book = harness
            .world
            .get_mut::<crate::state::QuestBook>(harness.player)
            .unwrap();
        book.parents.get_mut(&MAIN).unwrap().reward_index = 1;

        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        assert_eq!(mora(&harness), 0);
    }

    #[test]
    fn a_parent_quest_rewards_under_the_quest_type_or_the_repeatable_one() {
        let once = MainQuestRow::default();
        let repeatable = MainQuestRow {
            repeatable: true,
            ..MainQuestRow::default()
        };

        assert_eq!(item_limit(&once), ItemLimitType::QUEST);
        assert_eq!(
            item_limit(&repeatable),
            ItemLimitType::REPEATABLE_QUEST_REWARD
        );
    }
}
