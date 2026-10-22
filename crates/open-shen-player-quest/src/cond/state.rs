//! Accept conds on another quest's state.

use open_shen_resources::QuestCond;
use open_shen_types::QuestId;

use crate::api::state;
use crate::cond::CondCx;

/// Official `getQuestState`: a quest never accepted, or with no row, reads as `None` (0).
fn named_state(cx: &CondCx, cond: &QuestCond) -> Option<(i64, i64)> {
    let [quest, want, ..] = cond.params[..] else {
        return None;
    };
    let have =
        u32::try_from(quest).map_or(0, |quest| state(cx.world, cx.player, QuestId(quest)).code());
    Some((i64::from(have), want))
}

pub(super) fn state_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    named_state(cx, cond).is_some_and(|(have, want)| have == want)
}

pub(super) fn state_not_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    named_state(cx, cond).is_some_and(|(have, want)| have != want)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestCondType, TypeName};

    use super::*;
    use crate::state::QuestState;
    use crate::testing::{Harness, MAIN, QUEST};

    fn on(quest: u32, state: QuestState) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![i64::from(quest), i64::from(state.code())],
            ..QuestCond::default()
        }
    }

    fn cx(harness: &Harness) -> CondCx<'_> {
        CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        }
    }

    #[test]
    fn state_equal_holds_only_for_the_named_state() {
        let harness = Harness::with_live_quest();
        let cx = cx(&harness);

        assert!(state_equal(&cx, &on(QUEST.0, QuestState::Unfinished)));
        assert!(!state_equal(&cx, &on(QUEST.0, QuestState::Finished)));
        assert!(!state_not_equal(&cx, &on(QUEST.0, QuestState::Unfinished)));
        let short = QuestCond {
            params: vec![i64::from(QUEST.0)],
            ..on(QUEST.0, QuestState::None)
        };
        assert!(!state_equal(&cx, &short));
        assert!(!state_not_equal(&cx, &short));
    }

    #[test]
    fn state_not_equal_holds_for_a_quest_that_never_existed() {
        let harness = Harness::new();
        let cx = cx(&harness);

        assert!(state_not_equal(&cx, &on(QUEST.0, QuestState::Finished)));
        assert!(state_equal(&cx, &on(QUEST.0, QuestState::None)));
        assert!(state_equal(&cx, &on(4242, QuestState::None)));
        assert!(!state_equal(&cx, &on(4242, QuestState::Unfinished)));
    }
}
