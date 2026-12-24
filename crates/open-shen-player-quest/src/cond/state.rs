//! Accept conds on the state of another quest or an Abyss war level.

use open_shen_resources::QuestCond;
use open_shen_types::QuestId;

use crate::api::state;
use crate::cond::CondCx;
use crate::exec::state::ExecState;
use crate::state::QuestState;

/// A quest never accepted, or with no row, reads as `None` (0).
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

/// 7.2 client's check: `params[0]` started or finished, `params[1]` not ended, missing is quest 0.
pub(super) fn state_interval(cx: &CondCx, cond: &QuestCond) -> bool {
    let state_of = |index: usize| {
        let quest = cond.params.get(index).copied().unwrap_or(0);
        u32::try_from(quest).map_or(QuestState::None, |quest| {
            state(cx.world, cx.player, QuestId(quest))
        })
    };

    let started = matches!(state_of(0), QuestState::Unfinished | QuestState::Finished);
    let ended = matches!(state_of(1), QuestState::Finished | QuestState::Failed);

    started && !ended
}

/// `[6, 3]` as the content of the same name: a level, then its state, 0 when unset.
///
/// The client never reads this one, its evaluator answers false.
pub(super) fn abyss_war_level_state_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    let [level, want, ..] = cond.params[..] else {
        return false;
    };

    let levels = cx
        .world
        .get::<ExecState>(cx.player)
        .map(|state| &state.abyss_war.levels);
    let have = u32::try_from(level)
        .ok()
        .and_then(|level| levels?.get(&level).copied())
        .unwrap_or(0);

    i64::from(have) == want
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestCondType, TypeName};

    use super::*;
    use crate::exec::state::{ABYSS_WAR_STARTED, exec_state};
    use crate::state::{QuestBook, SubQuest};
    use crate::testing::{Harness, MAIN, NEXT, QUEST};

    fn on(quest: u32, state: QuestState) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![i64::from(quest), i64::from(state.code())],
            ..QuestCond::default()
        }
    }

    fn set_state(harness: &mut Harness, quest: QuestId, state: QuestState) {
        let live = SubQuest {
            id: quest,
            main: MAIN,
            state,
            ..SubQuest::default()
        };
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.quests.insert(quest, live);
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
    fn state_interval_holds_from_the_first_quest_s_start_until_the_second_ends() {
        let mut harness = Harness::new();
        let interval = QuestCond {
            kind: TypeName::Known(QuestCondType::StateInterval),
            params: vec![i64::from(QUEST.0), i64::from(NEXT.0)],
            ..QuestCond::default()
        };

        let holds = |harness: &Harness| state_interval(&cx(harness), &interval);
        assert!(!holds(&harness));

        set_state(&mut harness, QUEST, QuestState::Unfinished);
        assert!(holds(&harness));
        set_state(&mut harness, QUEST, QuestState::Finished);
        assert!(holds(&harness));
        set_state(&mut harness, NEXT, QuestState::Unfinished);
        assert!(holds(&harness));
        set_state(&mut harness, NEXT, QuestState::Finished);
        assert!(!holds(&harness));
        set_state(&mut harness, NEXT, QuestState::Failed);
        assert!(!holds(&harness));
        set_state(&mut harness, QUEST, QuestState::Failed);
        set_state(&mut harness, NEXT, QuestState::Unstarted);
        assert!(!holds(&harness));

        let short = QuestCond {
            params: vec![i64::from(QUEST.0)],
            ..interval.clone()
        };

        let empty = QuestCond { params: vec![], ..interval.clone() };
        set_state(&mut harness, QUEST, QuestState::Unfinished);
        assert!(state_interval(&cx(&harness), &short));
        assert!(!state_interval(&cx(&harness), &empty));
    }

    #[test]
    fn a_level_holds_in_the_state_the_player_s_pick_gave_it_and_unset_is_0() {
        let mut harness = Harness::new();
        let level = |id: i64, want: i64| QuestCond {
            kind: TypeName::Known(QuestCondType::AbyssWarLevelStateEqual),
            params: vec![id, want],
            ..QuestCond::default()
        };
        let running = i64::from(ABYSS_WAR_STARTED);
        assert!(!abyss_war_level_state_equal(
            &cx(&harness),
            &level(6, running)
        ));

        let state = &mut *exec_state(&mut harness.world, harness.player);
        state.abyss_war.levels.insert(6, ABYSS_WAR_STARTED);

        assert!(abyss_war_level_state_equal(
            &cx(&harness),
            &level(6, running)
        ));
        assert!(!abyss_war_level_state_equal(
            &cx(&harness),
            &level(7, running)
        ));
        assert!(abyss_war_level_state_equal(&cx(&harness), &level(7, 0)));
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
